//! Boxes, once laid out, as drawing nodes: backgrounds, borders, shadows,
//! text, pictures; and each element's transform, opacity and filters on
//! the group that holds it. Also the translation of CSS into Taffy styles.

use taffy::prelude::*;
use taffy::style::{GridAutoFlow, GridPlacement, GridTemplateArea, GridTemplateAreas, GridTemplateComponent, GridTemplateTracks, Overflow, TrackSizingFunction};
use vello::kurbo::{Affine, BezPath, Point, Rect as KRect, Shape};

use super::css::{self, Direction, Image, Length, RadialSize, Rgba, Units};
use super::style::{Computed, Display as Show};
use super::{list, svg, Assets, Element, Item, Kind, Mark, Marker, Measure, SvgDoc};
use std::collections::HashMap;
use std::rc::Rc;
use crate::display::{Clip, Effect, Group, Node, Paint, Style as Look, TextNode, Transfer};

// ---------------------------------------------------------------- layout

/// calc() values for layout: Taffy resolves them through a handle that
/// points at one of these (see the patch in vendor/taffy).
#[repr(C)]
struct CalcBox {
    resolve: fn(*const (), f32) -> f32,
    length: Length,
    units: Units,
}

fn resolve_calc(ptr: *const (), basis: f32) -> f32 {
    // SAFETY: the handles Taffy is given point at boxes in `Calcs`, which
    // the layout doesn't outlive.
    let b = unsafe { &*(ptr as *const CalcBox) };
    b.length.px(&b.units, basis).unwrap_or(0.0)
}

/// What a calc() handle comes to against `basis`, as `TaffyTree` resolves
/// one: for a measure function, which has no tree to ask.
pub fn calc_value(h: taffy::style::CalcHandle, basis: f32) -> f32 {
    let ptr = h.ptr();
    if ptr.is_null() {
        return 0.0;
    }
    // SAFETY: the handles Taffy is given point at boxes in `Calcs`, whose
    // first field is the function that resolves them.
    let b = unsafe { &*(ptr as *const CalcBox) };
    (b.resolve)(ptr, basis)
}

/// The calc() values of a frame's layout.
#[derive(Default)]
pub struct Calcs(std::cell::RefCell<Vec<Box<CalcBox>>>);

impl Calcs {
    /// A length or calc() as Taffy takes a least or greatest size.
    pub(super) fn lpa(&self, v: &str, u: &Units) -> Option<LengthPercentageAuto> {
        Some(match laid(Some(v), u, self)? {
            Laid::Auto => LengthPercentageAuto::auto(),
            Laid::Percent(p) => LengthPercentageAuto::percent(p),
            Laid::Px(px) => LengthPercentageAuto::length(px),
            Laid::Calc(h) => LengthPercentageAuto::calc(h),
        })
    }

    /// A length or calc() as Taffy takes a size.
    pub(super) fn dimension(&self, v: &str, u: &Units) -> Option<Dimension> {
        Some(match laid(Some(v), u, self)? {
            Laid::Auto => Dimension::auto(),
            Laid::Percent(p) => Dimension::percent(p),
            Laid::Px(px) => Dimension::length(px),
            Laid::Calc(h) => Dimension::calc(h),
        })
    }

    fn handle(&self, length: Length, units: &Units) -> taffy::style::CalcHandle {
        let b = Box::new(CalcBox { resolve: resolve_calc, length, units: *units });
        let ptr = &*b as *const CalcBox as *const ();
        self.0.borrow_mut().push(b);
        taffy::style::CalcHandle::from_ptr(ptr)
    }
}

/// A length as layout takes it: pixels, a percentage, or calc() that needs
/// the percentage basis.
enum Laid {
    Auto,
    Px(f32),
    Percent(f32),
    Calc(taffy::style::CalcHandle),
}

fn laid(v: Option<&str>, u: &Units, calcs: &Calcs) -> Option<Laid> {
    Some(match v.and_then(css::length)? {
        Length::Auto => Laid::Auto,
        Length::Percent(p) => Laid::Percent(p / 100.0),
        l @ Length::Calc(_) => match l.split(u) {
            Some((px, pct)) if pct == 0.0 => Laid::Px(px),
            Some((px, pct)) if px == 0.0 && l.px(u, 200.0).is_some_and(|v| (v - pct * 2.0).abs() < 1e-3) => Laid::Percent(pct / 100.0),
            _ => Laid::Calc(calcs.handle(l, u)),
        },
        l => Laid::Px(l.px(u, 0.0).unwrap_or(0.0)),
    })
}

fn lpa(v: Option<&str>, u: &Units, calcs: &Calcs, missing: LengthPercentageAuto) -> LengthPercentageAuto {
    match laid(v, u, calcs) {
        None => missing,
        Some(Laid::Auto) => LengthPercentageAuto::auto(),
        Some(Laid::Percent(p)) => LengthPercentageAuto::percent(p),
        Some(Laid::Px(px)) => LengthPercentageAuto::length(px),
        Some(Laid::Calc(h)) => LengthPercentageAuto::calc(h),
    }
}

fn dim(v: Option<&str>, u: &Units, calcs: &Calcs) -> Dimension {
    // Sized by what the box holds, or stretched to fill its container.
    match v.map(str::trim) {
        Some("min-content" | "-webkit-min-content") => return Dimension::min_content(),
        Some("max-content" | "-webkit-max-content") => return Dimension::max_content(),
        Some("fit-content" | "-webkit-fit-content") => return Dimension::fit_content(),
        Some("stretch" | "-webkit-fill-available") => return Dimension::stretch(),
        _ => {}
    }
    match laid(v, u, calcs) {
        None | Some(Laid::Auto) => Dimension::auto(),
        Some(Laid::Percent(p)) => Dimension::percent(p),
        Some(Laid::Px(px)) => Dimension::length(px),
        Some(Laid::Calc(h)) => Dimension::calc(h),
    }
}

fn lp(v: Option<&str>, u: &Units, calcs: &Calcs) -> LengthPercentage {
    match laid(v, u, calcs) {
        None | Some(Laid::Auto) => LengthPercentage::length(0.0),
        Some(Laid::Percent(p)) => LengthPercentage::percent(p),
        Some(Laid::Px(px)) => LengthPercentage::length(px),
        Some(Laid::Calc(h)) => LengthPercentage::calc(h),
    }
}

const SIDES: [&str; 4] = ["Top", "Right", "Bottom", "Left"];

/// A side's border width, 0 when it has no style.
pub(super) fn border_width(c: &Computed, side: &str, u: &Units) -> f32 {
    match c.get(&format!("border{side}Style")) {
        None | Some("none" | "hidden") => return 0.0,
        _ => {}
    }
    line_width(c.get(&format!("border{side}Width")), u)
}

/// A border's or outline's width as Chromium has it: whole pixels, and
/// at least one if not zero (`0.5px` is 1, `2.5px` is 2).
fn line_width(v: Option<&str>, u: &Units) -> f32 {
    let w = match v {
        Some("thin") => 1.0,
        Some("medium") | None => 3.0,
        Some("thick") => 5.0,
        Some(v) => css::length(v).and_then(|l| l.px(u, 0.0)).unwrap_or(3.0),
    };
    if w <= 0.0 {
        0.0
    } else if w < 1.0 {
        1.0
    } else {
        (w + 1.0 / 128.0).floor()
    }
}

/// The colors `inset`, `outset`, `groove` and `ridge` shade a border
/// with: (dark, light). Measured from Chromium: each channel scaled by
/// (v - 0.33) / v to darken and min(1, v + 0.33) / v to lighten, v the
/// largest channel; a color no brighter than rgb(32, 32, 32) is
/// lightened once and twice instead.
fn shades(c: Rgba) -> (Rgba, Rgba) {
    fn scale(c: Rgba, f: impl Fn(f32) -> f32) -> Rgba {
        let v = c[0].max(c[1]).max(c[2]);
        if v <= 0.0 {
            // Black lightens to 0.33 of white.
            let x = (f(0.0) * 255.99998).floor() / 255.0;
            return [x, x, x, c[3]];
        }
        let m = f(v) / v;
        let ch = |x: f32| ((x * m).clamp(0.0, 1.0) * 255.99998).floor() / 255.0;
        [ch(c[0]), ch(c[1]), ch(c[2]), c[3]]
    }
    let dark = |c: Rgba| scale(c, |v| (v - 0.33).max(0.0));
    let light = |c: Rgba| scale(c, |v| (v + 0.33).min(1.0));
    let luminance = |c: Rgba| {
        let lin = |x: f32| if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) };
        0.2126 * lin(c[0]) + 0.7152 * lin(c[1]) + 0.0722 * lin(c[2])
    };
    let g = 32.0 / 255.0;
    if luminance(c) <= luminance([g, g, g, 1.0]) {
        (light(c), light(light(c)))
    } else {
        (dark(c), light(c))
    }
}

/// A border drawn side by side: each side as bands of color from its
/// outer edge in (two for double, groove and ridge), and the bands at the
/// same place on every side as a ring: a polygon a side, meeting its
/// neighbors on the line from the outer corner through the inner one,
/// cut to the ring between the rounded outlines. `sides`: width, style,
/// color and whether it is the text's, clockwise from the top.
fn rings(bx: KRect, r: &Radii, sides: [(f64, &str, Option<Rgba>, bool); 4], out: &mut Vec<Node>) {
    let bands: Vec<Vec<(f64, f64, Rgba)>> = sides
        .iter()
        .enumerate()
        .map(|(i, (w, style, c, current))| match c.filter(|_| *w > 0.0) {
            Some(c) => bands(style, *w, c, i, *current),
            None => Vec::new(),
        })
        .collect();
    for ring in 0..2 {
        if bands.iter().all(|b| b.get(ring).is_none()) {
            break;
        }
        // A side with one band carries it in the first ring.
        let depth = |i: usize, outer: bool| match bands[i].get(ring) {
            Some(b) => if outer { b.0 } else { b.1 },
            None if ring == 0 => 0.0,
            None => sides[i].0,
        };
        let at = |outer: bool| {
            let d = [depth(0, outer), depth(1, outer), depth(2, outer), depth(3, outer)];
            (KRect::new(bx.x0 + d[3], bx.y0 + d[0], bx.x1 - d[1], bx.y1 - d[2]), inner(r, d))
        };
        let ((o, _), (n, nr)) = (at(true), at(false));
        let (cx, cy) = ((n.x0 + n.x1) / 2.0, (n.y0 + n.y1) / 2.0);
        // Corners clockwise from the top left: outer, inner, and the inner
        // one carried on along the same line far enough to take in the
        // inner corner's curve (no further than the middle).
        let outer = [(o.x0, o.y0), (o.x1, o.y0), (o.x1, o.y1), (o.x0, o.y1)];
        let inside = [(n.x0, n.y0), (n.x1, n.y0), (n.x1, n.y1), (n.x0, n.y1)];
        let on: [(f64, f64); 4] = std::array::from_fn(|k| {
            let ((ox, oy), (ix, iy), (rx, ry)) = (outer[k], inside[k], nr[k]);
            let (dx, dy) = (ix - ox, iy - oy);
            let t = [(rx, dx), (ry, dy)].iter().filter(|(_, d)| d.abs() > 1e-9).map(|(r, d)| r / d.abs()).fold(0.0, f64::max);
            let (mut x, mut y) = (ix + dx * t, iy + dy * t);
            if dx.abs() <= 1e-9 && dy.abs() > 1e-9 {
                y = iy + dy.signum() * ry;
            }
            if dy.abs() <= 1e-9 && dx.abs() > 1e-9 {
                x = ix + dx.signum() * rx;
            }
            let x = if k == 0 || k == 3 { x.min(cx) } else { x.max(cx) };
            let y = if k < 2 { y.min(cy) } else { y.max(cy) };
            (x, y)
        });
        let mut parts = Vec::new();
        for (i, band) in bands.iter().enumerate() {
            let Some((_, _, c)) = band.get(ring) else { continue };
            let (a, b) = (i, (i + 1) % 4);
            let mut p = BezPath::new();
            p.move_to(outer[a]);
            for pt in [outer[b], inside[b], on[b], on[a], inside[a]] {
                p.line_to(pt);
            }
            p.close_path();
            parts.push(Node::Path { d: p.to_svg(), style: look(Paint::Color(hex(*c))) });
        }
        let mut ring_path = BezPath::new();
        let (o, or) = at(true);
        round_path(&mut ring_path, o, &or);
        round_path(&mut ring_path, n, &nr);
        let mut g = group(parts);
        g.clip = Some(Clip { path: Some(ring_path.to_svg()), even_odd: true, ..clip(bx, r, false) });
        out.push(Node::Group(g));
    }
}

/// A side's border as bands from its outer edge in: (from, to, color),
/// in pixels. `side` counts clockwise from the top. `current`: the color
/// is the text's (`currentcolor`, or none given), which Chromium shades
/// with fixed greys instead.
fn bands(style: &str, w: f64, c: Rgba, side: usize, current: bool) -> Vec<(f64, f64, Rgba)> {
    let (dark, light) = if current { ([0.604, 0.604, 0.604, 1.0], [0.933, 0.933, 0.933, 1.0]) } else { shades(c) };
    // Top and left are the dark ones of an inset border.
    let top_left = side == 0 || side == 3;
    let (near, far) = if top_left { (dark, light) } else { (light, dark) };
    match style {
        "double" if w >= 3.0 => {
            let a = (w / 3.0).round();
            vec![(0.0, a, c), (w - a, w, c)]
        }
        "inset" => vec![(0.0, w, near)],
        "outset" => vec![(0.0, w, far)],
        "groove" | "ridge" if w >= 2.0 => {
            let half = (w / 2.0).ceil();
            let (outer, inner) = if style == "groove" { (near, far) } else { (far, near) };
            vec![(0.0, half, outer), (half, w, inner)]
        }
        _ => vec![(0.0, w, c)],
    }
}

fn rect4<T>(f: impl Fn(&str) -> T) -> taffy::Rect<T> {
    taffy::Rect { top: f("Top"), right: f("Right"), bottom: f("Bottom"), left: f("Left") }
}

/// CSS's layout properties as Taffy's.
pub fn layout_style(c: &Computed, u: &Units, calcs: &Calcs) -> Style {
    let mut s = Style {
        display: match c.display {
            Show::Flex => taffy::Display::Flex,
            Show::Grid => taffy::Display::Grid,
            Show::None => taffy::Display::None,
            // A block formatting context of its own: it holds its floats.
            _ if c.get("display") == Some("flow-root") => taffy::Display::FlowRoot,
            _ => taffy::Display::Block,
        },
        // Remotion's page sets `* { box-sizing: border-box }`, and
        // compositions are written against it.
        box_sizing: if c.get("boxSizing") == Some("content-box") { taffy::BoxSizing::ContentBox } else { taffy::BoxSizing::BorderBox },
        ..Default::default()
    };
    let get = |k: &str| c.get(k);
    match get("position") {
        Some("absolute" | "fixed") => s.position = taffy::Position::Absolute,
        _ => s.position = taffy::Position::Relative,
    }
    s.float = match c.float {
        Some(super::style::Side::Left) => taffy::Float::Left,
        Some(super::style::Side::Right) => taffy::Float::Right,
        None => taffy::Float::None,
    };
    s.clear = match c.get("clear") {
        Some("left" | "inline-start") => taffy::Clear::Left,
        Some("right" | "inline-end") => taffy::Clear::Right,
        Some("both") => taffy::Clear::Both,
        _ => taffy::Clear::None,
    };
    if matches!(get("position"), Some("absolute" | "fixed" | "relative" | "sticky")) {
        s.inset = rect4(|side| lpa(get(&side.to_lowercase()), u, calcs, LengthPercentageAuto::auto()));
    }
    s.size = Size { width: dim(get("width"), u, calcs), height: dim(get("height"), u, calcs) };
    let minmax = |k: &str| lpa(get(k).filter(|v| *v != "none"), u, calcs, LengthPercentageAuto::auto());
    s.min_size = Size { width: minmax("minWidth"), height: minmax("minHeight") };
    s.max_size = Size { width: minmax("maxWidth"), height: minmax("maxHeight") };
    s.aspect_ratio = get("aspectRatio").and_then(|v| {
        let parts: Vec<f32> = v.split('/').filter_map(css::number).collect();
        match parts.as_slice() {
            [r] => Some(*r),
            [a, b] if *b != 0.0 => Some(a / b),
            _ => None,
        }
    });
    s.margin = rect4(|side| lpa(get(&format!("margin{side}")), u, calcs, LengthPercentageAuto::length(0.0)));
    s.padding = rect4(|side| lp(get(&format!("padding{side}")), u, calcs));
    s.border = rect4(|side| LengthPercentage::length(border_width(c, side, u)));
    let overflow = |v: Option<&str>| match v {
        Some("hidden") => Overflow::Hidden,
        Some("clip") => Overflow::Clip,
        Some("scroll" | "auto") => Overflow::Scroll,
        _ => Overflow::Visible,
    };
    s.overflow = taffy::Point { x: overflow(get("overflowX")), y: overflow(get("overflowY")) };
    s.scrollbar_width = 0.0;
    // Flexbox.
    if let Some(v) = get("flexDirection").and_then(|v| v.parse().ok()) {
        s.flex_direction = v;
    }
    if let Some(v) = get("flexWrap").and_then(|v| v.parse().ok()) {
        s.flex_wrap = v;
    }
    if let Some(v) = get("flexGrow").and_then(css::number) {
        s.flex_grow = v;
    }
    if let Some(v) = get("flexShrink").and_then(css::number) {
        s.flex_shrink = v;
    }
    if let Some(v) = get("flexBasis") {
        s.flex_basis = if v == "content" { Dimension::max_content() } else { dim(Some(v), u, calcs) };
    }
    if let Some(v) = get("alignItems").and_then(|v| v.parse().ok()) {
        s.align_items = v;
    }
    if let Some(v) = get("justifyItems").and_then(|v| v.parse().ok()) {
        s.justify_items = v;
    }
    s.align_self = get("alignSelf").filter(|v| *v != "auto").and_then(|v| v.parse().ok());
    s.justify_self = get("justifySelf").filter(|v| *v != "auto").and_then(|v| v.parse().ok());
    if let Some(v) = get("alignContent").and_then(|v| v.parse().ok()) {
        s.align_content = v;
    }
    if let Some(v) = get("justifyContent").and_then(|v| v.parse().ok()) {
        s.justify_content = v;
    }
    let gap = |k: &str| lp(get(k).filter(|v| *v != "normal"), u, calcs);
    s.gap = Size { width: gap("columnGap"), height: gap("rowGap") };
    // Grid.
    // Tracks and the names of the lines between them (support::check
    // stops what Taffy can't read).
    let template = |v: Option<&str>| -> (Vec<GridTemplateComponent<String>>, Vec<Vec<String>>) {
        let Some(v) = v.filter(|v| *v != "none") else { return Default::default() };
        grid_tracks(v, u).map(|t| (t.tracks, t.line_names)).unwrap_or_default()
    };
    (s.grid_template_columns, s.grid_template_column_names) = template(get("gridTemplateColumns"));
    (s.grid_template_rows, s.grid_template_row_names) = template(get("gridTemplateRows"));
    s.grid_template_areas = get("gridTemplateAreas").and_then(grid_areas);
    let auto_tracks = |v: Option<&str>| -> Vec<TrackSizingFunction> {
        v.map(|v| css::split(&grid_lengths(v, u), ' ').into_iter().filter_map(|t| t.parse().ok()).collect()).unwrap_or_default()
    };
    s.grid_auto_columns = auto_tracks(get("gridAutoColumns"));
    s.grid_auto_rows = auto_tracks(get("gridAutoRows"));
    if let Some(v) = get("gridAutoFlow").and_then(|v| v.parse::<GridAutoFlow>().ok()) {
        s.grid_auto_flow = v;
    }
    let place = |k: &str| -> GridPlacement<String> { get(k).and_then(|v| v.parse().ok()).unwrap_or(GridPlacement::Auto) };
    s.grid_column = taffy::Line { start: place("gridColumnStart"), end: place("gridColumnEnd") };
    s.grid_row = taffy::Line { start: place("gridRowStart"), end: place("gridRowEnd") };
    s
}

/// A run of text set in `b`, the box Taffy gave it: as it is drawn.
pub fn placed(item: &Item, node: &TextNode, b: KRect) -> TextNode {
    let style = &item.style;
    let mut n = node.clone();
    n.around = item.around.borrow().clone();
    let wraps = style.white_space.wraps();
    n.max_width = if wraps { Some(b.width() as f32 + 0.02) } else { None };
    n.x = match n.align.as_deref() {
        Some("center") => b.x0 + b.width() / 2.0,
        Some("right") => b.x1,
        _ => b.x0,
    };
    n.y = b.y0;
    if !wraps && n.align.as_deref() == Some("justify") {
        n.align = Some("left".into());
    }
    // text-overflow: ellipsis, in a box that clips what overflows it.
    if style.get("textOverflow") == Some("ellipsis") && style.get("overflowX").is_some_and(|o| o != "visible") {
        n.ellipsis = Some(b.width() as f32);
    }
    n
}

// ---------------------------------------------------------------- order

/// Children about in the order they are painted, for where only their
/// text matters (`background-clip: text`): negative z-index first, then
/// what is in the flow, then positioned (and otherwise layered) boxes,
/// then positive z-index; document order within each. Painting itself
/// orders boxes by stacking context (`stack`).
pub fn stacking(items: &[Item], list: &[usize]) -> Vec<usize> {
    let mut out = list.to_vec();
    out.sort_by_key(|&i| {
        let item = &items[i];
        if matches!(item.kind, Kind::Text(..)) {
            return (1, 0);
        }
        let s = &item.style;
        let layered = s.positioned || stacking_context(s);
        match s.z_index {
            Some(z) if z < 0 => (0, z),
            Some(z) if z > 0 => (4, z),
            _ if layered => (3, 0),
            _ if s.float.is_some() => (2, 0),
            _ => (1, 0),
        }
    });
    out
}

