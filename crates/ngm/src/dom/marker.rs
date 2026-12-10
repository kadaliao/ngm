//! Where an SVG shape's markers go, and which way they point, as Blink
//! works it out (`SVGMarkerDataBuilder`): a marker at every vertex, the
//! first a start marker, the last an end marker, the rest mid markers;
//! each turned along the path there (`orient="auto"`).
//!
//! A path's data is read as Blink normalizes it for markers: absolute,
//! H and V as lines, quadratics as cubics, and an arc as one cubic with
//! the arc's tangents at its ends, so the pieces an arc is drawn in make
//! no vertices.

use vello::kurbo::{Arc, BezPath, PathEl, Point, SvgArc, Vec2};

/// A piece of a path, in absolute coordinates.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(Point),
    Line(Point),
    Cubic(Point, Point, Point),
    Close,
}

/// Which marker goes at a vertex.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Start,
    Mid,
    End,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Position {
    pub kind: Kind,
    pub at: Point,
    /// Degrees, clockwise from the x axis.
    pub angle: f64,
}

/// A path's pieces (a `<line>`'s, a `<polyline>`'s, a `<polygon>`'s).
pub fn of_path(path: &BezPath) -> Vec<Seg> {
    let mut out = Vec::new();
    let mut at = Point::ZERO;
    for el in path.elements() {
        out.push(match *el {
            PathEl::MoveTo(p) => Seg::Move(p),
            PathEl::LineTo(p) => Seg::Line(p),
            PathEl::QuadTo(q, p) => quad(at, q, p),
            PathEl::CurveTo(a, b, p) => Seg::Cubic(a, b, p),
            PathEl::ClosePath => Seg::Close,
        });
        at = match *el {
            PathEl::MoveTo(p) | PathEl::LineTo(p) | PathEl::QuadTo(_, p) | PathEl::CurveTo(_, _, p) => p,
            PathEl::ClosePath => at,
        };
    }
    out
}

/// A quadratic from `from` as the cubic that draws it.
fn quad(from: Point, q: Point, to: Point) -> Seg {
    Seg::Cubic(from + (q - from) * (2.0 / 3.0), to + (q - to) * (2.0 / 3.0), to)
}

/// Path data's pieces, up to the first that doesn't read.
pub fn segments(d: &str) -> Vec<Seg> {
    let mut r = Reader { b: d.as_bytes(), i: 0 };
    let mut out = Vec::new();
    let (mut at, mut start) = (Point::ZERO, Point::ZERO);
    // The control point a smooth curve reflects: a cubic's second, a
    // quadratic's one.
    let (mut last_cubic, mut last_quad): (Option<Point>, Option<Point>) = (None, None);
    let mut command: Option<u8> = None;
    r.space();
    while r.i < r.b.len() {
        let c = r.b[r.i];
        let cmd = if c.is_ascii_alphabetic() {
            r.i += 1;
            r.space();
            c
        } else {
            // More numbers: the command again (after a move, a line).
            match command {
                Some(b'M') => b'L',
                Some(b'm') => b'l',
                Some(c) if !matches!(c, b'Z' | b'z') => c,
                _ => break,
            }
        };
        if command.is_none() && !matches!(cmd, b'M' | b'm') {
            break;
        }
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { at.to_vec2() } else { Vec2::ZERO };
        let point = |r: &mut Reader| -> Option<Point> { Some(Point::new(r.number()?, r.number()?) + base) };
        let seg = match cmd.to_ascii_uppercase() {
            b'M' => point(&mut r).map(Seg::Move),
            b'L' => point(&mut r).map(Seg::Line),
            b'H' => r.number().map(|x| Seg::Line(Point::new(x + base.x, at.y))),
            b'V' => r.number().map(|y| Seg::Line(Point::new(at.x, y + base.y))),
            b'C' => (|| Some(Seg::Cubic(point(&mut r)?, point(&mut r)?, point(&mut r)?)))(),
            b'S' => (|| {
                let a = last_cubic.map_or(at, |c| at + (at - c));
                Some(Seg::Cubic(a, point(&mut r)?, point(&mut r)?))
            })(),
            b'Q' => (|| {
                let q = point(&mut r)?;
                Some((q, point(&mut r)?))
            })()
            .map(|(q, p)| {
                last_quad = Some(q);
                quad(at, q, p)
            }),
            b'T' => point(&mut r).map(|p| {
                let q = last_quad.map_or(at, |q| at + (at - q));
                last_quad = Some(q);
                quad(at, q, p)
            }),
            b'A' => (|| {
                let (rx, ry, rotation) = (r.number()?, r.number()?, r.number()?);
                let (large, sweep) = (r.flag()?, r.flag()?);
                let to = point(&mut r)?;
                Some(arc(at, to, rx, ry, rotation, large, sweep))
            })(),
            b'Z' => Some(Seg::Close),
            _ => None,
        };
        let Some(seg) = seg else { break };
        if !matches!(cmd.to_ascii_uppercase(), b'Q' | b'T') {
            last_quad = None;
        }
        last_cubic = match (seg, cmd.to_ascii_uppercase()) {
            (Seg::Cubic(_, b, _), b'C' | b'S') => Some(b),
            _ => None,
        };
        match seg {
            Seg::Move(p) => (at, start) = (p, p),
            Seg::Line(p) | Seg::Cubic(_, _, p) => at = p,
            Seg::Close => at = start,
        }
        out.push(seg);
        command = Some(cmd);
        r.space();
        if r.i < r.b.len() && r.b[r.i] == b',' {
            r.i += 1;
            r.space();
        }
    }
    out
}

