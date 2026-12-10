//! Multi-column layout (`column-count`, `column-width`), as Blink's
//! `ColumnLayoutAlgorithm` lays it out, from its source and measured.
//!
//! The content is laid out as one tall column as wide as a column (the
//! container's right padding grows by the rest of its content box), then
//! cut between lines and boxes into columns as tall as balancing makes
//! them; the container is that tall. Painting puts what each box draws
//! in its column, moved across and up, and a box broken between columns
//! once in each, cut to what that column holds (`paint::split`): sliced,
//! as `box-decoration-break: slice` has it.

use std::collections::HashMap;

use taffy::prelude::*;

use super::css::Units;
use super::{Builder, Kind, Show, css, paint};
use crate::text::Text;

/// What a multi-column container's own style says.
#[derive(Clone, Debug)]
pub struct Spec {
    count: Option<u32>,
    width: Option<f32>,
    /// `column-gap`: None for `normal` (1em).
    gap: Option<css::Length>,
    units: Units,
    /// `column-fill: auto`: columns filled one after another to the
    /// height, not balanced.
    fill_auto: bool,
}

impl Spec {
    /// The columns a box's style asks for, if any.
    pub fn of(c: &super::Computed, units: Units) -> Option<Spec> {
        let count = c.get("columnCount").and_then(|v| v.trim().parse::<u32>().ok()).filter(|n| *n >= 1);
        let width = c.get("columnWidth").filter(|v| *v != "auto").and_then(css::length).and_then(|l| l.px(&units, 0.0)).map(|w| w.max(1.0));
        if count.is_none() && width.is_none() {
            return None;
        }
        let gap = c.get("columnGap").filter(|v| *v != "normal").and_then(css::length);
        Some(Spec { count, width, gap, units, fill_auto: c.get("columnFill") == Some("auto") })
    }

    /// The gap against a content box `c` wide.
    fn gap_px(&self, c: f32) -> f32 {
        sixty_fourths(match &self.gap {
            Some(l) => l.px(&self.units, c).unwrap_or(0.0).max(0.0),
            None => self.units.font_size,
        })
    }

    /// How many columns, how wide, and the gap, in a content box `c`
    /// wide (Blink's `ResolveUsedColumnCount` and `ColumnInlineSize`, in
    /// 64ths of a pixel).
    fn resolve(&self, c: f32) -> (usize, f32, f32) {
        let gap = self.gap_px(c);
        let from_width = self.width.map(|w| (((c + gap) / (sixty_fourths(w) + gap)) as usize).max(1));
        let n = match (self.count, from_width) {
            (Some(k), Some(f)) => (k as usize).min(f).max(1),
            (Some(k), None) => k as usize,
            (None, Some(f)) => f,
            (None, None) => 1,
        };
        let combined = (c - (n - 1) as f32 * gap).max(0.0);
        (n, (combined * 64.0 / n as f32).floor() / 64.0, gap)
    }
}

fn sixty_fourths(v: f32) -> f32 {
    (v * 64.0).round() / 64.0
}

/// Where a multi-column container's columns are, for painting.
#[derive(Clone, Debug)]
pub struct Columns {
    /// Where its content box starts, in its border box.
    pub origin: (f64, f64),
    /// Each column's left, from the first's.
    pub lefts: Vec<f64>,
    pub gap: f64,
    /// How tall the columns are.
    pub height: f64,
    /// Where each column's content starts in the content laid out as one
    /// column, from its top (the first's at 0).
    pub starts: Vec<f64>,
}