/// Whether the element is the containing block of fixed boxes inside it
/// (and so of absolutely positioned ones too): transformed or filtered.
pub fn contains_fixed(s: &Computed) -> bool {
    ["transform", "translate", "rotate", "scale", "perspective", "filter", "backdropFilter"].iter().any(|k| s.get(k).is_some_and(|v| v != "none"))
        || s.get("willChange").is_some_and(|v| css::split(v, ',').iter().any(|w| matches!(*w, "transform" | "perspective" | "filter")))
        || s.get("contain").is_some_and(|v| css::split(v, ' ').iter().any(|w| matches!(*w, "paint" | "layout" | "strict" | "content")))
}

/// Whether the element is a stacking context of its own (a flex or grid
/// item with a z-index is one too, which only its parent knows): it paints
/// the positioned boxes inside it, and what blends inside it blends only
/// with what is inside it.
fn stacking_context(s: &Computed) -> bool {
    s.get("transformStyle") == Some("preserve-3d")
        || (s.positioned && s.z_index.is_some())
        || matches!(s.get("position"), Some("fixed" | "sticky"))
        || s.opacity < 1.0
        || s.get("isolation") == Some("isolate")
        || s.get("mixBlendMode").is_some_and(|v| v != "normal")
        || ["transform", "filter", "translate", "rotate", "scale", "perspective", "maskImage", "clipPath", "backdropFilter"]
            .iter()
            .any(|k| s.get(k).is_some_and(|v| v != "none"))
}

// ---------------------------------------------------------------- shapes

/// Corner radii as (x, y), clockwise from the top left.
type Radii = [(f64, f64); 4];

/// The border radii of a `w` by `h` box, scaled down where they overlap.
fn radii(c: &Computed, u: &Units, w: f64, h: f64) -> Radii {
    let mut r = [(0.0, 0.0); 4];
    for (i, corner) in ["TopLeft", "TopRight", "BottomRight", "BottomLeft"].iter().enumerate() {
        let Some(v) = c.get(&format!("border{corner}Radius")) else { continue };
        let parts = css::split(v, ' ');
        let px = |s: &str, basis: f64| css::length(s).and_then(|l| l.px(u, basis as f32)).unwrap_or(0.0).max(0.0) as f64;
        let x = parts.first().map_or(0.0, |p| px(p, w));
        let y = parts.get(1).map_or(x, |p| px(p, h));
        // A percentage of one axis stays one of that axis.
        let y = if parts.len() == 1 && parts[0].ends_with('%') { px(parts[0], h) } else { y };
        r[i] = (x, y);
    }
    fit(r, w, h)
}

/// Radii scaled down, all by the same factor, where they overlap in a
/// `w` by `h` box.
fn fit(mut r: Radii, w: f64, h: f64) -> Radii {
    let mut f: f64 = 1.0;
    let ratio = |side: f64, a: f64, b: f64| if a + b > side && a + b > 0.0 { side / (a + b) } else { 1.0 };
    f = f.min(ratio(w, r[0].0, r[1].0)).min(ratio(w, r[3].0, r[2].0)).min(ratio(h, r[0].1, r[3].1)).min(ratio(h, r[1].1, r[2].1));
    if f < 1.0 {
        for c in &mut r {
            *c = (c.0 * f, c.1 * f);
        }
    }
    r
}

/// The radii of a box `inset` inside the one with `r` (top, right, bottom, left).
fn inner(r: &Radii, inset: [f64; 4]) -> Radii {
    let [t, rt, b, l] = inset;
    [
        ((r[0].0 - l).max(0.0), (r[0].1 - t).max(0.0)),
        ((r[1].0 - rt).max(0.0), (r[1].1 - t).max(0.0)),
        ((r[2].0 - rt).max(0.0), (r[2].1 - b).max(0.0)),
        ((r[3].0 - l).max(0.0), (r[3].1 - b).max(0.0)),
    ]
}

fn grow(r: &Radii, by: f64) -> Radii {
    r.map(|(x, y)| if x > 0.0 || y > 0.0 { ((x + by).max(0.0), (y + by).max(0.0)) } else { (0.0, 0.0) })
}

fn round_path(path: &mut BezPath, b: KRect, r: &Radii) {
    const K: f64 = 0.552_284_749_8;
    let [tl, tr, br, bl] = *r;
    path.move_to((b.x0 + tl.0, b.y0));
    path.line_to((b.x1 - tr.0, b.y0));
    if tr.0 > 0.0 || tr.1 > 0.0 {
        path.curve_to((b.x1 - tr.0 * (1.0 - K), b.y0), (b.x1, b.y0 + tr.1 * (1.0 - K)), (b.x1, b.y0 + tr.1));
    }
    path.line_to((b.x1, b.y1 - br.1));
    if br.0 > 0.0 || br.1 > 0.0 {
        path.curve_to((b.x1, b.y1 - br.1 * (1.0 - K)), (b.x1 - br.0 * (1.0 - K), b.y1), (b.x1 - br.0, b.y1));
    }
    path.line_to((b.x0 + bl.0, b.y1));
    if bl.0 > 0.0 || bl.1 > 0.0 {
        path.curve_to((b.x0 + bl.0 * (1.0 - K), b.y1), (b.x0, b.y1 - bl.1 * (1.0 - K)), (b.x0, b.y1 - bl.1));
    }
    path.line_to((b.x0, b.y0 + tl.1));
    if tl.0 > 0.0 || tl.1 > 0.0 {
        path.curve_to((b.x0, b.y0 + tl.1 * (1.0 - K)), (b.x0 + tl.0 * (1.0 - K), b.y0), (b.x0 + tl.0, b.y0));
    }
    path.close_path();
}

fn look(fill: Paint) -> Look {
    Look { fill: Some(fill), stroke: None, stroke_width: 1.0, opacity: 1.0, cap: None, join: None, miter: None, dash: None, dash_offset: 0.0, even_odd: false, blur: 0.0 }
}

/// A box with rounded corners, filled.
fn shape(b: KRect, r: &Radii, fill: Paint) -> Node {
    if r.iter().all(|(x, y)| (x - y).abs() < 1e-6) {
        let radii = r.map(|(x, _)| x);
        return Node::Rect { x: b.x0, y: b.y0, width: b.width(), height: b.height(), radius: 0.0, radii: Some([radii[0], radii[1], radii[2], radii[3]]), style: look(fill) };
    }
    let mut path = BezPath::new();
    round_path(&mut path, b, r);
    Node::Path { d: path.to_svg(), style: look(fill) }
}

fn clip(b: KRect, r: &Radii, exclude: bool) -> Clip {
    // Clips take circular corners: the smaller radius of each.
    Clip { x: b.x0, y: b.y0, width: b.width(), height: b.height(), radii: r.map(|(x, y)| x.min(y)), exclude, path: None, even_odd: false }
}

fn group(children: Vec<Node>) -> Group {
    Group::of(children)
}

fn hex(c: Rgba) -> String {
    css::hex(c)
}

// ---------------------------------------------------------------- clip-path

/// `clip-path` as a clip in the box's own coordinates; None for `none`.
/// `boxes`: the margin, border, padding and content boxes, `r` the border
/// radii.
pub(super) fn clip_path(v: &str, u: &Units, boxes: [KRect; 4], r: &Radii) -> Result<Option<Clip>, String> {
    if v == "none" {
        return Ok(None);
    }
    let bad = |why: &str| format!("clip-path: {why}: {v}");
    let mut shape = None;
    let mut reference = None;
    for part in css::split(v, ' ') {
        match part {
            "margin-box" => reference = Some(0),
            "border-box" | "fill-box" | "stroke-box" | "view-box" => reference = Some(1),
            "padding-box" => reference = Some(2),
            "content-box" => reference = Some(3),
            _ => match css::function(part) {
                Some(("url", _)) => return Err(bad("ngm can't clip to an SVG <clipPath> (url()); use a shape such as inset(), circle(), ellipse(), polygon() or path()")),
                Some(f) => shape = Some(f),
                None => return Err(bad("ngm can't read this")),
            },
        }
    }
    let rb = boxes[reference.unwrap_or(1)];
    let (w, h) = (rb.width(), rb.height());
    let len = |s: &str, basis: f64| -> Result<f64, String> {
        css::length(s).filter(|l| *l != Length::Auto).and_then(|l| l.px(u, basis as f32)).map(|v| v as f64).ok_or_else(|| bad(&format!("not a length: {s}")))
    };
    let mut path = BezPath::new();
    let mut even_odd = false;
    let Some((name, args)) = shape else {
        // A box alone clips to it, corners and all.
        let inset = |b: KRect| [b.y0 - boxes[1].y0, boxes[1].x1 - b.x1, boxes[1].y1 - b.y1, b.x0 - boxes[1].x0];
        let corners = if reference == Some(0) { grow(r, (boxes[1].x0 - rb.x0).max(0.0)) } else { inner(r, inset(rb)) };
        round_path(&mut path, rb, &corners);
        return Ok(Some(Clip { x: rb.x0, y: rb.y0, width: w, height: h, radii: [0.0; 4], exclude: false, path: Some(path.to_svg()), even_odd: false }));
    };
    // `<shape> at <position>`: the point, in the reference box.
    let at = |words: &[&str]| -> (f64, f64) {
        match words.iter().position(|w| *w == "at") {
            Some(i) => {
                let (x, y) = position_of(&words[i + 1..].join(" "), u, w, h);
                (rb.x0 + x, rb.y0 + y)
            }
            None => (rb.x0 + w / 2.0, rb.y0 + h / 2.0),
        }
    };
    // `round <border-radius>` of a box `b`.
    let rounding = |words: &[&str], b: KRect| -> Result<Radii, String> {
        let Some(i) = words.iter().position(|w| *w == "round") else { return Ok([(0.0, 0.0); 4]) };
        let text = words[i + 1..].join(" ");
        let (hs, vs) = text.split_once('/').map_or((text.as_str(), None), |(a, b)| (a.trim(), Some(b.trim())));
        let four = |t: &str, basis: f64| -> Result<[f64; 4], String> {
            let v = css::split(t, ' ').iter().map(|s| len(s, basis)).collect::<Result<Vec<_>, _>>()?;
            Ok(match v.as_slice() {
                [a] => [*a; 4],
                [a, b] => [*a, *b, *a, *b],
                [a, b, c] => [*a, *b, *c, *b],
                [a, b, c, d, ..] => [*a, *b, *c, *d],
                [] => [0.0; 4],
            })
        };
        let x = four(hs, b.width())?;
        // Without a `/`, the same radii; a percentage of the height.
        let y = four(vs.unwrap_or(hs), b.height())?;
        let r = [(x[0], y[0]), (x[1], y[1]), (x[2], y[2]), (x[3], y[3])].map(|(x, y)| (x.max(0.0), y.max(0.0)));
        Ok(fit(r, b.width(), b.height()))
    };
    let words = css::split(args, ' ');
    let until_round = |words: &[&str]| -> Vec<String> { words.iter().take_while(|w| **w != "round").map(|w| w.to_string()).collect() };
    match name {
        "inset" => {
            let v = until_round(&words);
            let side = |i: usize| -> &str { v.get(i).map(String::as_str).unwrap_or("0") };
            let (t, rt, b, l) = match v.len() {
                1 => (side(0), side(0), side(0), side(0)),
                2 => (side(0), side(1), side(0), side(1)),
                3 => (side(0), side(1), side(2), side(1)),
                _ => (side(0), side(1), side(2), side(3)),
            };
            let b = KRect::new(rb.x0 + len(l, w)?, rb.y0 + len(t, h)?, rb.x1 - len(rt, w)?, rb.y1 - len(b, h)?);
            let b = KRect::new(b.x0, b.y0, b.x1.max(b.x0), b.y1.max(b.y0));
            round_path(&mut path, b, &rounding(&words, b)?);
        }
        "rect" | "xywh" => {
            let v = until_round(&words);
            let get = |i: usize, basis: f64, auto: f64| -> Result<f64, String> {
                match v.get(i).map(String::as_str) {
                    Some("auto") | None => Ok(auto),
                    Some(s) => len(s, basis),
                }
            };
            let b = if name == "rect" {
                // Top, right, bottom, left, each from the top or left edge.
                KRect::new(rb.x0 + get(3, w, 0.0)?, rb.y0 + get(0, h, 0.0)?, rb.x0 + get(1, w, w)?, rb.y0 + get(2, h, h)?)
            } else {
                KRect::from_origin_size((rb.x0 + get(0, w, 0.0)?, rb.y0 + get(1, h, 0.0)?), (get(2, w, 0.0)?.max(0.0), get(3, h, 0.0)?.max(0.0)))
            };
            let b = KRect::new(b.x0, b.y0, b.x1.max(b.x0), b.y1.max(b.y0));
            round_path(&mut path, b, &rounding(&words, b)?);
        }
        "circle" | "ellipse" => {
            let (cx, cy) = at(&words);
            let sizes: Vec<&str> = words.iter().take_while(|w| **w != "at").copied().collect();
            let (near_x, far_x) = ((cx - rb.x0).abs().min((rb.x1 - cx).abs()), (cx - rb.x0).abs().max((rb.x1 - cx).abs()));
            let (near_y, far_y) = ((cy - rb.y0).abs().min((rb.y1 - cy).abs()), (cy - rb.y0).abs().max((rb.y1 - cy).abs()));
            let radius = |s: Option<&&str>, near: f64, far: f64, basis: f64| -> Result<f64, String> {
                match s.copied() {
                    None | Some("closest-side") => Ok(near),
                    Some("farthest-side") => Ok(far),
                    Some(s) => len(s, basis),
                }
            };
            let (rx, ry) = if name == "circle" {
                let r = match sizes.first().copied() {
                    None | Some("closest-side") => near_x.min(near_y),
                    Some("farthest-side") => far_x.max(far_y),
                    Some(s) => len(s, w.hypot(h) / std::f64::consts::SQRT_2)?,
                };
                (r, r)
            } else {
                (radius(sizes.first(), near_x, far_x, w)?, radius(sizes.get(1), near_y, far_y, h)?)
            };
            path = vello::kurbo::Ellipse::new((cx, cy), (rx.max(0.0), ry.max(0.0)), 0.0).to_path(0.1);
        }
        "polygon" => {
            let mut points = css::split(args, ',');
            if let Some(rule) = points.first().map(|p| p.trim()).filter(|p| matches!(*p, "nonzero" | "evenodd")) {
                even_odd = rule == "evenodd";
                points.remove(0);
            }
            for (i, p) in points.iter().enumerate() {
                let xy = css::split(p, ' ');
                let [x, y] = xy.as_slice() else { return Err(bad(&format!("a point is two lengths, not {p:?}"))) };
                let pt = (rb.x0 + len(x, w)?, rb.y0 + len(y, h)?);
                if i == 0 {
                    path.move_to(pt);
                } else {
                    path.line_to(pt);
                }
            }
            path.close_path();
        }
        "path" => {
            let mut parts = css::split(args, ',');
            if parts.len() > 1 {
                even_odd = parts.remove(0).trim() == "evenodd";
            }
            let d = parts.first().map(|p| p.trim().trim_matches(|c| c == '"' || c == '\'')).unwrap_or("");
            let p = BezPath::from_svg(d).map_err(|e| bad(&format!("path data: {e}")))?;
            path = Affine::translate((rb.x0, rb.y0)) * p;
        }
        _ => return Err(bad(&format!("ngm can't clip to {name}(); it clips to inset(), rect(), xywh(), circle(), ellipse(), polygon() and path()"))),
    }
    let b = path.bounding_box();
    Ok(Some(Clip { x: b.x0, y: b.y0, width: b.width(), height: b.height(), radii: [0.0; 4], exclude: false, path: Some(path.to_svg()), even_odd }))
}

// ---------------------------------------------------------------- gradients

/// Stop offsets from 0 to 1 along a line `len` long, with the gaps CSS
/// leaves filled in.
fn offsets(stops: &[css::Stop], len: f64, u: &Units) -> Vec<f64> {
    let mut at: Vec<Option<f64>> = stops
        .iter()
        .map(|s| {
            s.at.as_ref().map(|l| match l {
                Length::Percent(p) => *p as f64 / 100.0,
                l => l.px(u, len as f32).unwrap_or(0.0) as f64 / len.max(1e-6),
            })
        })
        .collect();
    let n = at.len();
    if at[0].is_none() {
        at[0] = Some(0.0);
    }
    if at[n - 1].is_none() {
        at[n - 1] = Some(1.0);
    }
    let mut max = f64::MIN;
    for v in at.iter_mut().flatten() {
        max = max.max(*v);
        *v = max;
    }
    let mut i = 0;
    while i < n {
        if at[i].is_none() {
            let start = i - 1;
            let mut end = i;
            while at[end].is_none() {
                end += 1;
            }
            let (a, b) = (at[start].unwrap(), at[end].unwrap());
            for (k, slot) in at.iter_mut().enumerate().take(end).skip(start + 1) {
                *slot = Some(a + (b - a) * (k - start) as f64 / (end - start) as f64);
            }
            i = end;
        }
        i += 1;
    }
    at.into_iter().map(|v| v.unwrap()).collect()
}

/// Gradient stops as the painter takes them. Browsers mix stops in the
/// space a gradient names (`in oklab`); the painter mixes sRGB (with alpha
/// premultiplied, as browsers do), so segments in another space get stops
/// between.
fn mixed(stops: Vec<(f64, css::Rgba)>, space: Option<&str>) -> Vec<(f64, String)> {
    let space = space.unwrap_or("srgb");
    let mut out = Vec::with_capacity(stops.len());
    for (i, &(t, c)) in stops.iter().enumerate() {
        if i > 0 {
            let (t0, c0) = stops[i - 1];
            if space != "srgb" && t > t0 && c0 != c {
                const STEPS: usize = 12;
                for k in 1..STEPS {
                    let f = k as f32 / STEPS as f32;
                    out.push((t0 + (t - t0) * f as f64, hex(css::mix_colors(c0, c, f, space))));
                }
            }
        }
        out.push((t, hex(c)));
    }
    out
}

/// A grid template as Taffy reads it: its tracks and the names of its
/// lines. None for what Taffy can't read.
pub fn grid_tracks(v: &str, u: &Units) -> Option<GridTemplateTracks<String, GridTemplateComponent<String>>> {
    grid_lengths(v, u).parse().ok()
}

/// grid-template-areas as Taffy takes it: each name's rectangle, in
/// lines counted from 1. None for none or what isn't a grid of names
/// (support::valid drops that first).
pub fn grid_areas(v: &str) -> Option<GridTemplateAreas<String>> {
    let rows: Vec<Vec<String>> = super::support::strings(v)?.iter().map(|r| super::support::area_cells(r)).collect();
    let columns = rows.first()?.len();
    let mut areas: Vec<GridTemplateArea<String>> = Vec::new();
    for (y, row) in rows.iter().enumerate() {
        for (x, name) in row.iter().enumerate().filter(|(_, n)| *n != ".") {
            let (x, y) = (x as u16 + 1, y as u16 + 1);
            match areas.iter_mut().find(|a| a.name == *name) {
                Some(a) => {
                    a.column_end = a.column_end.max(x + 1);
                    a.row_end = a.row_end.max(y + 1);
                }
                None => areas.push(GridTemplateArea { name: name.clone(), row_start: y, row_end: y + 1, column_start: x, column_end: x + 1 }),
            }
        }
    }
    Some(GridTemplateAreas { areas, row_count: rows.len() as u16, column_count: columns as u16 })
}

