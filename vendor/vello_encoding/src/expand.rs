// Copyright 2026 the ngm authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! ngm: outlines grown by a box, as CoreGraphics dilates smoothed glyphs.

use peniko::kurbo::{
    Affine, BezPath, ParamCurve, ParamCurveArea, ParamCurveDeriv, ParamCurveExtrema, PathEl,
    PathSeg, Point, Vec2,
};

/// The corners of the box, counterclockwise (x right, y up).
const CORNERS: [(f64, f64); 4] = [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)];

/// `path` (filled, nonzero) grown by the box `[-dx, dx] × [-dy, dy]`
/// moved by `shift`, in the space `frame` takes it to: its Minkowski sum
/// with that box, there (the box should hold its center's old place).
/// Each segment is cut where it runs level or upright, so that along each
/// piece one corner of the box is farthest out; the piece is moved by that
/// corner. Where the outline turns outward, consecutive pieces are joined
/// round the box; where it turns inward, through the outline's own point,
/// so that where the moved pieces cross nothing is left out. Exact: curves
/// are only moved.
pub(crate) fn box_expand(path: &BezPath, frame: [f64; 4], dx: f64, dy: f64, shift: [f64; 2]) -> BezPath {
    let to = Affine::new([frame[0], frame[1], frame[2], frame[3], 0.0, 0.0]);
    if to.determinant().abs() < 1e-12 {
        return path.clone();
    }
    let back = to.inverse();
    let mut subpaths: Vec<Vec<PathSeg>> = Vec::new();
    let (mut start, mut last) = (Point::ZERO, Point::ZERO);
    let close = |subpaths: &mut Vec<Vec<PathSeg>>, last: Point, start: Point| {
        if let Some(segs) = subpaths.last_mut()
            && !segs.is_empty()
            && (last - start).hypot2() > 1e-18
        {
            segs.push(PathSeg::Line(peniko::kurbo::Line::new(last, start)));
        }
    };
    for el in path.elements() {
        match *el {
            PathEl::MoveTo(p) => {
                close(&mut subpaths, last, start);
                subpaths.push(Vec::new());
                start = to * p;
                last = start;
            }
            PathEl::LineTo(p) => {
                let p = to * p;
                if let Some(segs) = subpaths.last_mut() {
                    segs.push(PathSeg::Line(peniko::kurbo::Line::new(last, p)));
                }
                last = p;
            }
            PathEl::QuadTo(p1, p2) => {
                let (p1, p2) = (to * p1, to * p2);
                if let Some(segs) = subpaths.last_mut() {
                    segs.push(PathSeg::Quad(peniko::kurbo::QuadBez::new(last, p1, p2)));
                }
                last = p2;
            }
            PathEl::CurveTo(p1, p2, p3) => {
                let (p1, p2, p3) = (to * p1, to * p2, to * p3);
                if let Some(segs) = subpaths.last_mut() {
                    segs.push(PathSeg::Cubic(peniko::kurbo::CubicBez::new(last, p1, p2, p3)));
                }
                last = p3;
            }
            PathEl::ClosePath => {
                close(&mut subpaths, last, start);
                last = start;
            }
        }
    }
    close(&mut subpaths, last, start);
    let area: f64 = subpaths.iter().flatten().map(|s| s.signed_area()).sum();
    // Interior on the left (counterclockwise outer contours): the outward
    // normal is the tangent turned clockwise.
    let sigma = if area >= 0.0 { 1.0 } else { -1.0 };
    let outward = |t: Vec2| Vec2::new(t.y, -t.x) * sigma;
    let corner = |n: Vec2| -> usize {
        // Level or upright: the corner a little further on in the turn.
        let n = n + Vec2::new(-n.y, n.x) * (sigma * 1e-9);
        match (n.x >= 0.0, n.y >= 0.0) {
            (true, true) => 0,
            (false, true) => 1,
            (false, false) => 2,
            (true, false) => 3,
        }
    };
    let offset = |k: usize| Vec2::new(CORNERS[k].0 * dx + shift[0], CORNERS[k].1 * dy + shift[1]);
    let mut out = BezPath::new();
    for segs in &subpaths {
        let mut pieces: Vec<(PathSeg, usize)> = Vec::new();
        for seg in segs {
            let mut ts = seg.extrema();
            ts.push(1.0);
            let mut t0 = 0.0;
            for &t1 in &ts {
                if t1 - t0 < 1e-9 {
                    continue;
                }
                let piece = seg.subsegment(t0..t1);
                t0 = t1;
                let tan = tangent(&piece, 0.5);
                if tan.hypot2() < 1e-24 {
                    continue;
                }
                pieces.push((piece, corner(outward(tan))));
            }
        }
        if pieces.is_empty() {
            continue;
        }
        let first = pieces[0].0.start() + offset(pieces[0].1);
        out.move_to(back * first);
        for i in 0..pieces.len() {
            let (piece, k) = pieces[i];
            let v = offset(k);
            match piece {
                PathSeg::Line(l) => out.line_to(back * (l.p1 + v)),
                PathSeg::Quad(q) => out.quad_to(back * (q.p1 + v), back * (q.p2 + v)),
                PathSeg::Cubic(c) => out.curve_to(back * (c.p1 + v), back * (c.p2 + v), back * (c.p3 + v)),
            }
            let (next, kn) = pieces[(i + 1) % pieces.len()];
            if kn == k {
                continue;
            }
            let p = piece.end();
            let ta = tangent(&piece, 1.0).normalize();
            let tb = tangent(&next, 0.0).normalize();
            let mut turn = ta.cross(tb);
            if turn.abs() < 1e-6 {
                // A smooth join: which way the outline bends there.
                let bend = |s: &PathSeg, t: f64| {
                    let d1 = tangent(s, t);
                    let d2 = second(s, t);
                    d1.cross(d2)
                };
                let (a, b) = (bend(&piece, 1.0), bend(&next, 0.0));
                turn = if a.abs() >= b.abs() { a } else { b };
            }
            if sigma * turn >= 0.0 {
                // Outward: round the box, corner by corner.
                let step = if sigma > 0.0 { 1 } else { 3 };
                let mut j = k;
                for _ in 0..4 {
                    j = (j + step) % 4;
                    out.line_to(back * (p + offset(j)));
                    if j == kn {
                        break;
                    }
                }
            } else {
                out.line_to(back * p);
                out.line_to(back * (p + offset(kn)));
            }
        }
        out.close_path();
    }
    out
}