/// A multi-column box sized by what it holds (positioned absolutely
/// without both insets, a float, a flex item in a row) is as wide as
/// Blink makes its content's narrowest and widest
/// (`ColumnLayoutAlgorithm::ComputeMinMaxSizes`): a column's, times the
/// count, with the gaps (a percentage gap of nothing); with a column
/// width, the narrowest no wider than it (and not counted) and the widest
/// no narrower. Absolutely positioned or floated, it is that clamped to
/// the room there is (`fit-content`); in a flex row, that is its basis.
pub fn size(b: &mut Builder, text: &mut Text, m: usize) -> Result<(), String> {
    let s = b.items[m].style.clone();
    let node = b.items[m].node;
    if b.taffy.style(node).map_err(|e| e.to_string())?.size.width != Dimension::auto() {
        return Ok(());
    }
    let set = |k: &str| s.get(k).is_some_and(|v| v.trim() != "auto");
    let absolute = matches!(s.get("position"), Some("absolute" | "fixed"));
    let parent = b.items[m].parent.map(|p| &b.items[p].style);
    let flex_row = !absolute && parent.is_some_and(|p| p.display == Show::Flex && matches!(p.get("flexDirection"), None | Some("row" | "row-reverse")));
    if !((absolute && !(set("left") && set("right"))) || (!absolute && s.float.is_some()) || flex_row) {
        return Ok(());
    }
    let Some(spec) = Spec::of(&s, s.units(b.viewport)) else { return Ok(()) };
    let (narrowest, widest, mut style) = b.widths(text, m)?;
    let edges = widest.padding.left + widest.padding.right + widest.border.left + widest.border.right;
    let (mut min, mut max) = ((narrowest.size.width.min(widest.size.width) - edges).max(0.0), (widest.size.width - edges).max(0.0));
    let count = spec.count.unwrap_or(1) as f32;
    let gaps = spec.gap_px(0.0) * (count - 1.0);
    match spec.width {
        Some(w) => {
            min = min.min(w);
            max = max.max(w).max(min);
        }
        None => min = min * count + gaps,
    }
    max = max * count + gaps;
    let (min, max) = (min + edges, max + edges);
    style.box_sizing = BoxSizing::BorderBox;
    if flex_row {
        style.size.width = length(max);
        if !set("minWidth") && matches!(s.get("overflowX"), None | Some("visible" | "clip")) {
            style.min_size.width = LengthPercentageAuto::length(min);
        }
    } else {
        let u = s.units(b.viewport);
        let less = |k: &str| match s.get(k).map(str::trim) {
            None | Some("auto") => "0px".to_string(),
            Some(v) => v.to_string(),
        };
        let mut room = format!("100% - ({}) - ({})", less("marginLeft"), less("marginRight"));
        if absolute {
            room = format!("{room} - ({}) - ({})", less("left"), less("right"));
        }
        if let Some(d) = b.calcs.dimension(&format!("clamp({min}px, {room}, {max}px)"), &u) {
            style.size.width = d;
        }
    }
    b.taffy.set_style(node, style).map_err(|e| e.to_string())
}

/// A container being laid out in columns.
pub struct Narrowed {
    item: usize,
    name: String,
    spec: Spec,
    n: usize,
    width: f32,
    gap: f32,
    /// Its border box's width, which is kept.
    outer: f32,
    /// Its style as it was, whose height is read.
    original: Style,
}

/// Lays the content of each multi-column container out as wide as a
/// column, the rest of the container's content box taken up by its
/// right padding. The page has to be laid out again after.
pub fn narrow(b: &mut Builder) -> Result<Vec<Narrowed>, String> {
    let mut out = Vec::new();
    for (k, &(m, ref name)) in b.multicols.iter().enumerate() {
        // In another, or in a box standing in a line (laid out on its own).
        if b.multicols[..k].iter().any(|&(o, _)| o < m && m < b.items[o].end) || b.multicols[k + 1..].iter().any(|&(o, _)| m < o && o < b.items[m].end) {
            return Err(format!("ngm can't lay out columns in columns yet ({name}); use one multi-column box, with grid or flex inside"));
        }
        if b.atomics.iter().any(|&(_, _, a)| a < m && m < b.items[a].end) {
            return Err(format!("ngm can't lay out columns in a box standing in a line of text yet ({name}); make the box around it a block"));
        }
        let Some(spec) = Spec::of(&b.items[m].style, b.items[m].style.units(b.viewport)) else { continue };
        let node = b.items[m].node;
        let l = *b.taffy.layout(node).map_err(|e| e.to_string())?;
        let c = (l.size.width - l.padding.left - l.padding.right - l.border.left - l.border.right).max(0.0);
        let (n, width, gap) = spec.resolve(c);
        let original = b.taffy.style(node).map_err(|e| e.to_string())?.clone();
        let mut s = original.clone();
        s.box_sizing = BoxSizing::BorderBox;
        s.size.width = length(l.size.width);
        s.min_size.width = LengthPercentageAuto::auto();
        s.max_size.width = LengthPercentageAuto::auto();
        s.padding = taffy::Rect { left: length(l.padding.left), right: length(l.padding.right + (c - width)), top: length(l.padding.top), bottom: length(l.padding.bottom) };
        b.taffy.set_style(node, s).map_err(|e| e.to_string())?;
        out.push(Narrowed { item: m, name: name.clone(), spec, n, width, gap, outer: l.size.width, original });
    }
    Ok(out)
}