/// An arc as one cubic with its tangents at either end, or a line where
/// there is no arc (no radius, or ending where it starts).
fn arc(from: Point, to: Point, rx: f64, ry: f64, rotation: f64, large: bool, sweep: bool) -> Seg {
    let svg = SvgArc { from, to, radii: Vec2::new(rx, ry), x_rotation: rotation.to_radians(), large_arc: large, sweep };
    let Some(arc) = Arc::from_svg_arc(&svg) else { return Seg::Line(to) };
    let cubics: Vec<(Point, Point)> = arc
        .append_iter(0.1)
        .filter_map(|el| match el {
            PathEl::CurveTo(a, b, _) => Some((a, b)),
            _ => None,
        })
        .collect();
    match (cubics.first(), cubics.last()) {
        (Some(first), Some(last)) => Seg::Cubic(first.0, last.1, to),
        _ => Seg::Line(to),
    }
}

struct Reader<'a> {
    b: &'a [u8],
    i: usize,
}

impl Reader<'_> {
    fn space(&mut self) {
        while self.i < self.b.len() && matches!(self.b[self.i], b' ' | b'\t' | b'\n' | b'\r' | b'\x0c') {
            self.i += 1;
        }
    }

    /// A number, and the comma or space after it.
    fn number(&mut self) -> Option<f64> {
        let (b, from) = (self.b, self.i);
        let mut i = from;
        if i < b.len() && matches!(b[i], b'+' | b'-') {
            i += 1;
        }
        let digits = |i: &mut usize| {
            let s = *i;
            while *i < b.len() && b[*i].is_ascii_digit() {
                *i += 1;
            }
            *i > s
        };
        let whole = digits(&mut i);
        let mut fraction = false;
        if i < b.len() && b[i] == b'.' {
            i += 1;
            fraction = digits(&mut i);
        }
        if !whole && !fraction {
            return None;
        }
        // An exponent only where digits follow (not the `e` of a unit).
        if i < b.len() && matches!(b[i], b'e' | b'E') {
            let mut j = i + 1;
            if j < b.len() && matches!(b[j], b'+' | b'-') {
                j += 1;
            }
            if digits(&mut j) {
                i = j;
            }
        }
        let n: f64 = std::str::from_utf8(&b[from..i]).ok()?.parse().ok()?;
        self.i = i;
        self.separator();
        Some(n)
    }

    /// An arc's flag: one character, with nothing needed after it.
    fn flag(&mut self) -> Option<bool> {
        let f = match self.b.get(self.i)? {
            b'0' => false,
            b'1' => true,
            _ => return None,
        };
        self.i += 1;
        self.separator();
        Some(f)
    }

    fn separator(&mut self) {
        self.space();
        if self.i < self.b.len() && self.b[self.i] == b',' {
            self.i += 1;
            self.space();
        }
    }
}