fn tangent(s: &PathSeg, t: f64) -> Vec2 {
    match s {
        PathSeg::Line(l) => l.p1 - l.p0,
        PathSeg::Quad(q) => q.deriv().eval(t).to_vec2(),
        PathSeg::Cubic(c) => c.deriv().eval(t).to_vec2(),
    }
}

fn second(s: &PathSeg, t: f64) -> Vec2 {
    match s {
        PathSeg::Line(_) => Vec2::ZERO,
        PathSeg::Quad(q) => q.deriv().deriv().eval(t).to_vec2(),
        PathSeg::Cubic(c) => c.deriv().deriv().eval(t).to_vec2(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use peniko::kurbo::{Rect, Shape};

    fn area(p: &BezPath) -> f64 {
        p.area().abs()
    }

    #[test]
    fn a_square_grows_by_the_box() {
        let sq = Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1);
        let grown = box_expand(&sq, [1.0, 0.0, 0.0, 1.0], 0.5, 0.25, [0.0, 0.0]);
        assert!((area(&grown) - 11.0 * 10.5).abs() < 1e-9, "{}", area(&grown));
        let bb = grown.bounding_box();
        assert_eq!((bb.x0, bb.y0, bb.x1, bb.y1), (-0.5, -0.25, 10.5, 10.25));
        // Moved up: all of it grows at the top.
        let up = box_expand(&sq, [1.0, 0.0, 0.0, 1.0], 0.5, 0.25, [0.0, 0.25]);
        let bb = up.bounding_box();
        assert_eq!((bb.x0, bb.y0, bb.x1, bb.y1), (-0.5, 0.0, 10.5, 10.5));
    }

    #[test]
    fn a_diamond_grows_by_the_corners() {
        // A square turned 45°: each side moves out by d·(|nx| + |ny|).
        let mut p = BezPath::new();
        p.move_to((0.0, -1.0));
        p.line_to((1.0, 0.0));
        p.line_to((0.0, 1.0));
        p.line_to((-1.0, 0.0));
        p.close_path();
        let d = 0.1;
        let grown = box_expand(&p, [1.0, 0.0, 0.0, 1.0], d, d, [0.0, 0.0]);
        // An octagon: the diamond (area 2) and the box summed, its sides
        // (√2 long) each out by d·√2, and the box's area.
        let expected = 2.0 + 4.0 * 2f64.sqrt() * d * 2f64.sqrt() + 4.0 * d * d;
        assert!((area(&grown) - expected).abs() < 1e-9, "{} {}", area(&grown), expected);
    }

    #[test]
    fn holes_shrink_and_inward_corners_stay_filled() {
        // An L (a concave corner) and a ring (a hole, wound the other way).
        let mut l = BezPath::new();
        for (i, p) in [(0.0, 0.0), (4.0, 0.0), (4.0, 1.0), (1.0, 1.0), (1.0, 4.0), (0.0, 4.0)].iter().enumerate() {
            if i == 0 { l.move_to(*p) } else { l.line_to(*p) }
        }
        l.close_path();
        let grown = box_expand(&l, [1.0, 0.0, 0.0, 1.0], 0.1, 0.1, [0.0, 0.0]);
        // Within the box of the inner corner, and no further.
        let filled = |p: &BezPath, pt: (f64, f64)| p.winding(Point::new(pt.0, pt.1)) != 0;
        assert!(filled(&grown, (1.05, 1.05)));
        assert!(filled(&grown, (1.09, 1.09)));
        assert!(!filled(&grown, (1.11, 1.11)));
        let mut ring = BezPath::new();
        ring.extend(Rect::new(0.0, 0.0, 10.0, 10.0).to_path(0.1));
        ring.move_to((3.0, 3.0));
        ring.line_to((3.0, 7.0));
        ring.line_to((7.0, 7.0));
        ring.line_to((7.0, 3.0));
        ring.close_path();
        let grown = box_expand(&ring, [1.0, 0.0, 0.0, 1.0], 0.5, 0.5, [0.0, 0.0]);
        assert!(!filled(&grown, (5.0, 5.0)));
        assert!(filled(&grown, (3.4, 5.0)));
        assert!(!filled(&grown, (3.6, 5.0)));
        assert!(filled(&grown, (-0.4, 5.0)));
    }

    #[test]
    fn a_circle_grows_by_the_box_through_a_frame() {
        let c = peniko::kurbo::Circle::new((0.0, 0.0), 10.0).to_path(1e-6);
        let grown = box_expand(&c, [1.0, 0.0, 0.0, 1.0], 0.5, 0.5, [0.0, 0.0]);
        // A disc and a square summed: πr² + 8rd + 4d².
        let expected = std::f64::consts::PI * 100.0 + 8.0 * 10.0 * 0.5 + 4.0 * 0.25;
        assert!((area(&grown) - expected).abs() < 1e-3, "{} {}", area(&grown), expected);
        // Turned 30°, the box turns with the frame: same area, measured
        // back in the outline's space (the frame is a rotation).
        let (s, k) = (30f64.to_radians().sin(), 30f64.to_radians().cos());
        let turned = box_expand(&c, [k, s, -s, k], 0.5, 0.5, [0.0, 0.0]);
        assert!((area(&turned) - expected).abs() < 1e-3);
    }
}