/// Something that can't be broken (a line, a picture, a box Blink
/// doesn't break between columns), or the top or bottom of a box's
/// border and padding: from, to.
type Piece = (f32, f32);

/// A place to break: where the next column would start, and how much
/// Blink likes it (`BreakAppeal`): 3 perfect, 2 leaving too few lines
/// before it (orphans), 1 inside a box that asks not to be broken, 0
/// before a box's first content.
#[derive(Clone, Copy, Debug)]
struct Place {
    at: f32,
    appeal: u8,
    /// Between two lines of a paragraph: which, how many lines before it,
    /// and what the paragraph's orphans and widows are.
    line: Option<Line>,
}

#[derive(Clone, Copy, Debug)]
struct Line {
    paragraph: usize,
    before: i32,
    lines: i32,
    orphans: i32,
    widows: i32,
}

impl Place {
    /// How much Blink likes this place in a column that starts at
    /// `start`, from Blink's `BreakBeforeChildIfNeeded` for lines: fewer
    /// lines before it in the column than `orphans` (in a paragraph's
    /// first column; after a break, `orphans` or `widows`, whichever is
    /// more) is a violation; too few after it (`widows`) isn't, Blink
    /// breaks earlier instead, at the place leaving `widows` lines or
    /// `orphans` before it, whichever is later. None: Blink doesn't
    /// break here.
    fn appeal(&self, start: Option<&Place>) -> Option<u8> {
        let Some(l) = self.line else { return Some(self.appeal) };
        let first = match start.and_then(|s| s.line) {
            Some(s) if s.paragraph == l.paragraph => s.before,
            _ => 0,
        };
        let (before, lines) = (l.before - first, l.lines - first);
        let least = if first == 0 { l.orphans } else { l.orphans.max(l.widows) };
        if before < least {
            return Some(self.appeal.min(2));
        }
        if l.lines - l.before >= l.widows || before == (lines - l.widows).max(lines.min(l.orphans)) {
            return Some(self.appeal);
        }
        None
    }
}