/// The markers' places along `segs`, and their angles for `orient="auto"`.
pub fn positions(segs: &[Seg]) -> Vec<Position> {
    #[derive(Clone, Copy, PartialEq)]
    enum Last {
        Move,
        Other,
        Close,
    }
    let mut out: Vec<Position> = Vec::new();
    let (mut origin, mut start) = (Point::ZERO, Point::ZERO);
    let (mut slope_in, mut slope_out, mut start_out) = (Vec2::ZERO, Vec2::ZERO, Vec2::ZERO);
    let mut last = Last::Move;
    let mut start_index = 0;
    let degrees = |v: Vec2| v.y.atan2(v.x).to_degrees();
    // The angle at the vertex before: along the way in at the end of a
    // subpath, the way out at its start, else halfway between.
    let settle = |out: &mut Vec<Position>, last: Last, ends: bool, slope_in: Vec2, slope_out: &mut Vec2, start_out: Vec2, start_index: usize| {
        if last == Last::Close {
            *slope_out = start_out;
        }
        let (a, b) = (degrees(slope_in), degrees(*slope_out));
        let angle = if last == Last::Close || (!ends && last != Last::Move) {
            let a = if a - b > 180.0 || a - b <= -180.0 { a + 360.0 } else { a };
            (a + b) / 2.0
        } else if ends {
            a
        } else {
            b
        };
        let angle = angle as f32 as f64;
        // Closing a subpath turns its first marker too.
        if last == Last::Close {
            out[start_index].angle = angle;
        }
        out.last_mut().unwrap().angle = angle;
    };
    for seg in segs {
        // Where the piece ends, and which way it leaves and arrives.
        let (at, leave, arrive) = match *seg {
            Seg::Move(p) | Seg::Line(p) => (p, p - origin, p - origin),
            Seg::Cubic(a, b, p) => {
                let (mut leave, mut arrive) = (a - origin, p - b);
                // A control point on an end: as a quadratic of the other three.
                let quad = |s: Point, c: Point, e: Point| {
                    let (l, r) = (c - s, e - c);
                    if l == Vec2::ZERO {
                        (r, r)
                    } else if r == Vec2::ZERO {
                        (l, l)
                    } else {
                        (l, r)
                    }
                };
                if leave == Vec2::ZERO {
                    (leave, arrive) = quad(a, b, p);
                } else if arrive == Vec2::ZERO {
                    (leave, arrive) = quad(origin, a, b);
                }
                (p, leave, arrive)
            }
            Seg::Close => {
                let mut t = start - origin;
                if last != Last::Move && t == Vec2::ZERO {
                    t = start_out;
                }
                (start, t, t)
            }
        };
        slope_out = leave;
        if last == Last::Move {
            start_out = slope_out;
        }
        let moves = matches!(seg, Seg::Move(_));
        if !out.is_empty() {
            settle(&mut out, last, moves, slope_in, &mut slope_out, start_out, start_index);
        }
        slope_in = arrive;
        origin = at;
        if moves {
            start = at;
            start_index = out.len();
        }
        last = match seg {
            Seg::Move(_) => Last::Move,
            Seg::Close => Last::Close,
            _ => Last::Other,
        };
        out.push(Position { kind: if out.is_empty() { Kind::Start } else { Kind::Mid }, at, angle: 0.0 });
    }
    if !out.is_empty() {
        settle(&mut out, last, true, slope_in, &mut slope_out, start_out, start_index);
        out.last_mut().unwrap().kind = Kind::End;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn angles(d: &str) -> Vec<(Kind, (f64, f64), f64)> {
        positions(&segments(d)).iter().map(|p| (p.kind, (p.at.x, p.at.y), (p.angle * 100.0).round() / 100.0)).collect()
    }

    #[test]
    fn reads_path_data() {
        assert_eq!(segments("M10,20l5-5h3V0"), vec![Seg::Move(Point::new(10.0, 20.0)), Seg::Line(Point::new(15.0, 15.0)), Seg::Line(Point::new(18.0, 15.0)), Seg::Line(Point::new(18.0, 0.0))]);
        // Implicit lines after a move; numbers packed together; an error stops it.
        assert_eq!(segments("m1 1 2 2-1.5.5z x 3").len(), 4);
        // Arc flags packed with the numbers after them.
        assert!(matches!(segments("M0 0a5 5 0 0110 0")[1], Seg::Cubic(_, _, p) if p == Point::new(10.0, 0.0)));
        // A smooth cubic reflects the last control point.
        assert_eq!(segments("M0 0C0 10 10 10 10 0S20 -10 20 0")[2], Seg::Cubic(Point::new(10.0, -10.0), Point::new(20.0, -10.0), Point::new(20.0, 0.0)));
        // Nothing before a move.
        assert!(segments("L 10 10").is_empty());
    }

    #[test]
    fn markers_turn_with_the_path() {
        // A line: both ends along it.
        assert_eq!(angles("M0 0L10 10"), vec![(Kind::Start, (0.0, 0.0), 45.0), (Kind::End, (10.0, 10.0), 45.0)]);
        // A corner: halfway between the ways in and out.
        assert_eq!(angles("M0 0L10 0L10 10")[1].2, 45.0);
        // Closed: every corner bisected, the first by the closing side too.
        let t = angles("M0 0L10 0L10 10Z");
        assert_eq!(t.iter().map(|p| p.2).collect::<Vec<_>>(), vec![-67.5, 45.0, 157.5, -67.5]);
        // A curve: its tangents at the ends.
        assert_eq!(angles("M0 0C0 10 10 10 10 0").iter().map(|p| p.2).collect::<Vec<_>>(), vec![90.0, -90.0]);
        // An arc is one piece: a half circle from left to right, sweeping down then up.
        let a = angles("M0 0A5 5 0 0 0 10 0");
        assert_eq!(a.iter().map(|p| p.2).collect::<Vec<_>>(), vec![90.0, -90.0]);
        // No length: 0.
        assert_eq!(angles("M5 5L5 5")[1].2, 0.0);
        // A new subpath: its first vertex points the way out.
        assert_eq!(angles("M0 0L10 0M20 0L20 10")[2], (Kind::Mid, (20.0, 0.0), 90.0));
    }
}