/// Lengths in a grid template as Taffy reads them: pixels, and `0px`
/// rather than a bare zero.
fn grid_lengths(v: &str, u: &Units) -> String {
    let mut out = String::with_capacity(v.len());
    let b = v.as_bytes();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        let starts_number = (c.is_ascii_digit() || c == '.') && (i == 0 || !(b[i - 1] as char).is_ascii_alphanumeric() && b[i - 1] != b'-');
        if v[i..].starts_with("calc(") {
            let mut depth = 0;
            let mut end = v.len();
            for (k, ch) in v[i..].char_indices() {
                match ch {
                    '(' => depth += 1,
                    ')' => {
                        depth -= 1;
                        if depth == 0 {
                            end = i + k + 1;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            match css::length(&v[i..end]).and_then(|l| l.px(u, 0.0)) {
                Some(px) => out.push_str(&format!("{px}px")),
                None => out.push_str(&v[i..end]),
            }
            i = end;
            continue;
        }
        if starts_number {
            let start = i;
            while i < b.len() && ((b[i] as char).is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            let num_end = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphabetic() || b[i] == b'%') {
                i += 1;
            }
            let unit = &v[num_end..i];
            let text = &v[start..i];
            match unit {
                "" if v[start..num_end].parse::<f64>() == Ok(0.0) => out.push_str("0px"),
                "" | "px" | "%" | "fr" => out.push_str(text),
                _ => match css::length(text).and_then(|l| l.px(u, 0.0)) {
                    Some(px) => out.push_str(&format!("{px}px")),
                    None => out.push_str(text),
                },
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// One image of a `background-image` or `mask-image` list (`what`); None
/// for `none`, an error for what ngm can't draw.
pub(super) fn image_of(v: &str, color: Rgba, what: &str) -> Result<Option<Image>, String> {
    if v == "none" {
        return Ok(None);
    }
    let v = if v.to_ascii_lowercase().contains("currentcolor") { replace_ignoring_case(v, "currentcolor", &hex(color)) } else { v.to_string() };
    css::image(&v).map(Some).ok_or_else(|| {
        let kind = css::function(&v).map_or("", |(name, _)| name);
        if kind.ends_with("gradient") {
            format!("{what}: ngm can't read this {kind}(): {v}")
        } else {
            format!("{what}: ngm can't draw {v:?} (it draws url(), and linear, radial and conic gradients, repeating or not)")
        }
    })
}

fn replace_ignoring_case(s: &str, what: &str, with: &str) -> String {
    let lower = s.to_ascii_lowercase();
    let mut out = String::with_capacity(s.len());
    let mut last = 0;
    for (i, _) in lower.match_indices(what) {
        out.push_str(&s[last..i]);
        out.push_str(with);
        last = i + what.len();
    }
    out.push_str(&s[last..]);
    out
}

/// The most copies of a gradient one background draws.
const MAX_TILES: usize = 20_000;

/// One background (or mask) image positioned and sized in `area`, painted
/// on the shape `paint` with corners `r`, repeated as `repeat` says.
#[allow(clippy::too_many_arguments)]
fn background_image(
    image: &Image,
    area: KRect,
    paint: KRect,
    r: &Radii,
    u: &Units,
    out: &mut Vec<Node>,
    picture: &mut dyn FnMut(&str) -> Result<Source, String>,
    text: &mut crate::text::Text,
    size: &str,
    position: &str,
    repeat: &str,
) -> Result<(), String> {
    // A picture has a size of its own; an SVG file may have one, or only
    // proportions; a gradient takes the area's.
    let source = match image {
        Image::Url(src) => Some(picture(src)?),
        _ => None,
    };
    let natural = match &source {
        Some(Source::Raster(_, (w, h))) => {
            if *w == 0 || *h == 0 {
                return Ok(());
            }
            (Some(*w as f64), Some(*h as f64), Some(*w as f64 / *h as f64))
        }
        Some(Source::Svg(doc)) => doc.natural,
        None => (None, None, None),
    };
    let (dw, dh) = tile_size(size, natural, area.width(), area.height(), u);
    if dw <= 0.0 || dh <= 0.0 {
        return Ok(());
    }
    let (px, py) = position_of(position, u, area.width() - dw, area.height() - dh);
    let tile = KRect::from_origin_size((area.x0 + px, area.y0 + py), (dw, dh));
    let (rx, ry) = repeats(repeat);
    // What of `paint` the copies cover.
    let cover = KRect::new(
        if rx { paint.x0 } else { tile.x0.max(paint.x0) },
        if ry { paint.y0 } else { tile.y0.max(paint.y0) },
        if rx { paint.x1 } else { tile.x1.min(paint.x1) },
        if ry { paint.y1 } else { tile.y1.min(paint.y1) },
    );
    if cover.width() <= 0.0 || cover.height() <= 0.0 {
        return Ok(());
    }
    if let Some(Source::Raster(path, _)) = source {
        // One fill: the renderer repeats the picture itself.
        let copies = (rx || ry).then(|| [cover.x0, cover.y0, cover.width(), cover.height()]);
        let mut g = group(vec![Node::Image { src: path, x: tile.x0, y: tile.y0, width: dw, height: dh, opacity: 1.0, repeat: copies, pixelated: false, area: None, smoothing: None, upload: None, snap: None }]);
        g.clip = Some(clip(paint, r, false));
        out.push(Node::Group(g));
        return Ok(());
    }
    let svg = match &source {
        // The document drawn as big as a copy, in its viewport, which
        // clips it: cut to each copy only if it reaches out of it.
        Some(Source::Svg(doc)) => {
            let one = svg::lower(&doc.svg, KRect::new(0.0, 0.0, dw, dh), doc.root.color, &doc.root.decls, doc.units, text, &svg::Defs::default()).map_err(|e| format!("{e} in an SVG picture"))?;
            let inside = covered(text, &one, Affine::IDENTITY).is_some_and(|b| b.x0 >= -1e-6 && b.y0 >= -1e-6 && b.x1 <= dw + 1e-6 && b.y1 <= dh + 1e-6);
            Some((one, inside))
        }
        _ => None,
    };
    if svg.is_none() && tile.contains(Point::new(paint.x0, paint.y0)) && tile.contains(Point::new(paint.x1 - 1e-6, paint.y1 - 1e-6)) {
        // One copy covers it all: the gradient on the shape itself.
        return gradient(image, tile, paint, r, u, out);
    }
    let along = |start: f64, step: f64, lo: f64, hi: f64, on: bool| -> Vec<f64> {
        if !on {
            return vec![start];
        }
        let first = start - ((start - lo) / step).ceil() * step;
        (0..).map(|i| first + i as f64 * step).take_while(|v| *v < hi).collect()
    };
    let xs = along(tile.x0, dw, cover.x0, cover.x1, rx);
    let ys = along(tile.y0, dh, cover.y0, cover.y1, ry);
    if xs.len() * ys.len() > MAX_TILES {
        let what = if svg.is_some() { "an SVG picture" } else { "a gradient" };
        return Err(format!("background-size {size:?}: {} copies of {what} to draw; ngm draws up to {MAX_TILES} (make the size larger)", xs.len() * ys.len()));
    }
    let mut copies = Vec::new();
    let flat = [(0.0, 0.0); 4];
    for &y in &ys {
        for &x in &xs {
            let one = KRect::from_origin_size((x, y), (dw, dh));
            let shown = one.intersect(paint);
            if shown.width() <= 0.0 || shown.height() <= 0.0 {
                continue;
            }
            match &svg {
                Some((nodes, inside)) => {
                    let mut g = group(nodes.clone());
                    g.matrix = Some(Affine::translate((x, y)).as_coeffs());
                    if !inside {
                        g.clip = Some(clip(KRect::new(0.0, 0.0, dw, dh), &flat, false));
                    }
                    copies.push(Node::Group(g));
                }
                None => gradient(image, one, shown, &flat, u, &mut copies)?,
            }
        }
    }
    let mut g = group(copies);
    g.clip = Some(clip(paint, r, false));
    out.push(Node::Group(g));
    Ok(())
}

/// `background-size`: the size of one copy of an image whose natural
/// width, height and proportions are `natural` (those it has: a gradient
/// none, an SVG file maybe some), in an area `w` by `h` (CSS's default
/// sizing: what isn't given or had comes from the proportions, else the
/// area; with proportions only, as big as fits).
fn tile_size(size: &str, natural: (Option<f64>, Option<f64>, Option<f64>), w: f64, h: f64, u: &Units) -> (f64, f64) {
    let sizes = css::split(size, ' ');
    let len = |s: &str, basis: f64| css::length(s).filter(|l| *l != Length::Auto).and_then(|l| l.px(u, basis as f32)).map(|v| v as f64);
    let (nw, nh, ratio) = natural;
    let ratio = ratio.filter(|r| *r > 0.0 && r.is_finite());
    let fit = |cover: bool| match ratio {
        Some(r) => {
            let k = if cover { (w / r).max(h) } else { (w / r).min(h) };
            (k * r, k)
        }
        None => (w, h),
    };
    match sizes.as_slice() {
        ["cover"] => fit(true),
        ["contain"] => fit(false),
        [a] | [a, "auto"] if *a != "auto" => {
            let x = len(a, w).unwrap_or(w);
            (x, ratio.map(|r| x / r).or(nh).unwrap_or(h))
        }
        ["auto", b] => {
            let y = len(b, h).unwrap_or(h);
            (ratio.map(|r| y * r).or(nw).unwrap_or(w), y)
        }
        [a, b] => (len(a, w).unwrap_or(w), len(b, h).unwrap_or(h)),
        _ => match (nw, nh) {
            (Some(x), Some(y)) => (x, y),
            (Some(x), None) => (x, ratio.map(|r| x / r).unwrap_or(h)),
            (None, Some(y)) => (ratio.map(|r| y * r).unwrap_or(w), y),
            (None, None) => fit(false),
        },
    }
}

/// What `nodes` cover under `t`, if that can be told from their shapes
/// (None if a group with effects or in perspective might reach further).
fn covered(text: &mut crate::text::Text, nodes: &[Node], t: Affine) -> Option<KRect> {
    let mut out = KRect::ZERO;
    let mut add = |r: KRect| out = if out.area() == 0.0 && out.x0 == 0.0 && out.y0 == 0.0 { r } else { out.union(r) };
    for node in nodes {
        let pad = |s: &Look| if s.stroke.is_some() { s.stroke_width / 2.0 * if s.join.is_none() { 2.0 } else { 1.0 } } else { 0.0 }.max(3.0 * s.blur);
        match node {
            Node::Rect { x, y, width, height, style, .. } => add(t.transform_rect_bbox(KRect::new(*x, *y, x + width, y + height).inflate(pad(style), pad(style)))),
            Node::Circle { cx, cy, r, style } => add(t.transform_rect_bbox(KRect::new(cx - r, cy - r, cx + r, cy + r).inflate(pad(style), pad(style)))),
            Node::Path { d, style } => add(t.transform_rect_bbox(crate::display::path(d).ok()?.bounds.inflate(pad(style), pad(style)))),
            Node::Text(n) => add(t.transform_rect_bbox(text.ink(n))),
            Node::Image { x, y, width, height, repeat, area, .. } => {
                let [x, y, width, height] = repeat.or(*area).unwrap_or([*x, *y, *width, *height]);
                add(t.transform_rect_bbox(KRect::new(x, y, x + width, y + height)));
            }
            Node::Group(g) => {
                if !g.effects.is_empty() || g.project.is_some() || g.bitmap.is_some() {
                    return None;
                }
                let inner = t * g.transform();
                let c = g.clip.as_ref().filter(|c| !c.exclude).map(|c| inner.transform_rect_bbox(KRect::new(c.x, c.y, c.x + c.width, c.y + c.height)));
                let b = covered(text, &g.children, inner)?;
                add(match c {
                    Some(c) => b.intersect(c),
                    None => b,
                });
            }
        }
    }
    Some(out)
}

/// `background-repeat`: whether copies repeat across and down.
fn repeats(v: &str) -> (bool, bool) {
    let on = |w: &str| w != "no-repeat";
    match css::split(v, ' ').as_slice() {
        ["repeat-x"] => (true, false),
        ["repeat-y"] => (false, true),
        [one] => (on(one), on(one)),
        [a, b, ..] => (on(a), on(b)),
        [] => (true, true),
    }
}

/// Stops with their offsets, transition hints turned into stops along the
/// curve they ask for.
fn hinted(stops: &[css::Stop], at: &[f64], space: Option<&str>) -> Vec<(f64, Rgba)> {
    let mut out = Vec::with_capacity(stops.len());
    for (i, s) in stops.iter().enumerate() {
        if !s.hint {
            out.push((at[i], s.color));
            continue;
        }
        let (Some(a), Some(b)) = (stops.get(i.wrapping_sub(1)), stops.get(i + 1)) else { continue };
        let (t0, t1) = (at[i - 1], at[i + 1]);
        if t1 <= t0 {
            continue;
        }
        let h = ((at[i] - t0) / (t1 - t0)).clamp(1e-6, 1.0 - 1e-6);
        // As Chromium draws a hint: nine stops on the curve, mixed in
        // straight lines between. The side with more room gets seven, from
        // its middle on; the other two, at its thirds.
        let places: Vec<f64> = if h > 0.5 {
            (7..14).map(|k| h * k as f64 / 13.0).chain([h + (1.0 - h) / 3.0, h + (1.0 - h) * 2.0 / 3.0]).collect()
        } else {
            [h / 3.0, h * 2.0 / 3.0].into_iter().chain((0..7).map(|k| h + (1.0 - h) * k as f64 / 13.0)).collect()
        };
        for p in places {
            let weight = p.powf(0.5f64.ln() / h.ln());
            out.push((t0 + (t1 - t0) * p, css::mix_colors(a.color, b.color, weight as f32, space.unwrap_or("srgb"))));
        }
    }
    out
}

/// Stops cut to the part from 0 to 1, the colors at the ends mixed from
/// their neighbors.
fn clipped(stops: Vec<(f64, Rgba)>, space: Option<&str>) -> Vec<(f64, Rgba)> {
    let at = |t: f64| -> Rgba {
        let i = stops.iter().position(|s| s.0 >= t).unwrap_or(stops.len() - 1);
        if i == 0 || stops[i].0 <= stops[i - 1].0 {
            return stops[i].1;
        }
        let (a, b) = (stops[i - 1], stops[i]);
        css::mix_colors(a.1, b.1, ((t - a.0) / (b.0 - a.0)) as f32, space.unwrap_or("srgb"))
    };
    let mut out: Vec<(f64, Rgba)> = stops.iter().copied().filter(|s| (0.0..=1.0).contains(&s.0)).collect();
    if stops.first().is_some_and(|s| s.0 < 0.0) {
        out.insert(0, (0.0, at(0.0)));
    }
    if stops.last().is_some_and(|s| s.0 > 1.0) {
        out.push((1.0, at(1.0)));
    }
    if out.is_empty() {
        out.push((0.0, at(0.0)));
    }
    out
}

/// For a repeating gradient: the stops' first and last offsets (the
/// stretch that repeats), and the stops within it from 0 to 1. None when
/// the stretch has no length.
fn repeat_span(stops: Vec<(f64, Rgba)>) -> Option<(f64, f64, Vec<(f64, Rgba)>)> {
    let (first, last) = (stops.first()?.0, stops.last()?.0);
    (last - first > 1e-9).then(|| (first, last, stops.into_iter().map(|(t, c)| ((t - first) / (last - first), c)).collect()))
}

/// A gradient over `area` (which sets its geometry), filling `paint` with
/// corners `r`.
fn gradient(image: &Image, area: KRect, paint: KRect, r: &Radii, u: &Units, out: &mut Vec<Node>) -> Result<(), String> {
    let (w, h) = (area.width(), area.height());
    match image {
        Image::Linear { direction, stops, space, repeating } => {
            let (dx, dy) = match *direction {
                Direction::Angle(a) => (a.sin(), -a.cos()),
                Direction::To(x, y) if x != 0.0 && y != 0.0 => {
                    let v = (x * h, y * w);
                    let n = (v.0 * v.0 + v.1 * v.1).sqrt().max(1e-9);
                    (v.0 / n, v.1 / n)
                }
                Direction::To(x, y) => (x, y),
            };
            let len = (w * dx).abs() + (h * dy).abs();
            let c = area.center();
            let (a, b) = (Point::new(c.x - dx * len / 2.0, c.y - dy * len / 2.0), Point::new(c.x + dx * len / 2.0, c.y + dy * len / 2.0));
            let at = offsets(stops, len, u);
            let list = hinted(stops, &at, space.as_deref());
            let (p0, p1, list, repeat) = match repeat_span(list.clone()).filter(|_| *repeating) {
                Some((first, last, inside)) => (a + (b - a) * first, a + (b - a) * last, inside, true),
                None if *repeating => (a, b, vec![(0.0, list.last().unwrap().1)], false),
                None => {
                    // Stops past the ends: the line is made longer.
                    let (lo, hi) = (list[0].0.min(0.0), list[list.len() - 1].0.max(1.0));
                    let list = list.into_iter().map(|(t, c)| ((t - lo) / (hi - lo), c)).collect();
                    (a + (b - a) * lo, a + (b - a) * hi, list, false)
                }
            };
            let stops = mixed(list, space.as_deref());
            out.push(shape(paint, r, Paint::Linear { linear: [p0.x, p0.y, p1.x, p1.y], stops, repeat, straight: false }));
        }
        Image::Radial { circle, size: rs, at: (ax, ay), stops, space, repeating } => {
            let cx = area.x0 + ax.px(u, w as f32).unwrap_or(0.0) as f64;
            let cy = area.y0 + ay.px(u, h as f32).unwrap_or(0.0) as f64;
            let (l, rgt, t, b) = (cx - area.x0, area.x1 - cx, cy - area.y0, area.y1 - cy);
            let (near_x, far_x, near_y, far_y) = (l.abs().min(rgt.abs()), l.abs().max(rgt.abs()), t.abs().min(b.abs()), t.abs().max(b.abs()));
            let (rx, ry) = match rs {
                RadialSize::Radius(len) => {
                    let v = len.px(u, w as f32).unwrap_or(0.0) as f64;
                    (v, v)
                }
                RadialSize::Radii(across, down) => (across.px(u, w as f32).unwrap_or(0.0) as f64, down.px(u, h as f32).unwrap_or(0.0) as f64),
                RadialSize::ClosestSide if *circle => (near_x.min(near_y), near_x.min(near_y)),
                RadialSize::FarthestSide if *circle => (far_x.max(far_y), far_x.max(far_y)),
                RadialSize::ClosestCorner if *circle => {
                    let d = near_x.hypot(near_y);
                    (d, d)
                }
                RadialSize::FarthestCorner if *circle => {
                    let d = far_x.hypot(far_y);
                    (d, d)
                }
                RadialSize::ClosestSide => (near_x, near_y),
                RadialSize::FarthestSide => (far_x, far_y),
                RadialSize::ClosestCorner => (near_x * 2f64.sqrt(), near_y * 2f64.sqrt()),
                RadialSize::FarthestCorner => (far_x * 2f64.sqrt(), far_y * 2f64.sqrt()),
            };
            if rx <= 0.0 || ry <= 0.0 {
                return Ok(());
            }
            let at = offsets(stops, rx, u);
            let list = hinted(stops, &at, space.as_deref());
            let (inner, outer, list, repeat) = match repeat_span(list.clone()).filter(|_| *repeating) {
                Some((first, last, inside)) => (rx * first, rx * last, inside, true),
                None if *repeating => (0.0, rx, vec![(0.0, list.last().unwrap().1)], false),
                None => {
                    // Stops past the end: a larger circle.
                    let hi = list[list.len() - 1].0.max(1.0);
                    let list = clipped(list.into_iter().map(|(t, c)| (t / hi, c)).collect(), space.as_deref());
                    (0.0, rx * hi, list, false)
                }
            };
            let stops = mixed(list, space.as_deref());
            // An ellipse: a circle's gradient, squashed.
            let k = ry / rx;
            let fill = Paint::Radial { radial: [cx, cy, outer], stops, inner: inner.max(0.0), repeat, straight: false };
            if (k - 1.0).abs() < 1e-6 {
                out.push(shape(paint, r, fill));
            } else {
                let squash = Affine::translate((cx, cy)) * Affine::scale_non_uniform(1.0, k) * Affine::translate((-cx, -cy));
                let cover = squash.inverse().transform_rect_bbox(paint);
                let mut inner = group(vec![Node::Rect { x: cover.x0, y: cover.y0, width: cover.width(), height: cover.height(), radius: 0.0, radii: None, style: look(fill) }]);
                inner.matrix = Some(squash.as_coeffs());
                let mut outer = group(vec![Node::Group(inner)]);
                outer.clip = Some(clip(paint, r, false));
                out.push(Node::Group(outer));
            }
        }
        Image::Conic { from, at: (ax, ay), stops, space, repeating } => {
            let cx = area.x0 + ax.px(u, w as f32).unwrap_or(0.0) as f64;
            let cy = area.y0 + ay.px(u, h as f32).unwrap_or(0.0) as f64;
            let at = offsets(stops, 1.0, u);
            let list = hinted(stops, &at, space.as_deref());
            // CSS turns from twelve o'clock, the painter from three.
            let start = from - std::f64::consts::FRAC_PI_2;
            let turn = std::f64::consts::TAU;
            let (a0, a1, list) = match repeat_span(list.clone()).filter(|_| *repeating) {
                Some((first, last, inside)) => (start + turn * first, start + turn * last, inside),
                None if *repeating => (start, start + turn, vec![(0.0, list.last().unwrap().1)]),
                None => (start, start + turn, clipped(list, space.as_deref())),
            };
            // A whole turn repeated once is the turn: it also carries the
            // gradient across the angle the painter's turn starts at.
            let stops = mixed(list, space.as_deref());
            out.push(shape(paint, r, Paint::Sweep { sweep: [cx, cy, a0, a1], stops, repeat: true, straight: false }));
        }
        Image::Url(_) => unreachable!("pictures are drawn by background_image"),
    }
    Ok(())
}

/// `background-position` / `object-position`: the offset into `free`
/// space (the area less the image) each axis takes.
fn position_of(v: &str, u: &Units, free_x: f64, free_y: f64) -> (f64, f64) {
    let words = css::split(v, ' ');
    let kw = |w: &str, free: f64| -> Option<f64> {
        match w {
            "left" | "top" => Some(0.0),
            "center" => Some(free / 2.0),
            "right" | "bottom" => Some(free),
            other => css::length(other).and_then(|l| l.px(u, free as f32)).map(|v| v as f64),
        }
    };
    match words.as_slice() {
        [] => (free_x / 2.0, free_y / 2.0),
        [one] => match *one {
            "top" | "bottom" => (free_x / 2.0, kw(one, free_y).unwrap_or(0.0)),
            o => (kw(o, free_x).unwrap_or(0.0), free_y / 2.0),
        },
        [a, b, ..] => {
            if matches!(*a, "top" | "bottom") || matches!(*b, "left" | "right") {
                (kw(b, free_x).unwrap_or(0.0), kw(a, free_y).unwrap_or(0.0))
            } else {
                (kw(a, free_x).unwrap_or(0.0), kw(b, free_y).unwrap_or(0.0))
            }
        }
    }
}

// ---------------------------------------------------------------- filters

/// Color filters as 3x4 matrices on display values.
pub(super) fn color_matrix(name: &str, amount: f64) -> Option<[f64; 12]> {
    let diag = |a: f64, off: f64| [a, 0.0, 0.0, off, 0.0, a, 0.0, off, 0.0, 0.0, a, off];
    let saturate = |s: f64| {
        [
            0.213 + 0.787 * s, 0.715 - 0.715 * s, 0.072 - 0.072 * s, 0.0,
            0.213 - 0.213 * s, 0.715 + 0.285 * s, 0.072 - 0.072 * s, 0.0,
            0.213 - 0.213 * s, 0.715 - 0.715 * s, 0.072 + 0.928 * s, 0.0,
        ]
    };
    Some(match name {
        "brightness" => diag(amount, 0.0),
        "contrast" => diag(amount, 0.5 - 0.5 * amount),
        "saturate" => saturate(amount),
        "grayscale" => saturate(1.0 - amount.min(1.0)),
        "invert" => {
            let a = amount.min(1.0);
            diag(1.0 - 2.0 * a, a)
        }
        "sepia" => {
            let a = 1.0 - amount.min(1.0);
            [
                0.393 + 0.607 * a, 0.769 - 0.769 * a, 0.189 - 0.189 * a, 0.0,
                0.349 - 0.349 * a, 0.686 + 0.314 * a, 0.168 - 0.168 * a, 0.0,
                0.272 - 0.272 * a, 0.534 - 0.534 * a, 0.131 + 0.869 * a, 0.0,
            ]
        }
        "hue-rotate" => {
            let (s, c) = amount.sin_cos();
            [
                0.213 + c * 0.787 - s * 0.213, 0.715 - c * 0.715 - s * 0.715, 0.072 - c * 0.072 + s * 0.928, 0.0,
                0.213 - c * 0.213 + s * 0.143, 0.715 + c * 0.285 + s * 0.140, 0.072 - c * 0.072 - s * 0.283, 0.0,
                0.213 - c * 0.213 - s * 0.787, 0.715 - c * 0.715 + s * 0.715, 0.072 + c * 0.928 + s * 0.072, 0.0,
            ]
        }
        _ => return None,
    })
}


/// A canvas's `filter`, as its steps in the canvas's pixels, each to be
/// applied to what the one before made: None for a value Chromium doesn't
/// take (the filter stays as it was), an error for one ngm can't draw.
pub fn canvas_filter(v: &str) -> Option<Result<Vec<Effect>, String>> {
    let v = v.trim();
    if v.eq_ignore_ascii_case("none") {
        return Some(Ok(Vec::new()));
    }
    // Lengths relative to a font or the viewport differ between these.
    let (a, b) = (Units { font_size: 16.0, root_font_size: 16.0, viewport: (1000.0, 500.0) }, Units { font_size: 32.0, root_font_size: 32.0, viewport: (2000.0, 1000.0) });
    let absolute = |l: &Length| l.px(&a, 0.0).is_some_and(|x| Some(x) == l.px(&b, 0.0));
    let non_negative = |l: &Length| l.px(&a, 0.0).is_some_and(|x| x >= 0.0);
    let items = css::split(v, ' ');
    if items.is_empty() {
        return None;
    }
    for f in &items {
        let (name, args) = css::function(f)?;
        let args = args.trim();
        let name = name.to_ascii_lowercase();
        match name.as_str() {
            "url" => return Some(Err(format!("ngm can't draw on a canvas with an SVG <filter> (filter = \"{v}\") yet; use filter functions such as blur() or grayscale()"))),
            "blur" if args.is_empty() => {}
            "blur" => {
                let l = css::length(args)?;
                if !non_negative(&l) {
                    return None;
                }
                if !absolute(&l) {
                    return Some(Err(format!("ngm can't size a canvas's filter from its font or the page (filter = \"{v}\"); give blur() a length in px")));
                }
            }
            "drop-shadow" => {
                let [s] = css::shadows(args).try_into().ok()?;
                if s.inset || s.spread != Length::Px(0.0) || css::split(args, ' ').len() > 4 || !non_negative(&s.blur) {
                    return None;
                }
                if ![&s.x, &s.y, &s.blur].into_iter().all(absolute) {
                    return Some(Err(format!("ngm can't size a canvas's filter from its font or the page (filter = \"{v}\"); give drop-shadow() lengths in px")));
                }
                if s.color.is_none() {
                    return Some(Err(format!("ngm can't tell the color of a canvas's drop-shadow() given none (filter = \"{v}\"); give it one")));
                }
            }
            "hue-rotate" if args.is_empty() || args == "0" => {}
            "hue-rotate" => {
                css::angle(args)?;
            }
            "brightness" | "contrast" | "grayscale" | "invert" | "opacity" | "saturate" | "sepia" => {
                if !args.is_empty() && !super::style::amount(args).is_some_and(|x| x >= 0.0) {
                    return None;
                }
            }
            _ => return None,
        }
    }
    // Blink's FilterEffects, a step each (Skia clamps after each color
    // filter). brightness, contrast, invert and opacity are tables of 256
    // bytes (feComponentTransfer's), from amounts in single precision;
    // grayscale, sepia, saturate and hue-rotate are matrices, grayscale's
    // Rec. 709's.
    let rgb = |t: Transfer| Effect::Table { rgb: Some(t), alpha: None, red: None, green: None, blue: None };
    let mut out = Vec::new();
    for f in items {
        let (name, args) = css::function(f)?;
        let name = name.to_ascii_lowercase();
        let amount = || if args.trim().is_empty() { 1.0 } else { super::style::amount(args).unwrap_or(1.0) as f64 };
        let matrix = match name.as_str() {
            "brightness" => {
                out.push(rgb(Transfer::Linear { slope: amount() as f32, intercept: 0.0 }));
                continue;
            }
            "contrast" => {
                let a = amount() as f32;
                out.push(rgb(Transfer::Linear { slope: a, intercept: (-0.5 * a as f64 + 0.5) as f32 }));
                continue;
            }
            "invert" => {
                let a = amount().min(1.0);
                out.push(rgb(Transfer::Table { values: vec![a as f32, (1.0 - a) as f32] }));
                continue;
            }
            "grayscale" => {
                let k = 1.0 - amount().min(1.0);
                [
                    0.2126 + 0.7874 * k, 0.7152 - 0.7152 * k, 0.0722 - 0.0722 * k, 0.0,
                    0.2126 - 0.2126 * k, 0.7152 + 0.2848 * k, 0.0722 - 0.0722 * k, 0.0,
                    0.2126 - 0.2126 * k, 0.7152 - 0.7152 * k, 0.0722 + 0.9278 * k, 0.0,
                ]
            }
            "opacity" => {
                out.push(Effect::Table { rgb: None, alpha: Some(Transfer::Table { values: vec![0.0, amount().min(1.0) as f32] }), red: None, green: None, blue: None });
                continue;
            }
            "sepia" | "saturate" | "hue-rotate" => {
                let a = if name == "hue-rotate" { css::angle(args).unwrap_or(0.0) } else { amount() };
                color_matrix(&name, a)?
            }
            _ => {
                out.extend(filter_functions(f, [0.0, 0.0, 0.0, 1.0], &a));
                continue;
            }
        };
        out.push(Effect::Color { matrix, opacity: 1.0 });
    }
    Some(Ok(out))
}

/// A list of filter functions as effects, a color filter each (an
/// opacity is put on the one before). `color` is what `currentcolor` is.
/// Filter functions as they go after an SVG filter that left its work in
/// linear light: on those values as they are, so a shadow's color is
/// taken as linear (and comes out lighter once the whole is made sRGB).
/// The effects pass reads colors as sRGB in a linear group, so they are
/// given encoded.
fn in_space(mut effects: Vec<Effect>, linear: bool) -> Vec<Effect> {
    if linear {
        let encode = |v: f32| if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
        for e in &mut effects {
            if let Effect::Shadow { color, .. } = e
                && let Some([r, g, b, a]) = css::color(color)
            {
                *color = hex([encode(r), encode(g), encode(b), a]);
            }
        }
    }
    effects
}

pub(super) fn filter_functions(v: &str, color: Rgba, u: &Units) -> Vec<Effect> {
    let mut out: Vec<Effect> = Vec::new();
    for f in css::split(v, ' ') {
        let Some((name, args)) = css::function(f) else { continue };
        let amount = || -> f64 {
            let a = args.trim();
            if a.is_empty() {
                return 1.0;
            }
            super::style::amount(a).unwrap_or(1.0) as f64
        };
        match name {
            "blur" => {
                let r = css::length(args).and_then(|l| l.px(u, 0.0)).unwrap_or(0.0) as f64;
                if r > 0.0 {
                    out.push(Effect::Blur { radius: 2.0 * r });
                }
            }
            "drop-shadow" => {
                if let Some(s) = css::shadows(args).into_iter().next() {
                    let px = |l: &Length| l.px(u, 0.0).unwrap_or(0.0) as f64;
                    // Its blur length is the standard deviation (Filter
                    // Effects; measured in Chromium), where a shadow's
                    // blur is twice it.
                    out.push(Effect::Shadow { x: px(&s.x), y: px(&s.y), blur: 2.0 * px(&s.blur), color: hex(s.color.unwrap_or(color)), only: false, cut: false, morph: None, source: false, inner: false, hard: false, displace: None });
                }
            }
            "opacity" => {
                let a = amount().clamp(0.0, 1.0);
                match out.last_mut() {
                    Some(Effect::Color { opacity, .. }) => *opacity *= a,
                    _ => out.push(Effect::Color { matrix: [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], opacity: a }),
                }
            }
            _ => {
                // A step each: Chromium clamps after each (`render::fold`
                // puts together those it can).
                let a = if name == "hue-rotate" { css::angle(args).unwrap_or(0.0) } else { amount().max(0.0) };
                let Some(m) = color_matrix(name, a) else { continue };
                out.push(Effect::Color { matrix: m, opacity: 1.0 });
            }
        }
    }
    out
}

// ---------------------------------------------------------------- transforms

/// The element's transform as a 4×4 matrix: the `translate`, `rotate`
/// and `scale` properties, then `transform`, about `transform-origin`.
/// None for none; an error for what ngm can't read.
pub fn transform4(c: &Computed, u: &Units, w: f64, h: f64) -> Result<Option<css::M4>, String> {
    let bad = |k: &str, v: &str| format!("ngm can't read `{}: {v}`", super::support::kebab(k));
    let mut m = css::IDENTITY4;
    let mut any = false;
    if let Some(v) = c.get("translate").filter(|v| *v != "none") {
        let p = css::split(v, ' ');
        let len = |i: usize, basis: f64| match p.get(i) {
            None => Some(0.0),
            Some(s) => css::length(s).and_then(|l| l.px(u, basis as f32)).map(f64::from),
        };
        let (Some(x), Some(y), Some(z), true) = (len(0, w), len(1, h), len(2, 0.0), p.len() <= 3) else { return Err(bad("translate", v)) };
        m = css::mul4(&m, &css::translate4(x, y, z));
        any = true;
    }
    if let Some(v) = c.get("rotate").filter(|v| *v != "none") {
        let p = css::split(v, ' ');
        let n = |s: &str| s.parse::<f64>().ok();
        let turn = match p.as_slice() {
            [a] => Some((0.0, 0.0, 1.0, *a)),
            ["x", a] | [a, "x"] => Some((1.0, 0.0, 0.0, *a)),
            ["y", a] | [a, "y"] => Some((0.0, 1.0, 0.0, *a)),
            ["z", a] | [a, "z"] => Some((0.0, 0.0, 1.0, *a)),
            [x, y, z, a] => n(x).zip(n(y)).zip(n(z)).map(|((x, y), z)| (x, y, z, *a)),
            _ => None,
        };
        let Some((x, y, z, Some(a))) = turn.map(|(x, y, z, a)| (x, y, z, css::angle(a))) else { return Err(bad("rotate", v)) };
        m = css::mul4(&m, &css::rotate4(x, y, z, a));
        any = true;
    }
    if let Some(v) = c.get("scale").filter(|v| *v != "none") {
        let p: Option<Vec<f64>> = css::split(v, ' ').iter().map(|s| super::style::amount(s).map(f64::from)).collect();
        let (x, y, z) = match p.as_deref() {
            Some([x]) => (*x, *x, 1.0),
            Some([x, y]) => (*x, *y, 1.0),
            Some([x, y, z]) => (*x, *y, *z),
            _ => return Err(bad("scale", v)),
        };
        m = css::mul4(&m, &[[x, 0.0, 0.0, 0.0], [0.0, y, 0.0, 0.0], [0.0, 0.0, z, 0.0], [0.0, 0.0, 0.0, 1.0]]);
        any = true;
    }
    if let Some(v) = c.get("transform") {
        let list = css::transforms(v).ok_or_else(|| bad("transform", v))?;
        if !list.is_empty() {
            m = css::mul4(&m, &css::matrix4(&list, u, w as f32, h as f32));
            any = true;
        }
    }
    if !any {
        return Ok(None);
    }
    let origin = c.get("transformOrigin").unwrap_or("50% 50%");
    let (ox, oy) = position_of(origin, u, w, h);
    let oz = css::split(origin, ' ').get(2).and_then(|z| css::length(z)).and_then(|l| l.px(u, 0.0)).map_or(0.0, f64::from);
    Ok(Some(css::mul4(&css::mul4(&css::translate4(ox, oy, oz), &m), &css::translate4(-ox, -oy, -oz))))
}

/// What ngm can't draw of an element's transform: one it can't read.
pub fn check_transform(c: &Computed, viewport: (f32, f32)) -> Result<(), String> {
    transform4(c, &c.units(viewport), 100.0, 100.0).map(|_| ())
}

/// A box in a 3D rendering context, drawn flat in `group` and placed by
/// `m` (in the space of the box it is a plane of, then of the context's
/// root's parent).
pub struct Plane {
    m: css::M4,
    group: Group,
    size: (f64, f64),
    back_hidden: bool,
    /// Where it is in paint order, for planes in one plane.
    seq: usize,
    says: String,
}

/// The planes a box with `transform-style: preserve-3d` collects.
pub struct Context3 {
    owner: usize,
    planes: Vec<Plane>,
}

/// Whether a box keeps its children in 3D: `preserve-3d`, unless
/// something makes Chromium flatten it (opacity, a filter, a clip, a mask,
/// blending, isolation, overflow).
fn preserves_3d(s: &Computed) -> Result<bool, String> {
    if s.get("transformStyle") != Some("preserve-3d") {
        return Ok(false);
    }
    let overflow = [s.get("overflowX"), s.get("overflowY")];
    if overflow.contains(&Some("clip")) {
        return Err("ngm can't do `overflow: clip` with `transform-style: preserve-3d` yet".into());
    }
    Ok(s.opacity >= 1.0
        && ["filter", "backdropFilter", "clipPath", "maskImage"].iter().all(|k| s.get(k).is_none_or(|v| v == "none"))
        && s.get("mixBlendMode").is_none_or(|v| v == "normal")
        && s.get("isolation") != Some("isolate")
        && overflow.iter().all(|o| matches!(o, None | Some("visible"))))
}

/// `g`, a box `size` big, placed by `m`: an affine map, or a projection
/// (opacity and blending then go on the projection).
fn place(m: &css::M4, size: (f64, f64), mut g: Group, says: impl Fn() -> String) -> Result<Group, String> {
    if let Some(a) = css::project(m) {
        g.matrix = Some(a.as_coeffs());
        return Ok(g);
    }
    // The plane z = 0 of the box: (x, y, 1) to (X, Y, W).
    let h3 = [m[0][0], m[0][1], m[0][3], m[1][0], m[1][1], m[1][3], m[3][0], m[3][1], m[3][3]];
    let (w, h) = size;
    if [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)].iter().any(|(x, y)| h3[6] * x + h3[7] * y + h3[8] <= 1e-6) {
        return Err(format!("ngm can't draw a box that passes behind the viewer in perspective yet (`{}`)", says()));
    }
    let mut outer = group(Vec::new());
    outer.project = Some(h3);
    outer.opacity = std::mem::replace(&mut g.opacity, 1.0);
    outer.blend = g.blend.take();
    outer.children = vec![Node::Group(g)];
    Ok(outer)
}

/// A context's planes drawn back to front, those turned away with their
/// backs hidden left out. One is behind another when it is all on the far
/// side of the other's plane (as seen, after perspective); planes in one
/// plane go in paint order. Planes that cut through each other where they
/// overlap stop the render.
fn draw_planes(planes: Vec<Plane>) -> Result<Vec<Node>, String> {
    type V3 = [f64; 3];
    let planes: Vec<Plane> = planes.into_iter().filter(|p| !(p.back_hidden && css::faces_back(&p.m))).collect();
    let mut seen: Vec<(Plane, [V3; 4])> = Vec::new();
    for p in planes {
        let (w, h) = p.size;
        let mut c = [[0.0; 3]; 4];
        for (k, (x, y)) in [(0.0, 0.0), (w, 0.0), (w, h), (0.0, h)].into_iter().enumerate() {
            let m = &p.m;
            let at = |r: usize| m[r][0] * x + m[r][1] * y + m[r][3];
            let ww = at(3);
            if ww <= 1e-6 {
                return Err(format!("ngm can't draw a box that passes behind the viewer in perspective yet (`{}`)", p.says));
            }
            c[k] = [at(0) / ww, at(1) / ww, at(2) / ww];
        }
        seen.push((p, c));
    }
    let sub = |a: V3, b: V3| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let dot = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
    // A plane's normal toward the viewer (None when seen edge on), and
    // which side of it each corner of another is on.
    let normal = |c: &[V3; 4]| {
        let (u, v) = (sub(c[1], c[0]), sub(c[3], c[0]));
        let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        let len = dot(n, n).sqrt();
        (len > 1e-9 && n[2].abs() / len > 1e-6).then(|| {
            let s = n[2].signum() / len;
            [n[0] * s, n[1] * s, n[2] * s]
        })
    };
    const EPS: f64 = 0.01;
    // Some(true): b is in front of a's plane, Some(false): behind, None:
    // through it or in it.
    let side = |a: &[V3; 4], b: &[V3; 4]| -> Option<Option<bool>> {
        let n = normal(a)?;
        let d: Vec<f64> = b.iter().map(|q| dot(n, sub(*q, a[0]))).collect();
        Some(if d.iter().all(|v| v.abs() <= EPS) {
            None
        } else if d.iter().all(|v| *v >= -EPS) {
            Some(true)
        } else if d.iter().all(|v| *v <= EPS) {
            Some(false)
        } else {
            None
        })
    };
    let seen: Vec<(Plane, [V3; 4])> = seen.into_iter().filter(|(_, c)| normal(c).is_some()).collect();
    let n = seen.len();
    let bounds = |c: &[V3; 4]| {
        let xs = c.iter().map(|p| p[0]);
        let ys = c.iter().map(|p| p[1]);
        (xs.clone().fold(f64::MAX, f64::min), ys.clone().fold(f64::MAX, f64::min), xs.fold(f64::MIN, f64::max), ys.fold(f64::MIN, f64::max))
    };
    // first[b] lists the planes drawn before b.
    let mut first: Vec<Vec<usize>> = vec![Vec::new(); n];
    for a in 0..n {
        for b in a + 1..n {
            let (ca, cb) = (&seen[a].1, &seen[b].1);
            let coplanar = |x: &[V3; 4], y: &[V3; 4]| normal(x).is_some_and(|nx| y.iter().all(|q| dot(nx, sub(*q, x[0])).abs() <= EPS));
            let order = if coplanar(ca, cb) {
                Some(seen[a].0.seq <= seen[b].0.seq)
            } else {
                match (side(ca, cb).flatten(), side(cb, ca).flatten()) {
                    (Some(front), _) => Some(front),
                    (None, Some(front)) => Some(!front),
                    (None, None) => {
                        let (ba, bb) = (bounds(ca), bounds(cb));
                        if ba.0 < bb.2 && bb.0 < ba.2 && ba.1 < bb.3 && bb.1 < ba.3 {
                            return Err(format!("ngm can't draw boxes that cut through each other in `transform-style: preserve-3d` yet (`{}` and `{}`)", seen[a].0.says, seen[b].0.says));
                        }
                        None
                    }
                }
            };
            // true: a is drawn first.
            match order {
                Some(true) => first[b].push(a),
                Some(false) => first[a].push(b),
                None => {}
            }
        }
    }
    // Back to front; of those free to go, the first in paint order.
    let mut done = vec![false; n];
    let mut out = Vec::new();
    let mut slots: Vec<Option<Plane>> = seen.into_iter().map(|(p, _)| Some(p)).collect();
    for _ in 0..n {
        let next = (0..n)
            .filter(|&k| !done[k] && first[k].iter().all(|&f| done[f]))
            .min_by_key(|&k| slots[k].as_ref().map_or(usize::MAX, |p| p.seq))
            .ok_or("ngm can't put these boxes in `transform-style: preserve-3d` in depth order (each is in front of another)")?;
        done[next] = true;
        let p = slots[next].take().expect("drawn once");
        out.push(Node::Group(place(&p.m, p.size, p.group, || p.says.clone())?));
    }
    Ok(out)
}

/// The element's transforms as its style gives them, for messages.
fn transform_says(c: &Computed) -> String {
    ["translate", "rotate", "scale", "transform"].iter().filter_map(|k| c.get(k).filter(|v| *v != "none").map(|v| format!("{}: {v}", k))).collect::<Vec<_>>().join("; ")
}

// ---------------------------------------------------------------- lowering

pub struct Lowering<'a, 'd> {
    pub items: &'a [Item<'d>],
    pub assets: &'a Assets,
    pub taffy: &'a TaffyTree<Measure>,
    pub viewport: (f32, f32),
    pub text: &'a mut crate::text::Text,
    pub decos: &'a [std::rc::Rc<Computed>],
    /// Where boxes laid out further up than their parent are, from it.
    pub places: &'a [Option<(f32, f32)>],
    /// Each item's place in the document as `order` has it.
    pub seq: &'a [usize],
    /// The 3D rendering contexts being collected, innermost last.
    pub contexts: Vec<Context3>,
    /// Where the box whose children are being lowered is in the page,
    /// leaving transforms out: what its children's edges are snapped by.
    pub origin: (f64, f64),
    /// Where each box lowered so far starts in the page, so: its left
    /// edge (for list markers outside it).
    pub lefts: Vec<f64>,
    /// SVG files used as background and mask pictures, styled, by path.
    pub svgs: &'a HashMap<String, Rc<SvgDoc>>,
    /// The elements with an id in the page's `<svg>`s (`<filter>`s among
    /// them), the first of each.
    pub defs: &'a svg::Defs<'a>,
    /// Tables' rows' cells and collapsed borders.
    pub tables: &'a super::table::Paint,
    /// How far each of `decos` is drawn from where it is laid out.
    pub deco_moved: &'a [(f32, f32)],
    pub deco_layer: &'a [Option<(usize, i32)>],
    /// Boxes laid out in columns, by item.
    pub columns: &'a HashMap<usize, super::columns::Columns>,
}

/// What a script reads of an element's box (`dom::measure`), in the
/// page's pixels.
#[derive(Debug, serde::Serialize)]
pub struct Measured {
    /// The element (`Element::i`).
    pub i: u32,
    /// Its border box, transforms left out: x, y, width, height.
    pub at: [f64; 4],
    /// What its border box covers, transforms in: left, top, right, bottom.
    pub covers: [f64; 4],
    /// Its borders' widths and its padding: top, right, bottom, left.
    pub border: [f64; 4],
    pub padding: [f64; 4],
    /// How far what it holds reaches, from its corner: for `scrollWidth`.
    pub content: [f64; 2],
    /// The element its offsets are from (its `offsetParent`); None: the
    /// page, or none for a fixed box.
    pub parent: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    /// An inline element's box on each of its lines, transforms in (its
    /// client rects); None for a box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lines: Option<Vec<[f64; 4]>>,
    /// Its computed style as getComputedStyle() gives it, when asked for
    /// (`STYLED`).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub style: Option<serde_json::Map<String, serde_json::Value>>,
}

thread_local! {
    /// Whether a page measured carries each box's computed style.
    pub static STYLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Whether it carries the lengths of the text in its `<svg>`s.
    pub static TEXTS: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// A page measured: its numbered elements' boxes, and those with none,
/// not shown (`display: none`, with all in them) or only their
/// children's (`display: contents`).
#[derive(Debug, serde::Serialize)]
pub struct Page {
    pub boxes: Vec<Measured>,
    pub none: Vec<u32>,
    pub contents: Vec<u32>,
    /// What getComputedTextLength() gives each numbered `<text>` in a
    /// shown `<svg>`, when asked for (`TEXTS`).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub texts: Vec<(u32, f64)>,
}

/// An inline element's box on each line it is on, in the text's parent's
/// units: its fragments there joined (`spans` says which spans are in
/// it), as tall as the content area of its own text (`own`), padding and
/// borders above and below, margins taken off the first and last.
pub fn inline_lines(fragments: &[crate::text::Fragment], spans: impl Fn(usize) -> bool, own: impl Fn(usize) -> bool, s: &Computed, u: &Units) -> Vec<KRect> {
    let px = |k: &str| s.get(k).and_then(css::length).and_then(|l| l.px(u, 0.0)).unwrap_or(0.0) as f64;
    let bw = |side: &str| if matches!(s.get(&format!("border{side}Style")), None | Some("none" | "hidden")) { 0.0 } else { px(&format!("border{side}Width")) };
    let mut lines: Vec<(usize, KRect, Option<(f64, f64)>, Option<(f64, f64)>)> = Vec::new();
    for f in fragments.iter().filter(|f| spans(f.span)) {
        let at = match lines.iter().position(|l| l.0 == f.line) {
            Some(at) => at,
            None => {
                lines.push((f.line, KRect::new(f.x0, f.line_box.0, f.x1, f.line_box.1), None, None));
                lines.len() - 1
            }
        };
        let l = &mut lines[at];
        l.1.x0 = l.1.x0.min(f.x0);
        l.1.x1 = l.1.x1.max(f.x1);
        let join = |a: Option<(f64, f64)>, b: (f64, f64)| Some(a.map_or(b, |a| (a.0.min(b.0), a.1.max(b.1))));
        if let Some(g) = f.glyphs {
            l.3 = join(l.3, g);
            if own(f.span) {
                l.2 = join(l.2, g);
            }
        }
    }
    let n = lines.len();
    lines
        .into_iter()
        .enumerate()
        .map(|(i, (_, r, own, any))| {
            let l = match own.or(any) {
                Some((top, bottom)) => KRect::new(r.x0, top, r.x1, bottom),
                None => r,
            };
            // Margins are outside the box; padding and borders reach
            // above and below the text without moving the lines.
            let x0 = if i == 0 { l.x0 + px("marginLeft") } else { l.x0 };
            let x1 = if i == n - 1 { l.x1 - px("marginRight") } else { l.x1 };
            KRect::new(x0, l.y0 - px("paddingTop") - bw("Top"), x1, l.y1 + px("paddingBottom") + bw("Bottom"))
        })
        .collect()
}

/// A background or mask picture: a file of pixels and its size, or an
/// SVG document.
pub enum Source {
    Raster(String, (u32, u32)),
    Svg(Rc<SvgDoc>),
}

/// Where a picture named in a background or mask comes from.
fn source(assets: &Assets, svgs: &HashMap<String, Rc<SvgDoc>>, src: &str) -> Result<Source, String> {
    let path = assets.path(src)?;
    if let Some(doc) = svgs.get(&path) {
        return Ok(Source::Svg(doc.clone()));
    }
    let size = assets.size(src, &path)?;
    Ok(Source::Raster(path, size))
}

/// Pictures in `nodes` drawn with their pixels as squares
/// (`image-rendering: pixelated`).
fn pixelate(nodes: &mut [Node]) {
    for n in nodes {
        match n {
            Node::Image { pixelated, .. } => *pixelated = true,
            Node::Group(g) => pixelate(&mut g.children),
            _ => {}
        }
    }
}

/// `r`, in the coordinates of a box at `o` in the page, with each edge
/// moved to the nearest whole pixel of the page (halves away from zero),
/// as Chromium paints boxes: backgrounds, borders, shadows, outlines,
/// overflow clips and pictures. Transforms move what is snapped after.
fn snapped(o: (f64, f64), r: KRect) -> KRect {
    let at = |o: f64, v: f64| (o + v).round() - o;
    KRect::new(at(o.0, r.x0), at(o.1, r.y0), at(o.0, r.x1), at(o.1, r.y1))
}

/// What a box in a box's columns paints, moved across to its column and
/// up by where that starts: whole, where the box (`extent`, down the
/// multi-column box) is in one column, as Chromium paints a box's
/// fragment; else once in each column it reaches, cut to what that
/// column holds (the first from the top, the last on down).
fn split(cols: &super::columns::Columns, extent: Option<(f64, f64)>, nodes: Vec<Node>) -> Vec<Node> {
    let n = cols.starts.len();
    let (_, top) = cols.origin;
    let (first, last) = column_span(cols, extent);
    let moved = |k: usize, nodes: Vec<Node>| {
        let mut g = group(nodes);
        g.matrix = Some(Affine::translate((cols.lefts[k], -cols.starts[k])).as_coeffs());
        g
    };
    if first == last {
        return vec![Node::Group(moved(first, nodes))];
    }
    (first..=last)
        .map(|k| {
            let from = if k == 0 { -1e7 } else { top + cols.starts[k] };
            let to = if k + 1 == n { 1e7 } else { top + cols.starts[k + 1] };
            let mut g = moved(k, nodes.clone());
            g.clip = Some(Clip { x: -1e7, y: from, width: 2e7, height: to - from, radii: [0.0; 4], exclude: false, path: None, even_odd: false });
            Node::Group(g)
        })
        .collect()
}

/// The first and last columns a box reaches, from where it is down the
/// multi-column box (all of them when that isn't known).
fn column_span(cols: &super::columns::Columns, extent: Option<(f64, f64)>) -> (usize, usize) {
    const EPS: f64 = 0.01;
    let top = cols.origin.1;
    match extent {
        Some((a, z)) => {
            let (a, z) = (a - top, (z - top).max(a - top));
            let first = cols.starts.iter().rposition(|s| *s <= a + EPS).unwrap_or(0);
            let last = cols.starts.iter().rposition(|s| *s < z - EPS).unwrap_or(0).max(first);
            (first, last)
        }
        None => (0, cols.starts.len() - 1),
    }
}

/// The rules between columns (`column-rule`): one in the middle of each
/// gap between two columns with content, as tall as they are, drawn as
/// Blink draws a box's side (`GapDecorationsPainter`, `DrawBoxSide`): a
/// whole number of pixels wide, its rectangle snapped to pixels; inset
/// is drawn as ridge and outset as groove, as collapsed borders are.
fn column_rules(s: &Computed, u: &Units, cols: &super::columns::Columns, o: (f64, f64), out: &mut Vec<Node>) {
    let style = match s.get("columnRuleStyle").unwrap_or("none") {
        "none" | "hidden" => return,
        "inset" => "ridge",
        "outset" => "groove",
        v => v,
    };
    let w = line_width(s.get("columnRuleWidth"), u) as f64;
    // Gaps take `currentcolor` as it is (`VisitedDependentGapColor`),
    // not as borders shade it.
    let Some(c) = s.color_of("columnRuleColor").or(Some(s.color)).filter(|c| c[3] > 0.0 && w > 0.0) else { return };
    let (x0, y0) = cols.origin;
    for k in 1..cols.starts.len() {
        let middle = x0 + cols.lefts[k] - cols.gap / 2.0;
        let r = snapped(o, KRect::new(middle - w / 2.0, y0, middle + w / 2.0, y0 + cols.height));
        if r.width() <= 0.0 || r.height() <= 0.0 {
            continue;
        }
        match style {
            "dashed" | "dotted" => styled_line(r, style == "dotted", c, out),
            _ => {
                let none = (0.0, "none", None, false);
                rings(r, &[(0.0, 0.0); 4], [none, none, none, (r.width(), style, Some(c), false)], out);
            }
        }
    }
}

/// A dashed or dotted line down the middle of `r`, as Blink draws one
/// (`DrawLineWithStyle`, `StyledStrokeData`): dashes twice as long as
/// wide and a width apart from 3px (three and two below), spaced to end
/// on one; dots up to 3px are squares a width apart with whole dots made
/// at the ends (`EnforceDotsAtEndpoints`), wider ones round, spaced to
/// fit. A line too short for two is solid.
fn styled_line(r: KRect, dotted: bool, c: Rgba, out: &mut Vec<Node>) {
    let w = r.width().round();
    let half = (w / 2.0).floor();
    let x = r.x0 + half;
    let (mut from, mut to) = (r.y0, r.y1);
    let length = (to - from).round();
    let mut stroke = look(Paint::Color(hex(c)));
    stroke.fill = None;
    stroke.stroke = Some(Paint::Color(hex(c)));
    stroke.stroke_width = w;
    let square = !dotted || w <= 3.0;
    if square {
        let (dash, gap) = if dotted { (w, w) } else if w >= 3.0 { (2.0 * w, w) } else { (3.0 * w, 2.0 * w) };
        if length > 2.0 * dash {
            let two = 2.0 * dash + gap;
            stroke.dash = Some(if length <= two {
                vec![dash * length / two, gap * length / two]
            } else if dotted {
                vec![dash, gap]
            } else {
                vec![dash, best_gap(length, dash, gap)]
            });
        }
        if dotted && stroke.dash.is_some() {
            let (n, wi) = (length as i64, w as i64);
            let (m4, m6) = (n % 4, n % 6);
            let (mut start, mut grow, mut offset, mut end, mut end_grow) = (false, 0.0, 0.0, false, 0.0);
            if (wi == 1 && n % 2 == 0) || (wi == 3 && m6 == 0) {
                (start, grow, offset) = (true, 1.0, 1.0);
            }
            if (wi == 2 && (m4 == 0 || m4 == 1)) || (wi == 3 && (m6 == 1 || m6 == 2)) {
                (start, offset) = (true, -1.0);
            }
            if (wi == 2 && m4 == 0) || (wi == 3 && m6 == 1) {
                end = true;
            }
            if (wi == 2 && m4 == 3) || (wi == 3 && (m6 == 4 || m6 == 5)) {
                (start, offset) = (true, 1.0);
            }
            if wi == 3 && m6 == 5 {
                end = true;
            } else if wi == 3 && m6 == 0 {
                (end, end_grow) = (true, 1.0);
            }
            let dot = |y0: f64, y1: f64| Node::Path { d: KRect::new(x - half, y0, x - half + w, y1).to_path(0.1).to_svg(), style: look(Paint::Color(hex(c))) };
            if start {
                out.push(dot(from, from + w + grow));
                from += 2.0 * w + offset;
            }
            if end {
                out.push(dot(to - w - end_grow, to));
                to -= w + end_grow + 1.0;
            }
        }
    } else {
        // Round dots: strokes of no length with round caps, from half a
        // width in at each end.
        // Each a circle where Skia's dash of no length with a round cap
        // puts one.
        let every = if length < 2.0 * w { 2.0 * w } else { best_gap(length, w, w) + w - 0.01 };
        let (from, to) = (from + w / 2.0, to - w / 2.0);
        let mut dots = BezPath::new();
        let mut y = from;
        while y <= to + 1e-6 {
            dots.extend(vello::kurbo::Circle::new((r.x0 + w / 2.0, y), w / 2.0).path_elements(0.1));
            y += every;
        }
        out.push(Node::Path { d: dots.to_svg(), style: look(Paint::Color(hex(c))) });
        return;
    }
    if to <= from {
        return;
    }
    let x = if w % 2.0 == 1.0 { x + 0.5 } else { x };
    let mut path = BezPath::new();
    path.move_to((x, from));
    path.line_to((x, to));
    out.push(Node::Path { d: path.to_svg(), style: stroke });
}

/// The gap between dashes `dash` long along a line `length` long that
/// starts and ends on one, nearest to `gap` (Blink's `SelectBestDashGap`
/// for an open path).
fn best_gap(length: f64, dash: f64, gap: f64) -> f64 {
    let fewer = ((length + gap) / (dash + gap)).floor();
    let more = fewer + 1.0;
    let at = |n: f64| (length - n * dash) / (n - 1.0);
    let (a, b) = (at(fewer), at(more));
    if b <= 0.0 || (a - gap).abs() < (b - gap).abs() { a } else { b }
}

/// A box painted in the stacking context it belongs to rather than inside
/// its parent: positioned, or a stacking context itself. Handed up, it is
/// placed in the coordinates of the box it was handed to.
pub struct Layered {
    /// Paint order: below the flow (negative z-index), floats, with it
    /// (positioned, z-index 0 or none), or above (positive), then
    /// z-index, then document order (a box's place, and 1; a positioned
    /// inline element's, after the box before it, 2).
    order: (u8, i32, usize, u8),
    node: Node,
    /// Whether the clips of the boxes it is handed through apply: those
    /// from its containing block up.
    clipped: bool,
    /// Its containing block, when that is further up than its parent.
    cb: Option<usize>,
    /// The item it is.
    item: usize,
}

/// Where a layered box with z-index `z` goes, `after` (its place in the
/// document) among those of its z-index.
fn layer_order(z: i32, after: (usize, u8)) -> (u8, i32, usize, u8) {
    match z {
        z if z < 0 => (0, z, after.0, after.1),
        z if z > 0 => (3, z, after.0, after.1),
        _ => (2, 0, after.0, after.1),
    }
}

/// A span drawn as nothing, its room kept: for copies of a text that draw
/// only some of it.
fn hide_span(span: &mut crate::display::Span) {
    span.moved = (0.0, 0.0);
    span.layer = None;
    span.hidden = true;
    span.color = Some("#00000000".into());
    span.stroke = None;
    span.decorations.clear();
}

/// The boxes of a stacking context in paint order: those below the flow,
/// the flow, the rest. Those the context's overflow clips go in `clip`.
fn stack(flow: Vec<Node>, mut layered: Vec<Layered>, clip: Option<Clip>) -> Vec<Node> {
    layered.sort_by_key(|l| l.order);
    let below = layered.iter().take_while(|l| l.order.0 == 0).count();
    let mut rest = layered.split_off(below);
    let mut parts: Vec<(Node, bool)> = layered.into_iter().map(|l| (l.node, l.clipped)).collect();
    parts.extend(flow.into_iter().map(|n| (n, true)));
    parts.extend(rest.drain(..).map(|l| (l.node, l.clipped)));
    let Some(clip) = clip else { return parts.into_iter().map(|p| p.0).collect() };
    let mut out = Vec::new();
    let mut run = Vec::new();
    for (node, clipped) in parts {
        if clipped {
            run.push(node);
            continue;
        }
        if !run.is_empty() {
            let mut g = group(std::mem::take(&mut run));
            g.clip = Some(clip.clone());
            out.push(Node::Group(g));
        }
        out.push(node);
    }
    if !run.is_empty() {
        let mut g = group(run);
        g.clip = Some(clip);
        out.push(Node::Group(g));
    }
    out
}

impl Lowering<'_, '_> {
    /// The page's boxes, painted as the stacking context at the root.
    pub fn page(&mut self, top: &[usize]) -> Result<Vec<Node>, String> {
        let (mut flow, mut layered) = (Vec::new(), Vec::new());
        for &i in top {
            self.item(i, &mut flow, &mut layered, false)?;
        }
        Ok(stack(flow, layered, None))
    }

    /// The boxes of the page's numbered elements (`Measured`), the
    /// numbered inline elements of each run of text given by its item.
    /// The lengths of the text in the page's `<svg>`s that are shown
    /// (`svg::text_lengths`).
    pub fn text_lengths(&mut self) -> Result<Vec<(u32, f64)>, String> {
        let mut out = Vec::new();
        for item in self.items {
            if let Kind::Svg(el, _) = &item.kind {
                let s = &item.style;
                svg::text_lengths(el, s.color, &s.decls, s.units(self.viewport), self.text, self.defs, &mut out).map_err(|e| format!("{e} in {}", super::describe(el)))?;
            }
        }
        Ok(out)
    }

    pub fn measure(&mut self, top: &[usize], inlines: &HashMap<usize, Vec<(usize, u32, Rc<Computed>)>>) -> Result<Vec<Measured>, String> {
        let mut out = Vec::new();
        for &i in top {
            self.measure_item(i, None, (0.0, 0.0), &css::IDENTITY4, inlines, &mut out)?;
        }
        Ok(out)
    }

    /// The element the offsets of what is in box `up` are from (its
    /// `offsetParent`): the nearest box that would hold an absolutely
    /// positioned one (positioned, or transformed, filtered…, measured);
    /// None for the page, and for what is `fixed`.
    fn offset_parent(&self, s: &Computed, mut up: Option<usize>) -> Option<u32> {
        if matches!(s.get("position"), Some("fixed")) {
            return None;
        }
        while let Some(p) = up {
            let ps = &self.items[p].style;
            if ps.positioned || contains_fixed(ps) {
                return self.items[p].of;
            }
            up = self.items[p].parent;
        }
        None
    }

    /// Box `i` and what it holds: it is in box `host`, whose corner is at
    /// `origin` in the page and whose space `m` takes there.
    fn measure_item(&mut self, i: usize, host: Option<usize>, origin: (f64, f64), m: &css::M4, inlines: &HashMap<usize, Vec<(usize, u32, Rc<Computed>)>>, out: &mut Vec<Measured>) -> Result<(), String> {
        // What a rectangle covers in the page, taken there by `m`.
        let page = |m: &css::M4, r: KRect| {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY);
            for (px, py) in [(r.x0, r.y0), (r.x1, r.y0), (r.x0, r.y1), (r.x1, r.y1)] {
                let at = |row: usize| m[row][0] * px + m[row][1] * py + m[row][3];
                let (cx, cy) = (at(0) / at(3), at(1) / at(3));
                (x0, y0, x1, y1) = (x0.min(cx), y0.min(cy), x1.max(cx), y1.max(cy));
            }
            [x0, y0, x1, y1]
        };
        let items = self.items;
        let item = &items[i];
        match &item.kind {
            // The boxes in its lines are placed from the text's parent, and
            // so are its inline elements' lines.
            Kind::Text(node, ..) => {
                if let Some(list) = inlines.get(&i) {
                    let l = *self.taffy.layout(item.node).map_err(|e| e.to_string())?;
                    let (x, y) = self.location(i, &l);
                    let placed = placed(item, node, KRect::new(x, y, x + l.size.width as f64, y + l.size.height as f64));
                    let fragments = self.text.fragments(&placed);
                    for (at, of, s) in list {
                        let within = |span: usize| {
                            let mut e = placed.spans[span].inline;
                            while let Some(k) = e {
                                if k == *at {
                                    return true;
                                }
                                e = placed.inlines[k].parent;
                            }
                            false
                        };
                        let own = |span: usize| within(span) && placed.spans[span].size.unwrap_or(placed.size) == s.font_size;
                        let lines = inline_lines(&fragments, within, own, s, &s.units(self.viewport));
                        let Some(first) = lines.first() else { continue };
                        let all = lines.iter().fold(*first, |a, r| a.union(*r));
                        // Its offsets are its first line's, its size all of them.
                        out.push(Measured {
                            i: *of,
                            at: [origin.0 + first.x0, origin.1 + first.y0, all.width(), all.height()],
                            covers: page(m, all),
                            border: [0.0; 4],
                            padding: [0.0; 4],
                            content: [0.0; 2],
                            parent: self.offset_parent(s, host),
                            fixed: false,
                            lines: Some(lines.iter().map(|r| page(m, *r)).collect()),
                            style: STYLED.get().then(|| s.resolved(self.viewport)),
                        });
                    }
                }
                for &c in &item.children {
                    self.measure_item(c, host, origin, m, inlines, out)?;
                }
                return Ok(());
            }
            Kind::Marker(_) => return Ok(()),
            _ => {}
        }
        let l = *self.taffy.layout(item.node).map_err(|e| e.to_string())?;
        let ((x, y), w, h) = (self.location(i, &l), l.size.width as f64, l.size.height as f64);
        let s = &item.style;
        let u = s.units(self.viewport);
        let m = css::mul4(m, &self.placement(i, s, &u, (x, y), (w, h))?);
        let o = (origin.0 + x, origin.1 + y);
        if let Some(of) = item.of {
            let overflow = l.scrollable_overflow_rect;
            out.push(Measured {
                i: of,
                at: [o.0, o.1, w, h],
                covers: page(&m, KRect::new(0.0, 0.0, w, h)),
                border: [l.border.top, l.border.right, l.border.bottom, l.border.left].map(f64::from),
                padding: [l.padding.top, l.padding.right, l.padding.bottom, l.padding.left].map(f64::from),
                content: [overflow.right().abs() as f64, overflow.bottom().abs() as f64],
                parent: self.offset_parent(s, host),
                fixed: matches!(s.get("position"), Some("fixed")),
                lines: None,
                style: STYLED.get().then(|| s.resolved(self.viewport)),
            });
        }
        for &c in &item.children {
            // In columns, where its column has it.
            if let Some(cols) = self.columns.get(&i) {
                let k = column_span(cols, self.extent_in(c, i)).0;
                let (dx, dy) = (cols.lefts[k], -cols.starts[k]);
                let moved = css::mul4(&m, &css::translate4(dx, dy, 0.0));
                self.measure_item(c, Some(i), (o.0 + dx, o.1 + dy), &moved, inlines, out)?;
                continue;
            }
            self.measure_item(c, Some(i), o, &m, inlines, out)?;
        }
        Ok(())
    }

    /// How box `i`, at `at` in its parent, is placed in its parent's
    /// space: its transform, in the parent's `perspective` if it has one.
    fn placement(&self, i: usize, s: &Computed, u: &Units, at: (f64, f64), size: (f64, f64)) -> Result<css::M4, String> {
        let (w, h) = size;
        let own = transform4(s, u, w, h).ok().flatten().unwrap_or(css::IDENTITY4);
        let mut m = css::mul4(&css::translate4(at.0, at.1, 0.0), &own);
        if let Some(p) = self.items[i].parent.map(|p| &self.items[p]) {
            let ps = &p.style;
            if let Some(d) = ps.get("perspective").filter(|v| *v != "none") {
                let pu = ps.units(self.viewport);
                let d = css::length(d).and_then(|l| l.px(&pu, 0.0)).map(f64::from).ok_or_else(|| format!("ngm can't read `perspective: {d}`"))?;
                let l = self.taffy.layout(p.node).map_err(|e| e.to_string())?;
                let (ox, oy) = position_of(ps.get("perspectiveOrigin").unwrap_or("50% 50%"), &pu, l.size.width as f64, l.size.height as f64);
                // perspective(d) about the origin; under 1px, Chromium takes 1px.
                let mut p4 = css::IDENTITY4;
                p4[3][2] = -1.0 / d.max(1.0);
                let p4 = css::mul4(&css::mul4(&css::translate4(ox, oy, 0.0), &p4), &css::translate4(-ox, -oy, 0.0));
                m = css::mul4(&p4, &m);
            }
        }
        Ok(m)
    }

    /// Where box `i` is from its parent.
    fn location(&self, i: usize, l: &taffy::Layout) -> (f64, f64) {
        let (x, y) = self.places[i].unwrap_or((l.location.x, l.location.y));
        (x as f64, y as f64)
    }

    /// Lowers box `i` (and what it holds) into `out` if it is painted in
    /// the flow of its parent, or into `up` if it is painted in a stacking
    /// context further up. `in_grid`: its parent is a flex or grid box.
    pub fn item(&mut self, i: usize, out: &mut Vec<Node>, up: &mut Vec<Layered>, in_grid: bool) -> Result<(), String> {
        let item = &self.items[i];
        let l = *self.taffy.layout(item.node).map_err(|e| e.to_string())?;
        let ((x, y), w, h) = (self.location(i, &l), l.size.width as f64, l.size.height as f64);
        if let Kind::Marker(m) = &item.kind {
            self.marker(item, m, (x, y), out);
            return Ok(());
        }
        if let Kind::Text(node, decos, _) = &item.kind {
            let b = KRect::new(x, y, x + w, y + h);
            if item.style.writing.vertical() {
                return self.vertical_text(item, node, b, out);
            }
            // Positioned inline elements are painted with the positioned
            // boxes: the text is drawn with them hidden, and each again
            // with only its own shown, handed up.
            // One with a z-index is a stacking context: what is positioned
            // in it is painted with it, below its text or above by z-index.
            let mut layers: Vec<(usize, i32)> = Vec::new();
            for l in node.spans.iter().filter_map(|s| s.layer).chain(item.children.iter().filter_map(|&c| self.items[c].context)) {
                if !layers.contains(&l) {
                    layers.push(l);
                }
            }
            if !decos.is_empty() {
                self.inline_boxes(item, node, decos, b, out, None)?;
            }
            if layers.is_empty() {
                self.text_nodes(item, node, b, out, true);
            } else {
                let mut still = node.clone();
                for span in still.spans.iter_mut().filter(|s| s.layer.is_some()) {
                    hide_span(span);
                }
                self.text_nodes(item, &still, b, out, true);
                for l in layers {
                    let mut inner = Vec::new();
                    if !decos.is_empty() {
                        self.inline_boxes(item, node, decos, b, &mut inner, Some(l))?;
                    }
                    let mut copy = node.clone();
                    for span in copy.spans.iter_mut().filter(|s| s.layer != Some(l)) {
                        hide_span(span);
                    }
                    let mut text = Vec::new();
                    self.text_nodes(item, &copy, b, &mut text, true);
                    let (mut flow, mut held) = (Vec::new(), Vec::new());
                    for &c in item.children.iter().filter(|&&c| self.items[c].context == Some(l)) {
                        self.item(c, &mut flow, &mut held, false)?;
                    }
                    flow.extend(text);
                    inner.extend(stack(flow, held, None));
                    if !inner.is_empty() {
                        let after = if l.0 == 0 { (0, 0) } else { (self.seq[l.0 - 1], 2) };
                        up.push(Layered { order: layer_order(l.1, after), node: Node::Group(group(inner)), clipped: true, cb: None, item: i });
                    }
                }
            }
            // The boxes in its lines, placed from the text's parent.
            for &c in item.children.iter().filter(|&&c| self.items[c].context.is_none()) {
                self.item(c, out, up, false)?;
            }
            return Ok(());
        }
        let s = item.style.clone();
        let u = s.units(self.viewport);
        // A box turned, scaled or skewed (more than moved) is painted
        // from a whole pixel of the page: Chromium drops the fraction of
        // where it is, which its transform couldn't carry (its origin is
        // still of the box's own size). Measured: rotate(180deg) on a box
        // at y = 506.09, 87.81 tall, covers 505.81 to 593.81.
        let (x, y) = match transform4(&s, &u, w, h) {
            Ok(Some(m)) if !css::is_translation4(&m) => ((self.origin.0 + x).round() - self.origin.0, (self.origin.1 + y).round() - self.origin.1),
            _ => (x, y),
        };
        let back_hidden = s.get("backfaceVisibility") == Some("hidden");
        // In its parent's 3D rendering context, a box of its own is a plane
        // of it, painted on its own; whether its back shows is known at
        // the context's root. One that keeps 3D collects its children's.
        let in_context = self.contexts.last().is_some_and(|c| item.parent == Some(c.owner))
            && item.line_in.is_none()
            && (s.positioned || stacking_context(&s) || back_hidden);
        let preserve = preserves_3d(&s)?;
        // Turned away, with its back hidden: nothing of it is drawn.
        if !in_context && back_hidden && transform4(&s, &u, w, h).ok().flatten().is_some_and(|m| css::faces_back(&m)) {
            return Ok(());
        }
        let bx = KRect::new(0.0, 0.0, w, h);
        let border = [l.border.top as f64, l.border.right as f64, l.border.bottom as f64, l.border.left as f64];
        let pad = [l.padding.top as f64, l.padding.right as f64, l.padding.bottom as f64, l.padding.left as f64];
        let padding_box = KRect::new(border[3], border[0], w - border[1], h - border[2]);
        let content_box = KRect::new(padding_box.x0 + pad[3], padding_box.y0 + pad[0], padding_box.x1 - pad[1], padding_box.y1 - pad[2]);
        // What is painted is snapped to the page's pixels: the border box,
        // the padding box inside it (borders are whole pixels), and the
        // content box on its own. Clip paths and masks aren't.
        let o = (self.origin.0 + x, self.origin.1 + y);
        self.lefts[i] = o.0;
        let (bx_p, content_p) = (snapped(o, bx), snapped(o, content_box));
        let padding_p = KRect::new(bx_p.x0 + border[3], bx_p.y0 + border[0], bx_p.x1 - border[1], bx_p.y1 - border[2]);
        let r = radii(&s, &u, w, h);
        let r_padding = inner(&r, border);
        let r_content = inner(&r_padding, pad);
        let mut children = Vec::new();
        // `backdrop-filter`: what is behind the box, filtered, under all
        // it draws (`display::backdrops` fills it in once the frame is
        // drawn up), inside its opacity, clips and mask.
        let backdrop = match s.get("backdropFilter").filter(|v| *v != "none" && s.visible) {
            Some(v) if v.contains("url(") => {
                return Err(format!("ngm can't apply an SVG filter as a backdrop filter yet (`backdrop-filter: {v}`): use the filter functions (blur(), saturate()…)"));
            }
            Some(v) => filter_functions(v, s.color, &u),
            None => Vec::new(),
        };
        let holds_backdrop = !backdrop.is_empty();
        if holds_backdrop {
            let mut marker = group(Vec::new());
            marker.backdrop = backdrop;
            marker.clip = Some(clip(bx_p, &r, false));
            marker.mirror = Some([bx_p.x0, bx_p.y0, bx_p.x1, bx_p.y1]);
            children.push(Node::Group(marker));
        }
        let text_clip = s.get("backgroundClip") == Some("text");
        if s.visible {
            self.outer_shadows(&s, &u, bx_p, &r, &mut children);
            let mut back = Vec::new();
            let (paint_box, paint_r) = match s.get("backgroundClip") {
                Some("padding-box") => (padding_p, r_padding),
                Some("content-box") => (content_p, r_content),
                _ => (bx_p, r),
            };
            if let Some(c) = s.color_of("backgroundColor").filter(|c| c[3] > 0.0) {
                back.push(shape(paint_box, &paint_r, Paint::Color(hex(c))));
            }
            if let Some(list) = s.get("backgroundImage").filter(|v| *v != "none") {
                let images = css::split(list, ',');
                let sizes = css::split(s.get("backgroundSize").unwrap_or("auto"), ',');
                let positions = css::split(s.get("backgroundPosition").unwrap_or("0% 0%"), ',');
                let repeats = css::split(s.get("backgroundRepeat").unwrap_or("repeat"), ',');
                let pick = |v: &[&str], i: usize, d: &'static str| -> String { if v.is_empty() { d.to_string() } else { v[i % v.len()].to_string() } };
                let origin = match s.get("backgroundOrigin") {
                    Some("border-box") => bx_p,
                    Some("content-box") => content_p,
                    _ => padding_p,
                };
                let (assets, svgs) = (self.assets, self.svgs);
                let mut picture = |src: &str| source(assets, svgs, src);
                // Each layer blended with those under it and the color
                // (`background-blend-mode`), in a group of their own: not
                // with what is behind the box.
                let modes = css::split(s.get("backgroundBlendMode").unwrap_or("normal"), ',');
                let blending = modes.iter().any(|m| *m != "normal");
                for (i, img) in images.iter().enumerate().rev() {
                    if let Some(image) = image_of(img, s.color, "background-image")? {
                        let at = back.len();
                        background_image(&image, origin, paint_box, &paint_r, &u, &mut back, &mut picture, self.text, &pick(&sizes, i, "auto"), &pick(&positions, i, "0% 0%"), &pick(&repeats, i, "repeat"))?;
                        let mode = pick(&modes, i, "normal");
                        if mode != "normal" && back.len() > at {
                            let mut g = group(back.split_off(at));
                            g.blend = Some(mode);
                            back.push(Node::Group(g));
                        }
                    }
                }
                if blending && !back.is_empty() {
                    let mut g = group(back);
                    g.isolate = true;
                    back = vec![Node::Group(g)];
                }
                if s.pixelated {
                    pixelate(&mut back);
                }
            }
            // A table's row or row group: its background only behind its
            // cells.
            if let Some(cells) = self.tables.cells.get(&i).filter(|_| !back.is_empty()) {
                use std::fmt::Write;
                let mut path = String::new();
                for c in cells {
                    let r = snapped(o, KRect::new(c[0] as f64, c[1] as f64, c[2] as f64, c[3] as f64));
                    let _ = write!(path, "M{} {}H{}V{}H{}Z", r.x0, r.y0, r.x1, r.y1, r.x0);
                }
                let mut g = group(std::mem::take(&mut back));
                g.clip = Some(Clip { path: Some(path), ..clip(bx_p, &[(0.0, 0.0); 4], false) });
                back.push(Node::Group(g));
            } else if !back.is_empty() && matches!(s.part, super::table::Part::Row | super::table::Part::Group(_)) {
                back.clear();
            }
            if text_clip {
                let mut mask = Vec::new();
                for c in stacking(self.items, &item.children) {
                    self.text_only(c, &mut mask)?;
                }
                let mut g = group(back);
                g.mask = Some(mask);
                children.push(Node::Group(g));
            } else {
                children.extend(back);
            }
            // Collapsed, a table's borders and its cells' are the edges
            // between them, which the table draws.
            let own = if s.collapse && s.part != super::table::Part::None { [0.0; 4] } else { border };
            self.border(&s, &u, bx_p, &r, own, padding_p, &r_padding, &mut children);
            self.inset_shadows(&s, &u, padding_p, &r_padding, &mut children);
        }
        let mut content = Vec::new();
        match &item.kind {
            Kind::Image(el, path, (nw, nh)) => {
                if s.visible {
                    let _ = el;
                    self.picture(&s, &u, path, (*nw as f64, *nh as f64), content_p, o, &r_content, &mut content);
                }
            }
            Kind::Svg(el, _) => {
                if s.visible {
                    let nodes = svg::lower(el, content_p, s.color, &s.decls, u, self.text, self.defs).map_err(|e| format!("{e} in {}", super::describe(el)))?;
                    // An <svg> is a viewport, which clips to its content
                    // box (Chromium's sheet gives it `overflow: hidden`)
                    // unless its overflow is visible: a glow or a stroke
                    // then reaches out of it.
                    if s.get("overflowX") == Some("visible") {
                        content.extend(nodes);
                    } else {
                        let mut g = group(nodes);
                        g.clip = Some(clip(content_p, &r_content, false));
                        content.push(Node::Group(g));
                    }
                }
            }
            Kind::Picture(p) => {
                if s.visible {
                    // Laid out as big as object-fit makes it, its own
                    // viewport, which clips; then cut to the box.
                    if let Some(at) = fitted(&s, &u, p.natural, content_p).map(|at| snapped(o, at)) {
                        let d = &p.doc;
                        let nodes = svg::lower(&d.svg, at, d.root.color, &d.root.decls, d.units, self.text, &svg::Defs::default()).map_err(|e| format!("{e} in an SVG picture"))?;
                        let mut g = group(nodes);
                        g.clip = Some(clip(at, &[(0.0, 0.0); 4], false));
                        content.push(clipped_to(Node::Group(g), at, content_p, &r_content));
                    }
                }
            }
            Kind::Canvas(el, (bw, bh)) => {
                if s.visible {
                    self.canvas(&s, &u, el, (*bw as f64, *bh as f64), content_p, o, &r_content, &mut content)?;
                }
            }
            _ => {}
        }
        // What it holds: boxes in its flow stay in it; positioned ones and
        // stacking contexts are painted by the stacking context they are
        // in, this one if it is one.
        let sc = stacking_context(&s) || (in_grid && s.z_index.is_some()) || in_context;
        let grid = matches!(s.display, Show::Flex | Show::Grid);
        let mut layered = Vec::new();
        if preserve {
            self.contexts.push(Context3 { owner: i, planes: Vec::new() });
        }
        let outer = std::mem::replace(&mut self.origin, o);
        // In columns, what each child paints, to be put in its column.
        let mut spans = Vec::new();
        for &c in &item.children {
            let from = content.len();
            if let Err(e) = self.item(c, &mut content, &mut layered, grid) {
                self.origin = outer;
                return Err(e);
            }
            spans.push((c, from..content.len()));
        }
        // A table's collapsed borders, over its cells.
        if s.visible
            && let Some(rects) = self.tables.borders.get(&i)
        {
            for (r, color) in rects {
                let r = snapped(o, KRect::new(r[0] as f64, r[1] as f64, r[2] as f64, r[3] as f64));
                if r.width() > 0.0 && r.height() > 0.0 {
                    content.push(shape(r, &[(0.0, 0.0); 4], Paint::Color(hex(*color))));
                }
            }
        }
        self.origin = outer;
        let planes = if preserve { self.contexts.pop().map(|c| c.planes).unwrap_or_default() } else { Vec::new() };
        // In columns: what is in the flow once a column, moved there and
        // cut to what that column holds; the rules between them.
        if let Some(cols) = self.columns.get(&i) {
            if s.visible {
                column_rules(&s, &u, cols, o, &mut children);
            }
            let mut nodes = content.into_iter().map(Some).collect::<Vec<_>>();
            content = Vec::new();
            for (c, range) in spans {
                let mine: Vec<Node> = nodes[range].iter_mut().filter_map(Option::take).collect();
                if !mine.is_empty() {
                    content.extend(split(cols, self.extent_in(c, i), mine));
                }
            }
            for l in &mut layered {
                if self.in_flow_of(l.item, i) {
                    let node = std::mem::replace(&mut l.node, Node::Group(group(Vec::new())));
                    l.node = Node::Group(group(split(cols, self.extent_in(l.item, i), vec![node])));
                }
            }
        }
        for l in &mut layered {
            // Clips apply from a box's containing block up.
            if l.cb == Some(i) {
                l.clipped = true;
            }
        }
        let clips = !matches!(s.get("overflowX"), None | Some("visible")) || !matches!(s.get("overflowY"), None | Some("visible"));
        let own_clip = clips.then(|| clip(padding_p, &r_padding, false));
        if sc {
            children.extend(stack(content, layered, own_clip));
        } else {
            // A positioned box is painted as a stacking context is, but
            // for what is positioned in it: its floats are its own.
            let floats = if s.positioned { layered.extract_if(.., |l| l.order.0 == 1).collect() } else { Vec::new() };
            children.extend(stack(content, floats, own_clip.clone()));
            // Not a stacking context: nothing changes its coordinates but
            // where it is, so what it hands up only moves.
            for mut l in layered {
                let mut g = group(vec![l.node]);
                g.matrix = Some(Affine::translate((x, y)).as_coeffs());
                if l.clipped {
                    g.clip = own_clip.clone();
                }
                l.node = Node::Group(g);
                up.push(l);
            }
        }
        if s.visible {
            self.outline(&s, &u, bx_p, &r, &mut children);
        }
        // An SVG filter can make something of nothing (a flood, noise, a
        // light), which Chromium draws on an empty box too.
        let makes = s.get("filter").is_some_and(|v| v.contains("url("));
        if children.is_empty() && planes.is_empty() && !makes {
            return Ok(());
        }
        let mut g = group(children);
        let m4 = self.placement(i, &s, &u, (x, y), (w, h))?;
        g.opacity = s.opacity as f64;
        match s.get("filter").filter(|v| *v != "none") {
            // SVG filters among the functions, as CSS has them: each on
            // what the list before it made.
            // Measured, and as Blink's FilterEffectBuilder has it: what an
            // SVG filter makes stays in the space its last primitive works
            // in, linear light by default, for the functions after it
            // (`saturate()` mixes linear values there), and the whole is
            // made sRGB at the end.
            Some(v) if css::split(v, ' ').iter().any(|f| css::function(f).is_some_and(|(name, _)| name == "url")) => {
                let mut children = std::mem::take(&mut g.children);
                let mut before: Vec<&str> = Vec::new();
                let mut linear = false;
                for f in css::split(v, ' ') {
                    match css::function(f).filter(|(name, _)| *name == "url") {
                        None => before.push(f),
                        Some((_, inner)) => {
                            let Some(id) = inner.trim().trim_matches(|c| c == '"' || c == '\'').strip_prefix('#') else {
                                return Err(format!("ngm can't take an SVG <filter> from another file yet (`filter: {v}`): put it in an <svg> on the page and name it url(#id)"));
                            };
                            if !before.is_empty() {
                                let mut inner = group(children);
                                inner.effects = in_space(filter_functions(&before.join(" "), s.color, &u), linear);
                                inner.linear = linear;
                                children = vec![Node::Group(inner)];
                                before.clear();
                            }
                            let (made, space) = self.svg_filter(id, bx, children, s.color, u)?;
                            children = made;
                            linear = space.unwrap_or(linear);
                        }
                    }
                }
                g.children = children;
                g.effects = in_space(filter_functions(&before.join(" "), s.color, &u), linear);
                if linear && !g.effects.is_empty() {
                    // The group's own opacity, mask and blending stay outside.
                    let mut inner = group(std::mem::take(&mut g.children));
                    inner.effects = std::mem::take(&mut g.effects);
                    inner.linear = true;
                    g.children = vec![Node::Group(inner)];
                }
            }
            Some(v) => g.effects = filter_functions(v, s.color, &u),
            None => {}
        }
        g.blend = s.get("mixBlendMode").filter(|v| *v != "normal").map(str::to_string);
        g.isolate = sc && crate::display::blends(&g.children);
        if let Some(v) = s.get("clipPath") {
            let margin = KRect::new(-l.margin.left as f64, -l.margin.top as f64, w + l.margin.right as f64, h + l.margin.bottom as f64);
            g.clip = clip_path(v, &u, [margin, bx, padding_box, content_box], &r)?;
        }
        if let Some((mask, luminance)) = self.mask(&s, &u, bx, padding_box, content_box)? {
            if !g.effects.is_empty() {
                // The mask goes on the filtered picture, so the filters
                // get a group of their own inside.
                let mut inner = group(std::mem::take(&mut g.children));
                inner.effects = std::mem::take(&mut g.effects);
                g.children = vec![Node::Group(inner)];
            }
            g.mask = Some(mask);
            g.luminance = luminance;
        }
        if in_context || preserve {
            // Planes in this box's own space: itself, then those of its
            // context; then in its parent's.
            let mut list = Vec::new();
            if !g.children.is_empty() {
                list.push(Plane { m: css::IDENTITY4, group: g, size: (w, h), back_hidden, seq: self.seq[i], says: transform_says(&s) });
            }
            list.extend(planes);
            for p in &mut list {
                p.m = css::mul4(&m4, &p.m);
            }
            if in_context {
                self.contexts.last_mut().expect("in a context").planes.extend(list);
                return Ok(());
            }
            // The root of the context: its planes, back to front.
            g = group(draw_planes(list)?);
        } else {
            g = place(&m4, (w, h), g, || transform_says(&s))?;
        }
        g.holds_backdrop = holds_backdrop;
        if sc || s.positioned {
            let n = self.seq[i];
            let order = layer_order(s.z_index.filter(|_| sc).unwrap_or(0), (n, 1));
            let cb = self.items[i].cb.flatten();
            up.push(Layered { order, node: Node::Group(g), clipped: self.items[i].cb.is_none(), cb, item: i });
        } else if s.float.is_some() {
            // A float is painted by the stacking context it is in, after
            // the flow's boxes (a block after it draws its background
            // under it), before what is positioned.
            up.push(Layered { order: (1, 0, self.seq[i], 1), node: Node::Group(g), clipped: true, cb: None, item: i });
        } else {
            out.push(Node::Group(g));
        }
        Ok(())
    }

    /// Where box `k` is down box `m` (from `m`'s border box), through
    /// the boxes Taffy laid it out in.
    fn extent_in(&self, k: usize, m: usize) -> Option<(f64, f64)> {
        let stop = self.items[m].node;
        let mut node = self.items[k].node;
        let height = self.taffy.layout(node).ok()?.size.height as f64;
        let mut y = 0.0;
        while node != stop {
            y += self.taffy.layout(node).ok()?.location.y as f64;
            node = self.taffy.parent(node)?;
        }
        Some((y, y + height))
    }

    /// Whether item `k`, painted by a box above it, is in the flow of box
    /// `m`'s content: not positioned against `m` or something outside it.
    fn in_flow_of(&self, k: usize, m: usize) -> bool {
        let item = &self.items[k];
        // A run of text has its block's style, and is in the flow.
        if matches!(item.kind, Kind::Text(..)) || !matches!(item.style.get("position"), Some("absolute" | "fixed")) {
            return true;
        }
        // Positioned against its parent, or against a box further up.
        let cb = match item.cb {
            Some(cb) => cb,
            None => (0..k).rev().find(|&p| self.items[p].end > k),
        };
        // Against the multi-column box itself, it isn't in the columns.
        cb.is_some_and(|c| c > m && c < self.items[m].end)
    }

    /// The element's `mask-image` layers as the nodes of a mask (the
    /// bottom layer first), and whether it goes by luminance; None when
    /// it has none.
    /// What the SVG filter `id` makes of `children`, a box's content (or
    /// what filters before it in the list made of it), the box's border
    /// box `bx` its bounding box, and whether that is left in linear light
    /// (`svg::filter_on_box`). A name with no filter leaves it as it is,
    /// and the list goes on (measured).
    fn svg_filter(&mut self, id: &str, bx: KRect, children: Vec<Node>, color: Rgba, u: Units) -> Result<(Vec<Node>, Option<bool>), String> {
        let Some((f, shown)) = self.defs.by_id.get(id).filter(|(f, _)| f.t == "filter").map(|(f, home)| (*f, matches!(home, svg::Home::Shown { .. }))) else {
            return Ok((children, None));
        };
        let cut = |children: Vec<Node>, region: Option<KRect>| match region {
            Some(r) => {
                let mut within = group(children);
                within.clip = Some(Clip { x: r.x0, y: r.y0, width: r.width(), height: r.height(), radii: [0.0; 4], exclude: false, path: None, even_odd: false });
                vec![Node::Group(within)]
            }
            None => children,
        };
        let (filtered, space) = svg::filter_on_box(f, shown, bx, &children, color, u, self.text)?;
        Ok((match filtered {
            svg::Filtered::Nothing => Vec::new(),
            svg::Filtered::Unchanged => children,
            svg::Filtered::Cut(r) => cut(children, Some(r)),
            svg::Filtered::Made(src, r) => vec![Node::Image { src, x: r.x0, y: r.y0, width: r.width(), height: r.height(), opacity: 1.0, repeat: None, pixelated: false, area: None, smoothing: None, upload: None, snap: None }],
            // The region cuts what comes out; what goes in is the whole
            // box (measured: a blur at the region's edge takes in what is
            // outside it, where in an <svg> the input is cut too).
            svg::Filtered::By { effects, linear, region, fills } => {
                let mut children = children;
                if let (true, Some(r)) = (fills, region) {
                    children.insert(0, svg::region_rect(r));
                }
                let mut inner = group(children);
                inner.effects = effects;
                inner.linear = linear;
                cut(vec![Node::Group(inner)], region)
            }
        }, space))
    }

    fn mask(&mut self, s: &Computed, u: &Units, bx: KRect, padding_box: KRect, content_box: KRect) -> Result<Option<(Vec<Node>, bool)>, String> {
        let Some(list) = s.get("maskImage").filter(|v| *v != "none") else { return Ok(None) };
        let images = css::split(list, ',');
        let values = |k: &str| css::split(s.get(k).unwrap_or(""), ',').into_iter().map(str::to_string).collect::<Vec<_>>();
        let (sizes, positions, repeats, origins, clips, modes, composites) =
            (values("maskSize"), values("maskPosition"), values("maskRepeat"), values("maskOrigin"), values("maskClip"), values("maskMode"), values("maskComposite"));
        let pick = |v: &[String], i: usize, d: &str| -> String { if v.is_empty() { d.to_string() } else { v[i % v.len()].clone() } };
        // Outside the box a layer is clipped to, the mask hides everything.
        let far = (self.viewport.0 + self.viewport.1) as f64 * 4.0;
        let area = |v: &str| match v {
            "content-box" => content_box,
            "padding-box" => padding_box,
            "no-clip" => bx.inflate(far, far),
            _ => bx,
        };
        let reach = (0..images.len()).fold(KRect::ZERO, |r, i| r.union(area(&pick(&clips, i, "border-box"))));
        let (assets, svgs) = (self.assets, self.svgs);
        let mut picture = |src: &str| source(assets, svgs, src);
        let mut out: Vec<Node> = Vec::new();
        let mut luminance = None;
        for (i, img) in images.iter().enumerate().rev() {
            let mut nodes = Vec::new();
            if let Some(image) = image_of(img, s.color, "mask-image")? {
                let clip = area(&pick(&clips, i, "border-box"));
                let origin = match pick(&origins, i, "border-box").as_str() {
                    "content-box" => content_box,
                    "padding-box" => padding_box,
                    _ => bx,
                };
                let flat = [(0.0, 0.0); 4];
                background_image(&image, origin, clip, &flat, u, &mut nodes, &mut picture, self.text, &pick(&sizes, i, "auto"), &pick(&positions, i, "0% 0%"), &pick(&repeats, i, "repeat"))?;
            }
            let by_luminance = pick(&modes, i, "match-source") == "luminance";
            if *luminance.get_or_insert(by_luminance) != by_luminance {
                return Err("mask-mode: ngm can't mix luminance and alpha mask layers on one element".into());
            }
            let op = match pick(&composites, i, "add").as_str() {
                _ if i + 1 == images.len() => None,
                "subtract" => Some("source-out"),
                "intersect" => Some("source-in"),
                "exclude" => Some("xor"),
                _ => None,
            };
            match op {
                None => out.extend(nodes),
                Some(op) => {
                    // Over all the layers below, so what this one leaves
                    // uncovered is changed too.
                    let mut cover = vec![shape(reach, &[(0.0, 0.0); 4], Paint::Color("#00000000".into()))];
                    cover.extend(nodes);
                    let mut g = group(cover);
                    g.blend = Some(op.to_string());
                    out.push(Node::Group(g));
                }
            }
        }
        Ok(Some((out, luminance.unwrap_or(false))))
    }

    /// A list item's marker, its line box's top left at `at` (in its
    /// line, from the line's block): outside the item, its text ends
    /// where the item's border box starts, on the line's baseline; a
    /// shape is a square as wide as two thirds of its font's ascent,
    /// halved, set down from the ascent (measured in Chromium), filled
    /// (disc, square) or stroked 1px wide on its edge (circle), on whole
    /// pixels.
    fn marker(&mut self, item: &Item, m: &Marker, at: (f64, f64), out: &mut Vec<Node>) {
        let s = &item.style;
        if !s.visible {
            return;
        }
        let end = m.li.map(|li| self.lefts[li] - self.origin.0);
        match &m.mark {
            Mark::Text(node) => {
                let (w, h) = self.text.measure(node, None);
                let end = end.unwrap_or(at.0);
                self.text_nodes(item, node, KRect::new(end - w as f64, at.1, end, at.1 + h as f64), out, true);
            }
            Mark::Shape(shape) => {
                let base = self.text.baselines(&m.line).map_or(0.0, |b| b.0);
                let ascent = self.text.font_metrics(&m.line).map_or(0.0, |f| f.0).round() as i64;
                let (side, drop) = list::bullet(ascent);
                let left = match end {
                    Some(end) => end - list::outside_offset(ascent) as f64 + 1.0,
                    None => at.0,
                };
                let top = at.1 + base - (ascent - drop) as f64;
                let r = snapped(self.origin, KRect::new(left, top, left + side as f64, top + side as f64));
                let color = Paint::Color(hex(s.color));
                let (cx, cy, radius) = (r.center().x, r.center().y, r.width() / 2.0);
                out.push(match shape {
                    list::Shape::Disc => Node::Circle { cx, cy, r: radius, style: look(color) },
                    list::Shape::Circle => Node::Circle { cx, cy, r: radius, style: Look { fill: None, stroke: Some(color), ..look(Paint::Color("#00000000".into())) } },
                    list::Shape::Square => Node::Rect { x: r.x0, y: r.y0, width: r.width(), height: r.height(), radius: 0.0, radii: None, style: look(color) },
                });
            }
        }
    }

    /// Only the text under item `i`, drawn opaque: what `background-clip:
    /// text` shows the background through.
    fn text_only(&mut self, i: usize, out: &mut Vec<Node>) -> Result<(), String> {
        let item = &self.items[i];
        let l = *self.taffy.layout(item.node).map_err(|e| e.to_string())?;
        let ((x, y), w, h) = (self.location(i, &l), l.size.width as f64, l.size.height as f64);
        if let Kind::Text(node, ..) = &item.kind {
            let mut solid = node.clone();
            for s in solid.spans.iter_mut().filter(|s| !s.hidden) {
                s.color = Some("#000000ff".into());
                // Decorations are of the text the background shows
                // through, whatever their color.
                for d in &mut s.decorations {
                    d.color = "#000000ff".into();
                }
            }
            self.text_nodes(item, &solid, KRect::new(x, y, x + w, y + h), out, false);
            for &c in &item.children {
                self.text_only(c, out)?;
            }
            return Ok(());
        }
        let mut inner = Vec::new();
        for c in stacking(self.items, &item.children) {
            self.text_only(c, &mut inner)?;
        }
        if !inner.is_empty() {
            let u = item.style.units(self.viewport);
            let mut g = group(inner);
            match css::project(&self.placement(i, &item.style.clone(), &u, (x, y), (w, h))?) {
                Some(m) => g.matrix = Some(m.as_coeffs()),
                None => return Err(format!("ngm can't draw text in perspective inside `background-clip: text` yet (`{}`)", transform_says(&item.style))),
            }
            out.push(Node::Group(g));
        }
        Ok(())
    }

    /// The backgrounds and borders of inline elements in a run of text,
    /// drawn around the lines of text each holds.
    /// The boxes of the inline elements in the text that are in the
    /// positioned inline element `layer` (None: in none).
    fn inline_boxes(&mut self, item: &Item, node: &TextNode, decos: &[(usize, Vec<usize>)], b: KRect, out: &mut Vec<Node>, layer: Option<(usize, i32)>) -> Result<(), String> {
        if decos.iter().all(|(d, _)| self.deco_layer.get(*d).copied().flatten() != layer) {
            return Ok(());
        }
        let placed = self.placed(item, node, b);
        let fragments = self.text.fragments(&placed);
        for (d, spans) in decos {
            if self.deco_layer.get(*d).copied().flatten() != layer {
                continue;
            }
            let s = self.decos[*d].clone();
            if !s.visible {
                continue;
            }
            let u = s.units(self.viewport);
            let px = |k: &str| s.get(k).and_then(css::length).and_then(|l| l.px(&u, 0.0)).unwrap_or(0.0) as f64;
            let bw = |side: &str| if matches!(s.get(&format!("border{side}Style")), None | Some("none" | "hidden")) { 0.0 } else { px(&format!("border{side}Width")) };
            // One box per line, the element's fragments on it joined:
            // as tall as the content area of its own text (not that of
            // text in it with a box of its own, or of another size),
            // whatever the line's height.
            let own = |span: usize| {
                let innermost = decos.iter().filter(|(_, list)| list.contains(&span)).min_by_key(|(_, list)| list.len()).map(|(e, _)| *e);
                innermost == Some(*d) && placed.spans[span].size.unwrap_or(placed.size) == s.font_size
            };
            let mut boxes = inline_lines(&fragments, |span| spans.contains(&span), own, &s, &u);
            if boxes.is_empty() {
                continue;
            }
            if let Some(&(dx, dy)) = self.deco_moved.get(*d).filter(|m| **m != (0.0, 0.0)) {
                for bx in &mut boxes {
                    *bx = *bx + vello::kurbo::Vec2::new(dx as f64, dy as f64);
                }
            }
            let clip_text = s.get("backgroundClip") == Some("text");
            let area = boxes.iter().skip(1).fold(boxes[0], |a, r| a.union(*r));
            let mut back = Vec::new();
            for bx in &boxes {
                let bx = &snapped(self.origin, *bx);
                let local = KRect::new(0.0, 0.0, bx.width(), bx.height());
                let r = radii(&s, &u, bx.width(), bx.height());
                let widths = [bw("Top"), bw("Right"), bw("Bottom"), bw("Left")];
                let pbox = KRect::new(widths[3], widths[0], local.x1 - widths[1], local.y1 - widths[2]);
                let mut parts = Vec::new();
                if let Some(c) = s.color_of("backgroundColor").filter(|c| c[3] > 0.0) {
                    parts.push(shape(local, &r, Paint::Color(hex(c))));
                }
                if let Some(list) = s.get("backgroundImage").filter(|v| *v != "none") {
                    // With the text clipped, one image runs across all lines.
                    let origin = if clip_text { KRect::new(area.x0 - bx.x0, area.y0 - bx.y0, area.x1 - bx.x0, area.y1 - bx.y0) } else { local };
                    let (assets, svgs) = (self.assets, self.svgs);
                    let mut picture = |src: &str| source(assets, svgs, src);
                    let images = css::split(list, ',');
                    let sizes = css::split(s.get("backgroundSize").unwrap_or("auto"), ',');
                    let positions = css::split(s.get("backgroundPosition").unwrap_or("0% 0%"), ',');
                    let repeats = css::split(s.get("backgroundRepeat").unwrap_or("repeat"), ',');
                    let modes = css::split(s.get("backgroundBlendMode").unwrap_or("normal"), ',');
                    let pick = |v: &[&str], i: usize, d: &'static str| -> String { if v.is_empty() { d.to_string() } else { v[i % v.len()].to_string() } };
                    for (i, img) in images.iter().enumerate().rev() {
                        if let Some(image) = image_of(img, s.color, "background-image")? {
                            let at = parts.len();
                            background_image(&image, origin, local, &r, &u, &mut parts, &mut picture, self.text, &pick(&sizes, i, "auto"), &pick(&positions, i, "0% 0%"), &pick(&repeats, i, "repeat"))?;
                            let mode = pick(&modes, i, "normal");
                            if mode != "normal" && parts.len() > at {
                                let mut g = group(parts.split_off(at));
                                g.blend = Some(mode);
                                parts.push(Node::Group(g));
                            }
                        }
                    }
                    if modes.iter().any(|m| *m != "normal") && !parts.is_empty() {
                        let mut g = group(std::mem::take(&mut parts));
                        g.isolate = true;
                        parts.push(Node::Group(g));
                    }
                }
                if s.pixelated {
                    pixelate(&mut parts);
                }
                if !clip_text {
                    self.border(&s, &u, local, &r, widths, pbox, &inner(&r, widths), &mut parts);
                }
                if !parts.is_empty() {
                    let mut g = group(parts);
                    g.matrix = Some(Affine::translate((bx.x0, bx.y0)).as_coeffs());
                    back.push(Node::Group(g));
                }
            }
            if back.is_empty() {
                continue;
            }
            if clip_text {
                // The background shows through this element's text only.
                let mut solid = placed.clone();
                for (i, span) in solid.spans.iter_mut().enumerate() {
                    span.color = Some(if spans.contains(&i) { "#000000ff" } else { "#00000000" }.into());
                    // Its decorations are of the text the background shows
                    // through, whatever their color.
                    for d in &mut span.decorations {
                        d.color = span.color.clone().unwrap_or_default();
                    }
                }
                let mut g = group(back);
                g.mask = Some(vec![Node::Text(solid)]);
                out.push(Node::Group(g));
            } else {
                let mut g = group(back);
                g.opacity = s.opacity as f64;
                out.push(Node::Group(g));
            }
        }
        Ok(())
    }

    /// A run of text placed in its box `b`.
    fn placed(&self, item: &Item, node: &TextNode, b: KRect) -> TextNode {
        placed(item, node, b)
    }

    /// Text in vertical writing: laid out across, in the box with its
    /// sides swapped, and turned a quarter into it, clockwise (the tops of
    /// the letters to the right, the first line rightmost) or, for
    /// sideways-lr, the other way. Shadows are offset in the page.
    fn vertical_text(&mut self, item: &Item, node: &TextNode, b: KRect, out: &mut Vec<Node>) -> Result<(), String> {
        use super::style::Writing;
        let s = &item.style;
        let (w, h) = (b.width(), b.height());
        let turned = KRect::new(0.0, 0.0, h, w);
        let back = s.writing == Writing::SidewaysLr;
        if s.writing == Writing::VerticalLr && self.text.baselines(&placed(item, node, turned)).is_some_and(|(first, last)| first != last) {
            let words: String = node.spans.iter().map(|s| s.text.as_str()).collect();
            return Err(format!("ngm can't stack lines of vertical-lr text yet (\"{}\" takes more than one): give it room for one line, or use vertical-rl", words.trim()));
        }
        let mut inner = Vec::new();
        self.text_nodes(item, node, turned, &mut inner, true);
        // A shadow's offset is the page's: turned back into the text's.
        for n in &mut inner {
            if let Node::Group(g) = n {
                let (dx, dy) = (g.x, g.y);
                (g.x, g.y) = if back { (-dy, dx) } else { (dy, -dx) };
                for e in &mut g.effects {
                    if let Effect::Shadow { x, y, .. } = e {
                        (*x, *y) = if back { (-*y, *x) } else { (*y, -*x) };
                    }
                }
            }
        }
        // Its start is put on a whole pixel of the page (measured: a
        // label at y = 420.3 is drawn as at 420, at 420.6 as at 421).
        let at = |o: f64, v: f64| (o + v).round() - o;
        let (x0, y0) = (at(self.origin.0, b.x0), at(self.origin.1, b.y0));
        let mut g = group(inner);
        g.matrix = Some(if back { [0.0, -1.0, 1.0, 0.0, x0, y0 + h] } else { [0.0, 1.0, -1.0, 0.0, x0 + w, y0] });
        out.push(Node::Group(g));
        Ok(())
    }

    fn text_nodes(&mut self, item: &Item, node: &TextNode, b: KRect, out: &mut Vec<Node>, shadows: bool) {
        // Spans in relatively positioned inline elements are drawn moved:
        // the text laid out as it is, each part drawn in a copy with the
        // others hidden.
        let mut moves: Vec<(f32, f32)> = Vec::new();
        for m in node.spans.iter().map(|s| s.moved).filter(|m| *m != (0.0, 0.0)) {
            if !moves.contains(&m) {
                moves.push(m);
            }
        }
        if !moves.is_empty() {
            let hide = hide_span;
            let mut still = node.clone();
            for span in still.spans.iter_mut().filter(|s| s.moved != (0.0, 0.0)) {
                hide(span);
            }
            self.text_nodes(item, &still, b, out, shadows);
            for m in moves {
                let mut copy = node.clone();
                for span in &mut copy.spans {
                    if span.moved == m {
                        span.moved = (0.0, 0.0);
                    } else {
                        hide(span);
                    }
                }
                let mut inner = Vec::new();
                self.text_nodes(item, &copy, b, &mut inner, shadows);
                let mut g = group(inner);
                g.x = m.0 as f64;
                g.y = m.1 as f64;
                out.push(Node::Group(g));
            }
            return;
        }
        let s = &item.style;
        // Visibility is each span's: a hidden word in a sentence, a
        // visible one in a hidden block.
        if if node.spans.is_empty() { !s.visible } else { node.spans.iter().all(|s| s.hidden) } {
            return;
        }
        let n = placed(item, node, b);
        if shadows {
            // Each span's shadows are its own (in its color, by its
            // font's size); where they are all the block's, its spans go
            // together.
            let styles = match &item.kind {
                Kind::Text(_, _, styles) if styles.len() == n.spans.len() => &styles[..],
                _ => &[],
            };
            let own = |st: &Computed| Rc::ptr_eq(&st.text_shadows, &s.text_shadows) && (st.color == s.color || st.text_shadows.iter().all(|sh| sh.color.is_some()));
            if styles.iter().flatten().all(|st| st.text_shadows.is_empty() || own(st)) {
                self.text_shadows(&n, s, out);
            } else {
                let mut groups: Vec<(&Rc<Computed>, Vec<usize>)> = Vec::new();
                for (i, st) in styles.iter().enumerate() {
                    let Some(st) = st.as_ref().filter(|st| !st.text_shadows.is_empty()) else { continue };
                    match groups.iter_mut().find(|(g, _)| Rc::ptr_eq(&g.text_shadows, &st.text_shadows) && g.color == st.color && g.font_size == st.font_size) {
                        Some((_, members)) => members.push(i),
                        None => groups.push((st, vec![i])),
                    }
                }
                for (st, members) in groups {
                    let mut only = n.clone();
                    for (_, span) in only.spans.iter_mut().enumerate().filter(|(i, _)| !members.contains(i)) {
                        span.hidden = true;
                        span.color = Some("#00000000".into());
                        span.stroke = None;
                        span.decorations.clear();
                    }
                    self.text_shadows(&only, st, out);
                }
            }
        }
        out.push(Node::Text(n));
    }

    /// The shadows of text `n` that `s` gives, under where it is drawn.
    fn text_shadows(&self, n: &TextNode, s: &Computed, out: &mut Vec<Node>) {
        {
            let u = s.units(self.viewport);
            for sh in s.text_shadows.iter().rev() {
                let px = |l: &Length| l.px(&u, 0.0).unwrap_or(0.0) as f64;
                let color = sh.color.unwrap_or(s.color);
                let mut copy = n.clone();
                // The shadow is of the stroke too.
                let ink = if px(&sh.blur) <= 0.0 { hex(color) } else { "#000000ff".into() };
                for span in &mut copy.spans {
                    if let Some(st) = &mut span.stroke {
                        st.color = ink.clone();
                    }
                }
                // Of the decorations too, in the shadow's color.
                for d in copy.spans.iter_mut().flat_map(|s| &mut s.decorations) {
                    d.color = ink.clone();
                }
                if px(&sh.blur) <= 0.0 {
                    for span in copy.spans.iter_mut().filter(|s| !s.hidden) {
                        span.color = Some(hex(color));
                    }
                    let mut g = group(vec![Node::Text(copy)]);
                    g.x = px(&sh.x);
                    g.y = px(&sh.y);
                    out.push(Node::Group(g));
                } else {
                    for span in copy.spans.iter_mut().filter(|s| !s.hidden) {
                        span.color = Some("#000000ff".into());
                    }
                    copy.blurred = true;
                    let mut g = group(vec![Node::Text(copy)]);
                    g.effects = vec![Effect::Shadow { x: px(&sh.x), y: px(&sh.y), blur: px(&sh.blur), color: hex(color), only: true, cut: false, morph: None, source: false, inner: false, hard: false, displace: None }];
                    out.push(Node::Group(g));
                }
            }
        }
    }

    fn outer_shadows(&self, s: &Computed, u: &Units, bx: KRect, r: &Radii, out: &mut Vec<Node>) {
        let Some(v) = s.get("boxShadow") else { return };
        for sh in css::shadows(v).iter().rev().filter(|sh| !sh.inset) {
            let px = |l: &Length| l.px(u, 0.0).unwrap_or(0.0) as f64;
            let (dx, dy, blur, spread) = (px(&sh.x), px(&sh.y), px(&sh.blur), px(&sh.spread));
            let color = sh.color.unwrap_or(s.color);
            if color[3] <= 0.0 {
                continue;
            }
            let caster = bx.inflate(spread, spread);
            let cr = grow(r, spread);
            let round = cr.iter().all(|(x, y)| (x - y).abs() < 1e-6 && (x - cr[0].0).abs() < 1e-6);
            let inner = if blur <= 0.0 {
                let mut g = group(vec![shape(caster, &cr, Paint::Color(hex(color)))]);
                g.x = dx;
                g.y = dy;
                g
            } else if round {
                // One radius all round: a gaussian of blur / 2, worked out
                // where it is drawn, no layer to blur.
                let mut look = look(Paint::Color(hex(color)));
                look.blur = blur / 2.0;
                let at = caster.with_origin((caster.x0 + dx, caster.y0 + dy));
                group(vec![Node::Rect { x: at.x0, y: at.y0, width: at.width(), height: at.height(), radius: cr[0].0.min(at.width() / 2.0).min(at.height() / 2.0), radii: None, style: look }])
            } else {
                let mut g = group(vec![shape(caster, &cr, Paint::Color("#000000ff".into()))]);
                g.effects = vec![Effect::Shadow { x: dx, y: dy, blur, color: hex(color), only: true, cut: false, morph: None, source: false, inner: false, hard: false, displace: None }];
                g
            };
            let mut g = group(vec![Node::Group(inner)]);
            g.clip = Some(clip(bx, r, true));
            out.push(Node::Group(g));
        }
    }

    fn inset_shadows(&self, s: &Computed, u: &Units, pbox: KRect, r: &Radii, out: &mut Vec<Node>) {
        let Some(v) = s.get("boxShadow") else { return };
        for sh in css::shadows(v).iter().rev().filter(|sh| sh.inset) {
            let px = |l: &Length| l.px(u, 0.0).unwrap_or(0.0) as f64;
            let (dx, dy, blur, spread) = (px(&sh.x), px(&sh.y), px(&sh.blur), px(&sh.spread));
            let color = sh.color.unwrap_or(s.color);
            let hole = pbox.inset(-spread);
            let reach = blur * 2.0 + dx.abs().max(dy.abs()) + spread.abs() + 2.0;
            let mut path = KRect::new(pbox.x0 - reach, pbox.y0 - reach, pbox.x1 + reach, pbox.y1 + reach).to_path(0.1);
            round_path(&mut path, hole, &grow(r, -spread));
            let mut caster = look(Paint::Color("#000000ff".into()));
            caster.even_odd = true;
            let mut g = group(vec![Node::Path { d: path.to_svg(), style: caster }]);
            g.effects = vec![Effect::Shadow { x: dx, y: dy, blur: blur.max(0.01), color: hex(color), only: true, cut: false, morph: None, source: false, inner: false, hard: false, displace: None }];
            let mut outer = group(vec![Node::Group(g)]);
            outer.clip = Some(clip(pbox, r, false));
            out.push(Node::Group(outer));
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn border(&self, s: &Computed, u: &Units, bx: KRect, r: &Radii, widths: [f64; 4], pbox: KRect, pr: &Radii, out: &mut Vec<Node>) {
        let _ = u;
        if widths.iter().all(|w| *w <= 0.0) {
            return;
        }
        // A border's color is the text's unless given.
        let colors: Vec<Option<Rgba>> = SIDES.iter().map(|side| s.color_of(&format!("border{side}Color")).or(Some(s.color))).collect();
        let styles: Vec<&str> = SIDES.iter().map(|side| s.get(&format!("border{side}Style")).unwrap_or("none")).collect();
        let first = colors.iter().zip(&widths).find(|(_, w)| **w > 0.0).and_then(|(c, _)| *c);
        let same = colors.iter().zip(&widths).all(|(c, w)| *w <= 0.0 || *c == first);
        let style = styles.iter().zip(&widths).find(|(_, w)| **w > 0.0).map(|(s, _)| *s).unwrap_or("solid");
        let uniform = widths.iter().all(|w| (w - widths[0]).abs() < 1e-6);
        if same && uniform && matches!(style, "dashed" | "dotted") {
            let Some(c) = first else { return };
            let w = widths[0];
            let mid = bx.inset(-w / 2.0);
            let mut path = BezPath::new();
            round_path(&mut path, mid, &grow(r, -w / 2.0));
            let mut l = look(Paint::Color(hex(c)));
            l.fill = None;
            l.stroke = Some(Paint::Color(hex(c)));
            l.stroke_width = w;
            if style == "dotted" {
                l.cap = Some("round".into());
                l.dash = Some(vec![0.001, 2.0 * w]);
            } else {
                l.dash = Some(vec![2.0 * w, w]);
            }
            out.push(Node::Path { d: path.to_svg(), style: l });
            return;
        }
        let plain = styles.iter().zip(&widths).all(|(st, w)| *w <= 0.0 || matches!(*st, "solid" | "dashed" | "dotted"));
        if same && plain {
            let Some(c) = first else { return };
            let mut path = BezPath::new();
            round_path(&mut path, bx, r);
            round_path(&mut path, pbox, pr);
            let mut l = look(Paint::Color(hex(c)));
            l.even_odd = true;
            out.push(Node::Path { d: path.to_svg(), style: l });
            return;
        }
        let current = |i: usize| s.get(&format!("border{}Color", SIDES[i])).is_none_or(|v| v.eq_ignore_ascii_case("currentcolor"));
        let sides: [(f64, &str, Option<Rgba>, bool); 4] = std::array::from_fn(|i| (widths[i], styles[i], colors[i], current(i)));
        rings(bx, r, sides, out);
    }

    /// `outline`: a ring outside the border box, `outline-offset` away
    /// from it, round where the box is; over what the box holds.
    fn outline(&self, s: &Computed, u: &Units, bx: KRect, r: &Radii, out: &mut Vec<Node>) {
        let style = s.get("outlineStyle").unwrap_or("none");
        if matches!(style, "none" | "hidden") {
            return;
        }
        let w = line_width(s.get("outlineWidth"), u) as f64;
        let Some(c) = s.color_of("outlineColor").or(Some(s.color)).filter(|c| c[3] > 0.0 && w > 0.0) else { return };
        let off = s.get("outlineOffset").and_then(css::length).and_then(|l| l.px(u, 0.0)).unwrap_or(0.0) as f64;
        if matches!(style, "dashed" | "dotted") {
            let mut path = BezPath::new();
            round_path(&mut path, bx.inset(off + w / 2.0), &grow(r, off + w / 2.0));
            let mut l = look(Paint::Color(hex(c)));
            l.fill = None;
            l.stroke = Some(Paint::Color(hex(c)));
            l.stroke_width = w;
            if style == "dotted" {
                l.cap = Some("round".into());
                l.dash = Some(vec![0.001, 2.0 * w]);
            } else {
                l.dash = Some(vec![2.0 * w, w]);
            }
            out.push(Node::Path { d: path.to_svg(), style: l });
            return;
        }
        // As a border of the box it rings (kurbo's insets grow it).
        let ring = bx.inset(off + w);
        rings(ring, &grow(r, off + w), [(w, style, Some(c), false); 4], out);
    }

    #[allow(clippy::too_many_arguments)]
    #[allow(clippy::too_many_arguments)]
    fn picture(&self, s: &Computed, u: &Units, path: &str, natural: (f64, f64), cb: KRect, o: (f64, f64), r: &Radii, out: &mut Vec<Node>) {
        let Some(at) = fitted(s, u, natural, cb).map(|at| snapped(o, at)) else { return };
        let image = Node::Image { src: path.to_string(), x: at.x0, y: at.y0, width: at.width(), height: at.height(), opacity: 1.0, repeat: None, pixelated: s.pixelated, area: None, smoothing: None, upload: None, snap: None };
        out.push(clipped_to(image, at, cb, r));
    }

    /// A canvas: what is drawn on its bitmap, put in its box as a picture is.
    #[allow(clippy::too_many_arguments)]
    fn canvas(&self, s: &Computed, u: &Units, el: &Element, (bw, bh): (f64, f64), cb: KRect, o: (f64, f64), r: &Radii, out: &mut Vec<Node>) -> Result<(), String> {
        let Some(drawn) = el.v.as_ref().and_then(|v| v.get("n")).filter(|n| n.as_array().is_some_and(|a| !a.is_empty())) else { return Ok(()) };
        let Some(at) = fitted(s, u, (bw, bh), cb).map(|at| snapped(o, at)) else { return Ok(()) };
        let nodes: Vec<Node> = serde_json::from_value(drawn.clone()).map_err(|e| format!("what is drawn on a <canvas>: {e}"))?;
        let mut g = group(nodes);
        g.bitmap = Some([bw, bh]);
        g.pixelated = s.pixelated;
        g.matrix = Some((Affine::translate((at.x0, at.y0)) * Affine::scale_non_uniform(at.width() / bw, at.height() / bh)).as_coeffs());
        out.push(clipped_to(Node::Group(g), at, cb, r));
        Ok(())
    }
}

/// Where a picture `natural` big goes in the content box `cb`, by
/// `object-fit` and `object-position`; None if it has no size.
fn fitted(s: &Computed, u: &Units, (nw, nh): (f64, f64), cb: KRect) -> Option<KRect> {
    let (w, h) = (cb.width(), cb.height());
    if nw <= 0.0 || nh <= 0.0 || w <= 0.0 || h <= 0.0 {
        return None;
    }
    let (dw, dh) = match s.get("objectFit").unwrap_or("fill") {
        "contain" => {
            let k = (w / nw).min(h / nh);
            (nw * k, nh * k)
        }
        "cover" => {
            let k = (w / nw).max(h / nh);
            (nw * k, nh * k)
        }
        "none" => (nw, nh),
        "scale-down" => {
            let k = (w / nw).min(h / nh).min(1.0);
            (nw * k, nh * k)
        }
        _ => (w, h),
    };
    let (px, py) = position_of(s.get("objectPosition").unwrap_or("50% 50%"), u, w - dw, h - dh);
    Some(KRect::new(cb.x0 + px, cb.y0 + py, cb.x0 + px + dw, cb.y0 + py + dh))
}

/// A picture at `at`, clipped to the content box where it overflows it or
/// the box has round corners.
fn clipped_to(node: Node, at: KRect, cb: KRect, r: &Radii) -> Node {
    let overflows = at.width() > cb.width() + 0.01 || at.height() > cb.height() + 0.01;
    if overflows || r.iter().any(|(x, y)| *x > 0.0 || *y > 0.0) {
        let mut g = group(vec![node]);
        g.clip = Some(clip(cb, r, false));
        Node::Group(g)
    } else {
        node
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Inset borders' dark and light sides as Remotion's Chromium draws
    /// them, read from its screenshots.
    #[test]
    fn border_shades_as_chromium_has_them() {
        let rgb = |c: [u8; 3]| [c[0] as f32 / 255.0, c[1] as f32 / 255.0, c[2] as f32 / 255.0, 1.0];
        let back = |c: Rgba| [(c[0] * 255.0).round() as u8, (c[1] * 255.0).round() as u8, (c[2] * 255.0).round() as u8];
        for (color, dark, light) in [
            ([255, 0, 0], [171, 0, 0], [255, 0, 0]),
            ([100, 150, 200], [58, 87, 116], [127, 191, 255]),
            ([128, 128, 128], [44, 44, 44], [212, 212, 212]),
            ([255, 255, 255], [171, 171, 171], [255, 255, 255]),
            ([14, 165, 233], [8, 105, 149], [15, 181, 255]),
            ([86, 0, 0], [1, 0, 0], [170, 0, 0]),
            ([74, 0, 0], [0, 0, 0], [158, 0, 0]),
            // No brighter than rgb(32, 32, 32): lightened once and twice.
            ([73, 0, 0], [157, 0, 0], [242, 0, 0]),
            ([0, 0, 0], [84, 84, 84], [168, 168, 168]),
            ([10, 20, 30], [38, 76, 114], [66, 132, 198]),
            ([32, 32, 32], [116, 116, 116], [200, 200, 200]),
            ([33, 33, 33], [0, 0, 0], [117, 117, 117]),
            ([0, 38, 0], [0, 122, 0], [0, 206, 0]),
            ([0, 0, 180], [0, 0, 96], [0, 0, 255]),
        ] {
            let (d, l) = shades(rgb(color));
            assert_eq!((back(d), back(l)), (dark, light), "{color:?}");
        }
        // Double needs three pixels; groove's outer half takes the odd one.
        assert_eq!(bands("double", 10.0, [0.0; 4], 0, false).iter().map(|b| (b.0, b.1)).collect::<Vec<_>>(), [(0.0, 3.0), (7.0, 10.0)]);
        assert_eq!(bands("double", 2.0, [0.0; 4], 0, false).len(), 1);
        assert_eq!(bands("groove", 7.0, [0.0; 4], 0, false).iter().map(|b| (b.0, b.1)).collect::<Vec<_>>(), [(0.0, 4.0), (4.0, 7.0)]);
        let u = Units { font_size: 16.0, root_font_size: 16.0, viewport: (0.0, 0.0) };
        assert_eq!([line_width(Some("0.5px"), &u), line_width(Some("2.5px"), &u), line_width(Some("0.1875em"), &u)], [1.0, 2.0, 3.0]);
    }

    #[test]
    fn gradient_offsets() {
        let u = Units { font_size: 16.0, root_font_size: 16.0, viewport: (100.0, 100.0) };
        let stops: Vec<css::Stop> = ["red", "green 30%", "blue", "white"].iter().map(|c| css::Stop { color: css::color(&c[..c.find(' ').unwrap_or(c.len())]).unwrap(), at: c.find(' ').map(|i| css::length(&c[i + 1..]).unwrap()), hint: false }).collect();
        let at = offsets(&stops, 100.0, &u);
        assert_eq!(at.len(), 4);
        assert!((at[1] - 0.3).abs() < 1e-6 && (at[2] - 0.65).abs() < 1e-6 && at[3] == 1.0, "{at:?}");
    }

    #[test]
    fn color_filters_compose() {
        use crate::render::fold::compose;
        let id = color_matrix("brightness", 1.0).unwrap();
        let c = color_matrix("contrast", 2.0).unwrap();
        assert_eq!(compose(id, c), c);
        let half = compose(color_matrix("brightness", 0.5).unwrap(), color_matrix("brightness", 0.5).unwrap());
        assert!((half[0] - 0.25).abs() < 1e-9);
    }

    #[test]
    fn canvas_filters() {
        let steps = |v: &str| canvas_filter(v).map(|r| r.map(|e| serde_json::to_value(e).unwrap()));
        // Chromium drops these; the filter stays as it was.
        for v in ["blur(-1px)", "blur(abc)", "wobble(2)", "drop-shadow(1px 1px 2px 3px red)", "grayscale(-1)", ""] {
            assert!(steps(v).is_none(), "{v}");
        }
        assert_eq!(steps("none").unwrap().unwrap(), serde_json::json!([]));
        // Tables for brightness, matrices for the rest, a step each.
        let v = steps("brightness(1.3) saturate(2) blur(4px)").unwrap().unwrap();
        assert_eq!(v[0], serde_json::json!({ "k": "table", "rgb": { "type": "linear", "slope": 1.3f32, "intercept": 0.0 }, "alpha": null }));
        assert_eq!(v[1]["k"], "color");
        assert_eq!(v[2], serde_json::json!({ "k": "blur", "radius": 8.0 }));
        // What ngm can't draw is an error, at the draw.
        assert!(steps("url(#f)").unwrap().unwrap_err().contains("SVG <filter>"));
        assert!(steps("blur(1em)").unwrap().unwrap_err().contains("font"));
        assert!(steps("drop-shadow(2px 2px 4px)").unwrap().unwrap_err().contains("color"));
    }

    #[test]
    fn background_tiles() {
        let u = Units { font_size: 16.0, root_font_size: 16.0, viewport: (100.0, 100.0) };
        let none = (None, None, None);
        let pic = (Some(40.0), Some(20.0), Some(2.0));
        assert_eq!(tile_size("auto", none, 200.0, 100.0, &u), (200.0, 100.0));
        assert_eq!(tile_size("20px 10px", none, 200.0, 100.0, &u), (20.0, 10.0));
        assert_eq!(tile_size("50%", none, 200.0, 100.0, &u), (100.0, 100.0));
        assert_eq!(tile_size("50%", pic, 200.0, 100.0, &u), (100.0, 50.0));
        assert_eq!(tile_size("cover", pic, 200.0, 200.0, &u), (400.0, 200.0));
        assert_eq!(tile_size("auto", pic, 200.0, 200.0, &u), (40.0, 20.0));
        // An SVG file with proportions only is contained; with a width
        // only, as tall as the area.
        assert_eq!(tile_size("auto", (None, None, Some(4.0)), 200.0, 100.0, &u), (200.0, 50.0));
        assert_eq!(tile_size("auto", (Some(30.0), None, None), 200.0, 100.0, &u), (30.0, 100.0));
        assert_eq!(tile_size("auto 10px", (None, None, Some(4.0)), 200.0, 100.0, &u), (40.0, 10.0));
        assert_eq!(repeats("repeat-x"), (true, false));
        assert_eq!(repeats("no-repeat repeat"), (false, true));
        // A gradient 20 px square over 100 by 40: five by two copies.
        let image = css::image("radial-gradient(red, blue)").unwrap();
        let area = KRect::new(0.0, 0.0, 100.0, 40.0);
        let mut out = Vec::new();
        let mut picture = |_: &str| -> Result<Source, String> { unreachable!() };
        let mut text = crate::text::Text::default();
        background_image(&image, area, area, &[(0.0, 0.0); 4], &u, &mut out, &mut picture, &mut text, "20px 20px", "0 0", "repeat").unwrap();
        let Node::Group(g) = &out[0] else { panic!() };
        assert_eq!(g.children.len(), 10);
    }

    #[test]
    fn hints_bend_the_mix() {
        let (black, white) = ([0.0, 0.0, 0.0, 1.0], [1.0; 4]);
        let stops = [css::Stop { color: black, at: None, hint: false }, css::Stop { color: black, at: None, hint: true }, css::Stop { color: white, at: None, hint: false }];
        let out = hinted(&stops, &[0.0, 0.8, 1.0], None);
        assert_eq!(out.len(), 11);
        // Halfway at the hint, and still dark at the middle of the line.
        let at = |t: f64| out.iter().find(|s| (s.0 - t).abs() < 1e-9).unwrap().1[0];
        assert!((at(0.8) - 0.5).abs() < 1e-3);
        assert!(out.iter().all(|s| s.0 > 0.5 || s.1[0] < 0.15));
    }
}