#[derive(Default, Debug)]
struct Flow {
    pieces: Vec<Piece>,
    places: Vec<Place>,
    /// Boxes Blink would break and ngm doesn't (flex, grid, tables):
    /// where, and what.
    whole: Vec<(Piece, &'static str)>,
    /// How tall the content is as one column, down to its last box's
    /// margin.
    extent: f32,
}

/// Where the content of each container breaks into columns, and its
/// height: the columns balanced as Blink balances them (`column-fill:
/// balance`), or filled to the height (`auto`).
pub fn balance<'d, 'a>(b: &mut Builder<'d, 'a>, text: &mut Text, narrowed: Vec<Narrowed>, lay_page: &dyn Fn(&mut Builder<'d, 'a>, &mut Text) -> Result<(), String>) -> Result<HashMap<usize, Columns>, String> {
    let mut found = Vec::new();
    for c in &narrowed {
        let node = b.items[c.item].node;
        let l = *b.taffy.layout(node).map_err(|e| e.to_string())?;
        let flow = flow_of(b, text, c.item, &l)?;
        let vertical = l.padding.top + l.padding.bottom + l.border.top + l.border.bottom;
        let given = c.original.size.height != Dimension::auto();
        let room = given.then_some((l.size.height - vertical).max(0.0));
        let height = match room {
            Some(r) if c.spec.fill_auto => r,
            _ => balanced(&flow, c.n, flow.extent, room),
        };
        if !given {
            let mut s = b.taffy.style(node).map_err(|e| e.to_string())?.clone();
            s.size.height = length(height + vertical);
            b.taffy.set_style(node, s).map_err(|e| e.to_string())?;
        }
        found.push((c, flow, height));
    }
    lay_page(b, text)?;
    let mut out = HashMap::new();
    for (c, flow, height) in found {
        let l = *b.taffy.layout(b.items[c.item].node).map_err(|e| e.to_string())?;
        if (l.size.width - c.outer).abs() > 0.01 {
            return Err(format!("ngm can't lay out columns in a box sized by what it holds yet ({}); give it a width", c.name));
        }
        // Held shorter than its columns (max-height): they are filled to
        // what there is, the rest in columns beyond.
        let inner = l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom;
        let height = if inner + 0.01 < height { inner.max(0.0) } else { height };
        let (starts, _, _) = fill(&flow, height);
        for (piece, what) in &flow.whole {
            if piece.1 - piece.0 > height + 0.01 {
                return Err(format!("ngm can't break {what} between columns yet, and one in {} is taller than its columns ({:.0}px, the columns {:.0}px); make it shorter, or put it outside the columns", c.name, piece.1 - piece.0, height));
            }
        }
        let stride = c.width + c.gap;
        out.insert(
            c.item,
            Columns {
                origin: ((l.border.left + l.padding.left) as f64, (l.border.top + l.padding.top) as f64),
                lefts: (0..starts.len()).map(|k| (k as f32 * stride * 64.0).floor() as f64 / 64.0).collect(),
                gap: c.gap as f64,
                height: height as f64,
                starts: starts.iter().map(|s| *s as f64).collect(),
            },
        );
    }
    Ok(out)
}

/// How tall the columns are, balanced: Blink's first guess, the content
/// shared out evenly (rounded up to 1/64 px) or the tallest thing that
/// can't be broken, then made taller by the least that would fit one
/// more piece, until the content fits in `n` columns at places it likes
/// (`ColumnLayoutAlgorithm::LayoutRow`). No taller than `room`.
fn balanced(flow: &Flow, n: usize, total: f32, room: Option<f32>) -> f32 {
    let tallest = flow.pieces.iter().map(|p| p.1 - p.0).fold(0.0f32, f32::max);
    let mut h = ((total / n as f32) * 64.0).ceil() / 64.0;
    h = h.max(tallest);
    if let Some(r) = room {
        h = h.min(r);
    }
    for _ in 0..100 {
        let (starts, violating, shortage) = fill(flow, h);
        if starts.len() <= n && !violating {
            break;
        }
        let Some(more) = shortage.filter(|s| *s > 0.0) else { break };
        let next = room.map_or(h + more, |r| (h + more).min(r));
        if next <= h {
            break;
        }
        h = next;
    }
    h
}

/// Fills columns `h` tall one after another: where each starts, whether
/// a break was one Blink doesn't like, and the least height more that
/// would have fit one more piece in a column.
fn fill(flow: &Flow, h: f32) -> (Vec<f32>, bool, Option<f32>) {
    const EPS: f32 = 0.01;
    let mut starts = vec![0.0f32];
    let mut violating = false;
    let mut shortage: Option<f32> = None;
    let mut s = 0.0f32;
    let mut first = 0;
    let mut start: Option<&Place> = None;
    loop {
        // What is left.
        while first < flow.pieces.len() && flow.pieces[first].0 < s - EPS {
            first += 1;
        }
        let Some(&(top, _)) = flow.pieces.get(first) else { break };
        let limit = s + h;
        let Some(over) = flow.pieces[first..].iter().find(|p| p.1 > limit + EPS) else { break };
        shortage = Some(shortage.map_or(over.1 - limit, |m: f32| m.min(over.1 - limit)));
        // The best place at or before what doesn't fit, after something.
        let best = flow
            .places
            .iter()
            .filter(|p| p.at > top + EPS && p.at <= over.0 + EPS)
            .filter_map(|p| Some((p.appeal(start)?, p)))
            .max_by(|a, b| a.0.cmp(&b.0).then(a.1.at.total_cmp(&b.1.at)));
        let next = match best {
            Some((appeal, p)) => {
                violating |= appeal < 3;
                p
            }
            // Nothing fits before it: it goes in this column, too tall.
            None => match flow.places.iter().find(|p| p.at >= over.1 - EPS && p.at > top + EPS) {
                Some(p) => p,
                None => break,
            },
        };
        s = next.at;
        start = Some(next);
        starts.push(s);
    }
    (starts, violating, shortage)
}

/// The pieces and places to break of a container's content, from the top
/// of its content box.
fn flow_of(b: &Builder, text: &mut Text, m: usize, l: &taffy::Layout) -> Result<Flow, String> {
    let mut flow = Flow::default();
    let y = -(l.border.top + l.padding.top);
    let own = |p: &str| b.items[m].style.get(p).and_then(|v| v.trim().parse::<i32>().ok()).filter(|v| *v >= 1).unwrap_or(2);
    walk(b, text, m, y, false, (own("orphans"), own("widows")), &mut flow)?;
    for &c in &b.items[m].children {
        let item = &b.items[c];
        if item.style.display != Show::None && !away(item) {
            let cl = b.taffy.layout(item.node).map_err(|e| e.to_string())?;
            flow.extent = flow.extent.max(y + cl.location.y + cl.size.height + cl.margin.bottom.max(0.0));
        }
    }
    flow.pieces.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    flow.places.sort_by(|a, b| a.at.total_cmp(&b.at));
    // One place for each position: the best said of it.
    let mut places: Vec<Place> = Vec::new();
    for p in flow.places.drain(..) {
        match places.last_mut() {
            Some(last) if (last.at - p.at).abs() < 0.01 => {
                last.appeal = last.appeal.max(p.appeal);
                last.line = last.line.or(p.line);
            }
            _ => places.push(p),
        }
    }
    flow.places = places;
    Ok(flow)
}

/// Out of the flow: positioned absolutely. (A run of text has its block's
/// style, and is in the flow whatever that says.)
fn away(item: &super::Item) -> bool {
    !matches!(item.kind, Kind::Text(..)) && matches!(item.style.get("position"), Some("absolute" | "fixed"))
}

/// `k`'s children: `y` is where `k`'s border box starts; `avoid`, inside
/// a box with `break-inside: avoid`.
fn walk(b: &Builder, text: &mut Text, k: usize, y: f32, avoid: bool, inherited: (i32, i32), flow: &mut Flow) -> Result<(), String> {
    let inside = if avoid { 1 } else { 3 };
    let mut before_avoids = false;
    // Before a box's first content, with nothing of it before, is no
    // place to break (Blink's `has_container_separation`): the last resort.
    let mut first = true;
    for &c in &b.items[k].children {
        let item = &b.items[c];
        let s = &item.style;
        if s.display == Show::None || away(item) || matches!(item.kind, Kind::Marker(_)) {
            continue;
        }
        if let Some(v) = ["breakBefore", "breakAfter"].iter().find_map(|p| s.get(p).filter(|v| matches!(*v, "column" | "page" | "always" | "left" | "right" | "recto" | "verso"))) {
            return Err(format!("ngm can't force a break between columns yet (`break-before` or `break-after: {v}`); leave it to balancing, or use a grid"));
        }
        // `orphans` and `widows`, inherited (style keeps an element's own).
        let own = |p: &str, d: i32| match s.get(p).map(str::trim) {
            Some("inherit") | None => d,
            Some(v) => v.parse::<i32>().ok().filter(|v| *v >= 1).unwrap_or(2),
        };
        let wanted = (own("orphans", inherited.0), own("widows", inherited.1));
        let l = b.taffy.layout(item.node).map_err(|e| e.to_string())?;
        let top = y + l.location.y;
        let bottom = top + l.size.height;
        let avoid_before = s.get("breakBefore") == Some("avoid") || std::mem::replace(&mut before_avoids, s.get("breakAfter") == Some("avoid"));
        let appeal = if std::mem::replace(&mut first, false) {
            0
        } else if avoid_before {
            inside.min(1)
        } else {
            inside
        };
        flow.places.push(Place { at: top, appeal, line: None });
        if let Kind::Text(node, ..) = &item.kind {
            let area = vello::kurbo::Rect::new(0.0, 0.0, l.size.width as f64, l.size.height as f64);
            let placed = paint::placed(item, node, area);
            let lines = text.line_bands(&placed);
            let (orphans, widows) = wanted;
            for (j, (a, z)) in lines.iter().enumerate() {
                flow.pieces.push((top + a, top + z));
                if j > 0 {
                    let line = Line { paragraph: c, before: j as i32, lines: lines.len() as i32, orphans, widows };
                    flow.places.push(Place { at: top + a, appeal: inside, line: Some(line) });
                }
            }
            continue;
        }
        let breakable = matches!(item.kind, Kind::Box)
            && s.display == Show::Block
            && s.float.is_none()
            && s.part == super::table::Part::None
            && matches!(s.get("overflowX"), None | Some("visible" | "clip"))
            && matches!(s.get("overflowY"), None | Some("visible" | "clip"))
            && !item.children.is_empty();
        if !breakable {
            flow.pieces.push((top, bottom));
            if matches!(item.kind, Kind::Box) && (matches!(s.display, Show::Flex | Show::Grid) || s.part != super::table::Part::None) {
                let what = match s.display {
                    Show::Flex => "a flex box",
                    Show::Grid => "a grid",
                    _ => "a table",
                };
                flow.whole.push(((top, bottom), what));
            }
            continue;
        }
        let (head, tail) = (l.border.top + l.padding.top, l.border.bottom + l.padding.bottom);
        if head > 0.0 {
            flow.pieces.push((top, top + head));
        }
        if tail > 0.0 {
            flow.pieces.push((bottom - tail, bottom));
        }
        walk(b, text, c, top, avoid || s.get("breakInside").is_some_and(|v| v.starts_with("avoid")), wanted, flow)?;
    }
    Ok(())
}
