//! Inline SVG as drawing nodes: shapes, groups, transforms, the painting
//! attributes (inherited as SVG inherits them), and gradients defined in
//! the same SVG. What Chromium would draw and this doesn't (text, `<use>`,
//! clip paths, masks, filters, markers, patterns) stops the render.

use std::collections::HashMap;

use serde_json::Value;
use vello::kurbo::{Affine, BezPath, Circle, Ellipse, Line, ParamCurveArclen, Point, Rect, Shape};

use std::cell::{Cell, RefCell};

use super::css::{self, Rgba};
use super::{marker, DomNode, Element};
use crate::display::{Clip, Effect, Group, Morph, Node, Paint, Span, Style, TextNode, TextStroke, Transfer};
use crate::noise::{Blend, Lamp, Light, Made, Picture, Turbulence};
use crate::text::Text;

/// An SVG file, as its `<svg>` would be in the page: attributes as React
/// names them (`strokeWidth`, `className`, `xlinkHref`), `style`
/// attributes as declarations; with the text of its `<style>` elements,
/// its own style sheets.
#[derive(Debug)]
pub struct File {
    pub root: Element,
    pub sheets: Vec<String>,
}

const SVG_NS: &str = "http://www.w3.org/2000/svg";

/// An SVG file's text as a `File`; an error if it isn't SVG.
pub fn parse(text: &str) -> Result<File, String> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let doc = roxmltree::Document::parse_with_options(text, options).map_err(|e| format!("can't read it as SVG: {e}"))?;
    let root = doc.root_element();
    if root.tag_name().name() != "svg" || root.tag_name().namespace().is_some_and(|ns| ns != SVG_NS) {
        return Err(format!("can't read it as SVG: its root is <{}>", root.tag_name().name()));
    }
    let mut sheets = Vec::new();
    let root = file_element(root, &mut sheets);
    Ok(File { root, sheets })
}

/// `stroke-width` as React names it: `strokeWidth`.
pub(super) fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut up = false;
    for (i, c) in name.chars().enumerate() {
        if c == '-' {
            up = i > 0;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn file_element(n: roxmltree::Node, sheets: &mut Vec<String>) -> Element {
    let name = n.tag_name();
    // What isn't in SVG's namespace (an editor's metadata) is no SVG element.
    let t = if name.namespace().is_none_or(|ns| ns == SVG_NS) { name.name().to_string() } else { format!("ns:{}", name.name()) };
    let mut a = serde_json::Map::new();
    let mut s = serde_json::Map::new();
    for at in n.attributes() {
        let key = match (at.namespace(), at.name()) {
            (Some("http://www.w3.org/1999/xlink"), "href") => "xlinkHref".to_string(),
            (Some("http://www.w3.org/XML/1998/namespace"), "space") => "xmlSpace".to_string(),
            (Some(_), _) => continue,
            (None, "class") => "className".to_string(),
            (None, "style") => {
                for d in css::split(at.value(), ';') {
                    if let Some((k, v)) = d.split_once(':') {
                        let k = k.trim();
                        let key = if k.starts_with("--") { k.to_string() } else { camel(&k.to_ascii_lowercase()) };
                        s.insert(key, Value::String(v.trim().to_string()));
                    }
                }
                continue;
            }
            (None, n) if n.starts_with("data-") || n.starts_with("aria-") => n.to_string(),
            (None, n) => camel(n),
        };
        a.insert(key, Value::String(at.value().to_string()));
    }
    let mut c = Vec::new();
    for child in n.children() {
        if child.is_element() {
            match child.tag_name().name() {
                // A picture runs no scripts.
                "script" => continue,
                "style" => sheets.push(child.descendants().filter(|d| d.is_text()).filter_map(|d| d.text()).collect()),
                _ => {}
            }
            c.push(DomNode::Element(file_element(child, sheets)));
        } else if let Some(text) = child.text().filter(|_| child.is_text()) {
            c.push(DomNode::Text(text.to_string()));
        }
    }
    Element { t, s, a, c, v: None, k: None, i: None, pseudo: None }
}

impl File {
    /// Its natural width and height (absolute lengths in its `width` and
    /// `height`), and its proportions (its viewBox's, or else those), as
    /// Chromium has them for a picture.
    pub fn natural(&self) -> (Option<f64>, Option<f64>, Option<f64>) {
        let size = |k: &str| self.root.attr(k).and_then(|v| number(&v)).filter(|v| *v >= 0.0);
        let (w, h) = (size("width"), size("height"));
        let ratio = match (view_box(&self.root), w, h) {
            (Some(v), _, _) if v.2 > 0.0 && v.3 > 0.0 => Some(v.2 / v.3),
            (_, Some(w), Some(h)) if w > 0.0 && h > 0.0 => Some(w / h),
            _ => None,
        };
        (w, h, ratio)
    }
}

/// The size an `<svg>` has when CSS doesn't give it one.
pub fn natural_size(el: &Element) -> (f32, f32) {
    let num = |k: &str| el.attr(k).and_then(|v| v.trim_end_matches("px").parse::<f32>().ok());
    let vb = view_box(el);
    match (num("width"), num("height"), vb) {
        (Some(w), Some(h), _) => (w, h),
        (Some(w), None, Some(v)) if v.2 > 0.0 => (w, w * (v.3 / v.2) as f32),
        (None, Some(h), Some(v)) if v.3 > 0.0 => (h * (v.2 / v.3) as f32, h),
        (None, None, Some(v)) if v.2 > 0.0 => (300.0, 300.0 * (v.3 / v.2) as f32),
        _ => (300.0, 150.0),
    }
}

fn view_box(el: &Element) -> Option<(f64, f64, f64, f64)> {
    let v: Vec<f64> = el.attr("viewBox")?.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|p| p.parse().ok()).collect();
    (v.len() == 4).then(|| (v[0], v[1], v[2], v[3]))
}

/// Painting state, as SVG inherits it.
#[derive(Clone)]
struct Paints {
    fill: Option<String>,
    stroke: Option<String>,
    stroke_width: f64,
    fill_opacity: f64,
    stroke_opacity: f64,
    cap: Option<String>,
    join: Option<String>,
    dash: Option<Vec<f64>>,
    dash_offset: f64,
    even_odd: bool,
    miter: f64,
    /// `paint-order` puts the stroke under the fill.
    stroke_first: bool,
    /// Where `paint-order` puts the markers: before the fill and stroke
    /// (0), between them (1) or after (2).
    markers_at: usize,
    /// marker-start, marker-mid and marker-end: what each names.
    markers: [Option<String>; 3],
    /// `visibility` (inherited; a child can show itself again).
    visible: bool,
    color: Rgba,
    /// text-anchor and dominant-baseline, for text.
    anchor: String,
    baseline: String,
    /// xml:space="preserve" on a `<text>` or `<tspan>`, inherited: white
    /// space is kept, each tab and line break a space (Chromium's
    /// `white-space-collapse: preserve-spaces`).
    preserve: bool,
}

struct Gradient {
    linear: bool,
    /// x1 y1 x2 y2, or cx cy r fx fy.
    coords: Vec<f64>,
    user_space: bool,
    transform: Affine,
    stops: Vec<(f64, String)>,
}

/// Path data as a browser reads it: up to the first command that doesn't
/// read.
pub fn path_data(d: &str) -> BezPath {
    let parse = |s: &str| BezPath::from_svg(s).ok();
    parse(d)
        .or_else(|| {
            let starts = d.char_indices().filter(|(_, c)| c.is_ascii_alphabetic() && !matches!(c, 'e' | 'E')).map(|(i, _)| i);
            starts.collect::<Vec<_>>().into_iter().rev().find_map(|i| parse(&d[..i]))
        })
        .unwrap_or_default()
}

/// `paint-order`: whether the stroke goes under the fill, and where the
/// markers go among the two (0 before, 1 between, 2 after). None for a
/// value Chromium drops.
fn paint_order(v: &str) -> Option<(bool, usize)> {
    let words: Vec<&str> = v.split_whitespace().collect();
    if words == ["normal"] {
        return Some((false, 2));
    }
    let known = ["fill", "stroke", "markers"];
    if words.is_empty() || words.len() > 3 || words.iter().any(|w| !known.contains(w)) || (1..words.len()).any(|i| words[..i].contains(&words[i])) {
        return None;
    }
    // What isn't named follows, in the usual order.
    let order: Vec<&str> = words.iter().copied().chain(known.into_iter().filter(|k| !words.contains(k))).collect();
    let at = |w: &str| order.iter().position(|x| *x == w).unwrap();
    Some((at("stroke") < at("fill"), at("markers")))
}

/// A `<path>`'s data: its `d`, or CSS's `d: path("…")`.
fn d_of(el: &Element) -> Option<String> {
    let d = prop(el, "d")?;
    let inner = d.trim().strip_prefix("path(").and_then(|r| r.strip_suffix(')')).map(|r| r.trim().trim_matches(|c| c == '"' || c == '\'').to_string());
    Some(inner.unwrap_or(d))
}

/// `fillRule` as SVG writes it: `fill-rule`.
fn kebab(name: &str) -> String {
    name.chars().flat_map(|c| if c.is_ascii_uppercase() { vec!['-', c.to_ascii_lowercase()] } else { vec![c] }).collect()
}

/// SVG's properties that inherit.
const INHERITED: &[&str] = &[
    "fill", "stroke", "strokeWidth", "fillOpacity", "strokeOpacity", "strokeLinecap", "strokeLinejoin", "strokeDasharray",
    "strokeDashoffset", "strokeMiterlimit", "fillRule", "paintOrder", "color", "visibility", "clipRule", "textAnchor",
    "dominantBaseline", "marker", "markerStart", "markerMid", "markerEnd",
];

/// The element's property: from its style (style sheets and inline, as
/// cascaded), or else its attribute. On a property that inherits,
/// `inherit` and `unset` are the parent's: None.
fn prop(el: &Element, name: &str) -> Option<String> {
    let from_style = el.s.get(name).and_then(|v| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    from_style
        .or_else(|| el.attr(name))
        .filter(|v| !(INHERITED.contains(&name) && matches!(v.trim(), "inherit" | "unset" | "revert" | "revert-layer")))
}

/// A shape element's outline, in its own space, its lengths read by
/// `len`; None for what isn't one or has no area to draw (a rect with no
/// width).
fn outline(el: &Element, viewport: (f64, f64), len: &dyn Fn(&Element, &str, f64) -> Result<f64, String>) -> Result<Option<BezPath>, String> {
    let (vw, vh) = viewport;
    Ok(match el.t.as_str() {
        "path" => d_of(el).map(|d| path_data(&d)).filter(|p| !p.elements().is_empty()),
        "rect" => {
            let (x, y, w, h) = (len(el, "x", vw)?, len(el, "y", vh)?, len(el, "width", vw)?, len(el, "height", vh)?);
            // rx and ry: each the other when one is missing ("auto").
            let given = |k: &str, basis: f64| -> Result<Option<f64>, String> {
                Ok(match prop(el, k) {
                    Some(v) if v.trim() != "auto" => Some(len(el, k, basis)?).filter(|r| *r >= 0.0),
                    _ => None,
                })
            };
            let (rx, ry) = (given("rx", vw)?, given("ry", vh)?);
            let (rx, ry) = (rx.or(ry).unwrap_or(0.0).min(w / 2.0), ry.or(rx).unwrap_or(0.0).min(h / 2.0));
            (w > 0.0 && h > 0.0).then(|| {
                if rx <= 0.0 || ry <= 0.0 {
                    Rect::new(x, y, x + w, y + h).to_path(0.1)
                } else {
                    // As SVG says a rect's path goes, from the top
                    // edge's start: where its dashes start.
                    let (x1, y1) = (x + w, y + h);
                    let d = format!(
                        "M{} {y}H{}A{rx} {ry} 0 0 1 {x1} {}V{}A{rx} {ry} 0 0 1 {} {y1}H{}A{rx} {ry} 0 0 1 {x} {}V{}A{rx} {ry} 0 0 1 {} {y}Z",
                        x + rx, x1 - rx, y + ry, y1 - ry, x1 - rx, x + rx, y1 - ry, y + ry, x + rx
                    );
                    BezPath::from_svg(&d).expect("a rounded rect's path is well formed")
                }
            })
        }
        "circle" => {
            let r = len(el, "r", (vw.hypot(vh)) / 2f64.sqrt())?;
            (r > 0.0).then(|| Ok::<_, String>(Circle::new((len(el, "cx", vw)?, len(el, "cy", vh)?), r).to_path(0.1))).transpose()?
        }
        "ellipse" => {
            let (rx, ry) = (len(el, "rx", vw)?, len(el, "ry", vh)?);
            (rx > 0.0 && ry > 0.0).then(|| Ok::<_, String>(Ellipse::new((len(el, "cx", vw)?, len(el, "cy", vh)?), (rx, ry), 0.0).to_path(0.1))).transpose()?
        }
        "line" => Some(Line::new((len(el, "x1", vw)?, len(el, "y1", vh)?), (len(el, "x2", vw)?, len(el, "y2", vh)?)).to_path(0.1)),
        "polyline" | "polygon" => prop(el, "points").map(|pts| {
            let v: Vec<f64> = pts.split(|c: char| c == ',' || c.is_whitespace()).filter_map(|s| s.parse().ok()).collect();
            let mut path = BezPath::new();
            for (i, xy) in v.chunks_exact(2).enumerate() {
                if i == 0 {
                    path.move_to((xy[0], xy[1]));
                } else {
                    path.line_to((xy[0], xy[1]));
                }
            }
            if el.t == "polygon" {
                path.close_path();
            }
            path
        }),
        _ => None,
    })
}

/// What a ref's `getTotalLength()`, `getPointAtLength(at)` and
/// `getBBox()` give for a shape element, from its props as React has
/// them (`props`, JSON): `[length, x, y, box x, box y, box width, box
/// height]`, in its user units, its transform left out. A length given
/// as a percentage or in `em` depends on where the `<svg>` is laid out,
/// which a ref can't know yet: an error.
pub fn measure(tag: &str, props: &str, at: f64) -> Result<[f64; 7], String> {
    use vello::kurbo::ParamCurve;
    const ACCURACY: f64 = 1e-4;
    let Ok(Value::Object(mut a)) = serde_json::from_str::<Value>(props) else { return Err("a shape's props".into()) };
    let s = match a.remove("style") {
        Some(Value::Object(s)) => s,
        _ => serde_json::Map::new(),
    };
    let el = Element { t: tag.to_string(), s, a, c: Vec::new(), v: None, k: None, i: None, pseudo: None };
    let len = |el: &Element, name: &str, _: f64| -> Result<f64, String> {
        let Some(v) = prop(el, name) else { return Ok(0.0) };
        match number(&v) {
            Some(n) => Ok(n),
            None if v.trim().ends_with('%') || unread_length(&v) => Err(format!(
                "ngm can't measure <{tag}> with {}=\"{v}\" from JavaScript yet: that depends on where the <svg> is laid out; give it in user units",
                kebab(name)
            )),
            None => Ok(0.0),
        }
    };
    let Some(path) = outline(&el, (0.0, 0.0), &len)? else { return Ok([0.0; 7]) };
    let segments: Vec<_> = path.segments().collect();
    let lengths: Vec<f64> = segments.iter().map(|s| s.arclen(ACCURACY)).collect();
    let total: f64 = lengths.iter().sum();
    let mut left = if at.is_finite() { at.clamp(0.0, total) } else { 0.0 };
    let mut point = match path.elements().first() {
        Some(vello::kurbo::PathEl::MoveTo(p)) => *p,
        _ => vello::kurbo::Point::ZERO,
    };
    for (seg, l) in segments.iter().zip(&lengths) {
        if left <= *l {
            point = seg.eval(seg.inv_arclen(left, ACCURACY));
            break;
        }
        left -= l;
        point = seg.end();
    }
    let b = path.bounding_box();
    Ok([total, point.x, point.y, b.x0, b.y0, b.width(), b.height()])
}

/// A number in user units: plain, px, or an absolute unit (pt, pc, in,
/// cm, mm, Q). None for what isn't one (a percentage, em…).
fn number(v: &str) -> Option<f64> {
    let v = v.trim();
    // The unit starts at the first letter that isn't an exponent's `e`
    // (1.2e-16, as JavaScript writes a cosine that should be 0; not 1em).
    let b = v.as_bytes();
    let exponent = |i: usize| {
        matches!(b[i], b'e' | b'E') && i > 0 && {
            let digits = if matches!(b.get(i + 1), Some(b'+' | b'-')) { i + 2 } else { i + 1 };
            b.get(digits).is_some_and(u8::is_ascii_digit)
        }
    };
    let split = (0..b.len()).find(|&i| b[i].is_ascii_alphabetic() && !exponent(i)).unwrap_or(v.len());
    let (n, unit) = v.split_at(split);
    let n: f64 = n.trim().parse().ok()?;
    let k = match unit.trim().to_ascii_lowercase().as_str() {
        "" | "px" => 1.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "in" => 96.0,
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "q" => 96.0 / 101.6,
        _ => return None,
    };
    Some(n * k)
}

/// A length in user units, a percentage of `basis`: px and the absolute
/// units, em, rem, the viewport's units, calc(). None for what isn't one.
fn length(v: &str, basis: f64, u: &css::Units) -> Option<f64> {
    let v = v.trim();
    if let Some(n) = number(v) {
        return Some(n);
    }
    if let Some(p) = v.strip_suffix('%') {
        return p.trim().parse::<f64>().ok().map(|p| p / 100.0 * basis);
    }
    css::length(v).filter(|l| !matches!(l, css::Length::Auto)).and_then(|l| l.px(u, basis as f32)).map(f64::from)
}

/// Whether `v` reads as a length to Chromium but not to `length`: one
/// that must stop the render rather than count as 0.
fn unread_length(v: &str) -> bool {
    let v = v.trim();
    v.trim_start_matches(['-', '+', '.']).starts_with(|c: char| c.is_ascii_digit()) && v.ends_with(|c: char| c.is_ascii_alphabetic())
}

/// An angle in degrees: plain (the attribute's), or with a CSS unit.
fn degrees(v: &str) -> Option<f64> {
    let v = v.trim();
    for (unit, k) in [("deg", 1.0), ("grad", 0.9), ("rad", 180.0 / std::f64::consts::PI), ("turn", 360.0)] {
        if let Some(n) = v.strip_suffix(unit) {
            return n.trim().parse::<f64>().ok().map(|n| n * k);
        }
    }
    v.parse().ok()
}

/// A transform: the attribute's (unitless degrees, rotation about a point)
/// or CSS's on an SVG element (with units). One ngm can't read is an error.
fn transform(v: &str) -> Result<Affine, String> {
    let mut m = Affine::IDENTITY;
    let mut rest = v.trim();
    let bad = || format!("ngm can't do transform=\"{v}\" on an SVG element yet");
    if rest == "none" {
        return Ok(m);
    }
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let Some(close) = rest[open..].find(')') else { return Err(bad()) };
        let raw: Vec<&str> = rest[open + 1..open + close].split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
        let angle = matches!(name, "rotate" | "rotateZ" | "skewX" | "skewY" | "skew");
        let args: Vec<f64> = raw
            .iter()
            .enumerate()
            .map(|(i, p)| if angle && (i == 0 || name == "skew") { degrees(p) } else { number(p) })
            .collect::<Option<_>>()
            .ok_or_else(bad)?;
        let a = |i: usize| args.get(i).copied().unwrap_or(0.0);
        m *= match (name, args.len()) {
            ("translate", 1 | 2) => Affine::translate((a(0), a(1))),
            ("translateX", 1) => Affine::translate((a(0), 0.0)),
            ("translateY", 1) => Affine::translate((0.0, a(0))),
            ("scale", 1 | 2) => Affine::scale_non_uniform(a(0), args.get(1).copied().unwrap_or(a(0))),
            ("scaleX", 1) => Affine::scale_non_uniform(a(0), 1.0),
            ("scaleY", 1) => Affine::scale_non_uniform(1.0, a(0)),
            ("rotate", 3) => Affine::rotate_about(a(0).to_radians(), Point::new(a(1), a(2))),
            ("rotate" | "rotateZ", 1) => Affine::rotate(a(0).to_radians()),
            ("skewX", 1) => Affine::skew(a(0).to_radians().tan(), 0.0),
            ("skewY", 1) => Affine::skew(0.0, a(0).to_radians().tan()),
            ("skew", 1 | 2) => Affine::skew(a(0).to_radians().tan(), a(1).to_radians().tan()),
            ("matrix", 6) => Affine::new([a(0), a(1), a(2), a(3), a(4), a(5)]),
            _ => return Err(bad()),
        };
        rest = &rest[open + close + 1..];
    }
    if !rest.trim().trim_matches(',').trim().is_empty() {
        return Err(bad());
    }
    Ok(m)
}

/// How much a shape's dashes and their offset are scaled by `pathLength`
/// (how long its author says the path is), as Blink has it
/// (`SVGGeometryElement::PathLengthScaleFactor`): the path's real length
/// over the one given, all its subpaths added up; 1 for a negative length
/// or a path of no length, and 0 for a length of 0, which leaves no dashes.
fn dash_scale(el: &Element, path: &BezPath) -> f64 {
    let Some(given) = el.attr("pathLength").and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v >= 0.0) else { return 1.0 };
    if given == 0.0 {
        return 0.0;
    }
    let length: f64 = path.segments().map(|s| s.arclen(1e-3)).sum();
    if length > 0.0 { length / given } else { 1.0 }
}

/// Every element with an id, by id: what `url(#…)` and `href` name.
fn collect_ids<'e>(nodes: &'e [DomNode], out: &mut HashMap<String, &'e Element>) {
    for n in nodes {
        let DomNode::Element(el) = n else { continue };
        if let Some(id) = el.attr("id") {
            out.entry(id).or_insert(el);
        }
        collect_ids(&el.c, out);
    }
}

/// What `href` (or `xlink:href`) names, without its `#`.
fn href(el: &Element) -> Option<String> {
    el.attr("href").or_else(|| el.attr("xlinkHref")).or_else(|| el.attr("xlink:href")).and_then(|h| h.trim().strip_prefix('#').map(str::to_string))
}

fn collect_gradients(ids: &HashMap<String, &Element>, out: &mut HashMap<String, Gradient>) -> Result<(), String> {
    for (id, el) in ids {
        if matches!(el.t.as_str(), "linearGradient" | "radialGradient") {
            out.insert(id.clone(), gradient_of(el, &|h| ids.get(h).copied())?);
        }
    }
    Ok(())
}

/// A `<linearGradient>` or `<radialGradient>`, what it doesn't give taken
/// from those its href names (`find` looks them up).
fn gradient_of<'e>(el: &'e Element, find: &dyn Fn(&str) -> Option<&'e Element>) -> Result<Gradient, String> {
    {
        let linear = el.t == "linearGradient";
        {
            // Attributes and stops it doesn't give come from the gradient its
            // href names (and that one's), as SVG has it.
            let mut chain = vec![el];
            while let Some(next) = href(chain[chain.len() - 1]).and_then(|h| find(&h)).filter(|n| matches!(n.t.as_str(), "linearGradient" | "radialGradient")) {
                if chain.iter().any(|c| std::ptr::eq(*c, next)) || chain.len() > 16 {
                    break;
                }
                chain.push(next);
            }
            let attr = |k: &str| chain.iter().find_map(|e| prop(e, k));
            let user_space = attr("gradientUnits").as_deref() == Some("userSpaceOnUse");
            if let Some(s) = attr("spreadMethod").filter(|s| s != "pad") {
                return Err(format!("ngm can't do spreadMethod=\"{s}\" on a gradient in an <svg> yet"));
            }
            let coord = |k: &str, d: f64| -> f64 {
                match attr(k) {
                    Some(v) if v.trim().ends_with('%') => v.trim().trim_end_matches('%').parse::<f64>().unwrap_or(0.0) / 100.0,
                    Some(v) => number(&v).unwrap_or(d),
                    None => d,
                }
            };
            let coords = if linear {
                vec![coord("x1", 0.0), coord("y1", 0.0), coord("x2", 1.0), coord("y2", 0.0)]
            } else {
                let (cx, cy) = (coord("cx", 0.5), coord("cy", 0.5));
                if attr("fr").is_some_and(|v| number(&v).is_none_or(|n| n != 0.0)) {
                    return Err("ngm can't do fr on a radial gradient in an <svg> yet".into());
                }
                vec![cx, cy, coord("r", 0.5), coord("fx", cx), coord("fy", cy)]
            };
            let owner = chain.iter().find(|e| e.c.iter().any(|c| matches!(c, DomNode::Element(s) if s.t == "stop"))).copied().unwrap_or(el);
            let mut stops = Vec::new();
            for s in &owner.c {
                let DomNode::Element(stop) = s else { continue };
                if stop.t != "stop" {
                    continue;
                }
                let offset = prop(stop, "offset").map_or(0.0, |v| match v.trim().strip_suffix('%') {
                    Some(p) => p.parse::<f64>().unwrap_or(0.0) / 100.0,
                    None => v.trim().parse().unwrap_or(0.0),
                });
                let mut c = prop(stop, "stopColor").and_then(|v| css::color(&v)).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                c[3] *= prop(stop, "stopOpacity").and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.0);
                // Offsets never go back.
                let offset = stops.last().map_or(offset, |l: &(f64, String)| offset.max(l.0));
                stops.push((offset.clamp(0.0, 1.0), css::hex(c)));
            }
            let transform = match attr("gradientTransform") {
                Some(v) => transform(&v)?,
                None => Affine::IDENTITY,
            };
            Ok(Gradient { linear, coords, user_space, transform, stops })
        }
    }
}

/// Where an element of the page's `<svg>`s is, for `url(#id)` and `<use>`
/// in another: Chromium looks an id up in the whole document.
#[derive(Clone, Copy)]
pub enum Home<'d> {
    /// In an `<svg>` that is shown: the element is its styled copy's
    /// (`Builder::svg_styled`), and that `<svg>` is `svg`, with its color
    /// and declarations, which masks and patterns paint from.
    Shown { svg: &'d Element, color: Rgba, style: &'d super::style::HashMap<String, String> },
    /// In one that isn't (`display: none`, or inside something that is):
    /// the element as written, with no style.
    Hidden,
}

/// The elements with an id in the page's `<svg>`s, the first of each in
/// the document (as `getElementById` finds it).
#[derive(Default)]
pub struct Defs<'d> {
    pub by_id: HashMap<String, (&'d Element, Home<'d>)>,
}

/// What an id names, from an `<svg>` being drawn.
enum Found<'e> {
    /// In this `<svg>` (its copy being drawn).
    Own(&'e Element),
    /// In another that is shown.
    Shown(&'e Element),
    /// In one that isn't.
    Hidden(&'e Element),
    Nothing,
}

struct Lower<'e, 't> {
    gradients: HashMap<String, Gradient>,
    ids: HashMap<String, &'e Element>,
    /// What em, rem and the viewport's units are: the `<svg>`'s.
    units: css::Units,
    /// Lays text out.
    text: RefCell<&'t mut Text>,
    /// The `<svg>`'s painting properties: where a `<mask>`'s content
    /// inherits from.
    root: Paints,
    /// How many `<use>`s and markers deep drawing is.
    depth: Cell<u32>,
    /// What `context-fill` and `context-stroke` are: the fill and stroke
    /// of the shape a marker is drawn on, or of the `<use>` drawing.
    context: RefCell<Option<(Option<String>, Option<String>)>>,
    /// The `<svg>`'s own box, in its user units: its bounding box for what
    /// is in bounding-box units on it (a filter, clip path or mask). Taken
    /// by the first element drawn, which is the `<svg>`.
    outer: Cell<Option<Rect>>,
    /// A filter being read is from an `<svg>` that isn't shown: its
    /// elements have no style in Chromium, only attributes.
    unstyled: Cell<bool>,
    /// Whether the last primitive of the last filter read works in linear
    /// light (None: it had none): the space a CSS filter list goes on in.
    last_linear: Cell<Option<bool>>,
    /// The page's other `<svg>`s' elements, and this one's copy among them.
    defs: &'e Defs<'e>,
    svg: *const Element,
    /// From the space an element is drawn in to the `<svg>`'s (its
    /// viewBox's fit too), translation left out: where a
    /// `vector-effect="non-scaling-stroke"` is stroked. Kept only when
    /// one is (`fixed`).
    ctm: Cell<Affine>,
    fixed: bool,
    /// Text is only measured (getComputedTextLength()): its paint isn't read.
    measuring: bool,
}

/// Whether `el` or anything in it has a non-scaling stroke.
fn has_fixed_strokes(el: &Element) -> bool {
    prop(el, "vectorEffect").is_some_and(|v| v.trim() == "non-scaling-stroke") || el.c.iter().any(|c| matches!(c, DomNode::Element(c) if has_fixed_strokes(c)))
}

/// `a` without its translation.
fn linear(a: Affine) -> Affine {
    let [a, b, c, d, ..] = a.as_coeffs();
    Affine::new([a, b, c, d, 0.0, 0.0])
}

/// The font a text element has, as cascaded (`Builder::svg_styled` puts
/// it in `ngm:font`).
struct Font {
    family: String,
    size: f32,
    weight: f32,
    italic: bool,
    stretch: f32,
    letter_spacing: f32,
    word_spacing: f32,
    transform: String,
    /// OpenType features and variation settings, as a span has them
    /// (`Computed::features`, `variations`): tabular figures in a chart's
    /// numbers.
    features: Option<String>,
    variations: Option<String>,
}

impl Font {
    fn of(el: &Element) -> Result<Font, String> {
        let f = el.s.get("ngm:font").ok_or_else(|| format!("<{}> has no font", el.t))?;
        let num = |k: &str| f.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let text = |k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
        Ok(Font {
            family: text("family"),
            size: num("size"),
            weight: num("weight"),
            italic: f.get("italic").and_then(Value::as_bool).unwrap_or(false),
            stretch: f.get("stretch").and_then(Value::as_f64).map_or(1.0, |s| s as f32),
            letter_spacing: num("letterSpacing"),
            word_spacing: num("wordSpacing"),
            transform: text("transform"),
            features: f.get("features").and_then(Value::as_str).map(str::to_string),
            variations: f.get("variations").and_then(Value::as_str).map(str::to_string),
        })
    }
}

/// What a text element can't have yet: an error, as it would be drawn
/// differently.
fn text_checks(el: &Element) -> Result<(), String> {
    const FINE: &[(&str, &[&str])] = &[
        ("textDecoration", &["none"]),
        ("textDecorationLine", &["none"]),
        ("writingMode", &["horizontal-tb", "lr", "lr-tb", "rl", "rl-tb"]),
        ("direction", &["ltr"]),
        ("baselineShift", &["0", "0px", "baseline"]),
        ("alignmentBaseline", &["auto", "baseline"]),
        ("textShadow", &["none"]),
        ("whiteSpace", &["normal", "nowrap"]),
        ("whiteSpaceCollapse", &["collapse"]),
    ];
    for (key, fine) in FINE {
        if let Some(v) = prop(el, key).filter(|v| !fine.contains(&v.trim()) && !matches!(v.trim(), "initial" | "unset" | "inherit")) {
            return Err(format!("ngm can't do {}: {v} on SVG text yet", kebab(key)));
        }
    }
    Ok(())
}

/// A single length of a text's position attribute (x, y, dx, dy) in user
/// units, em being the text's own; a list of them can't be done yet.
fn position(el: &Element, name: &str, basis: f64, u: &css::Units) -> Result<f64, String> {
    let Some(v) = prop(el, name) else { return Ok(0.0) };
    let parts: Vec<&str> = v.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
    match parts.as_slice() {
        [] => Ok(0.0),
        [one] => match length(one, basis, u) {
            Some(n) => Ok(n),
            None if unread_length(one) => Err(format!("ngm can't do {name}=\"{v}\" on <{}> yet", el.t)),
            None => Ok(0.0),
        },
        _ => Err(format!("ngm can't place each character of a <{}> on its own ({name}=\"{v}\") yet", el.t)),
    }
}

/// A run of a `<text>`'s spans laid out together: its first character
/// is placed by the attributes a `<text>` or `<tspan>` gives it (x and y
/// where it is, dx and dy moving it from where it would be), the rest
/// follow on from it.
struct Piece {
    spans: Vec<Span>,
    x: Option<f64>,
    y: Option<f64>,
    dx: f64,
    dy: f64,
    /// The text-anchor of the element its first character is in.
    anchor: String,
}

impl Piece {
    fn empty(&self) -> bool {
        self.spans.iter().all(|s| s.text.is_empty())
    }
}

/// Where a `<tspan>` places its first character: x, y, dx and dy, each
/// None if not given.
fn placement(el: &Element, viewport: (f64, f64), u: &css::Units) -> Result<[Option<f64>; 4], String> {
    let mut out = [None; 4];
    for (i, (name, basis)) in [("x", viewport.0), ("y", viewport.1), ("dx", viewport.0), ("dy", viewport.1)].into_iter().enumerate() {
        if prop(el, name).is_some() {
            out[i] = Some(position(el, name, basis, u)?);
        }
    }
    Ok(out)
}

impl<'e> Lower<'e, '_> {
    /// Property `name` of `el` as a length, a percentage of `basis`; 0 if
    /// not given or not a length (as Chromium reads a bad attribute).
    fn len(&self, el: &Element, name: &str, basis: f64) -> Result<f64, String> {
        let Some(v) = prop(el, name) else { return Ok(0.0) };
        match length(&v, basis, &self.units) {
            Some(n) => Ok(n),
            None if unread_length(&v) => Err(format!("ngm can't do {}=\"{v}\" on <{}> yet", kebab(name), el.t)),
            None => Ok(0.0),
        }
    }

    /// A fill or stroke value as a paint for a shape with bounding box
    /// `bbox`, and the space it is in when that isn't the shape's: a
    /// radial gradient's circle that is an ellipse on the shape.
    fn paint(&self, value: &str, opacity: f64, color: Rgba, bbox: Rect) -> Result<Option<(Paint, Option<Affine>)>, String> {
        let value = value.trim();
        if value == "none" || value.is_empty() {
            return Ok(None);
        }
        if let Some(rest) = value.strip_prefix("url(") {
            let Some((id, fallback)) = rest.split_once(')') else { return Ok(None) };
            let id = id.trim().trim_matches(|c| c == '"' || c == '\'').trim_start_matches('#');
            let cant = |el: &Element| -> String {
                if el.t == "pattern" {
                    return "ngm can't stroke with a <pattern>, or fill text with one, yet (it fills shapes)".into();
                }
                format!("ngm can't fill or stroke with a <{}> in an <svg> yet", el.t)
            };
            let other;
            let g = match self.find(id) {
                Found::Own(el) => self.gradients.get(id).ok_or_else(|| cant(el))?,
                Found::Shown(el) if matches!(el.t.as_str(), "linearGradient" | "radialGradient") => {
                    other = gradient_of(el, &|h| match self.find(h) {
                        Found::Own(e) | Found::Shown(e) => Some(e),
                        _ => None,
                    })?;
                    &other
                }
                Found::Shown(el) => return Err(cant(el)),
                // Nothing of that name, or in an <svg> that isn't shown
                // (measured: Chromium paints none from there): the
                // fallback, or nothing.
                Found::Hidden(_) | Found::Nothing => return if fallback.trim().is_empty() { Ok(None) } else { self.paint(fallback, opacity, color, bbox) },
            };
            // A gradient on a shape with no width or height paints nothing
            // (bounding-box units).
            if !g.user_space && (bbox.width() <= 0.0 || bbox.height() <= 0.0) {
                return Ok(None);
            }
            // Bounding-box units map 0..1 onto the shape's box.
            let to_user = if g.user_space { g.transform } else { Affine::new([bbox.width(), 0.0, 0.0, bbox.height(), bbox.x0, bbox.y0]) * g.transform };
            let stops: Vec<(f64, String)> = g.stops.iter().map(|(o, c)| (*o, fade(c, opacity))).collect();
            if stops.is_empty() {
                return Ok(None);
            }
            if stops.len() == 1 {
                return Ok(Some((Paint::Color(stops[0].1.clone()), None)));
            }
            // A circle is round in the gradient's own space: where the
            // transform to the shape's space doesn't keep angles (a box that
            // isn't square, in bounding-box units), it is drawn in that space.
            let k = to_user.as_coeffs();
            let conformal = (k[0] - k[3]).abs() < 1e-9 && (k[1] + k[2]).abs() < 1e-9 || (k[0] + k[3]).abs() < 1e-9 && (k[1] - k[2]).abs() < 1e-9;
            let (space, to) = if conformal { (None, to_user) } else { (Some(to_user), Affine::IDENTITY) };
            return Ok(Some(if g.linear {
                // Its lines of one color are straight across its vector in
                // its own space, so not across it in the shape's when the
                // transform doesn't keep angles. It is still a linear
                // gradient there: from where its start goes, along how its
                // position grows in the shape's space.
                let (a, b) = (Point::new(g.coords[0], g.coords[1]), Point::new(g.coords[2], g.coords[3]));
                let d = b - a;
                let det = k[0] * k[3] - k[1] * k[2];
                if det.abs() < 1e-12 || d.hypot2() < 1e-18 {
                    // Nowhere for it to go: its last color (SVG has that for a vector of no length).
                    let last = stops.last().map(|s| s.1.clone()).unwrap();
                    return Ok(Some((Paint::Color(last), None)));
                }
                let n = vello::kurbo::Vec2::new(k[3] * d.x - k[1] * d.y, -k[2] * d.x + k[0] * d.y) / (det * d.hypot2());
                let p0 = to_user * a;
                let p1 = p0 + n / n.hypot2();
                (Paint::Linear { linear: [p0.x, p0.y, p1.x, p1.y], stops, repeat: false, straight: false }, None)
            } else {
                let (c, f) = (Point::new(g.coords[0], g.coords[1]), Point::new(g.coords[3], g.coords[4]));
                let round = space.is_none();
                let (c, f) = (to * c, to * f);
                let r = g.coords[2] * if round { k[0].hypot(k[1]) } else { 1.0 };
                let paint = if (c - f).hypot() > 1e-9 {
                    // A focal point: from it (radius 0) out to the circle.
                    Paint::Conical { conical: [f.x, f.y, 0.0, c.x, c.y, r], stops, straight: false }
                } else {
                    Paint::Radial { radial: [c.x, c.y, r], stops, inner: 0.0, repeat: false, straight: false }
                };
                (paint, space)
            }));
        }
        let Some(mut c) = (if value.eq_ignore_ascii_case("currentcolor") { Some(color) } else { css::color(value) }) else { return Ok(None) };
        c[3] *= opacity as f32;
        Ok(Some((Paint::Color(css::hex(c)), None)))
    }

    /// The shape's style, and the space its fill is in when that isn't the
    /// shape's (`paint`).
    fn style(&self, p: &Paints, bbox: Rect) -> Result<(Style, Option<Affine>), String> {
        let (fill, space) = match p.fill.as_deref() {
            Some(f) => self.paint(f, p.fill_opacity, p.color, bbox)?.map_or((None, None), |(paint, space)| (Some(paint), space)),
            None => (None, None),
        };
        let stroke = match p.stroke.as_deref() {
            Some(s) => match self.paint(s, p.stroke_opacity, p.color, bbox)? {
                Some((_, Some(_))) => return Err("ngm can't stroke with a radial gradient stretched over the shape (in bounding-box units, on a shape that isn't square) yet".into()),

                other => other.map(|(paint, _)| paint),
            },
            None => None,
        };
        Ok((Style {
            fill,
            stroke,
            stroke_width: p.stroke_width,
            opacity: 1.0,
            cap: p.cap.clone(),
            join: p.join.clone(),
            miter: Some(p.miter),
            dash: p.dash.clone(),
            dash_offset: p.dash_offset,
            even_odd: p.even_odd,
            blur: 0.0,
        }, space))
    }

    /// `el` drawn into `out`; an error names the element.
    fn element(&self, el: &Element, inherited: &Paints, viewport: (f64, f64), out: &mut Vec<Node>) -> Result<(), String> {
        self.draw(el, inherited, viewport, out).map_err(|e| if e.contains(", on <") { e } else { format!("{e}, on {}", super::describe(el)) })
    }

    /// What `id` names: the first element of that id in the page (in
    /// this `<svg>`, or another), else in this one.
    fn find(&self, id: &str) -> Found<'e> {
        match self.defs.by_id.get(id) {
            Some((el, Home::Shown { svg, .. })) if !std::ptr::eq(*svg, self.svg) => Found::Shown(el),
            Some((el, Home::Hidden)) => Found::Hidden(el),
            _ => self.ids.get(id).copied().map_or(Found::Nothing, Found::Own),
        }
    }

    /// Where a mask's or pattern's content inherits from: this `<svg>`'s
    /// properties, or for one in another `<svg>`, that one's.
    fn base_of(&self, el: &Element, viewport: (f64, f64)) -> Result<Paints, String> {
        if let Some((found, Home::Shown { svg, color, style })) = el.attr("id").and_then(|id| self.defs.by_id.get(&id)) {
            if std::ptr::eq(*found, el) && !std::ptr::eq(*svg, self.svg) {
                return self.paints(&rooted(svg, style), &initial(*color), viewport);
            }
        }
        Ok(self.root.clone())
    }

    /// Whether `el` is in an `<svg>` of the page that isn't shown.
    fn hidden(&self, el: &Element) -> bool {
        el.attr("id").and_then(|id| self.defs.by_id.get(&id)).is_some_and(|(found, home)| std::ptr::eq(*found, el) && matches!(home, Home::Hidden))
    }

    /// A fill or stroke as given: `context-fill` and `context-stroke` are
    /// what the shape a marker is on, or the `<use>` drawing, has (none
    /// outside them).
    fn context_paint(&self, v: String) -> Result<String, String> {
        let which = match v.trim() {
            "context-fill" => 0,
            "context-stroke" => 1,
            _ => return Ok(v),
        };
        let given = self.context.borrow().as_ref().and_then(|c| if which == 0 { c.0.clone() } else { c.1.clone() });
        match given {
            Some(g) if g.trim().starts_with("url(") => Err(format!("ngm can't paint {} with a gradient or pattern yet", v.trim())),
            Some(g) => Ok(g),
            None => Ok("none".into()),
        }
    }

    /// `el`'s painting properties, inheriting the rest.
    fn paints(&self, el: &Element, inherited: &Paints, viewport: (f64, f64)) -> Result<Paints, String> {
        let mut p = inherited.clone();
        if let Some(v) = prop(el, "visibility") {
            p.visible = !matches!(v.trim(), "hidden" | "collapse");
        }
        if let Some(v) = prop(el, "color").and_then(|v| css::color(&v)) {
            p.color = v;
        }
        if let Some(v) = prop(el, "fill") {
            p.fill = Some(if v.trim() == "initial" { "black".into() } else { self.context_paint(v)? });
        }
        if let Some(v) = prop(el, "stroke") {
            p.stroke = Some(if v.trim() == "initial" { "none".into() } else { self.context_paint(v)? });
        }
        // Percentages of the viewport's diagonal over √2.
        let diagonal = viewport.0.hypot(viewport.1) / 2f64.sqrt();
        if let Some(v) = prop(el, "strokeWidth") {
            match length(&v, diagonal, &self.units) {
                Some(w) if w >= 0.0 => p.stroke_width = w,
                None if unread_length(&v) => return Err(format!("ngm can't do stroke-width=\"{v}\" on <{}> yet", el.t)),
                _ => {}
            }
        }
        if let Some(v) = prop(el, "fillOpacity").and_then(|v| v.parse().ok()) {
            p.fill_opacity = v;
        }
        if let Some(v) = prop(el, "strokeOpacity").and_then(|v| v.parse().ok()) {
            p.stroke_opacity = v;
        }
        if let Some(v) = prop(el, "strokeLinecap") {
            p.cap = Some(v);
        }
        if let Some(v) = prop(el, "strokeLinejoin") {
            p.join = Some(v);
        }
        if let Some(v) = prop(el, "strokeDasharray") {
            let parts: Vec<&str> = v.split(|c: char| c == ',' || c.is_whitespace()).filter(|p| !p.is_empty()).collect();
            let d: Option<Vec<f64>> = parts.iter().map(|p| length(p, diagonal, &self.units)).collect();
            p.dash = match d {
                _ if v.trim() == "none" => None,
                // One it can't read, or with a negative length: none.
                Some(d) if !d.is_empty() && d.iter().all(|x| *x >= 0.0) && d.iter().any(|x| *x > 0.0) => {
                    Some(if d.len() % 2 == 1 { [d.clone(), d].concat() } else { d })
                }
                None if parts.iter().any(|p| unread_length(p) && length(p, diagonal, &self.units).is_none()) => {
                    return Err(format!("ngm can't do stroke-dasharray=\"{v}\" on <{}> yet", el.t));
                }
                _ => None,
            };
        }
        if let Some(v) = prop(el, "strokeDashoffset") {
            match length(&v, diagonal, &self.units) {
                Some(o) => p.dash_offset = o,
                None if unread_length(&v) => return Err(format!("ngm can't do stroke-dashoffset=\"{v}\" on <{}> yet", el.t)),
                None => {}
            }
        }
        if let Some(v) = prop(el, "fillRule") {
            p.even_odd = v == "evenodd";
        }
        if let Some(v) = prop(el, "strokeMiterlimit").and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| *v >= 1.0) {
            p.miter = v;
        }
        if let Some((stroke_first, markers_at)) = prop(el, "paintOrder").as_deref().and_then(paint_order) {
            (p.stroke_first, p.markers_at) = (stroke_first, markers_at);
        }
        // Markers: the `marker` shorthand is CSS's alone (as an attribute
        // it is nothing), so it is under what the style gives each, over
        // what an attribute gives.
        let shorthand = el.s.get("marker").and_then(Value::as_str).filter(|v| !matches!(v.trim(), "inherit" | "unset" | "revert" | "revert-layer"));
        for (i, key) in ["markerStart", "markerMid", "markerEnd"].into_iter().enumerate() {
            let styled = el.s.get(key).and_then(Value::as_str).map(str::to_string);
            let v = match (styled, shorthand) {
                (Some(v), _) => Some(v),
                (None, Some(m)) => Some(m.to_string()),
                (None, None) => el.attr(key),
            };
            if let Some(v) = v.filter(|v| !matches!(v.trim(), "inherit" | "unset" | "revert" | "revert-layer")) {
                p.markers[i] = Some(v.trim().to_string()).filter(|v| v.starts_with("url("));
            }
        }
        if let Some(v) = prop(el, "textAnchor") {
            p.anchor = v.trim().to_string();
        }
        if let Some(v) = prop(el, "dominantBaseline") {
            p.baseline = v.trim().to_string();
        }
        // Only text's own elements take it (Blink's presentation attribute
        // of SVGTextContentElement), which their children inherit.
        if matches!(el.t.as_str(), "text" | "tspan" | "textPath") {
            match el.attr("xmlSpace").or_else(|| el.attr("xml:space")).as_deref().map(str::trim) {
                Some("preserve") => p.preserve = true,
                Some("default") => p.preserve = false,
                _ => {}
            }
        }
        Ok(p)
    }

    /// A `<text>`: its text and its `<tspan>`s' as one line, on its
    /// baseline at x and y (moved by `dominant-baseline`), anchored as
    /// `text-anchor` says. Gives the box it covers.
    fn text(&self, el: &Element, p: &Paints, viewport: (f64, f64), out: &mut Vec<Node>) -> Result<Option<Rect>, String> {
        for key in ["textLength", "lengthAdjust", "rotate"] {
            if let Some(v) = el.attr(key) {
                return Err(format!("ngm can't do {}=\"{v}\" on <text> yet", kebab(key)));
            }
        }
        text_checks(el)?;
        let font = Font::of(el)?;
        let u = css::Units { font_size: font.size, ..self.units };
        let (vw, vh) = viewport;
        let x = position(el, "x", vw, &u)?;
        let y = position(el, "y", vh, &u)?;
        let (dx, dy) = (position(el, "dx", vw, &u)?, position(el, "dy", vh, &u)?);
        let mut pieces = vec![Piece { spans: Vec::new(), x: Some(x), y: Some(y), dx, dy, anchor: p.anchor.clone() }];
        let mut space = true;
        self.spans(el, p, &font, viewport, &mut pieces, &mut space)?;
        pieces.retain(|piece| !piece.empty());
        // White space at the end goes too, unless it is kept (`space`: the
        // last character was a space that collapses).
        if let Some(last) = pieces.last_mut().and_then(|piece| piece.spans.iter_mut().rev().find(|s| !s.text.is_empty()))
            && last.text.ends_with(' ')
            && space
        {
            last.text.pop();
        }
        pieces.retain(|piece| !piece.empty());
        if pieces.is_empty() {
            return Ok(None);
        }
        let node = TextNode {
            text: String::new(),
            stretch: Some(font.stretch),
            x: 0.0,
            y: 0.0,
            size: font.size,
            weight: font.weight,
            font: Some(font.family.clone()),
            color: None,
            align: Some("left".into()),
            max_width: None,
            letter_spacing: font.letter_spacing,
            line_height: None,
            leading: None,
            italic: font.italic,
            opacity: 1.0,
            blurred: false,
            spans: Vec::new(),
            clamp: None,
            ellipsis: None,
            indent: None,
            wrap: Default::default(),
            inlines: Vec::new(),
            upright: None,
            words: false,
            around: Vec::new(),
        };
        let mut text = self.text.borrow_mut();
        // dominant-baseline, from the text's own font, as Chromium places it
        // (measured): from its ascent and descent, rounded, and x-height.
        let shift = if matches!(p.baseline.as_str(), "middle" | "central" | "hanging" | "mathematical" | "text-before-edge" | "text-after-edge" | "ideographic") {
            let probe = TextNode { text: "x".into(), spans: Vec::new(), align: None, ..node.clone() };
            let (ascent, descent, x_height) = text.font_metrics(&probe).ok_or_else(|| format!("no font for {}", font.family))?;
            let (a, d) = (ascent.round(), descent.round());
            match p.baseline.as_str() {
                "middle" => x_height.ok_or_else(|| format!("ngm can't find the x-height of {} for dominant-baseline: middle", font.family))? / 2.0,
                "central" => (a - d) / 2.0,
                "hanging" => 0.8 * a,
                "mathematical" => a / 2.0,
                "text-before-edge" => a,
                _ => -d,
            }
        } else {
            // auto, alphabetic, and what Chromium drops.
            0.0
        };
        // Each piece where its attributes put it, or on from the one
        // before; then each chunk (from a piece placed by x or y to the
        // next) moved by its anchor, as SVG 2 lays text out.
        let mut placed = Vec::new();
        let (mut cx, mut cy) = (0.0, 0.0);
        for piece in pieces {
            let node = TextNode { spans: piece.spans, ..node.clone() };
            let Some((first, _)) = text.baselines(&node) else { continue };
            let advance = text.advance(&node);
            let (px, py) = (piece.x.unwrap_or(cx) + piece.dx, piece.y.unwrap_or(cy) + piece.dy);
            (cx, cy) = (px + advance, py);
            let chunk = placed.is_empty() || piece.x.is_some() || piece.y.is_some();
            placed.push((node, px, py - first, advance, chunk, piece.anchor));
        }
        let mut bounds: Option<Rect> = None;
        let mut start = 0;
        while start < placed.len() {
            let end = (start + 1..placed.len()).find(|&i| placed[i].4).unwrap_or(placed.len());
            let chunk = &mut placed[start..end];
            let a = chunk.iter().map(|c| c.1.min(c.1 + c.3)).fold(f64::INFINITY, f64::min);
            let b = chunk.iter().map(|c| c.1.max(c.1 + c.3)).fold(f64::NEG_INFINITY, f64::max);
            let move_by = chunk[0].1
                - match chunk[0].5.as_str() {
                    "middle" => (a + b) / 2.0,
                    "end" => b,
                    _ => a,
                };
            for (node, px, top, ..) in chunk.iter_mut() {
                node.x = *px + move_by;
                node.y = *top + shift;
                let r = text.bounds(node);
                bounds = Some(bounds.map_or(r, |b| b.union(r)));
            }
            start = end;
        }
        for (node, ..) in placed {
            out.push(Node::Text(node));
        }
        Ok(bounds)
    }

    /// The text in `el` (a `<text>`, or a `<tspan>` in one) as spans, white
    /// space collapsed across them as CSS does (`space`: what came before
    /// ended in one, or nothing did).
    fn spans(&self, el: &Element, p: &Paints, font: &Font, viewport: (f64, f64), out: &mut Vec<Piece>, space: &mut bool) -> Result<(), String> {
        let style = self.span(p, font)?;
        for c in &el.c {
            match c {
                DomNode::Text(t) => {
                    let mut text = String::new();
                    for ch in t.chars() {
                        if p.preserve && matches!(ch, ' ' | '\t' | '\n' | '\r') {
                            text.push(' ');
                            *space = false;
                        } else if ch.is_whitespace() && ch != '\u{a0}' {
                            if !*space {
                                text.push(' ');
                                *space = true;
                            }
                        } else {
                            text.push(ch);
                            *space = false;
                        }
                    }
                    let text = match font.transform.as_str() {
                        "uppercase" => text.to_uppercase(),
                        "lowercase" => text.to_lowercase(),
                        "capitalize" => super::capitalize(&text),
                        _ => text,
                    };
                    out.last_mut().expect("a piece to start with").spans.push(Span { text, ..style.clone() });
                }
                DomNode::Element(c) => {
                    if prop(c, "display").as_deref() == Some("none") {
                        continue;
                    }
                    match c.t.as_str() {
                        "tspan" | "a" => {
                            let keys: &[&str] = if c.t == "a" { &["x", "y", "dx", "dy", "rotate"] } else { &["rotate", "textLength", "lengthAdjust"] };
                            for &key in keys {
                                if let Some(v) = c.attr(key) {
                                    return Err(format!("ngm can't place a <{}> on its own ({}=\"{v}\") yet, on {}", c.t, kebab(key), super::describe(c)));
                                }
                            }
                            text_checks(c).map_err(|e| format!("{e}, on {}", super::describe(c)))?;
                            let inner = self.paints(c, p, viewport)?;
                            let font = Font::of(c)?;
                            let u = css::Units { font_size: font.size, ..self.units };
                            let [x, y, dx, dy] = placement(c, viewport, &u).map_err(|e| format!("{e}, on {}", super::describe(c)))?;
                            let placed = x.is_some() || y.is_some() || dx.is_some() || dy.is_some();
                            // Its attributes go to its first character: into
                            // the piece that has none yet (an inner one's
                            // over an outer one's), else a piece of its own.
                            let last = out.last_mut().expect("a piece to start with");
                            let before = (last.x, last.y, last.dx, last.dy, last.anchor.clone());
                            let joined = placed && last.empty();
                            if joined {
                                last.x = x.or(last.x);
                                last.y = y.or(last.y);
                                last.dx = dx.unwrap_or(last.dx);
                                last.dy = dy.unwrap_or(last.dy);
                                last.anchor = inner.anchor.clone();
                            } else if placed {
                                out.push(Piece { spans: Vec::new(), x, y, dx: dx.unwrap_or(0.0), dy: dy.unwrap_or(0.0), anchor: inner.anchor.clone() });
                            }
                            let n = out.len();
                            self.spans(c, &inner, &font, viewport, out, space)?;
                            // With no character to place, they place nothing.
                            if placed && out.len() == n && out[n - 1].empty() {
                                if joined {
                                    let last = &mut out[n - 1];
                                    (last.x, last.y, last.dx, last.dy, last.anchor) = before;
                                } else {
                                    let gone = out.pop().unwrap();
                                    out[n - 2].spans.extend(gone.spans);
                                }
                            }
                        }
                        "textPath" | "animate" | "animateTransform" | "animateMotion" | "set" => return Err(format!("ngm can't draw <{}> yet, on {}", c.t, super::describe(c))),
                        // <title>, <desc>, and what SVG doesn't know.
                        _ => {}
                    }
                }
            }
        }
        Ok(())
    }

    /// A span's style: its font, and its fill as its color (transparent
    /// for none), its stroke as an outline.
    fn span(&self, p: &Paints, font: &Font) -> Result<Span, String> {
        if self.measuring {
            return Ok(Span { size: Some(font.size), weight: Some(font.weight), font: Some(font.family.clone()), italic: Some(font.italic), stretch: Some(font.stretch), letter_spacing: Some(font.letter_spacing), word_spacing: font.word_spacing, features: font.features.clone(), variations: font.variations.clone(), ..Default::default() });
        }
        let unit = Rect::new(0.0, 0.0, 1.0, 1.0);
        let color = |v: Option<&str>, opacity: f64| -> Result<Option<String>, String> {
            match v.filter(|_| p.visible).map(|v| self.paint(v, opacity, p.color, unit)).transpose()?.flatten() {
                Some((Paint::Color(c), _)) => Ok(Some(c)),
                Some(_) => Err("ngm can't paint text with a gradient yet".into()),
                None => Ok(None),
            }
        };
        let fill = color(p.fill.as_deref(), p.fill_opacity)?.unwrap_or_else(|| "#00000000".into());
        let stroke = match color(p.stroke.as_deref(), p.stroke_opacity)? {
            Some(_) if p.dash.is_some() => return Err("ngm can't draw dashed outlines on text yet".into()),
            Some(_) if p.join.as_deref().is_some_and(|j| j != "miter") || p.miter != 4.0 => {
                return Err("ngm can't draw outlines on text with a stroke-linejoin or stroke-miterlimit of their own yet".into());
            }
            Some(c) if p.stroke_width > 0.0 => Some(TextStroke { width: p.stroke_width as f32, color: c, first: p.stroke_first, join: None, miter: 4.0 }),
            _ => None,
        };
        Ok(Span {
            size: Some(font.size),
            weight: Some(font.weight),
            font: Some(font.family.clone()),
            color: Some(fill),
            italic: Some(font.italic),
            stretch: Some(font.stretch),
            letter_spacing: Some(font.letter_spacing),
            word_spacing: font.word_spacing,
            features: font.features.clone(),
            variations: font.variations.clone(),
            stroke,
            ..Default::default()
        })
    }

    fn draw(&self, el: &Element, inherited: &Paints, viewport: (f64, f64), out: &mut Vec<Node>) -> Result<(), String> {
        let outer = self.outer.take();
        if prop(el, "display").as_deref() == Some("none") {
            return Ok(());
        }
        // Not drawn: definitions (drawn where they are used, if at all),
        // and elements SVG doesn't know.
        const DRAWN: &[&str] = &["path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "g", "svg", "a", "switch", "text", "use", "image"];
        match el.t.as_str() {
            t if DRAWN.contains(&t) => {}
            "tspan" | "textPath" | "foreignObject" => {
                return Err(format!("ngm can't draw <{}> yet", el.t));
            }
            "animate" | "animateTransform" | "animateMotion" | "set" => {
                return Err(format!("<{}>: SVG animations run on a clock, not the frame; animate with useCurrentFrame() and interpolate()", el.t));
            }
            _ => return Ok(()),
        }
        // An animation element animates its parent, a shape too.
        if let Some(a) = el.c.iter().find_map(|c| match c {
            DomNode::Element(a) if matches!(a.t.as_str(), "animate" | "animateTransform" | "animateMotion" | "set") => Some(a),
            _ => None,
        }) {
            return Err(format!("<{}>: SVG animations run on a clock, not the frame; animate with useCurrentFrame() and interpolate()", a.t));
        }
        // What changes the picture and isn't done: an error, not a picture
        // without it.
        if let Some(v) = prop(el, "shapeRendering").filter(|v| matches!(v.trim(), "crispEdges" | "optimizeSpeed")) {
            return Err(format!("ngm can't do shape-rendering=\"{v}\" (drawing without anti-aliasing) yet"));
        }
        if let Some(v) = prop(el, "vectorEffect").filter(|v| !matches!(v.trim(), "none" | "non-scaling-stroke")) {
            return Err(format!("ngm can't do vector-effect=\"{v}\" yet"));
        }
        // Where this element is drawn, to the <svg>'s space: what holds it
        // and its own transform (its linear part, which no box moves).
        let parent_ctm = self.ctm.get();
        let here = if self.fixed { parent_ctm * linear(self.matrix(el, viewport, Rect::ZERO)?.unwrap_or(Affine::IDENTITY)) } else { parent_ctm };
        let fixed = self.fixed && prop(el, "vectorEffect").is_some_and(|v| v.trim() == "non-scaling-stroke") && (here.as_coeffs().iter().zip(Affine::IDENTITY.as_coeffs()).any(|(a, b)| (a - b).abs() > 1e-9));
        // CSS on an element in an SVG that changes the picture.
        for (key, fine) in [("maskImage", "none"), ("offsetPath", "none"), ("outlineStyle", "none"), ("backdropFilter", "none")] {
            if let Some(v) = el.s.get(key).and_then(Value::as_str).filter(|v| v.trim() != fine) {
                return Err(format!("ngm can't do {}: {v} on an element in an SVG yet", kebab(key)));
            }
        }
        let mut p = self.paints(el, inherited, viewport)?;
        let (vw, vh) = viewport;
        let mut children = Vec::new();
        let mut bounds = None;
        // Its stroke's bounds, tight (a CSS shape's box by default).
        let mut stroke_box = None;
        if let Some(path) = self.shape(el, viewport)? {
            // Lines have no inside to fill.
            if el.t == "line" {
                p.fill = None;
            }
            bounds = Some(path.bounding_box());
            // A pattern fills the shape with copies of its tile, not a paint.
            let mut fills = Vec::new();
            if let Some(pattern) = p.fill.as_deref().and_then(|f| self.pattern_named(f)) {
                if p.visible {
                    fills.extend(self.pattern(pattern, &path, &p, viewport)?);
                }
                p.fill = None;
            }
            let mut strokes = Vec::new();
            let (mut style, space) = self.style(&p, path.bounding_box())?;
            if style.stroke.is_some() && style.stroke_width > 0.0 && prop(el, "clipPath").is_some_and(|v| !v.trim().starts_with("url(") && v.trim() != "none") {
                let outline = vello::kurbo::stroke(path.iter(), &crate::render::stroke_of(&style), &vello::kurbo::StrokeOpts::default(), 0.01);
                stroke_box = Some(outline.bounding_box().union(path.bounding_box()));
            }
            // A non-scaling stroke is stroked in the <svg>'s space: the path
            // taken there, stroked, and brought back.
            let stroked = |style: Style| -> Result<Vec<Node>, String> {
                if !fixed {
                    return Ok(fill_in(&path, style, space).into_iter().collect());
                }
                if !matches!(style.stroke, Some(Paint::Color(_))) {
                    return Err("ngm can't do a non-scaling stroke (vector-effect) of a gradient or pattern yet".into());
                }
                if here.determinant().abs() < 1e-12 {
                    return Ok(Vec::new());
                }
                Ok(vec![Node::Group(Group { matrix: Some(here.inverse().as_coeffs()), ..plain(vec![Node::Path { d: (here * path.clone()).to_svg(), style }]) })])
            };
            // `pathLength`: dashes are in units of which the path is that many long.
            let k = dash_scale(el, &path);
            if k != 1.0 {
                style.dash_offset *= k;
                style.dash = style.dash.map(|d| d.iter().map(|x| x * k).collect::<Vec<f64>>()).filter(|d| d.iter().any(|x| *x > 0.0));
            }
            if p.visible && (style.fill.is_some() || style.stroke.is_some()) {
                // One draw for both, unless something goes between them
                // or the fill is in a space of its own.
                let apart = p.stroke_first || space.is_some() || p.markers_at == 1 || fixed;
                match (style.fill.is_some(), style.stroke.is_some()) {
                    (true, true) if apart && fixed => {
                        strokes.extend(stroked(Style { fill: None, ..style.clone() })?);
                        fills.extend(fill_in(&path, Style { stroke: None, ..style }, space));
                    }
                    (true, true) if apart => {
                        strokes.push(Node::Path { d: path.to_svg(), style: Style { fill: None, ..style.clone() } });
                        fills.extend(fill_in(&path, Style { stroke: None, ..style }, space));
                    }
                    (_, false) | (true, true) => fills.extend(fill_in(&path, style, space)),
                    (false, true) => strokes.extend(stroked(style)?),
                }
            }
            // Chromium draws markers on these shapes only.
            let markers = if p.visible && matches!(el.t.as_str(), "path" | "line" | "polyline" | "polygon") && p.markers.iter().any(Option::is_some) {
                let segs = match el.t.as_str() {
                    "path" => marker::segments(&d_of(el).unwrap_or_default()),
                    _ => marker::of_path(&path),
                };
                self.markers(&segs, &p, viewport)?
            } else {
                Vec::new()
            };
            // paint-order.
            let (first, second) = if p.stroke_first { (strokes, fills) } else { (fills, strokes) };
            let mut parts = [first, second];
            for (i, part) in parts.iter_mut().enumerate() {
                if p.markers_at == i {
                    children.extend(markers.iter().cloned());
                }
                children.append(part);
            }
            if p.markers_at == 2 {
                children.extend(markers);
            }
        } else if el.t == "text" {
            bounds = self.text(el, &p, viewport, &mut children)?;
        } else if el.t == "image" {
            bounds = self.image(el, &p, viewport, &mut children)?;
        } else if el.t == "use" {
            self.ctm.set(here);
            let drawn = self.used(el, &p, viewport, &mut children);
            self.ctm.set(parent_ctm);
            drawn?;
        } else if matches!(el.t.as_str(), "g" | "svg" | "a" | "switch") {
            let mut inner_viewport = viewport;
            let mut place = Affine::IDENTITY;
            if el.t == "svg" {
                // A nested viewport.
                let (x, y) = (self.len(el, "x", vw)?, self.len(el, "y", vh)?);
                let w = if prop(el, "width").is_some() { self.len(el, "width", vw)? } else { vw };
                let h = if prop(el, "height").is_some() { self.len(el, "height", vh)? } else { vh };
                place = Affine::translate((x, y)) * fit(el, w, h);
                inner_viewport = view_box(el).map_or((w, h), |v| (v.2, v.3));
            }
            let kids = el.c.iter().filter_map(|c| match c {
                DomNode::Element(child) => Some(child),
                _ => None,
            });
            // A switch draws its first child (none of them asks for a
            // feature or language).
            let kids: Vec<&Element> = if el.t == "switch" { kids.take(1).collect() } else { kids.collect() };
            self.ctm.set(here * linear(place));
            let drawn = kids.into_iter().try_for_each(|child| self.element(child, &p, inner_viewport, &mut children));
            self.ctm.set(parent_ctm);
            drawn?;
            if place != Affine::IDENTITY && !children.is_empty() {
                children = vec![Node::Group(Group { matrix: Some(place.as_coeffs()), ..plain(children) })];
            }
        }
        if children.is_empty() {
            return Ok(());
        }
        // The element's own box, for what is in bounding-box units (worked
        // out only when something is).
        let (mask, clip) = (prop(el, "mask").filter(|v| v.trim() != "none"), prop(el, "clipPath").filter(|v| v.trim() != "none"));
        let filter = prop(el, "filter").filter(|v| v.trim() != "none");
        let own = match outer {
            Some(b) => b,
            None if mask.is_some() || clip.is_some() || filter.is_some() || el.s.contains_key("transformBox") => bounds.or_else(|| self.bounds(&children)).unwrap_or(Rect::ZERO),
            None => Rect::ZERO,
        };
        // The filter, then clip-path and mask, in the element's own space.
        if let Some(v) = filter {
            let cut = |children: Vec<Node>, region: Option<Rect>| match region {
                Some(r) => vec![Node::Group(Group { clip: Some(Clip { x: r.x0, y: r.y0, width: r.width(), height: r.height(), radii: [0.0; 4], exclude: false, path: None, even_odd: false }), ..plain(children) })],
                None => children,
            };
            match self.filter(&v, &p, viewport, own, &children)? {
                Filtered::Nothing => return Ok(()),
                Filtered::Unchanged => {}
                Filtered::Cut(r) => children = cut(children, Some(r)),
                Filtered::Made(src, r) => {
                    children = vec![Node::Image { src, x: r.x0, y: r.y0, width: r.width(), height: r.height(), opacity: 1.0, repeat: None, pixelated: false, area: None, smoothing: None, upload: None, snap: None }];
                }
                Filtered::By { effects, linear, region, fills } => {
                    // The region cuts what goes in and what comes out.
                    if let (true, Some(r)) = (fills, region) {
                        children.insert(0, region_rect(r));
                    }
                    let g = Group { effects, linear, ..plain(cut(children, region)) };
                    children = cut(vec![Node::Group(g)], region);
                }
            }
        }
        if let Some(v) = mask {
            match self.mask(&v, viewport, own)? {
                Some(Masked::Nothing) => return Ok(()),
                Some(Masked::By(mask, luminance)) => children = vec![Node::Group(Group { mask: Some(mask), luminance, ..plain(children) })],
                Some(Masked::Clip(_)) | None => {}
            }
        }
        if let Some(v) = clip {
            match self.clip(&v, viewport, own, stroke_box.unwrap_or(own))? {
                Some(Masked::Nothing) => return Ok(()),
                // A clip path isolates what blends in it (measured; a clip
                // of the page doesn't).
                Some(Masked::Clip(clip)) => {
                    let isolate = crate::display::blends(&children);
                    children = vec![Node::Group(Group { clip: Some(clip), isolate, ..plain(children) })]
                }
                Some(Masked::By(mask, luminance)) => children = vec![Node::Group(Group { mask: Some(mask), luminance, ..plain(children) })],
                None => {}
            }
        }
        let mut g = plain(children);
        // Blending: with what is under it in the <svg>, and through the
        // <svg> with the page (it isn't isolated, measured), up to a group
        // that isolates (opacity, a clip path, a mask, a filter,
        // `isolation: isolate`).
        g.blend = el.s.get("mixBlendMode").and_then(Value::as_str).map(str::trim).filter(|v| *v != "normal").map(str::to_string);
        g.isolate = el.s.get("isolation").and_then(Value::as_str).is_some_and(|v| v.trim() == "isolate") && crate::display::blends(&g.children);
        if let Some(m) = self.matrix(el, viewport, own)? {
            g.matrix = Some(m.as_coeffs());
        }
        g.opacity = prop(el, "opacity")
            .and_then(|v| match v.trim().strip_suffix('%') {
                Some(pc) => pc.trim().parse::<f64>().ok().map(|n| n / 100.0),
                None => v.trim().parse().ok(),
            })
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        if g.matrix.is_none() && g.opacity >= 1.0 && g.blend.is_none() && !g.isolate {
            out.extend(g.children);
        } else {
            out.push(Node::Group(g));
        }
        Ok(())
    }

    /// A shape element's outline, in its own space; None for what isn't
    /// one or has no area to draw (a rect with no width).
    fn shape(&self, el: &Element, viewport: (f64, f64)) -> Result<Option<BezPath>, String> {
        outline(el, viewport, &|el, name, basis| self.len(el, name, basis))
    }

    /// The element's transform (its attribute, or CSS's with the
    /// individual properties), about its origin; `own` is its bounding
    /// box, for transform-box: fill-box. None for none.
    fn matrix(&self, el: &Element, viewport: (f64, f64), own: Rect) -> Result<Option<Affine>, String> {
        let given = |k: &str| prop(el, k).filter(|v| !matches!(v.trim(), "none" | "initial" | "unset" | "revert" | "revert-layer"));
        let (t, tr, ro, sc) = (given("transform"), given("translate"), given("rotate"), given("scale"));
        if t.is_none() && tr.is_none() && ro.is_none() && sc.is_none() {
            return Ok(None);
        }
        // The box transforms are about: the view box, or with
        // transform-box: fill-box, the element's own.
        let reference = match el.s.get("transformBox").and_then(Value::as_str).map(str::trim) {
            None | Some("view-box") => Rect::new(0.0, 0.0, viewport.0, viewport.1),
            Some("fill-box" | "content-box") => own,
            Some(other) => return Err(format!("ngm can't do transform-box: {other} on an element in an SVG yet")),
        };
        let bad = |k: &str, v: &str| format!("ngm can't do {k}: {v} on an element in an SVG yet");
        // translate, rotate, scale, then transform, as CSS has them.
        let mut m = Affine::IDENTITY;
        if let Some(v) = tr {
            let w: Vec<&str> = v.split_whitespace().collect();
            let at = |i: usize, basis: f64| w.get(i).map_or(Some(0.0), |x| length(x, basis, &self.units));
            match (w.len(), at(0, reference.width()), at(1, reference.height()), w.get(2).map(|z| length(z, 0.0, &self.units))) {
                (1..=3, Some(x), Some(y), None | Some(Some(0.0))) => m *= Affine::translate((x, y)),
                _ => return Err(bad("translate", &v)),
            }
        }
        if let Some(v) = ro {
            let w: Vec<&str> = v.split_whitespace().collect();
            let angle = match w.as_slice() {
                [a] | ["z", a] | [a, "z"] | ["0", "0", "1", a] => degrees(a).filter(|_| a.ends_with(|c: char| c.is_ascii_alphabetic()) || a.trim() == "0"),
                _ => None,
            };
            m *= Affine::rotate(angle.ok_or_else(|| bad("rotate", &v))?.to_radians());
        }
        if let Some(v) = sc {
            let w: Vec<Option<f64>> = v
                .split_whitespace()
                .map(|x| match x.strip_suffix('%') {
                    Some(p) => p.parse::<f64>().ok().map(|p| p / 100.0),
                    None => x.parse().ok(),
                })
                .collect();
            match w.as_slice() {
                [Some(s)] => m *= Affine::scale(*s),
                [Some(x), Some(y)] | [Some(x), Some(y), Some(1.0)] => m *= Affine::scale_non_uniform(*x, *y),
                _ => return Err(bad("scale", &v)),
            }
        }
        if let Some(t) = t {
            m *= transform(&t)?;
        }
        // About transform-origin (0 0 unless given: Chromium's sheet has it
        // so for elements in an SVG).
        if let Some(o) = el.s.get("transformOrigin").and_then(Value::as_str) {
            let origin = origin_of(o, reference, &self.units).ok_or_else(|| bad("transform-origin", o))?;
            m = Affine::translate(origin.to_vec2()) * m * Affine::translate(-origin.to_vec2());
        } else if reference.origin() != Point::ZERO {
            m = Affine::translate(reference.origin().to_vec2()) * m * Affine::translate(-reference.origin().to_vec2());
        }
        Ok(Some(m))
    }

    /// The `<pattern>` a fill names, if it names one.
    fn pattern_named(&self, fill: &str) -> Option<&Element> {
        let id = fill.trim().strip_prefix("url(")?.split_once(')')?.0;
        let id = id.trim().trim_matches(|c| c == '"' || c == '\'').strip_prefix('#')?;
        // In an <svg> that isn't shown it paints nothing (measured).
        match self.find(id) {
            Found::Own(el) | Found::Shown(el) => Some(el).filter(|e| e.t == "pattern"),
            Found::Hidden(_) | Found::Nothing => None,
        }
    }

    /// A `<pattern>` filling `path`: its tile's content, copied across the
    /// shape's box and cut to the shape. The tile is at x, y in the
    /// pattern's space (the shape's, through patternTransform), its content
    /// drawn from the tile's corner and cut to it. None paints nothing.
    fn pattern(&self, pattern: &Element, path: &BezPath, p: &Paints, viewport: (f64, f64)) -> Result<Option<Node>, String> {
        if pattern.attr("href").or_else(|| pattern.attr("xlinkHref")).is_some() {
            return Err("ngm can't do a <pattern> that takes after another (href) yet".into());
        }
        let own = path.bounding_box();
        let bbox_units = |k: &str, default_bbox: bool| pattern.attr(k).map_or(default_bbox, |u| u.trim() == "objectBoundingBox");
        let (vw, vh) = viewport;
        let tile = if bbox_units("patternUnits", true) {
            let frac = |k: &str| prop(pattern, k).map_or(0.0, |v| match v.trim().strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().unwrap_or(0.0) / 100.0,
                None => v.trim().parse().unwrap_or(0.0),
            });
            Rect::from_origin_size((own.x0 + frac("x") * own.width(), own.y0 + frac("y") * own.height()), (frac("width") * own.width(), frac("height") * own.height()))
        } else {
            Rect::from_origin_size((self.len(pattern, "x", vw)?, self.len(pattern, "y", vh)?), (self.len(pattern, "width", vw)?, self.len(pattern, "height", vh)?))
        };
        let (w, h) = (tile.width(), tile.height());
        let turned = match pattern.attr("patternTransform") {
            Some(t) => transform(&t)?,
            None => Affine::IDENTITY,
        };
        if !(w > 0.0 && h > 0.0) || turned.determinant().abs() < 1e-12 {
            return Ok(None);
        }
        // Its content is painted from the <svg>'s properties down, as a
        // mask's is; lengths in it are of its viewBox, when it has one.
        let boxed = view_box(pattern).filter(|v| v.2 > 0.0 && v.3 > 0.0);
        let inherited = self.paints(pattern, &self.base_of(pattern, viewport)?, viewport)?;
        let mut content = Vec::new();
        for c in &pattern.c {
            if let DomNode::Element(c) = c {
                self.element(c, &inherited, boxed.map_or(viewport, |v| (v.2, v.3)), &mut content)?;
            }
        }
        if content.is_empty() {
            return Ok(None);
        }
        // The content's space in the tile's.
        let place = if boxed.is_some() {
            fit(pattern, w, h)
        } else if bbox_units("patternContentUnits", false) {
            Affine::scale_non_uniform(own.width(), own.height())
        } else {
            Affine::IDENTITY
        };
        // The tiles the shape's box reaches, in the pattern's space.
        let area = turned.inverse().transform_rect_bbox(own);
        let (i0, i1) = (((area.x0 - tile.x0) / w).floor() as i64, ((area.x1 - tile.x0) / w).ceil() as i64);
        let (j0, j1) = (((area.y0 - tile.y0) / h).floor() as i64, ((area.y1 - tile.y0) / h).ceil() as i64);
        let count = (i1 - i0).max(0) * (j1 - j0).max(0);
        if count == 0 {
            return Ok(None);
        }
        // Whether the content stays in its tile (then no tile needs cutting),
        // as far as can be told: paths by their boxes and their strokes.
        let k = place.as_coeffs();
        let scale = k[0].hypot(k[1]).max(k[2].hypot(k[3]));
        let within = content.iter().all(|n| match n {
            Node::Path { d, style } => BezPath::from_svg(d).is_ok_and(|path| {
                let reach = if style.stroke.is_some() { style.stroke_width * style.miter.unwrap_or(4.0).max(1.0) / 2.0 } else { 0.0 };
                Rect::new(0.0, 0.0, w, h).inflate(1e-6, 1e-6).contains_rect(place.transform_rect_bbox(path.bounding_box().inflate(reach, reach)))
            }),
            _ => false,
        });
        // Shapes in plain colors, kept whole and only moved and scaled
        // evenly: every copy of one is a single path, which costs a
        // fraction of a group a copy.
        let even = (k[0] - k[3]).abs() < 1e-9 && k[1].abs() < 1e-9 && k[2].abs() < 1e-9 && k[0] > 0.0;
        let flat = |paint: &Option<Paint>| matches!(paint, None | Some(Paint::Color(_)));
        let merged = within && even && content.iter().all(|n| matches!(n, Node::Path { style, .. } if flat(&style.fill) && flat(&style.stroke) && style.opacity >= 1.0 && style.blur == 0.0));
        if count > if merged { 400_000 } else { 20_000 } {
            return Err(format!("ngm can't fill a shape with {count} copies of a <pattern>'s tile yet (the tile is {w} by {h})"));
        }
        let at = |i: i64, j: i64| Affine::translate((tile.x0 + i as f64 * w, tile.y0 + j as f64 * h));
        let tiles: Vec<Node> = if merged {
            content
                .iter()
                .filter_map(|n| {
                    let Node::Path { d, style } = n else { return None };
                    // Writing a hundred thousand numbers out takes longer
                    // than the rest of a frame: the last few are kept.
                    let key = format!("{d}|{:?}|{:?}|{i0},{i1},{j0},{j1}", place.as_coeffs(), (tile.x0, tile.y0, w, h));
                    let kept = TILED.with(|t| t.borrow().iter().find(|(k, _)| *k == key).map(|(_, all)| all.clone()));
                    let all = match kept {
                        Some(all) => all,
                        None => {
                            let one = BezPath::from_svg(d).ok()?;
                            let mut all = BezPath::new();
                            for j in j0..j1 {
                                for i in i0..i1 {
                                    let mut copy = one.clone();
                                    copy.apply_affine(at(i, j) * place);
                                    all.extend(copy);
                                }
                            }
                            let all = all.to_svg();
                            TILED.with(|t| {
                                let mut t = t.borrow_mut();
                                if t.len() >= 8 {
                                    t.remove(0);
                                }
                                t.push((key, all.clone()));
                            });
                            all
                        }
                    };
                    let mut style = style.clone();
                    style.stroke_width *= scale;
                    style.dash_offset *= scale;
                    style.dash = style.dash.map(|d| d.iter().map(|x| x * scale).collect());
                    Some(Node::Path { d: all, style })
                })
                .collect()
        } else {
            let cut = (!within).then_some(Clip { x: 0.0, y: 0.0, width: w, height: h, radii: [0.0; 4], exclude: false, path: None, even_odd: false });
            let inner = Node::Group(Group { matrix: (place != Affine::IDENTITY).then_some(place.as_coeffs()), ..plain(content) });
            (j0..j1).flat_map(|j| (i0..i1).map(move |i| (i, j))).map(|(i, j)| Node::Group(Group { matrix: Some(at(i, j).as_coeffs()), clip: cut.clone(), ..plain(vec![inner.clone()]) })).collect()
        };
        let cut = Clip { x: own.x0, y: own.y0, width: own.width(), height: own.height(), radii: [0.0; 4], exclude: false, path: Some(path.to_svg()), even_odd: p.even_odd };
        let turned = Node::Group(Group { matrix: (turned != Affine::IDENTITY).then_some(turned.as_coeffs()), ..plain(tiles) });
        Ok(Some(Node::Group(Group { clip: Some(cut), opacity: p.fill_opacity.clamp(0.0, 1.0), ..plain(vec![turned]) })))
    }

    /// What `url(#id)` in `value` names, if it is an element of this SVG
    /// of tag `tag`; Err for a value that isn't a url() (a CSS shape or
    /// picture, which ngm can't do here yet).
    fn named(&self, value: &str, tag: &str, property: &str) -> Result<Option<&Element>, String> {
        let v = value.trim();
        let Some(id) = v.strip_prefix("url(").and_then(|r| r.strip_suffix(')')) else {
            return Err(format!("ngm can't do {property}: {v} on an element in an SVG yet"));
        };
        let id = id.trim().trim_matches(|c| c == '"' || c == '\'');
        let Some(id) = id.strip_prefix('#') else {
            return Err(format!("ngm can't do {property}: {v} (another file's) on an element in an SVG yet"));
        };
        // Naming nothing, or something else, is as if not given; so is a
        // clip path or mask in an <svg> that isn't shown (measured), but
        // a filter there applies, without style.
        Ok(match self.find(id) {
            Found::Own(el) | Found::Shown(el) => Some(el),
            Found::Hidden(el) if tag == "filter" => Some(el),
            Found::Hidden(_) | Found::Nothing => None,
        }
        .filter(|e| e.t == tag))
    }

    /// clip-path: a `<clipPath>`'s shapes, in the element's space (`own` its
    /// box). One shape is a clip; more, a mask of them all, which covers
    /// their union whatever their directions.
    /// A CSS shape (`inset()`, `circle()`…) is in a box of the element:
    /// its stroke's bounds (`stroke`) unless it names another, as Blink
    /// has it (`fill-box`, `content-box` and `padding-box` its own box;
    /// `view-box` the viewport).
    fn clip(&self, value: &str, viewport: (f64, f64), own: Rect, stroke: Rect) -> Result<Option<Masked>, String> {
        let v = value.trim();
        if !v.starts_with("url(") {
            let words = css::split(v, ' ');
            let mut reference = stroke;
            let mut rest = Vec::new();
            for w in words {
                match w {
                    "fill-box" | "content-box" | "padding-box" => reference = own,
                    "stroke-box" | "border-box" | "margin-box" => reference = stroke,
                    "view-box" => reference = Rect::new(0.0, 0.0, viewport.0, viewport.1),
                    w => rest.push(w),
                }
            }
            let shape = if rest.is_empty() { "border-box".to_string() } else { rest.join(" ") };
            let clip = super::paint::clip_path(&shape, &self.units, [reference; 4], &[(0.0, 0.0); 4]).map_err(|e| e.replace(&format!(": {shape}"), &format!(": {v}")))?;
            return Ok(clip.map(Masked::Clip));
        }
        let Some(target) = self.named(value, "clipPath", "clip-path")? else { return Ok(None) };
        if prop(target, "clipPath").is_some_and(|v| v.trim() != "none") {
            return Err("ngm can't do a <clipPath> clipped by another yet".into());
        }
        let mut space = match target.attr("clipPathUnits").as_deref() {
            Some("objectBoundingBox") => Affine::new([own.width(), 0.0, 0.0, own.height(), own.x0, own.y0]),
            _ => Affine::IDENTITY,
        };
        if let Some(t) = prop(target, "transform") {
            space *= transform(&t)?;
        }
        let inherited_rule = prop(target, "clipRule").is_some_and(|r| r.trim() == "evenodd");
        let mut shapes = Vec::new();
        for c in &target.c {
            let DomNode::Element(c) = c else { continue };
            if prop(c, "display").as_deref() == Some("none") || prop(c, "visibility").is_some_and(|v| matches!(v.trim(), "hidden" | "collapse")) {
                continue;
            }
            match c.t.as_str() {
                "path" | "rect" | "circle" | "ellipse" | "line" | "polyline" | "polygon" => {}
                "text" | "use" => return Err(format!("ngm can't clip with a <{}> yet", c.t)),
                _ => continue,
            }
            if prop(c, "clipPath").is_some_and(|v| v.trim() != "none") {
                return Err("ngm can't do a clip path whose shapes are clipped yet".into());
            }
            let Some(mut path) = self.shape(c, viewport)? else { continue };
            if let Some(m) = self.matrix(c, viewport, path.bounding_box())? {
                path.apply_affine(m);
            }
            path.apply_affine(space);
            let even_odd = prop(c, "clipRule").map_or(inherited_rule, |r| r.trim() == "evenodd");
            shapes.push((path, even_odd));
        }
        Ok(Some(match shapes.len() {
            0 => Masked::Nothing,
            1 => {
                let (path, even_odd) = shapes.pop().unwrap();
                let b = path.bounding_box();
                Masked::Clip(Clip { x: b.x0, y: b.y0, width: b.width(), height: b.height(), radii: [0.0; 4], exclude: false, path: Some(path.to_svg()), even_odd })
            }
            _ => {
                let fill = |even_odd: bool| Style { fill: Some(Paint::Color("#ffffffff".into())), stroke: None, stroke_width: 0.0, opacity: 1.0, cap: None, join: None, miter: None, dash: None, dash_offset: 0.0, even_odd, blur: 0.0 };
                Masked::By(shapes.into_iter().map(|(path, even_odd)| Node::Path { d: path.to_svg(), style: fill(even_odd) }).collect(), false)
            }
        }))
    }

    /// mask: a `<mask>`'s content, by its luminance (or alpha, with
    /// mask-type: alpha), cut to its region; `own` is the element's box.
    fn mask(&self, value: &str, viewport: (f64, f64), own: Rect) -> Result<Option<Masked>, String> {
        let Some(target) = self.named(value, "mask", "mask")? else { return Ok(None) };
        let bbox_units = |k: &str, default_bbox: bool| target.attr(k).map_or(default_bbox, |u| u.trim() == "objectBoundingBox");
        // The region: x, y, width, height, as fractions of the element's box
        // (or lengths in its space, with maskUnits="userSpaceOnUse").
        let region = if bbox_units("maskUnits", true) {
            let frac = |k: &str, d: f64| prop(target, k).map_or(d, |v| match v.trim().strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().unwrap_or(d * 100.0) / 100.0,
                None => v.trim().parse().unwrap_or(d),
            });
            let (x, y, w, h) = (frac("x", -0.1), frac("y", -0.1), frac("width", 1.2), frac("height", 1.2));
            Rect::new(own.x0 + x * own.width(), own.y0 + y * own.height(), own.x0 + (x + w) * own.width(), own.y0 + (y + h) * own.height())
        } else {
            let (vw, vh) = viewport;
            let or = |k: &str, basis: f64, d: f64| -> Result<f64, String> { if prop(target, k).is_some() { self.len(target, k, basis) } else { Ok(d * basis) } };
            let (x, y) = (or("x", vw, -0.1)?, or("y", vh, -0.1)?);
            Rect::new(x, y, x + or("width", vw, 1.2)?, y + or("height", vh, 1.2)?)
        };
        if region.width() <= 0.0 || region.height() <= 0.0 {
            return Ok(Some(Masked::Nothing));
        }
        // Its content is painted as it would be where the mask is: from the
        // <svg>'s painting properties down.
        let p = self.paints(target, &self.base_of(target, viewport)?, viewport)?;
        let mut content = Vec::new();
        for c in &target.c {
            if let DomNode::Element(c) = c {
                self.element(c, &p, viewport, &mut content)?;
            }
        }
        if content.is_empty() {
            return Ok(Some(Masked::Nothing));
        }
        let mut inner = plain(content);
        if bbox_units("maskContentUnits", false) {
            inner.matrix = Some([own.width(), 0.0, 0.0, own.height(), own.x0, own.y0]);
        }
        let cut = Clip { x: region.x0, y: region.y0, width: region.width(), height: region.height(), radii: [0.0; 4], exclude: false, path: None, even_odd: false };
        let luminance = !prop(target, "maskType").is_some_and(|t| t.trim() == "alpha");
        Ok(Some(Masked::By(vec![Node::Group(Group { clip: Some(cut), ..plain(vec![Node::Group(inner)]) })], luminance)))
    }

    /// The bounding box of what was drawn, in its space.
    fn bounds(&self, nodes: &[Node]) -> Option<Rect> {
        nodes
            .iter()
            .filter_map(|n| match n {
                Node::Path { d, .. } => crate::display::path(d).ok().map(|p| p.bounds),
                Node::Image { area: Some([x, y, width, height]), .. } | Node::Image { x, y, width, height, .. } => Some(Rect::new(*x, *y, x + width, y + height)),
                Node::Text(t) => Some(self.text.borrow_mut().bounds(t)),
                Node::Group(g) => self.bounds(&g.children).map(|b| g.transform().transform_rect_bbox(b)),
                _ => None,
            })
            .reduce(|a, b| a.union(b))
    }

    /// filter: CSS's filter functions, or an SVG `<filter>`'s primitives
    /// as far as ngm draws them (`Fx`), in the element's space (`own` its
    /// box). What the element draws is `drawn`.
    fn filter(&self, value: &str, p: &Paints, viewport: (f64, f64), own: Rect, drawn: &[Node]) -> Result<Filtered, String> {
        let items = css::split(value.trim(), ' ');
        let urls = items.iter().filter(|f| f.starts_with("url(")).count();
        if urls == 0 {
            let effects = super::paint::filter_functions(value, p.color, &self.units);
            return Ok(if effects.is_empty() { Filtered::Unchanged } else { Filtered::By { effects, linear: false, region: None, fills: false } });
        }
        if items.len() > 1 {
            return Err(format!("ngm can't chain an SVG <filter> with other filters yet (filter: {})", value.trim()));
        }
        // Naming nothing, or something else, is as if not given (Chromium
        // draws the element without it).
        let Some(f) = self.named(value, "filter", "filter")? else { return Ok(Filtered::Unchanged) };
        // One in an <svg> that isn't shown is read without style.
        if self.hidden(f) && !self.unstyled.get() {
            self.unstyled.set(true);
            let out = self.filter(value, p, viewport, own, drawn);
            self.unstyled.set(false);
            return out;
        }
        let id = f.attr("id").unwrap_or_default();
        let bad = |why: String| format!("filter #{id}: {why}");
        if href(f).is_some() {
            return Err(bad("ngm can't do a <filter> that takes its primitives from another (href) yet".into()));
        }
        if f.attr("primitiveUnits").is_some_and(|u| u.trim() == "objectBoundingBox") {
            return Err(bad("ngm can't do primitiveUnits=\"objectBoundingBox\" yet".into()));
        }
        // The region: x, y, width, height, as fractions of the element's
        // box (or lengths in its space, with filterUnits="userSpaceOnUse").
        let region = if f.attr("filterUnits").is_none_or(|u| u.trim() != "userSpaceOnUse") {
            // An element with no width or height has no region: nothing
            // is drawn (a horizontal line, in Chromium).
            if own.width() <= 0.0 || own.height() <= 0.0 {
                return Ok(Filtered::Nothing);
            }
            let frac = |k: &str, d: f64| prop(f, k).map_or(d, |v| match v.trim().strip_suffix('%') {
                Some(p) => p.trim().parse::<f64>().unwrap_or(d * 100.0) / 100.0,
                None => v.trim().parse().unwrap_or(d),
            });
            let (x, y, w, h) = (frac("x", -0.1), frac("y", -0.1), frac("width", 1.2), frac("height", 1.2));
            Rect::new(own.x0 + x * own.width(), own.y0 + y * own.height(), own.x0 + (x + w) * own.width(), own.y0 + (y + h) * own.height())
        } else {
            let (vw, vh) = viewport;
            let or = |k: &str, basis: f64, d: f64| -> Result<f64, String> { if prop(f, k).is_some() { self.len(f, k, basis) } else { Ok(d * basis) } };
            let (x, y) = (or("x", vw, -0.1)?, or("y", vh, -0.1)?);
            Rect::new(x, y, x + or("width", vw, 1.2)?, y + or("height", vh, 1.2)?)
        };
        if region.width() <= 0.0 || region.height() <= 0.0 {
            return Ok(Filtered::Nothing);
        }
        // The primitives, each on the one before unless it names its input.
        // In an <svg> that isn't shown (display: none), measured: its
        // elements have no computed style, so a primitive that needs one
        // for its color isn't made (Blink's Build gives none, and the
        // builder goes on without it; what names its result gets the one
        // before); the color space is the attribute's, else sRGB.
        let skipped = |c: &Element| self.unstyled.get() && matches!(c.t.as_str(), "feFlood" | "feDropShadow" | "feDiffuseLighting" | "feSpecularLighting");
        let space = |el: &Element| if self.unstyled.get() { el.attr("colorInterpolationFilters") } else { prop(el, "colorInterpolationFilters") }.map(|v| v.trim().to_string());
        let filter_space = space(f);
        let mut linear: Option<bool> = None;
        // Whether alpha 0 comes out above it: the whole region is filled.
        let mut fills = false;
        let mut results: HashMap<String, Fx> = HashMap::new();
        let mut last: Option<Fx> = None;
        let mut tags = Vec::new();
        for c in &f.c {
            let DomNode::Element(c) = c else { continue };
            if !c.t.starts_with("fe") || skipped(c) {
                continue;
            }
            tags.push(format!("<{}>", c.t));
            let bad = |why: &str| bad(format!("<{}>: {why}", c.t));
            if ["x", "y", "width", "height"].iter().any(|k| c.attr(k).is_some()) {
                return Err(bad("ngm can't do a primitive's own subregion (x, y, width, height) yet"));
            }
            // Its color space: linearRGB unless it or the filter says sRGB.
            let lin = space(c).or_else(|| filter_space.clone()).map_or(!self.unstyled.get(), |v| !matches!(v.as_str(), "sRGB" | "auto"));
            self.last_linear.set(Some(lin));
            if !matches!(c.t.as_str(), "feOffset" | "feMerge") {
                match linear {
                    Some(l) if l != lin => return Err(bad("ngm can't mix color-interpolation-filters spaces in one filter yet")),
                    _ => linear = Some(lin),
                }
            }
            let input = |name: &str| -> Result<Fx, String> {
                match c.attr(name).as_deref().map(str::trim) {
                    Some("SourceGraphic") => Ok(Fx::Source),
                    Some("SourceAlpha") => Ok(Fx::Alpha),
                    Some(other @ ("BackgroundImage" | "BackgroundAlpha" | "FillPaint" | "StrokePaint")) => Err(bad(&format!("ngm can't take {other} as an input yet"))),
                    // A result not made (yet) is as if none were named.
                    Some(r) if results.contains_key(r) => Ok(results[r].clone()),
                    _ => Ok(last.clone().unwrap_or(Fx::Source)),
                }
            };
            let num = |k: &str, d: f64| -> Result<f64, String> {
                match c.attr(k) {
                    None => Ok(d),
                    Some(v) => v.trim().parse::<f64>().map_err(|_| bad(&format!("ngm can't read {k}=\"{v}\""))),
                }
            };
            // The deviation each way: one number is both.
            let sigmas = || -> Result<(f64, f64), String> {
                let v = c.attr("stdDeviation").unwrap_or_else(|| if c.t == "feDropShadow" { "2".into() } else { "0".into() });
                let n: Vec<f64> = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| bad(&format!("ngm can't read stdDeviation=\"{v}\"")))?;
                match n.as_slice() {
                    [s] => Ok((s.max(0.0), s.max(0.0))),
                    [x, y] => Ok((x.max(0.0), y.max(0.0))),
                    _ => Err(bad(&format!("ngm can't read stdDeviation=\"{v}\""))),
                }
            };
            let sigma = || -> Result<f64, String> {
                match sigmas()? {
                    (x, y) if (x - y).abs() < 1e-9 => Ok(x),
                    _ => Err(bad("ngm can't blur a shadow more one way than the other yet")),
                }
            };
            let flood = || -> Result<Fx, String> {
                let v = prop(c, "floodColor").unwrap_or_else(|| "black".into());
                let mut color = if v.trim().eq_ignore_ascii_case("currentcolor") { p.color } else { css::color(&v).ok_or_else(|| bad(&format!("ngm can't read flood-color \"{v}\"")))? };
                let o = prop(c, "floodOpacity").map_or(Ok(1.0), |v| match v.trim().strip_suffix('%') {
                    Some(pc) => pc.trim().parse::<f64>().map(|n| n / 100.0),
                    None => v.trim().parse::<f64>(),
                });
                color[3] *= o.map_err(|_| bad("ngm can't read flood-opacity"))?.clamp(0.0, 1.0) as f32;
                Ok(Fx::Flood(color))
            };
            let fx = match c.t.as_str() {
                "feGaussianBlur" => {
                    if c.attr("edgeMode").is_some_and(|m| m.trim() != "none") {
                        return Err(bad("ngm can't do edgeMode yet"));
                    }
                    match sigmas()? {
                        (x, y) if (x - y).abs() < 1e-9 => Fx::Blur(x, Box::new(input("in")?)),
                        (x, y) => Fx::BlurBy(x, y, Box::new(input("in")?)),
                    }
                }
                "feOffset" => Fx::Offset(num("dx", 0.0)?, num("dy", 0.0)?, Box::new(input("in")?)),
                "feFlood" => flood()?,
                "feMerge" => {
                    let mut items = Vec::new();
                    for n in &c.c {
                        if let DomNode::Element(n) = n {
                            if n.t == "feMergeNode" {
                                items.push(match n.attr("in").as_deref().map(str::trim) {
                                    Some("SourceGraphic") => Fx::Source,
                                    Some("SourceAlpha") => Fx::Alpha,
                                    Some(other @ ("BackgroundImage" | "BackgroundAlpha" | "FillPaint" | "StrokePaint")) => return Err(bad(&format!("ngm can't take {other} as an input yet"))),
                                    Some(r) if results.contains_key(r) => results[r].clone(),
                                    _ => last.clone().unwrap_or(Fx::Source),
                                });
                            }
                        }
                    }
                    merge(items)
                }
                "feBlend" => match c.attr("mode").as_deref().map(str::trim) {
                    None | Some("normal") => merge(vec![input("in2")?, input("in")?]),
                    // Of what is made without the element, a pixel at a time.
                    Some(m) => match (Blend::named(m), input("in")?, input("in2")?) {
                        (Some(mode), a, b) if a.made().is_some() && b.made().is_some() => Fx::Blend(mode, Box::new(a), Box::new(b)),
                        _ => return Err(bad(&format!("ngm can't blend with mode=\"{m}\" in a filter yet, but between what noise and floods make"))),
                    },
                },
                "feComposite" => {
                    let (a, b) = (input("in")?, input("in2")?);
                    match c.attr("operator").as_deref().map(str::trim) {
                        None | Some("over") => merge(vec![b, a]),
                        Some("in") => Fx::In(Box::new(a), Box::new(b)),
                        Some("out") => Fx::Out(Box::new(a), Box::new(b)),
                        Some("arithmetic") => {
                            let k = ["k1", "k2", "k3", "k4"].map(|n| c.attr(n).and_then(|v| number(&v)).unwrap_or(0.0));
                            Fx::Arith(k, Box::new(a), Box::new(b))
                        }
                        Some(op) => return Err(bad(&format!("ngm can't do operator=\"{op}\" yet"))),
                    }
                }
                "feColorMatrix" => {
                    let full = fe_color_matrix(c).map_err(|why| bad(&why))?;
                    let i = input("in")?;
                    if i.noisy() {
                        Fx::Full(full, Box::new(i))
                    } else if let Some(alpha) = alpha_line(&full) {
                        // Alpha a line of itself (the gooey look's
                        // threshold, `0 0 0 18 -7`): the colors as a
                        // matrix, then alpha through a table.
                        if alpha.bytes()[0] > 0 {
                            return Err(bad("ngm can't make what is transparent visible with a color matrix yet (alpha above 0 where it was 0)"));
                        }
                        let mut colors_only = full;
                        (colors_only[18], colors_only[19]) = (1.0, 0.0);
                        let (m, a) = on_a_picture(&colors_only).map_err(|why| bad(why))?;
                        let colored = if colors_only == colors([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]) { i } else { Fx::Matrix(m, a, Box::new(i)) };
                        Fx::Transfer(Box::new([None, None, None, Some(alpha)]), Box::new(colored))
                    } else {
                        let (m, a) = on_a_picture(&full).map_err(|why| bad(why))?;
                        Fx::Matrix(m, a, Box::new(i))
                    }
                }
                "feComponentTransfer" => {
                    // The last function of each channel counts, as in Blink.
                    let mut funcs: [Option<Transfer>; 4] = Default::default();
                    for n in &c.c {
                        if let DomNode::Element(f) = n {
                            let channel = match f.t.as_str() {
                                "feFuncR" => 0,
                                "feFuncG" => 1,
                                "feFuncB" => 2,
                                "feFuncA" => 3,
                                _ => continue,
                            };
                            funcs[channel] = transfer_function(f).map_err(|why| bad(&why))?;
                        }
                    }
                    // Chromium fills the whole region where alpha 0 comes
                    // out above it (lottie-web's inverted mattes).
                    if funcs[3].as_ref().is_some_and(|t| t.bytes()[0] > 0) {
                        fills = true;
                    }
                    let i = input("in")?;
                    if funcs.iter().all(Option::is_none) { i } else { Fx::Transfer(Box::new(funcs), Box::new(i)) }
                }
                "feMorphology" => {
                    // As Blink reads it: a radius each way (one is both),
                    // each at least 0; none either way is the input.
                    let v = c.attr("radius").unwrap_or_else(|| "0".into());
                    let n: Vec<f64> = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| bad(&format!("ngm can't read radius=\"{v}\"")))?;
                    let (x, y) = match n.as_slice() {
                        [r] => (r.max(0.0), r.max(0.0)),
                        [x, y] => (x.max(0.0), y.max(0.0)),
                        _ => return Err(bad(&format!("ngm can't read radius=\"{v}\""))),
                    };
                    let dilate = c.attr("operator").is_some_and(|o| o.trim() == "dilate");
                    let i = input("in")?;
                    if x > 0.0 || y > 0.0 { Fx::Morph(Morph { x, y, dilate }, Box::new(i)) } else { i }
                }
                "feTurbulence" => {
                    // As Blink reads them: a frequency for each way (one is
                    // both; either negative, neither), whole octaves.
                    let v = c.attr("baseFrequency").unwrap_or_default();
                    let f: Vec<f64> = v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<f64>()).collect::<Result<_, _>>().map_err(|_| bad(&format!("ngm can't read baseFrequency=\"{v}\"")))?;
                    let frequency = match f.as_slice() {
                        [] => (0.0, 0.0),
                        [a] => (*a, *a),
                        [a, b] => (*a, *b),
                        _ => return Err(bad(&format!("ngm can't read baseFrequency=\"{v}\""))),
                    };
                    let frequency = if frequency.0 < 0.0 || frequency.1 < 0.0 { (0.0, 0.0) } else { frequency };
                    let fractal = match c.attr("type").as_deref().map(str::trim) {
                        None | Some("turbulence") => false,
                        Some("fractalNoise") => true,
                        Some(t) => return Err(bad(&format!("ngm can't read type=\"{t}\""))),
                    };
                    let octaves = num("numOctaves", 1.0)?;
                    if octaves < 0.0 || octaves.fract() != 0.0 {
                        return Err(bad(&format!("ngm can't read numOctaves=\"{octaves}\"")));
                    }
                    // The tile is the region's size cut to whole pixels,
                    // in Blink's single precision: 120% of 1920 is 2304
                    // there, a hair under it in double.
                    let whole = |v: f64| if (v - v.round()).abs() < 1e-3 { v.round() } else { v.trunc() };
                    let tile = c.attr("stitchTiles").is_some_and(|v| v.trim() == "stitch").then_some((whole(region.width()), whole(region.height())));
                    Fx::Noise(Turbulence { fractal, frequency, octaves: octaves as u32, seed: num("seed", 0.0)?, tile })
                }
                "feDiffuseLighting" | "feSpecularLighting" => {
                    let i = input("in")?;
                    if i.made().is_none() {
                        return Err(bad("ngm can't light the element's own picture yet, only what noise and floods make"));
                    }
                    match lighting(c, p).map_err(|why| bad(&why))? {
                        Some(light) => Fx::Light(Box::new(light), Box::new(i)),
                        // With no light, transparent black.
                        None => Fx::Flood([0.0; 4]),
                    }
                }
                "feDisplacementMap" => {
                    let (color, map) = (input("in")?, input("in2")?);
                    let Some(made) = map.made() else {
                        return Err(bad("ngm can't displace by what the element draws yet, only by what noise and floods make (in2)"));
                    };
                    // As Blink reads them: A unless given, and what isn't
                    // a channel is blue (Skia's raster code's).
                    let channel = |k: &str| match c.attr(k).as_deref().map(str::trim) {
                        None => 3,
                        Some("R") => 0,
                        Some("G") => 1,
                        Some("B") => 2,
                        Some("A") => 3,
                        Some(_) => 2,
                    };
                    let scale = num("scale", 0.0)?;
                    if scale == 0.0 {
                        color
                    } else {
                        Fx::Displace(Box::new(color), Box::new(made), [region.x0, region.y0, region.width(), region.height()], scale, [channel("xChannelSelector"), channel("yChannelSelector")])
                    }
                }
                "feDropShadow" => {
                    let i = input("in")?;
                    let shadow = Fx::Offset(num("dx", 2.0)?, num("dy", 2.0)?, Box::new(Fx::Blur(sigma()?, Box::new(i.clone()))));
                    merge(vec![Fx::In(Box::new(flood()?), Box::new(shadow)), i])
                }
                _ => return Err(bad("ngm can't do it in a filter yet")),
            };
            if let Some(r) = c.attr("result") {
                results.insert(r.trim().to_string(), fx.clone());
            }
            last = Some(fx);
        }
        let linear = linear.unwrap_or(true);
        let fx = match last {
            // No primitives: nothing is drawn.
            None => return Ok(Filtered::Nothing),
            Some(fx) => fx,
        };
        if fx == Fx::Merge(Vec::new()) || matches!(fx, Fx::Flood(c) if c[3] <= 0.0) {
            return Ok(Filtered::Nothing);
        }
        // Noise, and what is made of it alone, is a picture in the region
        // whatever the element draws.
        if fx.noisy() {
            return match fx.made() {
                Some(made) => Ok(Filtered::Made(Picture { made, linear, raw: false }.src(), region)),
                None => Err(bad(format!("ngm can't blur or move feTurbulence's noise, or put it together with the element's picture, yet ({})", tags.join(", ")))),
            };
        }
        let opaque = opaque(drawn);
        let effects = effects_of(&fx, linear, opaque).map_err(|why| bad(format!("{why} ({})", tags.join(", "))))?;
        // Filling the region is drawing the element on nothing that covers
        // it: done for what works a pixel at a time.
        if fills && !effects.iter().all(|e| matches!(e, Effect::Table { .. } | Effect::Color { .. })) {
            return Err(bad(format!("ngm can't make what is transparent visible with feFuncA and then blur, move or shadow it yet ({})", tags.join(", "))));
        }
        Ok(if effects.is_empty() { Filtered::Cut(region) } else { Filtered::By { effects, linear, region: Some(region), fills } })
    }

    /// A `<use>`: what it names, drawn where it is (moved by x and y),
    /// inheriting from it; a `<symbol>` as a nested viewport as big as the
    /// `<use>` says.
    /// The markers of a shape whose pieces are `segs` and whose painting
    /// properties are `p`, in its space. Each is its `<marker>`'s content,
    /// placed so its reference point is on the vertex, turned as it says
    /// (`orient`), scaled by the stroke's width unless it is in user units,
    /// and cut to its box (markerWidth by markerHeight) unless its
    /// overflow is visible; the content inherits from the marker, and
    /// `context-fill` and `context-stroke` in it are the shape's.
    fn markers(&self, segs: &[marker::Seg], p: &Paints, viewport: (f64, f64)) -> Result<Vec<Node>, String> {
        let mut out = Vec::new();
        // Each <marker> drawn once, then placed at its vertices.
        let mut drawn: Vec<(usize, Option<(Vec<Node>, Affine, Option<Rect>, Point)>)> = Vec::new();
        for at in marker::positions(segs) {
            let i = match at.kind {
                marker::Kind::Start => 0,
                marker::Kind::Mid => 1,
                marker::Kind::End => 2,
            };
            let Some(value) = &p.markers[i] else { continue };
            let Some(el) = self.marker_named(value) else { continue };
            // Its content, viewBox and box, once.
            let made = match drawn.iter().position(|(k, _)| *k == i) {
                Some(j) => &drawn[j].1,
                None => {
                    let made = self.marker_content(el, p, viewport)?;
                    drawn.push((i, made));
                    &drawn.last().unwrap().1
                }
            };
            let Some((content, fitted, cut, reference)) = made else { continue };
            let angle = match el.attr("orient").as_deref().map(str::trim) {
                Some("auto") => at.angle,
                Some("auto-start-reverse") if at.kind == marker::Kind::Start => at.angle + 180.0,
                Some("auto-start-reverse") => at.angle,
                Some(v) => degrees(v).unwrap_or(0.0),
                None => 0.0,
            };
            let scale = if el.attr("markerUnits").is_some_and(|u| u.trim() == "userSpaceOnUse") { 1.0 } else { p.stroke_width };
            let place = Affine::translate(at.at.to_vec2()) * Affine::rotate(angle.to_radians()) * Affine::scale(scale) * Affine::translate(-reference.to_vec2());
            let mut inner = content.clone();
            if *fitted != Affine::IDENTITY {
                inner = vec![Node::Group(Group { matrix: Some(fitted.as_coeffs()), ..plain(inner) })];
            }
            if let Some(r) = cut {
                let clip = Clip { x: r.x0, y: r.y0, width: r.width(), height: r.height(), radii: [0.0; 4], exclude: false, path: None, even_odd: false };
                inner = vec![Node::Group(Group { clip: Some(clip), ..plain(inner) })];
            }
            out.push(Node::Group(Group { matrix: Some(place.as_coeffs()), ..plain(inner) }));
        }
        Ok(out)
    }

    /// The `<marker>` a marker property names; None for nothing, or one
    /// in an `<svg>` that isn't shown (measured: Chromium draws none).
    fn marker_named(&self, value: &str) -> Option<&'e Element> {
        let id = value.trim().strip_prefix("url(")?.split_once(')')?.0;
        let id = id.trim().trim_matches(|c| c == '"' || c == '\'').strip_prefix('#')?;
        match self.find(id) {
            Found::Own(el) | Found::Shown(el) => Some(el).filter(|e| e.t == "marker"),
            Found::Hidden(_) | Found::Nothing => None,
        }
    }

    /// A `<marker>`'s content as drawn on a shape painted with `p`; how
    /// its viewBox fits in its box; its box, when it cuts to it; and where
    /// its reference point is, fitted. None when it draws nothing.
    #[allow(clippy::type_complexity)]
    fn marker_content(&self, el: &Element, p: &Paints, viewport: (f64, f64)) -> Result<Option<(Vec<Node>, Affine, Option<Rect>, Point)>, String> {
        let (vw, vh) = viewport;
        let size = |k: &str, basis: f64| -> Result<f64, String> { Ok(if prop(el, k).is_some() { self.len(el, k, basis)?.max(0.0) } else { 3.0 }) };
        let (w, h) = (size("markerWidth", vw)?, size("markerHeight", vh)?);
        // A viewBox of no area draws nothing.
        let boxed = view_box(el).filter(|v| v.2 >= 0.0 && v.3 >= 0.0);
        if boxed.is_some_and(|v| v.2 == 0.0 || v.3 == 0.0) {
            return Ok(None);
        }
        // With a box of no area, the viewBox isn't fitted (Chromium's).
        let fitted = if w > 0.0 && h > 0.0 { fit(el, w, h) } else { Affine::IDENTITY };
        let visible = prop(el, "overflowX").or_else(|| prop(el, "overflow")).is_some_and(|v| v.split_whitespace().next() == Some("visible"));
        let cut = (!visible).then(|| Rect::new(0.0, 0.0, w, h));
        if cut.is_some_and(|r| r.area() <= 0.0) {
            return Ok(None);
        }
        let reference = fitted * Point::new(self.len(el, "refX", vw)?, self.len(el, "refY", vh)?);
        if self.depth.get() > 16 {
            return Err(format!("<marker> #{} draws itself", el.attr("id").unwrap_or_default()));
        }
        self.depth.set(self.depth.get() + 1);
        let outer_context = self.context.replace(Some((p.fill.clone(), p.stroke.clone())));
        let content = (|| -> Result<Vec<Node>, String> {
            let inherited = self.paints(el, &self.base_of(el, viewport)?, viewport)?;
            let inner_viewport = boxed.map_or((w, h), |v| (v.2, v.3));
            let mut content = Vec::new();
            for c in &el.c {
                if let DomNode::Element(c) = c {
                    self.element(c, &inherited, inner_viewport, &mut content)?;
                }
            }
            Ok(content)
        })();
        *self.context.borrow_mut() = outer_context;
        self.depth.set(self.depth.get() - 1);
        let content = content.map_err(|e| format!("{e}, in <marker> #{}", el.attr("id").unwrap_or_default()))?;
        if content.is_empty() {
            return Ok(None);
        }
        Ok(Some((content, fitted, cut, reference)))
    }

    fn used(&self, el: &Element, p: &Paints, viewport: (f64, f64), out: &mut Vec<Node>) -> Result<(), String> {
        let (vw, vh) = viewport;
        let Some(id) = href(el) else {
            let given = el.attr("href").or_else(|| el.attr("xlinkHref")).or_else(|| el.attr("xlink:href"));
            return match given {
                Some(h) if !h.trim().is_empty() => Err(format!("ngm can't <use> \"{}\" yet: only an element of the page (#id), not another file's", h.trim())),
                _ => Ok(()),
            };
        };
        // Anywhere in the page, as Chromium looks it up; naming nothing,
        // nothing is drawn.
        let target = match self.find(&id) {
            Found::Own(t) | Found::Shown(t) => t,
            Found::Hidden(t) => {
                // Chromium styles what it takes from there in the <use>'s
                // tree, by the page's style sheets too; ngm has the
                // element only as written, which the sheets haven't seen.
                fn classed(el: &Element) -> bool {
                    el.attr("className").is_some() || el.attr("class").is_some() || el.c.iter().any(|c| matches!(c, DomNode::Element(c) if classed(c)))
                }
                if classed(t) {
                    return Err(format!("ngm can't <use> #{id} from an <svg> that isn't shown when it has classes yet (style it with attributes, or keep that <svg> shown at 0 by 0)"));
                }
                t
            }
            Found::Nothing => return Ok(()),
        };
        if self.depth.get() > 16 {
            return Err(format!("<use> of #{id} refers to itself"));
        }
        self.depth.set(self.depth.get() + 1);
        // What it draws takes context-fill and context-stroke from it.
        let outer_context = self.context.replace(Some((p.fill.clone(), p.stroke.clone())));
        let drawn = (|| -> Result<Vec<Node>, String> {
            let mut inner = Vec::new();
            if target.t == "symbol" {
                let w = if prop(el, "width").is_some_and(|v| v.trim() != "auto") { self.len(el, "width", vw)? } else { vw };
                let h = if prop(el, "height").is_some_and(|v| v.trim() != "auto") { self.len(el, "height", vh)? } else { vh };
                let inner_viewport = view_box(target).map_or((w, h), |v| (v.2, v.3));
                let sp = self.paints(target, p, viewport)?;
                for c in &target.c {
                    if let DomNode::Element(c) = c {
                        self.element(c, &sp, inner_viewport, &mut inner)?;
                    }
                }
                let place = fit(target, w, h);
                if place != Affine::IDENTITY && !inner.is_empty() {
                    inner = vec![Node::Group(Group { matrix: Some(place.as_coeffs()), ..plain(inner) })];
                }
            } else {
                self.element(target, p, viewport, &mut inner)?;
            }
            Ok(inner)
        })();
        self.depth.set(self.depth.get() - 1);
        *self.context.borrow_mut() = outer_context;
        let inner = drawn?;
        let (x, y) = (self.len(el, "x", vw)?, self.len(el, "y", vh)?);
        if !inner.is_empty() {
            out.push(Node::Group(Group { matrix: Some(Affine::translate((x, y)).as_coeffs()), ..plain(inner) }));
        }
        Ok(())
    }

    /// An `<image>`: its picture (resolved by `Builder::svg_styled`, in
    /// `ngm:src` and `ngm:size`) fitted to its box as preserveAspectRatio
    /// says. Gives its box.
    fn image(&self, el: &Element, p: &Paints, viewport: (f64, f64), out: &mut Vec<Node>) -> Result<Option<Rect>, String> {
        let (vw, vh) = viewport;
        let Some(src) = el.s.get("ngm:src").and_then(Value::as_str) else { return Ok(None) };
        let size = el.s.get("ngm:size").and_then(Value::as_array).map(|a| (a[0].as_f64().unwrap_or(0.0), a[1].as_f64().unwrap_or(0.0))).unwrap_or((0.0, 0.0));
        let (nw, nh) = size;
        if nw <= 0.0 || nh <= 0.0 {
            return Ok(None);
        }
        let given = |k: &str| prop(el, k).filter(|v| v.trim() != "auto");
        let (x, y) = (self.len(el, "x", vw)?, self.len(el, "y", vh)?);
        // auto: the picture's own size, or what its proportions make of the
        // other.
        let (w, h) = match (given("width"), given("height")) {
            (Some(_), Some(_)) => (self.len(el, "width", vw)?, self.len(el, "height", vh)?),
            (Some(_), None) => {
                let w = self.len(el, "width", vw)?;
                (w, w * nh / nw)
            }
            (None, Some(_)) => {
                let h = self.len(el, "height", vh)?;
                (h * nw / nh, h)
            }
            (None, None) => (nw, nh),
        };
        if w <= 0.0 || h <= 0.0 || !p.visible {
            return Ok(None);
        }
        let par = el.attr("preserveAspectRatio").unwrap_or_else(|| "xMidYMid meet".into());
        let par = par.trim();
        let placed = if par == "none" {
            Rect::new(x, y, x + w, y + h)
        } else {
            let s = if par.contains("slice") { (w / nw).max(h / nh) } else { (w / nw).min(h / nh) };
            let ax = if par.contains("xMin") { 0.0 } else if par.contains("xMax") { 1.0 } else { 0.5 };
            let ay = if par.contains("YMin") { 0.0 } else if par.contains("YMax") { 1.0 } else { 0.5 };
            let (iw, ih) = (nw * s, nh * s);
            let (ix, iy) = (x + (w - iw) * ax, y + (h - ih) * ay);
            Rect::new(ix, iy, ix + iw, iy + ih)
        };
        let pixelated = prop(el, "imageRendering").is_some_and(|v| matches!(v.trim(), "pixelated" | "crisp-edges"));
        let image = Node::Image { src: src.to_string(), x: placed.x0, y: placed.y0, width: placed.width(), height: placed.height(), opacity: 1.0, repeat: None, pixelated, area: None, smoothing: None, upload: None, snap: None };
        let frame = Rect::new(x, y, x + w, y + h);
        if placed.x0 < frame.x0 - 1e-9 || placed.y0 < frame.y0 - 1e-9 || placed.x1 > frame.x1 + 1e-9 || placed.y1 > frame.y1 + 1e-9 {
            // slice: what falls outside the box isn't drawn.
            let cut = Clip { x, y, width: w, height: h, radii: [0.0; 4], exclude: false, path: None, even_odd: false };
            out.push(Node::Group(Group { clip: Some(cut), ..plain(vec![image]) }));
        } else {
            out.push(image);
        }
        Ok(Some(frame))
    }
}

/// What clip-path and mask make of an element: a clip, a mask (by
/// luminance or not), or nothing drawn at all.
enum Masked {
    Clip(Clip),
    By(Vec<Node>, bool),
    Nothing,
}

/// What a filter does to the element.
pub enum Filtered {
    /// Nothing is drawn.
    Nothing,
    /// The element as it is.
    Unchanged,
    /// The element, cut to the filter's region.
    Cut(Rect),
    /// Effects, working in linear light or not, cut to a region; with
    /// `fills`, they make what is transparent visible, over the region.
    By { effects: Vec<Effect>, linear: bool, region: Option<Rect>, fills: bool },
    /// A picture the filter makes itself (`noise::Picture::src`), in the
    /// region, in place of the element.
    Made(String, Rect),
}

/// What a filter's primitives make, as far as ngm draws it: the element's
/// picture (`Source`) and what is done to it.
#[derive(Clone, Debug, PartialEq)]
enum Fx {
    Source,
    /// SourceAlpha: black where the picture is.
    Alpha,
    Blur(f64, Box<Fx>),
    Offset(f64, f64, Box<Fx>),
    /// A color everywhere (straight sRGB).
    Flood(Rgba),
    /// feComposite in: the first where the second is.
    In(Box<Fx>, Box<Fx>),
    /// feComposite out: the first where the second isn't.
    Out(Box<Fx>, Box<Fx>),
    /// Each over the ones before it (feMerge, feBlend normal, feComposite
    /// over); never one of these inside another, nor a transparent flood.
    Merge(Vec<Fx>),
    /// feColorMatrix: rows for red, green and blue (r, g, b, offset) and
    /// alpha times a number.
    Matrix([f64; 12], f64, Box<Fx>),
    /// feGaussianBlur with a deviation of its own each way.
    BlurBy(f64, f64, Box<Fx>),
    /// feTurbulence: noise, whatever the element draws.
    Noise(Turbulence),
    /// feColorMatrix, whole (four rows of r, g, b, a and an offset), over
    /// what holds noise: that is made a pixel at a time, so any matrix does.
    Full([f64; 20], Box<Fx>),
    /// feComponentTransfer: red, green, blue and alpha through functions
    /// (None leaves the channel).
    Transfer(Box<[Option<Transfer>; 4]>, Box<Fx>),
    /// feMorphology: made thicker (dilate) or thinner.
    Morph(Morph, Box<Fx>),
    /// feComposite arithmetic: k1·a·b + k2·a + k3·b + k4.
    Arith([f64; 4], Box<Fx>, Box<Fx>),
    /// feDiffuseLighting or feSpecularLighting on what is made of noise
    /// or floods.
    Light(Box<Light>, Box<Fx>),
    /// feBlend other than normal, `in` on `in2`, of what is made of noise
    /// or floods.
    Blend(Blend, Box<Fx>, Box<Fx>),
    /// feDisplacementMap: what is displaced, by a map made of noise or
    /// floods over the filter's region (x, y, width, height), its scale and
    /// the channels read each way.
    Displace(Box<Fx>, Box<Made>, [f64; 4], f64, [u8; 2]),
}

impl Fx {
    /// Whether noise is in it.
    fn noisy(&self) -> bool {
        match self {
            // Lighting fills its region whatever it lights: made like noise.
            Fx::Noise(_) | Fx::Light(..) => true,
            Fx::Source | Fx::Alpha | Fx::Flood(_) => false,
            Fx::Blur(_, x) | Fx::BlurBy(_, _, x) | Fx::Offset(_, _, x) | Fx::Matrix(_, _, x) | Fx::Full(_, x) | Fx::Transfer(_, x) | Fx::Morph(_, x) => x.noisy(),
            Fx::In(a, b) | Fx::Out(a, b) | Fx::Arith(_, a, b) | Fx::Blend(_, a, b) => a.noisy() || b.noisy(),
            Fx::Displace(x, ..) => x.noisy(),
            Fx::Merge(items) => items.iter().any(Fx::noisy),
        }
    }

    /// As a picture made without the element's (`noise::Made`), if it
    /// takes nothing from the element and nothing is blurred or moved.
    fn made(&self) -> Option<Made> {
        Some(match self {
            Fx::Noise(t) => Made::Noise(t.clone()),
            Fx::Flood(c) => Made::Flood(*c),
            Fx::Full(m, x) => Made::Matrix(*m, Box::new(x.made()?)),
            Fx::Matrix(m, a, x) => {
                let mut full = colors(*m);
                full[18] = *a;
                Made::Matrix(full, Box::new(x.made()?))
            }
            Fx::Transfer(t, x) => Made::Transfer(t.clone(), Box::new(x.made()?)),
            Fx::Light(l, x) => Made::Light(l.clone(), Box::new(x.made()?)),
            Fx::Blend(mode, a, b) => Made::Blend(*mode, Box::new(a.made()?), Box::new(b.made()?)),
            Fx::Merge(items) => Made::Over(items.iter().map(Fx::made).collect::<Option<_>>()?),
            Fx::In(a, b) => Made::In(Box::new(a.made()?), Box::new(b.made()?)),
            Fx::Out(a, b) => Made::Out(Box::new(a.made()?), Box::new(b.made()?)),
            Fx::Source | Fx::Alpha | Fx::Blur(..) | Fx::BlurBy(..) | Fx::Offset(..) | Fx::Morph(..) | Fx::Arith(..) | Fx::Displace(..) => return None,
        })
    }
}

/// An feDiffuseLighting's or feSpecularLighting's light and surface, as
/// Blink reads them (`FELighting`, `SVGFELightElement`): None without a
/// light.
fn lighting(c: &Element, p: &Paints) -> Result<Option<Light>, String> {
    let num = |el: &Element, k: &str, d: f64| -> Result<f64, String> {
        match el.attr(k) {
            None => Ok(d),
            Some(v) => number(&v).ok_or_else(|| format!("ngm can't read {k}=\"{v}\"")),
        }
    };
    // The first light in it counts.
    let Some(lamp) = c.c.iter().find_map(|n| match n {
        DomNode::Element(e) if matches!(e.t.as_str(), "feDistantLight" | "fePointLight" | "feSpotLight") => Some(e),
        _ => None,
    }) else {
        return Ok(None);
    };
    let at = || -> Result<[f64; 3], String> { Ok([num(lamp, "x", 0.0)?, num(lamp, "y", 0.0)?, num(lamp, "z", 0.0)?]) };
    let lamp = match lamp.t.as_str() {
        "feDistantLight" => {
            let (azimuth, elevation) = (num(lamp, "azimuth", 0.0)?.to_radians() as f32, num(lamp, "elevation", 0.0)?.to_radians() as f32);
            Lamp::Distant([(azimuth.cos() * elevation.cos()) as f64, (azimuth.sin() * elevation.cos()) as f64, elevation.sin() as f64])
        }
        "fePointLight" => Lamp::Point(at()?),
        _ => {
            let at = at()?;
            let toward = [num(lamp, "pointsAtX", 0.0)?, num(lamp, "pointsAtY", 0.0)?, num(lamp, "pointsAtZ", 0.0)?];
            let mut cone = num(lamp, "limitingConeAngle", 0.0)? as f32;
            if cone == 0.0 || !(-90.0..=90.0).contains(&cone) {
                cone = 90.0;
            }
            Lamp::Spot {
                at,
                toward: [toward[0] - at[0], toward[1] - at[1], toward[2] - at[2]],
                falloff: num(lamp, "specularExponent", 1.0)?.clamp(1.0, 128.0),
                cutoff: cone.to_radians().cos() as f64,
            }
        }
    };
    let v = prop(c, "lightingColor").unwrap_or_else(|| "white".into());
    let color = if v.trim().eq_ignore_ascii_case("currentcolor") { p.color } else { css::color(&v).ok_or_else(|| format!("ngm can't read lighting-color \"{v}\""))? };
    let color = [color[0], color[1], color[2]].map(|v| (v * 255.0).round() / 255.0);
    // Blink's lighting is specular when its specular constant is above 0,
    // else diffuse with the diffuse constant (none on feSpecularLighting).
    let (constant, shininess) = if c.t == "feSpecularLighting" {
        match num(c, "specularConstant", 1.0)? {
            k if k > 0.0 => (k, Some(num(c, "specularExponent", 1.0)?.clamp(1.0, 128.0))),
            _ => (0.0, None),
        }
    } else {
        (num(c, "diffuseConstant", 1.0)?.max(0.0), None)
    };
    Ok(Some(Light { lamp, color, constant, surface: num(c, "surfaceScale", 1.0)?, shininess }))
}

fn merge(items: Vec<Fx>) -> Fx {
    let mut out = Vec::new();
    for f in items {
        match f {
            Fx::Merge(inner) => out.extend(inner),
            Fx::Flood(c) if c[3] <= 0.0 => {}
            f => out.push(f),
        }
    }
    if out.len() == 1 { out.pop().unwrap() } else { Fx::Merge(out) }
}

/// An feColorMatrix as the effects on an element's picture can do it:
/// rows for red, green and blue that don't read alpha, and alpha scaled.
/// A matrix's alpha row as a table, where it reads alpha alone and is
/// more than a multiple of it (an offset, or a negative factor), and the
/// colors don't read alpha. Each byte is the row's value rounded, as a
/// matrix's result is held.
fn alpha_line(v: &[f64; 20]) -> Option<Transfer> {
    if [3, 8, 13, 15, 16, 17].iter().any(|&i| v[i] != 0.0) || (v[19] == 0.0 && v[18] >= 0.0) {
        return None;
    }
    // A table of 256 values is read at each byte's own value, and its
    // bytes truncated: each is put half a level up.
    let values = (0..256).map(|i| (((v[18] * i as f64 / 255.0 + v[19]).clamp(0.0, 1.0) * 255.0).round() + 0.5) as f32 / 255.0).collect();
    Some(Transfer::Table { values })
}

fn on_a_picture(v: &[f64; 20]) -> Result<([f64; 12], f64), &'static str> {
    if [3, 8, 13].iter().any(|&i| v[i] != 0.0) {
        return Err("ngm can't do a color matrix whose colors read alpha yet");
    }
    if [15, 16, 17, 19].iter().any(|&i| v[i] != 0.0) || v[18] < 0.0 {
        return Err("ngm can't do a color matrix whose alpha is more than a multiple of alpha yet");
    }
    let row = |r: usize| [v[r * 5], v[r * 5 + 1], v[r * 5 + 2], v[r * 5 + 4]];
    let (r, g, b) = (row(0), row(1), row(2));
    Ok(([r[0], r[1], r[2], r[3], g[0], g[1], g[2], g[3], b[0], b[1], b[2], b[3]], v[18]))
}

/// An feColorMatrix's matrix: four rows of r, g, b, a and an offset.
fn fe_color_matrix(c: &Element) -> Result<[f64; 20], String> {
    let values = c.attr("values");
    let numbers = || -> Result<Vec<f64>, String> {
        let v = values.clone().unwrap_or_default();
        v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<f64>().map_err(|_| format!("ngm can't read values=\"{v}\""))).collect()
    };
    let one = |d: f64| -> Result<f64, String> {
        match numbers()?.as_slice() {
            [] => Ok(d),
            [n] => Ok(*n),
            _ => Err(format!("ngm can't read values=\"{}\"", values.clone().unwrap_or_default())),
        }
    };
    match c.attr("type").as_deref().map(str::trim).unwrap_or("matrix") {
        "matrix" => {
            let v = numbers()?;
            if values.is_none() {
                return Ok(colors([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0]));
            }
            v.try_into().map_err(|_| format!("ngm can't read values=\"{}\" (20 numbers)", values.unwrap_or_default()))
        }
        "saturate" => Ok(colors(super::paint::color_matrix("saturate", one(1.0)?.max(0.0)).unwrap())),
        "hueRotate" => Ok(colors(super::paint::color_matrix("hue-rotate", one(0.0)?.to_radians()).unwrap())),
        // Alpha from the color's luminance, the color black.
        "luminanceToAlpha" => Ok([0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.2125, 0.7154, 0.0721, 0.0, 0.0]),
        t => Err(format!("ngm can't do type=\"{t}\" yet")),
    }
}

/// An feFuncR, feFuncG, feFuncB or feFuncA: None where it changes
/// nothing (`identity`, or no type). Parameters as Blink keeps them, in
/// single precision.
fn transfer_function(f: &Element) -> Result<Option<Transfer>, String> {
    let num = |k: &str, d: f32| -> Result<f32, String> {
        match f.attr(k) {
            None => Ok(d),
            Some(v) => v.trim().parse::<f32>().map_err(|_| format!("ngm can't read {k}=\"{v}\" on <{}>", f.t)),
        }
    };
    let values = || -> Result<Vec<f32>, String> {
        let v = f.attr("tableValues").unwrap_or_default();
        v.split(|ch: char| ch == ',' || ch.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<f32>().map_err(|_| format!("ngm can't read tableValues=\"{v}\" on <{}>", f.t))).collect()
    };
    Ok(Some(match f.attr("type").as_deref().map(str::trim) {
        None | Some("identity") => return Ok(None),
        Some("table") => Transfer::Table { values: values()? },
        Some("discrete") => Transfer::Discrete { values: values()? },
        Some("linear") => Transfer::Linear { slope: num("slope", 1.0)?, intercept: num("intercept", 0.0)? },
        Some("gamma") => Transfer::Gamma { amplitude: num("amplitude", 1.0)?, exponent: num("exponent", 1.0)?, offset: num("offset", 0.0)? },
        Some(t) => return Err(format!("ngm can't read type=\"{t}\" on <{}>", f.t)),
    }))
}

/// A matrix of the colors alone (rows of r, g, b and an offset) as a whole one.
fn colors(m: [f64; 12]) -> [f64; 20] {
    let mut full = [0.0; 20];
    for row in 0..3 {
        full[row * 5..row * 5 + 3].copy_from_slice(&m[row * 4..row * 4 + 3]);
        full[row * 5 + 4] = m[row * 4 + 3];
    }
    full[18] = 1.0;
    full
}

/// Whether everything in `nodes` is opaque where it is drawn (edges aside):
/// fills and strokes of opaque colors, nothing faded, masked or filtered.
/// A picture or text isn't known to be.
fn opaque(nodes: &[Node]) -> bool {
    let paint = |p: &Option<Paint>| match p {
        None => true,
        Some(Paint::Color(c)) => css::color(c).is_some_and(|c| c[3] >= 1.0),
        Some(Paint::Linear { stops, .. } | Paint::Radial { stops, .. } | Paint::Sweep { stops, .. } | Paint::Conical { stops, .. }) => stops.iter().all(|(_, c)| css::color(c).is_some_and(|c| c[3] >= 1.0)),
    };
    nodes.iter().all(|n| match n {
        Node::Path { style, .. } | Node::Rect { style, .. } | Node::Circle { style, .. } => style.opacity >= 1.0 && paint(&style.fill) && paint(&style.stroke),
        Node::Group(g) => g.opacity >= 1.0 && g.mask.is_none() && g.effects.is_empty() && g.bitmap.is_none() && opaque(&g.children),
        _ => false,
    })
}

/// `fx` as effects on the element's picture, in order. `opaque`: the
/// picture is (`opaque`), so its alpha made all or nothing is its alpha.
fn effects_of(fx: &Fx, linear: bool, opaque: bool) -> Result<Vec<Effect>, String> {
    const CANT: &str = "ngm can't draw what these primitives make yet";
    match fx {
        Fx::Source => Ok(Vec::new()),
        Fx::Blur(s, x) => {
            let mut e = effects_of(x, linear, opaque)?;
            if *s > 0.0 {
                e.push(Effect::Blur { radius: 2.0 * s });
            }
            Ok(e)
        }
        // A deviation of none one way blurs the other way only.
        Fx::BlurBy(sx, sy, x) => {
            let mut e = effects_of(x, linear, opaque)?;
            e.push(Effect::BlurBy { x: 2.0 * sx, y: 2.0 * sy });
            Ok(e)
        }
        Fx::Matrix(m, a, x) => {
            let mut e = effects_of(x, linear, opaque)?;
            e.push(Effect::Color { matrix: *m, opacity: *a });
            Ok(e)
        }
        Fx::Transfer(t, x) => {
            let mut e = effects_of(x, linear, opaque)?;
            let [red, green, blue, alpha] = (**t).clone();
            e.push(Effect::Table { rgb: None, alpha, red, green, blue });
            Ok(e)
        }
        Fx::Morph(m, x) => {
            let mut e = effects_of(x, linear, opaque)?;
            e.push(Effect::Morph(*m));
            Ok(e)
        }
        Fx::Displace(x, map, at, scale, channels) => {
            let mut e = effects_of(x, linear, opaque)?;
            e.push(Effect::Displace(displacement(map, *at, *scale, *channels, linear)));
            Ok(e)
        }
        // The picture is the last of them that is it (one under it is the
        // picture over itself: a glow of no blur).
        Fx::Merge(items) => match (items.as_slice(), items.iter().rposition(|f| *f == Fx::Source)) {
            // The picture with shadows and glows of it under it, each
            // under the ones after it (Figma's stacked shadows), and inner
            // shadows over it, each over the ones before. Over is
            // associative: the inner shadows go on the picture first, then
            // the shadows under that, the last first, each cast by the
            // picture as it was.
            (_, Some(at)) if at + 1 < items.len() || at >= 2 => {
                let (unders, overs) = (&items[..at], &items[at + 1..]);
                let mut e = Vec::new();
                for (i, over) in overs.iter().enumerate() {
                    let mut fx = inner_of(over, linear)?;
                    if let Effect::Shadow { source, .. } = &mut fx {
                        *source = i > 0;
                    }
                    e.push(fx);
                }
                for (i, under) in unders.iter().rev().enumerate() {
                    let mut fx = under_of(under, &Fx::Source, linear)?;
                    if let Effect::Shadow { source, .. } | Effect::Glow { source, .. } = &mut fx {
                        *source = i > 0 || !overs.is_empty();
                    }
                    // The first is cut out by what is there (the inner
                    // shadows keep to the picture); under it, the picture
                    // covers where the others would be cut, unless it is
                    // translucent: their cut would need its alpha, which
                    // is under the first's.
                    if let Effect::Shadow { cut, .. } = &mut fx
                        && i > 0
                        && *cut
                    {
                        if !opaque {
                            return Err("ngm can't cut more than one shadow out of what is translucent yet".into());
                        }
                        *cut = false;
                    }
                    e.push(fx);
                }
                Ok(e)
            }
            ([under, over], _) => {
                let mut e = effects_of(over, linear, opaque)?;
                e.push(under_of(under, over, linear)?);
                Ok(e)
            }
            _ => Err(CANT.into()),
        },
        _ => Err(CANT.into()),
    }
}

/// A displacement by a map made of noise or floods: its values as made,
/// not encoded (Skia reads them as numbers).
fn displacement(map: &Made, at: [f64; 4], scale: f64, channels: [u8; 2], linear: bool) -> crate::display::Displacement {
    crate::display::Displacement { x: scale, y: scale, channels, map: Picture { made: map.clone(), linear, raw: true }.src(), at }
}

/// An alpha made all or nothing: black, alpha times 127 or more
/// (Figma's `hardAlpha`).
fn hard(f: &Fx) -> bool {
    matches!(f, Fx::Matrix(m, a, x) if **x == Fx::Alpha && m.iter().all(|v| *v == 0.0) && *a >= 127.0)
}

/// What gives `fx` a color: a flood where it is, or a matrix that makes
/// one; and what is under that.
fn tinted(fx: &Fx, linear: bool) -> Result<(Option<Rgba>, &Fx), String> {
    Ok(match fx {
        Fx::In(a, b) => match &**a {
            Fx::Flood(c) => (Some(*c), &**b),
            _ => return Err("ngm can't draw what these primitives make yet".into()),
        },
        Fx::Matrix(m, a, b) if [0, 1, 2, 4, 5, 6, 8, 9, 10].iter().all(|&i| m[i] == 0.0) => {
            // Its constant colors are in the filter's space.
            let c = [m[3], m[7], m[11]].map(|v| {
                let v = v.clamp(0.0, 1.0);
                (if linear { if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } } else { v }) as f32
            });
            (Some([c[0], c[1], c[2], a.clamp(0.0, 1.0) as f32]), &**b)
        }
        _ => (None, fx),
    })
}

/// An inner shadow over the picture, as Figma makes one: in a color,
/// where the picture's alpha made all or nothing is less that alpha
/// moved and blurred (feComposite arithmetic, k2 = −1, k3 = 1).
fn inner_of(fx: &Fx, linear: bool) -> Result<Effect, String> {
    const CANT: &str = "ngm can't draw what these primitives make over the picture yet";
    let (color, body) = tinted(fx, linear)?;
    let Fx::Arith(k, a, b) = body else { return Err(CANT.into()) };
    if *k != [0.0, -1.0, 1.0, 0.0] || !hard(b) {
        return Err(CANT.into());
    }
    let (mut dx, mut dy, mut sigma) = (0.0, 0.0, 0.0);
    let mut body = &**a;
    loop {
        match body {
            Fx::Offset(x, y, b) => {
                (dx, dy) = (dx + x, dy + y);
                body = b;
            }
            Fx::Blur(s, b) if sigma == 0.0 => {
                sigma = *s;
                body = b;
            }
            _ => break,
        }
    }
    if !(hard(body) || *body == Fx::Alpha) {
        return Err(CANT.into());
    }
    let color = color.unwrap_or([0.0, 0.0, 0.0, 1.0]);
    Ok(Effect::Shadow { x: dx, y: dy, blur: 2.0 * sigma, color: css::hex(color), only: false, cut: false, morph: None, source: false, inner: true, hard: hard(body), displace: None })
}

/// What is under `over` as an effect: the same picture blurred (a glow),
/// or a shadow of it: its alpha (or that made all or nothing, as Figma's
/// `hardAlpha`), moved and blurred, in a color. Either made thicker or
/// thinner (feMorphology) before it is blurred: an outline, a spread.
fn under_of(under: &Fx, over: &Fx, linear: bool) -> Result<Effect, String> {
    const CANT: &str = "ngm can't draw what these primitives make yet";
    let (color, body) = tinted(under, linear)?;
    // Cut out where the picture is (feComposite out of its hard alpha).
    let (cut, mut body) = match body {
        Fx::Out(a, b) if hard(b) && *over == Fx::Source => (true, &**a),
        Fx::Out(..) => return Err(CANT.into()),
        _ => (false, body),
    };
    // Moved and blurred, in either order, made thicker or thinner and
    // then displaced before it is blurred (moving goes either side of
    // either).
    let (mut dx, mut dy, mut sigma) = (0.0, 0.0, 0.0);
    let (mut moved, mut blurred) = (false, false);
    let mut morph = None;
    let mut displace = None;
    loop {
        match body {
            Fx::Offset(x, y, b) if !moved => {
                (dx, dy, moved) = (*x, *y, true);
                body = b;
            }
            Fx::Blur(s, b) if !blurred && morph.is_none() && displace.is_none() => {
                (sigma, blurred) = (*s, true);
                body = b;
            }
            Fx::Displace(b, map, at, scale, channels) if displace.is_none() && morph.is_none() => {
                displace = Some(Box::new(displacement(map, *at, *scale, *channels, linear)));
                body = b;
            }
            Fx::Morph(m, b) if morph.is_none() => {
                morph = Some(*m);
                body = b;
            }
            _ => break,
        }
    }
    let black = [0.0, 0.0, 0.0, 1.0];
    let color = if body == over && color.is_some() {
        // In a color where `over` is.
        color.unwrap()
    } else if body == over {
        // `over` itself, blurred: a glow, if it isn't moved.
        if moved && (dx != 0.0 || dy != 0.0) || displace.is_some() {
            return Err(CANT.into());
        }
        return Ok(Effect::Glow { radius: 2.0 * sigma, color: None, strength: 1.0, morph, source: false });
    } else if *over == Fx::Source && (*body == Fx::Alpha || hard(body)) {
        // SourceAlpha is black; a color matrix or flood over it colors it.
        let c = color.unwrap_or(black);
        if color.is_none() { black } else { c }
    } else {
        return Err(CANT.into());
    };
    Ok(Effect::Shadow { x: dx, y: dy, blur: 2.0 * sigma, color: css::hex(color), only: false, cut, morph, source: false, inner: false, hard: hard(body), displace })
}

/// Where `transform-origin` puts the origin in `reference`: keywords,
/// percentages and lengths (px); None for what ngm can't read.
fn origin_of(v: &str, reference: Rect, u: &css::Units) -> Option<Point> {
    let words: Vec<&str> = v.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 || words.get(2).is_some_and(|z| length(z, 0.0, u) != Some(0.0)) {
        return None;
    }
    // Keywords that name an axis go to it, whatever the order; lengths
    // are x then y; what is left is the center.
    let (w, h) = (reference.width(), reference.height());
    let (mut x, mut y) = (None, None);
    for (i, word) in words.iter().take(2).enumerate() {
        match *word {
            "top" => y = Some(0.0),
            "bottom" => y = Some(h),
            "left" => x = Some(0.0),
            "right" => x = Some(w),
            "center" => {}
            _ if i == 0 => x = Some(length(word, w, u)?),
            _ => y = Some(length(word, h, u)?),
        }
    }
    Some(Point::new(reference.x0 + x.unwrap_or(w / 2.0), reference.y0 + y.unwrap_or(h / 2.0)))
}

thread_local! {
    /// A pattern's copies of a shape as one path, by what they are copies
    /// of and where (`Lower::pattern`).
    static TILED: RefCell<Vec<(String, String)>> = const { RefCell::new(Vec::new()) };
}

/// `path` with `style`, its fill in `space` when there is one: the path
/// taken into that space and drawn back out of it.
fn fill_in(path: &BezPath, style: Style, space: Option<Affine>) -> Option<Node> {
    let Some(space) = space else { return Some(Node::Path { d: path.to_svg(), style }) };
    if space.determinant().abs() < 1e-12 {
        return None;
    }
    let mut inner = path.clone();
    inner.apply_affine(space.inverse());
    Some(Node::Group(Group { matrix: Some(space.as_coeffs()), ..plain(vec![Node::Path { d: inner.to_svg(), style }]) }))
}

fn plain(children: Vec<Node>) -> Group {
    Group::of(children)
}

fn fade(hex: &str, opacity: f64) -> String {
    if opacity >= 1.0 {
        return hex.to_string();
    }
    let mut c = css::color(hex).unwrap_or([0.0; 4]);
    c[3] *= opacity as f32;
    css::hex(c)
}

/// The viewBox onto a `w` by `h` viewport, as preserveAspectRatio says.
fn fit(el: &Element, w: f64, h: f64) -> Affine {
    let Some((x, y, vw, vh)) = view_box(el).filter(|v| v.2 > 0.0 && v.3 > 0.0) else { return Affine::IDENTITY };
    let par = el.attr("preserveAspectRatio").unwrap_or_else(|| "xMidYMid meet".into());
    if par.trim() == "none" {
        return Affine::scale_non_uniform(w / vw, h / vh) * Affine::translate((-x, -y));
    }
    let slice = par.contains("slice");
    let s = if slice { (w / vw).max(h / vh) } else { (w / vw).min(h / vh) };
    let (free_x, free_y) = (w - vw * s, h - vh * s);
    let ax = if par.contains("xMin") { 0.0 } else if par.contains("xMax") { 1.0 } else { 0.5 };
    let ay = if par.contains("YMin") { 0.0 } else if par.contains("YMax") { 1.0 } else { 0.5 };
    Affine::translate((free_x * ax, free_y * ay)) * Affine::scale(s) * Affine::translate((-x, -y))
}

/// An SVG `<filter>` on a box of the page (`filter: url(#id)` on an
/// element outside an `<svg>`): what it comes to, for `own`, the box's
/// border box in its own space (its bounding box, and where its user
/// space starts), drawing `drawn`. `color` is the box's. `shown`: the
/// filter's `<svg>` is (not `display: none`, nor in something that is).
///
/// With it, whether the filter's last primitive works in linear light
/// (None if none is made): Chromium leaves what it makes in that space
/// for the filter functions after it in the list, and converts the whole
/// to sRGB at the end (`FilterEffectBuilder::BuildFilterOperations`).
pub fn filter_on_box(filter: &Element, shown: bool, own: Rect, drawn: &[Node], color: Rgba, units: css::Units, text: &mut Text) -> Result<(Filtered, Option<bool>), String> {
    // From an <svg> that isn't shown, a filter whose primitives all need
    // style for their color is none (measured: the box is drawn as it is;
    // an element in an <svg> isn't drawn).
    let primitives: Vec<&Element> = filter.c.iter().filter_map(|c| if let DomNode::Element(c) = c { Some(c) } else { None }).filter(|c| c.t.starts_with("fe")).collect();
    if !shown && !primitives.is_empty() && primitives.iter().all(|c| matches!(c.t.as_str(), "feFlood" | "feDropShadow" | "feDiffuseLighting" | "feSpecularLighting")) {
        return Ok((Filtered::Unchanged, None));
    }
    let id = filter.attr("id").unwrap_or_default();
    let ids = HashMap::from([(id.clone(), filter)]);
    let p = initial(color);
    let viewport = (units.viewport.0 as f64, units.viewport.1 as f64);
    let none = Defs::default();
    let l = Lower { gradients: HashMap::new(), ids, units, text: RefCell::new(text), root: p.clone(), depth: Cell::new(0), context: RefCell::new(None), outer: Cell::new(None), unstyled: Cell::new(!shown), last_linear: Cell::new(None), defs: &none, svg: std::ptr::null(), ctm: Cell::new(Affine::IDENTITY), fixed: false, measuring: false };
    let out = l.filter(&format!("url(#{id})"), &p, viewport, own, drawn)?;
    Ok((out, l.last_linear.get()))
}

/// The painting properties everything starts from.
fn initial(color: Rgba) -> Paints {
    Paints {
        fill: Some("black".into()),
        stroke: None,
        stroke_width: 1.0,
        fill_opacity: 1.0,
        stroke_opacity: 1.0,
        cap: None,
        join: None,
        dash: None,
        dash_offset: 0.0,
        even_odd: false,
        miter: 4.0,
        stroke_first: false,
        markers_at: 2,
        markers: [None, None, None],
        visible: true,
        color,
        anchor: "start".into(),
        baseline: "auto".into(),
        preserve: false,
    }
}

/// An `<svg>` element drawn into its content box `b`; `color` is what
/// currentColor means.
///
/// `defs`: the page's `<svg>`s' elements by id, which `url(#id)` and
/// `<use>` here may name (Chromium looks the whole document up); `el` is
/// the copy among them when it is one of the page's.
pub fn lower(el: &Element, b: Rect, color: Rgba, style: &super::style::HashMap<String, String>, units: css::Units, text: &mut Text, defs: &Defs) -> Result<Vec<Node>, String> {
    let mut ids = HashMap::new();
    collect_ids(&el.c, &mut ids);
    let mut gradients = HashMap::new();
    collect_gradients(&ids, &mut gradients)?;
    let p = initial(color);
    let root = rooted(el, style);
    let viewport = view_box(el).map_or((b.width(), b.height()), |v| (v.2, v.3));
    let fitted = fit(el, b.width(), b.height());
    let outer = (fitted.determinant().abs() > 1e-12).then(|| fitted.inverse().transform_rect_bbox(Rect::new(0.0, 0.0, b.width(), b.height())));
    let l = Lower { gradients, ids, units, text: RefCell::new(text), root: p.clone(), depth: Cell::new(0), context: RefCell::new(None), outer: Cell::new(outer), unstyled: Cell::new(false), last_linear: Cell::new(None), defs, svg: el, ctm: Cell::new(linear(fitted)), fixed: has_fixed_strokes(el), measuring: false };
    let mut out = Vec::new();
    l.element(&root, &p, viewport, &mut out)?;
    let place = Affine::translate((b.x0, b.y0)) * fitted;
    Ok(vec![Node::Group(Group { matrix: Some(place.as_coeffs()), ..plain(out) })])
}

/// What getComputedTextLength() gives each `<text>` in `el` (a shown
/// `<svg>`'s styled copy) that is numbered for measuring (`Element::i`):
/// the advance of its characters, letter and word spacing in, where they
/// are placed left out. Wherever it is, in `<defs>` too, as Chromium
/// measures it (lottie-web measures its fonts with a `<text>` there); one
/// not shown has none.
pub fn text_lengths(el: &Element, color: Rgba, style: &super::style::HashMap<String, String>, units: css::Units, text: &mut Text, defs: &Defs, out: &mut Vec<(u32, f64)>) -> Result<(), String> {
    if !has_numbered_text(el) {
        return Ok(());
    }
    let mut ids = HashMap::new();
    collect_ids(&el.c, &mut ids);
    let p = initial(color);
    let root = rooted(el, style);
    let viewport = view_box(el).map_or((300.0, 150.0), |v| (v.2, v.3));
    let l = Lower { gradients: HashMap::new(), ids, units, text: RefCell::new(text), root: p.clone(), depth: Cell::new(0), context: RefCell::new(None), outer: Cell::new(None), unstyled: Cell::new(false), last_linear: Cell::new(None), defs, svg: el, ctm: Cell::new(Affine::IDENTITY), fixed: false, measuring: true };
    let p = l.paints(&root, &p, viewport)?;
    l.text_lengths(&root, &p, viewport, out)
}

fn has_numbered_text(el: &Element) -> bool {
    el.c.iter().any(|c| matches!(c, DomNode::Element(c) if (c.t == "text" && c.i.is_some()) || has_numbered_text(c)))
}

impl Lower<'_, '_> {
    fn text_lengths(&self, el: &Element, p: &Paints, viewport: (f64, f64), out: &mut Vec<(u32, f64)>) -> Result<(), String> {
        for c in &el.c {
            let DomNode::Element(c) = c else { continue };
            if prop(c, "display").as_deref() == Some("none") {
                continue;
            }
            let inner = self.paints(c, p, viewport)?;
            if c.t == "text" {
                if let Some(i) = c.i {
                    out.push((i, self.text_length(c, &inner, viewport).map_err(|e| format!("{e}, measuring {}", super::describe(c)))?));
                }
            } else {
                self.text_lengths(c, &inner, viewport, out)?;
            }
        }
        Ok(())
    }

    fn text_length(&self, el: &Element, p: &Paints, viewport: (f64, f64)) -> Result<f64, String> {
        let font = Font::of(el)?;
        let mut pieces = vec![Piece { spans: Vec::new(), x: None, y: None, dx: 0.0, dy: 0.0, anchor: p.anchor.clone() }];
        let mut space = true;
        self.spans(el, p, &font, viewport, &mut pieces, &mut space)?;
        if let Some(last) = pieces.iter_mut().rev().flat_map(|piece| piece.spans.iter_mut().rev()).find(|s| !s.text.is_empty())
            && last.text.ends_with(' ')
            && space
        {
            last.text.pop();
        }
        let mut text = self.text.borrow_mut();
        let node = TextNode {
            text: String::new(),
            stretch: Some(font.stretch),
            x: 0.0,
            y: 0.0,
            size: font.size,
            weight: font.weight,
            font: Some(font.family.clone()),
            color: None,
            align: Some("left".into()),
            max_width: None,
            letter_spacing: font.letter_spacing,
            line_height: None,
            leading: None,
            italic: font.italic,
            opacity: 1.0,
            blurred: false,
            spans: Vec::new(),
            clamp: None,
            ellipsis: None,
            indent: None,
            wrap: Default::default(),
            inlines: Vec::new(),
            upright: None,
            words: false,
            around: Vec::new(),
        };
        // Each piece's width in 1/64 px, rounded up (Blink's LayoutUnit,
        // measured: 322.3633 is 322.375).
        Ok(pieces.into_iter().filter(|piece| !piece.empty()).map(|piece| (text.advance(&TextNode { spans: piece.spans, ..node.clone() }) * 64.0).ceil() / 64.0).sum())
    }
}

/// An `<svg>` as the group its children are drawn in: the painting
/// properties of its box (`style`) on it, what the page puts on the box
/// taken off.
fn rooted(el: &Element, style: &super::style::HashMap<String, String>) -> Element {
    // The svg's own painting attributes apply to its children.
    let mut root = el.clone();
    // Style sheets' painting properties (`fill-current`, `stroke-2`) beat
    // the attributes.
    for key in ["fill", "stroke", "strokeWidth", "strokeLinecap", "strokeLinejoin", "strokeDasharray", "strokeDashoffset", "fillOpacity", "strokeOpacity", "fillRule"] {
        if let Some(v) = style.get(key) {
            root.s.insert(key.to_string(), Value::String(v.clone()));
        }
    }
    root.t = "g".into();
    root.a.remove("transform");
    root.a.remove("opacity");
    // The <svg>'s box is the page's: its opacity, transform, filter
    // functions, clip and blending are put on it there (`paint.rs`), as
    // on any box, not once more on what is in it. An SVG filter, mask or
    // clip path it names is still looked up here.
    for key in ["opacity", "transform", "translate", "rotate", "scale", "transformOrigin", "transformBox", "mixBlendMode", "isolation", "maskImage", "offsetPath", "outlineStyle", "backdropFilter", "display"] {
        root.s.remove(key);
    }
    for key in ["filter", "mask", "clipPath"] {
        if root.s.get(key).and_then(Value::as_str).is_some_and(|v| !v.contains("url(")) {
            root.s.remove(key);
        }
    }
    root
}

/// Nothing drawn over `r`: what a filter that fills its region is given
/// to cover it (the effects work on the pixels their layer covers).
pub fn region_rect(r: Rect) -> Node {
    let style = Style { fill: None, stroke: None, stroke_width: 1.0, opacity: 1.0, cap: None, join: None, miter: None, dash: None, dash_offset: 0.0, even_odd: false, blur: 0.0 };
    Node::Rect { x: r.x0, y: r.y0, width: r.width(), height: r.height(), radius: 0.0, radii: None, style }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_are_measured_from_their_props() {
        let m = |tag: &str, props: &str, at: f64| measure(tag, props, at);
        // A line: its length, a point along it (clamped), its box.
        let line = m("line", r#"{"x1":0,"y1":0,"x2":30,"y2":40}"#, 25.0).unwrap();
        assert_eq!(line, [50.0, 15.0, 20.0, 0.0, 0.0, 30.0, 40.0]);
        assert_eq!(m("line", r#"{"x1":0,"y1":0,"x2":30,"y2":40}"#, 99.0).unwrap()[1..3], [30.0, 40.0]);
        // A closed path counts its closing side; moves count nothing.
        assert!((m("path", r#"{"d":"M0 0 H10 V10 Z M50 50 h5"}"#, 0.0).unwrap()[0] - (20.0 + 200f64.sqrt() + 5.0)).abs() < 1e-6);
        let circle = m("circle", r#"{"cx":10,"cy":10,"r":5,"style":{"strokeWidth":3}}"#, 0.0).unwrap();
        assert!((circle[0] - 10.0 * std::f64::consts::PI).abs() < 0.01, "{circle:?}");
        assert_eq!(circle[1..], [15.0, 10.0, 5.0, 5.0, 10.0, 10.0]);
        let e = m("circle", r#"{"cx":10,"cy":10,"r":"50%"}"#, 0.0).unwrap_err();
        assert!(e.contains("r=\"50%\""), "{e}");
    }

    #[test]
    fn icon() {
        let el: Element = serde_json::from_str(
            r##"{"t":"svg","a":{"width":24,"height":24,"viewBox":"0 0 24 24","fill":"none","stroke":"currentColor","strokeWidth":2,"strokeLinecap":"round"},
                "c":[{"t":"circle","a":{"cx":12,"cy":12,"r":10}},{"t":"path","a":{"d":"M12 6v6l4 2"}}]}"##,
        )
        .unwrap();
        assert_eq!(natural_size(&el), (24.0, 24.0));
        let nodes = lower(&el, Rect::new(0.0, 0.0, 48.0, 48.0), [1.0, 0.0, 0.0, 1.0], &Default::default(), css::Units { font_size: 16.0, root_font_size: 16.0, viewport: (100.0, 100.0) }, &mut Text::default(), &Defs::default()).unwrap();
        let Node::Group(g) = &nodes[0] else { panic!() };
        assert_eq!(g.matrix.unwrap()[0], 2.0);
        assert_eq!(g.children.len(), 2);
        let Node::Path { style, .. } = &g.children[0] else { panic!() };
        assert!(style.fill.is_none());
        assert!(matches!(&style.stroke, Some(Paint::Color(c)) if c == "#ff0000ff"));
        assert_eq!(style.cap.as_deref(), Some("round"));
    }

    const UNITS: css::Units = css::Units { font_size: 10.0, root_font_size: 16.0, viewport: (100.0, 100.0) };

    /// The first group with effects, and the clip of the group around it.
    /// The first group with a clip.
    fn clipped(nodes: &[Node]) -> Option<(&Group, ())> {
        nodes.iter().find_map(|n| match n {
            Node::Group(g) if g.clip.is_some() => Some((g, ())),
            Node::Group(g) => clipped(&g.children),
            _ => None,
        })
    }

    fn effects(nodes: &[Node]) -> Option<(&Group, Option<&Clip>)> {
        fn walk<'a>(nodes: &'a [Node], clip: Option<&'a Clip>) -> Option<(&'a Group, Option<&'a Clip>)> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) if !g.effects.is_empty() => Some((g, clip)),
                Node::Group(g) => walk(&g.children, g.clip.as_ref()),
                _ => None,
            })
        }
        walk(nodes, None)
    }

    #[test]
    fn filters() {
        let with = |filter: &str, attrs: &str| draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f"{attrs}}},"c":[{filter}]}},{{"t":"rect","a":{{"width":10,"height":10,"fill":"#f97316","filter":"url(#f)"}}}}]}}"##));
        // A blur, in linear light, cut to the region: -10% and 120% of the box.
        let nodes = with(r#"{"t":"feGaussianBlur","a":{"stdDeviation":4}}"#, "").unwrap();
        let (g, clip) = effects(&nodes).unwrap();
        assert!(matches!(g.effects[..], [Effect::Blur { radius }] if radius == 8.0) && g.linear);
        let c = clip.unwrap();
        assert!([c.x, c.y, c.width, c.height].iter().zip([-1.0, -1.0, 12.0, 12.0]).all(|(a, b)| (a - b).abs() < 1e-9));
        // sRGB as asked, and `auto` too (as in Chromium).
        for space in ["sRGB", "auto"] {
            let nodes = with(r#"{"t":"feGaussianBlur","a":{"stdDeviation":4}}"#, &format!(r#","colorInterpolationFilters":"{space}""#)).unwrap();
            assert!(!effects(&nodes).unwrap().0.linear);
        }
        // A glow: the blur under the picture.
        let glow = r#"{"t":"feGaussianBlur","a":{"stdDeviation":3,"result":"b"}},{"t":"feMerge","c":[{"t":"feMergeNode","a":{"in":"b"}},{"t":"feMergeNode","a":{"in":"SourceGraphic"}}]}"#;
        assert!(matches!(effects(&with(glow, "").unwrap()).unwrap().0.effects[..], [Effect::Glow { radius, color: None, .. }] if radius == 6.0));
        // feDropShadow, and the same made of primitives.
        let drop = r##"{"t":"feDropShadow","a":{"dx":3,"dy":4,"stdDeviation":2,"floodColor":"#ff0000","floodOpacity":0.5}}"##;
        let classic = r##"{"t":"feGaussianBlur","a":{"in":"SourceAlpha","stdDeviation":2}},{"t":"feOffset","a":{"dx":3,"dy":4,"result":"o"}},{"t":"feFlood","a":{"floodColor":"#ff0000","floodOpacity":0.5}},{"t":"feComposite","a":{"in2":"o","operator":"in"}},{"t":"feMerge","c":[{"t":"feMergeNode"},{"t":"feMergeNode","a":{"in":"SourceGraphic"}}]}"##;
        for f in [drop, classic] {
            let nodes = with(f, "").unwrap();
            let e = &effects(&nodes).unwrap().0.effects;
            assert!(matches!(&e[..], [Effect::Shadow { x, y, blur, color, only: false, cut: false, morph: None, .. }] if *x == 3.0 && *y == 4.0 && *blur == 4.0 && color == "#ff000080"), "{e:?}");
        }
        // Figma's drop shadow: cut out where the shape is.
        let figma = r#"{"t":"feFlood","a":{"floodOpacity":0,"result":"BackgroundImageFix"}},{"t":"feColorMatrix","a":{"in":"SourceAlpha","type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0","result":"hardAlpha"}},{"t":"feOffset","a":{"dy":4}},{"t":"feGaussianBlur","a":{"stdDeviation":2}},{"t":"feComposite","a":{"in2":"hardAlpha","operator":"out"}},{"t":"feColorMatrix","a":{"type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0.25 0"}},{"t":"feBlend","a":{"mode":"normal","in2":"BackgroundImageFix","result":"effect1_dropShadow"}},{"t":"feBlend","a":{"mode":"normal","in":"SourceGraphic","in2":"effect1_dropShadow","result":"shape"}}"#;
        let nodes = with(figma, r#","colorInterpolationFilters":"sRGB""#).unwrap();
        let e = &effects(&nodes).unwrap().0.effects;
        assert!(matches!(&e[..], [Effect::Shadow { x, y, blur, color, cut: true, .. }] if *x == 0.0 && *y == 4.0 && *blur == 4.0 && color == "#00000040"), "{e:?}");
        // A blur of its own amount each way (a digit rolling by).
        let nodes = with(r#"{"t":"feGaussianBlur","a":{"stdDeviation":"0 6"}}"#, "").unwrap();
        let e = &effects(&nodes).unwrap().0.effects;
        assert!(matches!(&e[..], [Effect::BlurBy { x, y }] if *x == 0.0 && *y == 12.0), "{e:?}");
        // A url() naming nothing: drawn without it. No primitives: not drawn.
        let plain = draw(r##"{"t":"svg","c":[{"t":"rect","a":{"width":10,"height":10,"filter":"url(#none)"}}]}"##).unwrap();
        assert!(effects(&plain).is_none() && !format!("{plain:?}").contains("clip: Some"));
        let empty = with("", "").unwrap();
        assert!(!format!("{empty:?}").contains("Path"));
        // What ngm can't do stops.
        for (f, says) in [
            (r#"{"t":"feGaussianBlur","a":{"in":"BackgroundImage","stdDeviation":2}}"#, "BackgroundImage"),
            (r#"{"t":"feDropShadow","a":{"dx":3,"dy":4,"stdDeviation":"2 4"}}"#, "one way"),
            (r#"{"t":"feComposite","a":{"operator":"arithmetic"}}"#, "can't draw"),
            // A shadow cast by a shadow and the picture.
            (r#"{"t":"feDropShadow"},{"t":"feDropShadow"}"#, "can't draw"),
        ] {
            let e = with(f, "").unwrap_err();
            assert!(e.contains("filter #f") && e.contains(says), "{e}");
        }
        // hardAlpha of something translucent: cast as if opaque.
        let nodes = draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f","colorInterpolationFilters":"sRGB"}},"c":[{figma}]}},{{"t":"rect","a":{{"width":10,"height":10,"fill":"#f97316","fillOpacity":0.5,"filter":"url(#f)"}}}}]}}"##)).unwrap();
        assert!(matches!(&effects(&nodes).unwrap().0.effects[..], [Effect::Shadow { cut: true, hard: true, .. }]));
        // CSS's filter functions: in display values, not cut.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"rect","a":{"width":10,"height":10},"s":{"filter":"blur(2px)"}}]}"##).unwrap();
        let (g, clip) = effects(&nodes).unwrap();
        assert!(matches!(g.effects[..], [Effect::Blur { radius }] if radius == 4.0) && !g.linear && clip.is_none());
    }

    fn draw(json: &str) -> Result<Vec<Node>, String> {
        let el: Element = serde_json::from_str(json).unwrap();
        lower(&el, Rect::new(0.0, 0.0, 100.0, 100.0), [0.0, 0.0, 0.0, 1.0], &Default::default(), UNITS, &mut Text::default(), &Defs::default())
    }

    #[test]
    fn patterns_fill_shapes_with_copies_of_their_tile() {
        fn paths(n: &Node, out: &mut Vec<(String, usize)>, groups: &mut usize) {
            match n {
                Node::Path { d, .. } => out.push((d.clone(), d.matches('M').count())),
                Node::Group(g) => {
                    *groups += 1;
                    g.children.iter().for_each(|c| paths(c, out, groups));
                }
                _ => {}
            }
        }
        let drawn = |pattern: &str, shape: &str| {
            let nodes = draw(&format!(r##"{{"t":"svg","c":[{pattern},{shape}]}}"##)).unwrap();
            let (mut out, mut groups) = (Vec::new(), 0);
            nodes.iter().for_each(|n| paths(n, &mut out, &mut groups));
            (nodes, out, groups)
        };
        // Dots that stay in their tile: every copy in one path, cut to the
        // shape. A 40 by 20 box of 10 by 10 tiles holds 8.
        let dots = r##"{"t":"pattern","a":{"id":"p","width":10,"height":10,"patternUnits":"userSpaceOnUse"},"c":[{"t":"circle","a":{"cx":5,"cy":5,"r":2,"fill":"red"}}]}"##;
        let (nodes, out, _) = drawn(dots, r##"{"t":"rect","a":{"x":10,"y":20,"width":40,"height":20,"fill":"url(#p)"}}"##);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].1, 8);
        fn shaped(n: &Node) -> usize {
            match n {
                Node::Group(g) => g.clip.as_ref().is_some_and(|c| c.path.is_some()) as usize + g.children.iter().map(shaped).sum::<usize>(),
                _ => 0,
            }
        }
        assert_eq!(nodes.iter().map(shaped).sum::<usize>(), 1);
        // A box that starts between tiles takes in the ones it cuts.
        let (_, out, _) = drawn(dots, r##"{"t":"rect","a":{"x":15,"y":20,"width":40,"height":20,"fill":"url(#p)","stroke":"blue"}}"##);
        assert_eq!((out[0].1, out.len()), (10, 2));
        // Content that reaches out of its tile: a group a tile, each cut.
        let big = r##"{"t":"pattern","a":{"id":"p","width":10,"height":10,"patternUnits":"userSpaceOnUse"},"c":[{"t":"circle","a":{"cx":0,"cy":0,"r":6,"fill":"red"}}]}"##;
        let (nodes, out, _) = drawn(big, r##"{"t":"rect","a":{"width":30,"height":20,"fill":"url(#p)"}}"##);
        assert_eq!(out.len(), 6);
        fn cuts(n: &Node) -> usize {
            match n {
                Node::Group(g) => g.clip.as_ref().is_some_and(|c| c.path.is_none()) as usize + g.children.iter().map(cuts).sum::<usize>(),
                _ => 0,
            }
        }
        assert_eq!(nodes.iter().map(cuts).sum::<usize>(), 6);
        // Bounding-box units (the default): a quarter of the box each way.
        let quarters = r##"{"t":"pattern","a":{"id":"p","width":0.25,"height":0.5,"patternContentUnits":"objectBoundingBox"},"c":[{"t":"rect","a":{"width":0.1,"height":0.1,"fill":"red"}}]}"##;
        let (_, out, _) = drawn(quarters, r##"{"t":"rect","a":{"x":10,"y":10,"width":80,"height":40,"fill":"url(#p)"}}"##);
        assert_eq!(out.len(), 8);
        // A tile of no size paints nothing; a stroke can't be one yet.
        let none = r##"{"t":"pattern","a":{"id":"p","width":0,"height":10,"patternUnits":"userSpaceOnUse"},"c":[{"t":"rect","a":{"width":5,"height":5}}]}"##;
        assert!(drawn(none, r##"{"t":"rect","a":{"width":30,"height":20,"fill":"url(#p)"}}"##).1.is_empty());
    }

    #[test]
    fn noise_is_a_picture_in_the_filters_region() {
        // feTurbulence, and a matrix and a merge of it: a picture named by
        // what it is made of, in the region, whatever the rect draws.
        let filter = |primitives: &str, region: &str| format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f"{region}}},"c":[{primitives}]}},{{"t":"rect","a":{{"x":10,"y":20,"width":50,"height":40,"filter":"url(#f)"}}}}]}}"##);
        let picture = |primitives: &str, region: &str| -> (Picture, [f64; 4]) {
            let nodes = draw(&filter(primitives, region)).unwrap();
            fn find(n: &Node) -> Option<(String, [f64; 4])> {
                match n {
                    Node::Image { src, x, y, width, height, .. } => Some((src.clone(), [*x, *y, *width, *height])),
                    Node::Group(g) => g.children.iter().find_map(find),
                    _ => None,
                }
            }
            let (src, place) = nodes.iter().find_map(find).unwrap();
            (Picture::named(&src).unwrap().unwrap(), place)
        };
        let turbulence = r##"{"t":"feTurbulence","a":{"type":"fractalNoise","baseFrequency":"0.8 0.4","numOctaves":3,"seed":7,"stitchTiles":"stitch"}}"##;
        let (made, place) = picture(turbulence, "");
        // The default region: a tenth of the box more on each side (the
        // tile, its size in whole pixels).
        assert!(place.iter().zip([5.0, 16.0, 60.0, 48.0]).all(|(a, b)| (a - b).abs() < 1e-9), "{place:?}");
        let noise = Turbulence { fractal: true, frequency: (0.8, 0.4), octaves: 3, seed: 7.0, tile: Some((60.0, 48.0)) };
        assert_eq!(made, Picture { made: Made::Noise(noise.clone()), linear: true, raw: false });
        // Gray, in sRGB, in a region given: any matrix does over noise.
        let gray = format!(r##"{turbulence},{{"t":"feColorMatrix","a":{{"type":"matrix","values":"0 0 0 0 1  0 0 0 0 1  0 0 0 0 1  2 0 0 0 -1"}}}}"##);
        let (made, place) = picture(&gray, r##","filterUnits":"userSpaceOnUse","x":0,"y":0,"width":100,"height":80,"colorInterpolationFilters":"sRGB""##);
        assert_eq!(place, [0.0, 0.0, 100.0, 80.0]);
        let Made::Matrix(m, inner) = &made.made else { panic!("{made:?}") };
        assert_eq!((m[4], m[15], m[19], made.linear), (1.0, 2.0, -1.0, false));
        assert_eq!(**inner, Made::Noise(Turbulence { tile: Some((100.0, 80.0)), ..noise }));
        // The defaults: turbulence, one octave, no frequency, not stitched.
        let (made, _) = picture(r##"{"t":"feTurbulence"}"##, "");
        assert_eq!(made.made, Made::Noise(Turbulence { fractal: false, frequency: (0.0, 0.0), octaves: 1, seed: 0.0, tile: None }));
        // Paper: noise lit, multiplied onto a flood.
        let paper = r##"{"t":"feTurbulence","a":{"result":"h"}},{"t":"feDiffuseLighting","a":{"in":"h","surfaceScale":2,"lightingColor":"#ff0000","result":"lit"},"c":[{"t":"feDistantLight","a":{"azimuth":90,"elevation":90}}]},{"t":"feFlood","a":{"floodColor":"#00ff00","result":"f"}},{"t":"feBlend","a":{"in":"lit","in2":"f","mode":"multiply"}}"##;
        let (made, _) = picture(paper, "");
        let Made::Blend(Blend::Multiply, lit, flood) = &made.made else { panic!("{made:?}") };
        let Made::Light(light, _) = &**lit else { panic!("{lit:?}") };
        assert_eq!((light.color, light.surface, light.shininess, light.constant), ([1.0, 0.0, 0.0], 2.0, None, 1.0));
        let Lamp::Distant(way) = light.lamp else { panic!() };
        assert!(way[0].abs() < 1e-6 && way[1].abs() < 1e-6 && (way[2] - 1.0).abs() < 1e-6, "{way:?}");
        assert_eq!(**flood, Made::Flood([0.0, 1.0, 0.0, 1.0]));
        // Specular, a spot light, its cone; with no light, nothing.
        let spot = r##"{"t":"feTurbulence"},{"t":"feSpecularLighting","a":{"specularExponent":300},"c":[{"t":"feSpotLight","a":{"x":1,"y":2,"z":3,"pointsAtX":1,"pointsAtY":2,"limitingConeAngle":60}}]}"##;
        let Made::Light(light, _) = picture(spot, "").0.made else { panic!() };
        assert_eq!(light.shininess, Some(128.0));
        let Lamp::Spot { at, toward, falloff, cutoff } = light.lamp else { panic!() };
        assert_eq!((at, toward, falloff), ([1.0, 2.0, 3.0], [0.0, 0.0, -3.0], 1.0));
        assert!((cutoff - 0.5).abs() < 1e-6);
        assert!(draw(&filter(r##"{"t":"feTurbulence"},{"t":"feDiffuseLighting"}"##, "")).unwrap().iter().all(|n| !matches!(n, Node::Image { .. })));
    }

    #[test]
    fn styles_beat_attributes() {
        // A style sheet's fill (in `s`, as cascaded) over the attribute;
        // an em length in the element's style; `inherit` is the parent's.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"g","a":{"fill":"blue"},"c":[
            {"t":"rect","s":{"fill":"#ff0000","width":"2em"},"a":{"fill":"green","width":5,"height":5}},
            {"t":"rect","s":{"fill":"inherit"},"a":{"width":5,"height":5}}]}]}"##).unwrap();
        let Node::Group(root) = &nodes[0] else { panic!() };
        let paths: Vec<_> = root.children.iter().filter_map(|n| if let Node::Path { d, style } = n { Some((d, style)) } else { None }).collect();
        assert!(matches!(&paths[0].1.fill, Some(Paint::Color(c)) if c == "#ff0000ff"));
        assert!(paths[0].0.contains("20"), "{}", paths[0].0);
        assert!(matches!(&paths[1].1.fill, Some(Paint::Color(c)) if c == "#0000ffff"));
    }

    #[test]
    fn what_isnt_drawn_stops() {
        for (json, says) in [
            (r##"{"t":"svg","c":[{"t":"foreignObject"}]}"##, "<foreignObject>"),
            (r##"{"t":"svg","c":[{"t":"text","a":{"x":"1 2 3"},"s":{"ngm:font":{"family":"Arial","size":10,"weight":400}},"c":["Hi"]}]}"##, "each character"),
            (r##"{"t":"svg","c":[{"t":"rect","a":{"width":5,"height":5,"clipPath":"wobble(50%)"}}]}"##, "clip-path"),
            (r##"{"t":"svg","c":[{"t":"filter","a":{"id":"f"},"c":[{"t":"feDisplacementMap"}]},{"t":"rect","a":{"width":5,"height":5,"filter":"url(#f)"}}]}"##, "filter #f: <feDisplacementMap>"),
            (r##"{"t":"svg","c":[{"t":"filter","a":{"id":"f"},"c":[{"t":"feDiffuseLighting","a":{"in":"SourceAlpha"},"c":[{"t":"feDistantLight"}]}]},{"t":"rect","a":{"width":5,"height":5,"filter":"url(#f)"}}]}"##, "light the element's own picture"),
            (r##"{"t":"svg","c":[{"t":"filter","a":{"id":"f"},"c":[{"t":"feBlend","a":{"in":"SourceGraphic","mode":"screen"}}]},{"t":"rect","a":{"width":5,"height":5,"filter":"url(#f)"}}]}"##, "mode=\"screen\""),
            (r##"{"t":"svg","c":[{"t":"filter","a":{"id":"f"},"c":[{"t":"feTurbulence"},{"t":"feGaussianBlur","a":{"stdDeviation":"2"}}]},{"t":"rect","a":{"width":5,"height":5,"filter":"url(#f)"}}]}"##, "blur or move feTurbulence's noise"),
            (r##"{"t":"svg","c":[{"t":"pattern","a":{"id":"p"}},{"t":"rect","a":{"width":5,"height":5,"stroke":"url(#p)"}}]}"##, "stroke with a <pattern>"),
            (r##"{"t":"svg","c":[{"t":"rect","a":{"width":5,"height":5},"c":[{"t":"animate"}]}]}"##, "clock"),
        ] {
            let e = draw(json).unwrap_err();
            assert!(e.contains(says), "{e}");
        }
        // Definitions and what SVG doesn't know draw nothing, and aren't errors.
        assert!(draw(r##"{"t":"svg","c":[{"t":"title","c":["x"]},{"t":"defs"},{"t":"div"}]}"##).is_ok());
    }

    #[test]
    fn stretched_linear_gradients_keep_their_lines() {
        // Corner to corner of a box twice as wide as tall: its lines of one
        // color run along the other diagonal, so the top right corner is
        // halfway.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"linearGradient","a":{"id":"g","x1":0,"y1":0,"x2":1,"y2":1},"c":[{"t":"stop","a":{"offset":0,"stopColor":"#000"}},{"t":"stop","a":{"offset":1,"stopColor":"#fff"}}]},{"t":"rect","a":{"x":10,"y":10,"width":40,"height":20,"fill":"url(#g)","stroke":"url(#g)"}}]}"##).unwrap();
        let Node::Group(g) = &nodes[0] else { panic!() };
        let Node::Path { style, .. } = &g.children[0] else { panic!("{:?}", g.children) };
        let Some(Paint::Linear { linear: [x0, y0, x1, y1], .. }) = style.fill else { panic!("{style:?}") };
        let along = |x: f64, y: f64| ((x - x0) * (x1 - x0) + (y - y0) * (y1 - y0)) / ((x1 - x0).powi(2) + (y1 - y0).powi(2));
        assert!(along(10.0, 10.0).abs() < 1e-9 && (along(50.0, 30.0) - 1.0).abs() < 1e-9);
        assert!((along(50.0, 10.0) - 0.5).abs() < 1e-9 && (along(10.0, 30.0) - 0.5).abs() < 1e-9);
        assert!(matches!(style.stroke, Some(Paint::Linear { .. })));
    }

    #[test]
    fn stretched_radial_gradients_are_drawn_in_their_space() {
        let nodes = draw(r##"{"t":"svg","c":[{"t":"radialGradient","a":{"id":"g"},"c":[
            {"t":"stop","a":{"offset":0,"stopColor":"white"}},{"t":"stop","a":{"offset":1,"stopColor":"black"}}]},
            {"t":"rect","a":{"x":10,"y":10,"width":80,"height":40,"fill":"url(#g)"}}]}"##).unwrap();
        let Node::Group(root) = &nodes[0] else { panic!() };
        let Node::Group(space) = &root.children[0] else { panic!("{:?}", root.children) };
        assert_eq!(space.matrix, Some([80.0, 0.0, 0.0, 40.0, 10.0, 10.0]));
        let Node::Path { style, .. } = &space.children[0] else { panic!() };
        assert!(matches!(&style.fill, Some(Paint::Radial { radial: [0.5, 0.5, 0.5], .. })));
    }

    #[test]
    fn text_sits_on_its_baseline() {
        // x and y are where the baseline starts; text-anchor middle centers
        // it there, dominant-baseline central moves it down by half of
        // ascent less descent (Arial at 20px: 18 and 4, rounded).
        let font = r#""ngm:font":{"family":"Arial","size":20,"weight":400}"#;
        let json = format!(
            r##"{{"t":"svg","c":[{{"t":"text","a":{{"x":100,"y":50,"textAnchor":"middle","dominantBaseline":"central"}},"s":{{{font}}},
                "c":["  Hello ",{{"t":"tspan","a":{{"fill":"red"}},"s":{{{font}}},"c":[" world "]}}]}}]}}"##
        );
        let el: Element = serde_json::from_str(&json).unwrap();
        let mut text = Text::default();
        let nodes = lower(&el, Rect::new(0.0, 0.0, 200.0, 100.0), [0.0, 0.0, 0.0, 1.0], &Default::default(), UNITS, &mut text, &Defs::default()).unwrap();
        let Node::Group(root) = &nodes[0] else { panic!() };
        let Node::Text(t) = &root.children[0] else { panic!("{:?}", root.children) };
        let texts: Vec<&str> = t.spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Hello ", "world"]);
        assert_eq!(t.spans[1].color.as_deref(), Some("#ff0000ff"));
        // Centered: placed from its left, half its advance before x.
        assert!((t.x + text.advance(t) / 2.0 - 100.0).abs() < 1e-6, "{}", t.x);
        let (baseline, _) = text.baselines(t).unwrap();
        assert!((baseline - 57.0).abs() < 1e-3, "{baseline}");
    }

    #[test]
    fn clip_paths_and_masks() {
        // One shape: a clip with its path. Two: a mask covering both.
        let one = draw(r##"{"t":"svg","c":[{"t":"clipPath","a":{"id":"c"},"c":[{"t":"circle","a":{"r":5}}]},
            {"t":"rect","a":{"width":10,"height":10,"clipPath":"url(#c)"}}]}"##).unwrap();
        let Node::Group(root) = &one[0] else { panic!() };
        let Node::Group(g) = &root.children[0] else { panic!() };
        assert!(g.clip.as_ref().is_some_and(|c| c.path.is_some() && (c.width - 10.0).abs() < 1e-6));
        let two = draw(r##"{"t":"svg","c":[{"t":"clipPath","a":{"id":"c"},"c":[{"t":"circle","a":{"r":5}},{"t":"rect","a":{"x":5,"width":5,"height":5}}]},
            {"t":"rect","a":{"width":10,"height":10,"clipPath":"url(#c)"}}]}"##).unwrap();
        let Node::Group(root) = &two[0] else { panic!() };
        let Node::Group(g) = &root.children[0] else { panic!() };
        assert!(g.mask.as_ref().is_some_and(|m| m.len() == 2) && !g.luminance);
        // A clip path with nothing in it hides the element; one that names
        // nothing is as if not given.
        let none = draw(r##"{"t":"svg","c":[{"t":"clipPath","a":{"id":"c"}},{"t":"rect","a":{"width":10,"height":10,"clipPath":"url(#c)"}}]}"##).unwrap();
        let Node::Group(root) = &none[0] else { panic!() };
        assert!(root.children.is_empty());
        let missing = draw(r##"{"t":"svg","c":[{"t":"rect","a":{"width":10,"height":10,"clipPath":"url(#nope)"}}]}"##).unwrap();
        let Node::Group(root) = &missing[0] else { panic!() };
        assert!(matches!(root.children[0], Node::Path { .. }));
        // A mask is by luminance, cut to its region.
        let masked = draw(r##"{"t":"svg","c":[{"t":"mask","a":{"id":"m"},"c":[{"t":"rect","a":{"width":10,"height":10,"fill":"white"}}]},
            {"t":"rect","a":{"width":10,"height":10,"mask":"url(#m)"}}]}"##).unwrap();
        let Node::Group(root) = &masked[0] else { panic!() };
        let Node::Group(g) = &root.children[0] else { panic!() };
        assert!(g.luminance && g.mask.is_some());
    }

    #[test]
    fn stacked_shadows() {
        // Figma's: two shadows from hardAlpha, blended over each other, the
        // picture over them. The upper one first, on the picture; the lower
        // one cast by the picture again, under both.
        let shadow = |dy: u32, s: u32, a: f64, i: u32| {
            let under = if i == 1 { "BackgroundImageFix".to_string() } else { format!("e{}", i - 1) };
            format!(
                r#"{{"t":"feColorMatrix","a":{{"in":"SourceAlpha","type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0","result":"hardAlpha"}}}},{{"t":"feOffset","a":{{"dy":{dy}}}}},{{"t":"feGaussianBlur","a":{{"stdDeviation":{s}}}}},{{"t":"feComposite","a":{{"in2":"hardAlpha","operator":"out"}}}},{{"t":"feColorMatrix","a":{{"type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 {a} 0"}}}},{{"t":"feBlend","a":{{"mode":"normal","in2":"{under}","result":"e{i}"}}}}"#
            )
        };
        let primitives = format!(
            r#"{{"t":"feFlood","a":{{"floodOpacity":0,"result":"BackgroundImageFix"}}}},{},{},{{"t":"feBlend","a":{{"mode":"normal","in":"SourceGraphic","in2":"e2"}}}}"#,
            shadow(4, 2, 0.25, 1),
            shadow(16, 12, 0.15, 2)
        );
        let nodes = draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f","colorInterpolationFilters":"sRGB"}},"c":[{primitives}]}},{{"t":"rect","a":{{"width":10,"height":10,"fill":"#ffffff","filter":"url(#f)"}}}}]}}"##)).unwrap();
        let e = &effects(&nodes).unwrap().0.effects;
        assert!(matches!(&e[..], [Effect::Shadow { y: 16.0, blur: 24.0, cut: true, source: false, .. }, Effect::Shadow { y: 4.0, blur: 4.0, source: true, .. }]), "{e:?}");
    }

    #[test]
    fn neumorphic_shadows() {
        // Figma's, from a project: a light shadow up and left from the
        // alpha made thicker, a dark one down and right from hardAlpha
        // (whose first copy nothing reads).
        let hard = r#"{"t":"feColorMatrix","a":{"in":"SourceAlpha","type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0"}}"#;
        let primitives = format!(
            r#"{{"t":"feFlood","a":{{"floodOpacity":0,"result":"BackgroundImageFix"}}}},{hard},{{"t":"feMorphology","a":{{"radius":5,"operator":"dilate","in":"SourceAlpha","result":"effect1_dropShadow"}}}},{{"t":"feOffset","a":{{"dx":-5,"dy":-5}}}},{{"t":"feGaussianBlur","a":{{"stdDeviation":2.5}}}},{{"t":"feColorMatrix","a":{{"type":"matrix","values":"0 0 0 0 0.933333 0 0 0 0 0.933333 0 0 0 0 0.933333 0 0 0 1 0"}}}},{{"t":"feBlend","a":{{"mode":"normal","in2":"BackgroundImageFix","result":"effect1_dropShadow"}}}},{hard},{{"t":"feOffset","a":{{"dx":5,"dy":5}}}},{{"t":"feGaussianBlur","a":{{"stdDeviation":2.5}}}},{{"t":"feColorMatrix","a":{{"type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0.15 0"}}}},{{"t":"feBlend","a":{{"mode":"normal","in2":"effect1_dropShadow","result":"effect2_dropShadow"}}}},{{"t":"feBlend","a":{{"mode":"normal","in":"SourceGraphic","in2":"effect2_dropShadow","result":"shape"}}}}"#
        );
        let nodes = draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f","colorInterpolationFilters":"sRGB"}},"c":[{primitives}]}},{{"t":"rect","a":{{"width":10,"height":10,"fill":"#f2f2f2","opacity":0.8,"filter":"url(#f)"}}}}]}}"##)).unwrap();
        let e = &effects(&nodes).unwrap().0.effects;
        assert!(matches!(&e[..], [Effect::Shadow { x: 5.0, hard: true, source: false, .. }, Effect::Shadow { x: -5.0, morph: Some(_), source: true, .. }]), "{e:?}");
    }

    #[test]
    fn css_shapes_clip_svg_elements() {
        // In the stroke's bounds unless another box is named.
        let clip = |style: &str| {
            let nodes = draw(&format!(r##"{{"t":"svg","c":[{{"t":"rect","a":{{"x":10,"y":10,"width":100,"height":50,"stroke":"red","strokeWidth":10}},"s":{{"clipPath":"{style}"}}}}]}}"##)).unwrap();
            let (g, _) = clipped(&nodes).unwrap();
            let c = g.clip.clone().unwrap();
            let b = crate::display::path(c.path.as_deref().unwrap()).unwrap().bounds;
            (b.x0, b.y0, b.x1, b.y1)
        };
        assert_eq!(clip("inset(0 50% 0 0)"), (5.0, 5.0, 60.0, 65.0));
        assert_eq!(clip("inset(0 50% 0 0) fill-box"), (10.0, 10.0, 60.0, 60.0));
        assert_eq!(clip("inset(10px) view-box"), (10.0, 10.0, 90.0, 90.0));
    }

    #[test]
    fn non_scaling_strokes() {
        // Stroked in the <svg>'s space: the path taken there by the group's
        // scale (translation left out), the group's inverse around it.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"g","a":{"transform":"translate(5 5) scale(4 2)"},"c":[{"t":"line","a":{"x2":10,"stroke":"red","strokeWidth":3,"vectorEffect":"non-scaling-stroke"}}]}]}"##).unwrap();
        fn find(nodes: &[Node], out: &mut Vec<(Option<[f64; 6]>, String, f64)>, m: Option<[f64; 6]>) {
            for n in nodes {
                match n {
                    Node::Group(g) => find(&g.children, out, g.matrix.or(m)),
                    Node::Path { d, style } => out.push((m, d.clone(), style.stroke_width)),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        find(&nodes, &mut out, None);
        assert_eq!(out.len(), 1, "{out:?}");
        let (m, d, w) = &out[0];
        assert_eq!((m.unwrap(), d.as_str(), *w), ([0.25, 0.0, 0.0, 0.5, 0.0, 0.0], "M0,0 L40,0", 3.0));
        // Other effects stop; a gradient's stroke too.
        assert!(draw(r##"{"t":"svg","c":[{"t":"line","a":{"x2":10,"stroke":"red","vectorEffect":"non-scaling-size"}}]}"##).unwrap_err().contains("vector-effect"));
    }

    #[test]
    fn displacement_maps() {
        let of = |primitives: &str, linear: &str| {
            let nodes = draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f","x":0,"y":0,"width":1,"height":1{linear}}},"c":[{primitives}]}},{{"t":"rect","a":{{"x":10,"y":20,"width":100,"height":50,"filter":"url(#f)"}}}}]}}"##))?;
            Ok::<_, String>(effects(&nodes).map_or(Vec::new(), |(g, _)| g.effects.clone()))
        };
        let noise = r#"{"t":"feTurbulence","a":{"baseFrequency":0.05,"result":"n"}}"#;
        // Channels as Blink reads them: A unless given, what isn't one is B.
        let e = of(&format!(r#"{noise},{{"t":"feDisplacementMap","a":{{"in":"SourceGraphic","in2":"n","scale":-12,"yChannelSelector":"Q"}}}}"#), "").unwrap();
        let [Effect::Displace(crate::display::Displacement { x: -12.0, y: -12.0, channels: [3, 2], map, at: [10.0, 20.0, 100.0, 50.0] })] = &e[..] else { panic!("{e:?}") };
        // Linear light's map isn't encoded: Skia reads it as numbers.
        let p = Picture::named(map).unwrap().unwrap();
        assert!(p.linear && p.raw, "{p:?}");
        let e = of(&format!(r#"{noise},{{"t":"feDisplacementMap","a":{{"in":"SourceGraphic","in2":"n","scale":5}}}}"#), r#","colorInterpolationFilters":"sRGB""#).unwrap();
        let [Effect::Displace(crate::display::Displacement { map, .. })] = &e[..] else { panic!("{e:?}") };
        assert!(!Picture::named(map).unwrap().unwrap().linear);
        // No scale is no displacement.
        assert!(of(&format!(r#"{noise},{{"t":"feDisplacementMap","a":{{"in":"SourceGraphic","in2":"n"}}}}"#), "").unwrap().is_empty());
        // A sticker's torn border: the alpha made thicker, displaced,
        // flooded, under the picture.
        let e = of(&format!(r##"{{"t":"feMorphology","a":{{"in":"SourceAlpha","operator":"dilate","radius":9,"result":"d"}}}},{noise},{{"t":"feDisplacementMap","a":{{"in":"d","in2":"n","scale":10,"result":"rough"}}}},{{"t":"feFlood","a":{{"floodColor":"#f7f4ec"}}}},{{"t":"feComposite","a":{{"in2":"rough","operator":"in","result":"border"}}}},{{"t":"feMerge","c":[{{"t":"feMergeNode","a":{{"in":"border"}}}},{{"t":"feMergeNode","a":{{"in":"SourceGraphic"}}}}]}}"##), r#","colorInterpolationFilters":"sRGB""#).unwrap();
        assert!(matches!(&e[..], [Effect::Shadow { morph: Some(_), displace: Some(d), blur: 0.0, .. }] if d.x == 10.0), "{e:?}");
        // By the element's own picture, it stops.
        let e = of(r#"{"t":"feDisplacementMap","a":{"in":"SourceGraphic","in2":"SourceAlpha","scale":4}}"#, "").unwrap_err();
        assert!(e.contains("only by what noise and floods make"), "{e}");
    }

    #[test]
    fn inner_shadows() {
        // Figma's: a drop shadow, the shape over it, an inner shadow over
        // that. The inner shadow goes on the picture first, then the drop
        // shadow under both, cast by the picture again.
        let hard = r#"{"t":"feColorMatrix","a":{"in":"SourceAlpha","type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 127 0","result":"hardAlpha"}}"#;
        let primitives = format!(
            r#"{{"t":"feFlood","a":{{"floodOpacity":0,"result":"BackgroundImageFix"}}}},{hard},{{"t":"feOffset","a":{{"dy":8}}}},{{"t":"feGaussianBlur","a":{{"stdDeviation":6}}}},{{"t":"feComposite","a":{{"in2":"hardAlpha","operator":"out"}}}},{{"t":"feColorMatrix","a":{{"type":"matrix","values":"0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0 0.2 0"}}}},{{"t":"feBlend","a":{{"mode":"normal","in2":"BackgroundImageFix","result":"e1"}}}},{{"t":"feBlend","a":{{"mode":"normal","in":"SourceGraphic","in2":"e1","result":"shape"}}}},{hard},{{"t":"feOffset","a":{{"dy":-2}}}},{{"t":"feGaussianBlur","a":{{"stdDeviation":1}}}},{{"t":"feComposite","a":{{"in2":"hardAlpha","operator":"arithmetic","k2":"-1","k3":"1"}}}},{{"t":"feColorMatrix","a":{{"type":"matrix","values":"0 0 0 0 1 0 0 0 0 1 0 0 0 0 1 0 0 0 0.5 0"}}}},{{"t":"feBlend","a":{{"mode":"normal","in2":"shape"}}}}"#
        );
        let nodes = draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f","colorInterpolationFilters":"sRGB"}},"c":[{primitives}]}},{{"t":"rect","a":{{"width":10,"height":10,"fill":"#2563eb","filter":"url(#f)"}}}}]}}"##)).unwrap();
        let e = &effects(&nodes).unwrap().0.effects;
        assert!(
            matches!(&e[..], [Effect::Shadow { y: -2.0, blur: 2.0, inner: true, source: false, color: c, .. }, Effect::Shadow { y: 8.0, blur: 12.0, cut: true, inner: false, source: true, .. }] if c == "#ffffff80"),
            "{e:?}"
        );
        // Other arithmetic stops.
        let other = format!(r#"{hard},{{"t":"feComposite","a":{{"in":"SourceGraphic","in2":"hardAlpha","operator":"arithmetic","k1":"1"}}}}"#);
        let e = draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f"}},"c":[{other}]}},{{"t":"rect","a":{{"width":10,"height":10,"filter":"url(#f)"}}}}]}}"##)).unwrap_err();
        assert!(e.contains("can't draw"), "{e}");
    }

    #[test]
    fn morphology() {
        let with = |filter: &str| draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f"}},"c":[{filter}]}},{{"t":"rect","a":{{"width":10,"height":10,"filter":"url(#f)"}}}}]}}"##));
        // On the picture: erode unless it says dilate; one radius is both,
        // a negative one none, and none either way changes nothing.
        let e = |f: &str| effects(&with(f).unwrap()).unwrap().0.effects.clone();
        assert!(matches!(e(r#"{"t":"feMorphology","a":{"radius":3}}"#)[..], [Effect::Morph(Morph { x: 3.0, y: 3.0, dilate: false })]));
        assert!(matches!(e(r#"{"t":"feMorphology","a":{"radius":"4 -1","operator":"dilate"}}"#)[..], [Effect::Morph(Morph { x: 4.0, y: 0.0, dilate: true })]));
        assert!(effects(&with(r#"{"t":"feMorphology","a":{"radius":0}}"#).unwrap()).is_none());
        // An outline: the alpha made thicker, flooded, under the picture.
        let outline = r#"{"t":"feMorphology","a":{"in":"SourceAlpha","operator":"dilate","radius":2,"result":"t"}},{"t":"feFlood","a":{"floodColor":"red"}},{"t":"feComposite","a":{"in2":"t","operator":"in"}},{"t":"feMerge","c":[{"t":"feMergeNode"},{"t":"feMergeNode","a":{"in":"SourceGraphic"}}]}"#;
        assert!(matches!(&e(outline)[..], [Effect::Shadow { blur: 0.0, color, morph: Some(Morph { x: 2.0, dilate: true, .. }), .. }] if color == "#ff0000ff"));
        // Made thicker, then blurred: a glow with a spread. Blurred first
        // it would be another thing, which isn't done.
        let glow = |a: &str, b: &str| format!(r#"{a},{b},{{"t":"feMerge","c":[{{"t":"feMergeNode"}},{{"t":"feMergeNode","a":{{"in":"SourceGraphic"}}}}]}}"#);
        let (m, b) = (r#"{"t":"feMorphology","a":{"operator":"dilate","radius":2}}"#, r#"{"t":"feGaussianBlur","a":{"stdDeviation":3}}"#);
        assert!(matches!(&e(&glow(m, b))[..], [Effect::Glow { radius: 6.0, morph: Some(_), .. }]));
        assert!(with(&glow(b, m)).is_err());
    }

    #[test]
    fn component_transfer() {
        let with = |funcs: &str| draw(&format!(r##"{{"t":"svg","c":[{{"t":"filter","a":{{"id":"f"}},"c":[{{"t":"feGaussianBlur","a":{{"stdDeviation":2}}}},{{"t":"feComponentTransfer","c":[{funcs}]}}]}},{{"t":"rect","a":{{"width":10,"height":10,"filter":"url(#f)"}}}}]}}"##));
        // A blur, then the functions of each channel; the last of a channel counts.
        let nodes = with(r#"{"t":"feFuncR","a":{"type":"linear","slope":2}},{"t":"feFuncR","a":{"type":"discrete","tableValues":"0 0.25 0.5 0.75 1"}},{"t":"feFuncB","a":{"type":"gamma","amplitude":1.2,"exponent":0.6,"offset":-0.05}},{"t":"feFuncA","a":{"type":"table","tableValues":"0 0 1 1"}},{"t":"feFuncG","a":{"type":"identity"}}"#).unwrap();
        let (g, _) = effects(&nodes).unwrap();
        let [Effect::Blur { .. }, table] = &g.effects[..] else { panic!("{:?}", g.effects) };
        let t = crate::display::tables(table).unwrap();
        assert_eq!([0, 50, 51, 128, 204, 255].map(|i| t[0][i]), [0, 0, 63, 127, 255, 255]);
        assert_eq!(t[1][77], 77);
        assert_eq!(t[2][128], 189);
        assert_eq!([t[3][0], t[3][128], t[3][255]], [0, 129, 255]);
        // Identity everywhere is no effect.
        let nodes = with(r#"{"t":"feFuncR","a":{"type":"identity"}}"#).unwrap();
        assert!(matches!(effects(&nodes).unwrap().0.effects[..], [Effect::Blur { .. }]));
        // What makes transparent pixels visible fills the region in
        // Chromium: the layer is given nothing drawn over it, to work on.
        // After a blur it would need the blur's edge filled too: an error.
        let e = with(r#"{"t":"feFuncA","a":{"type":"linear","slope":1,"intercept":0.5}}"#).err().unwrap();
        assert!(e.contains("transparent"), "{e}");
        // lottie-web's inverted matte: alpha made 1 less itself.
        let inverted = r##"{"t":"svg","c":[{"t":"filter","a":{"id":"f"},"c":[{"t":"feComponentTransfer","c":[{"t":"feFuncA","a":{"type":"table","tableValues":"1.0 0.0"}}]}]},{"t":"rect","a":{"width":10,"height":10,"filter":"url(#f)"}}]}"##;
        let nodes = draw(inverted).unwrap();
        let (g, clip) = effects(&nodes).unwrap();
        assert!(matches!(&g.effects[..], [Effect::Table { .. }]), "{:?}", g.effects);
        let Node::Group(cut) = &g.children[0] else { panic!("{:?}", g.children[0]) };
        assert!(matches!(&cut.children[0], Node::Rect { x: -1.0, y: -1.0, width, style, .. } if (width - 12.0).abs() < 1e-9 && style.fill.is_none()), "{:?}", cut.children[0]);
        assert!([clip, cut.clip.as_ref()].iter().all(|c| c.is_some_and(|c| c.x == -1.0 && (c.width - 12.0).abs() < 1e-9)));
        let e = with(r#"{"t":"feFuncR","a":{"type":"wobble"}}"#).err().unwrap();
        assert!(e.contains("type=\"wobble\""), "{e}");
    }

    #[test]
    fn names_reach_other_svgs() {
        // Defs in another <svg> of the page: a gradient and a symbol.
        let other: Element = serde_json::from_str(
            r##"{"t":"svg","c":[{"t":"linearGradient","a":{"id":"g"},"c":[{"t":"stop","a":{"offset":0,"stopColor":"red"}},{"t":"stop","a":{"offset":1,"stopColor":"blue"}}]},
                {"t":"symbol","a":{"id":"s"},"c":[{"t":"circle","a":{"r":4,"fill":"green"}}]},{"t":"symbol","a":{"id":"k"},"c":[{"t":"circle","a":{"r":4,"className":"fill-red-500"}}]}]}"##,
        )
        .unwrap();
        let [DomNode::Element(g), DomNode::Element(sym), DomNode::Element(classed)] = &other.c[..] else { panic!() };
        let style = crate::dom::style::HashMap::default();
        let shown = Home::Shown { svg: &other, color: [0.0, 0.0, 0.0, 1.0], style: &style };
        let el: Element = serde_json::from_str(r##"{"t":"svg","c":[{"t":"rect","a":{"width":10,"height":10,"fill":"url(#g) green"}},{"t":"use","a":{"href":"#s"}}]}"##).unwrap();
        let lowered = |defs: &Defs| format!("{:?}", lower(&el, Rect::new(0.0, 0.0, 100.0, 100.0), [0.0, 0.0, 0.0, 1.0], &Default::default(), UNITS, &mut Text::default(), defs).unwrap());
        let mut defs = Defs::default();
        defs.by_id.insert("g".into(), (g, shown));
        defs.by_id.insert("s".into(), (sym, shown));
        let json = lowered(&defs);
        assert!(json.contains("Linear") && json.contains("#0000ffff"), "{json}");
        assert!(json.contains("Circle") || json.contains("Path"), "{json}");
        // From an <svg> that isn't shown, measured: a gradient paints as if
        // named nothing (the fallback), a <use> still draws.
        defs.by_id.insert("g".into(), (g, Home::Hidden));
        defs.by_id.insert("s".into(), (sym, Home::Hidden));
        let json = lowered(&defs);
        assert!(!json.contains("Linear") && json.contains("#008000ff"), "{json}");
        // What a <use> takes from there by its classes, the sheets haven't styled.
        defs.by_id.insert("s".into(), (classed, Home::Hidden));
        let e = lower(&el, Rect::new(0.0, 0.0, 100.0, 100.0), [0.0, 0.0, 0.0, 1.0], &Default::default(), UNITS, &mut Text::default(), &defs).unwrap_err();
        assert!(e.contains("classes"), "{e}");
    }

    #[test]
    fn markers_go_on_the_vertices() {
        fn walk(n: &Node, matrices: &mut Vec<[f64; 6]>, fills: &mut Vec<String>) {
            match n {
                Node::Group(g) => {
                    matrices.extend(g.matrix);
                    g.children.iter().for_each(|c| walk(c, matrices, fills));
                }
                Node::Path { style, .. } => fills.extend(match &style.fill {
                    Some(Paint::Color(c)) => Some(c.clone()),
                    _ => None,
                }),
                _ => {}
            }
        }
        let m = r##"{"t":"marker","a":{"id":"m","viewBox":"0 0 10 10","refX":10,"refY":5,"markerWidth":6,"markerHeight":6,"orient":"auto-start-reverse"},"c":[{"t":"path","a":{"d":"M0 0L10 5L0 10z","fill":"context-stroke"}}]}"##;
        let with = |shape: &str| -> Result<(Vec<[f64; 6]>, Vec<String>), String> {
            let nodes = draw(&format!(r##"{{"t":"svg","c":[{m},{shape}]}}"##))?;
            let (mut matrices, mut fills) = (Vec::new(), Vec::new());
            nodes.iter().for_each(|n| walk(n, &mut matrices, &mut fills));
            Ok((matrices, fills))
        };
        let near = |a: [f64; 6], b: [f64; 6]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        // Both ends of a line, scaled by its stroke, the start turned back,
        // the reference point on the vertex, in the stroke's color.
        let (matrices, fills) = with(r##"{"t":"path","a":{"d":"M10 10L50 10","fill":"none","stroke":"#00f","strokeWidth":2,"markerStart":"url(#m)","markerEnd":"url(#m)"}}"##).unwrap();
        let placed: Vec<[f64; 6]> = matrices.iter().copied().filter(|k| k[0].abs() == 2.0).collect();
        assert!(placed.len() == 2 && near(placed[0], [-2.0, 0.0, 0.0, -2.0, 22.0, 16.0]) && near(placed[1], [2.0, 0.0, 0.0, 2.0, 38.0, 4.0]), "{matrices:?}");
        assert!(matrices.iter().any(|k| near(*k, [0.6, 0.0, 0.0, 0.6, 0.0, 0.0])), "{matrices:?}");
        assert_eq!(fills, ["#0000ffff", "#0000ffff"]);
        // CSS's shorthand gives all three; as an attribute it is nothing,
        // and Chromium puts none on a rect or circle.
        assert_eq!(with(r##"{"t":"polyline","a":{"points":"0 0 10 0 10 10","fill":"none","stroke":"red"},"s":{"marker":"url(#m)"}}"##).unwrap().1.len(), 3);
        assert!(with(r##"{"t":"polyline","a":{"points":"0 0 10 0 10 10","fill":"none","stroke":"red","marker":"url(#m)"}}"##).unwrap().1.is_empty());
        assert_eq!(with(r##"{"t":"rect","a":{"width":10,"height":10,"stroke":"red","markerStart":"url(#m)"}}"##).unwrap().1.len(), 1);
        // Painted first with paint-order: markers.
        let nodes = draw(&format!(r##"{{"t":"svg","c":[{m},{{"t":"line","a":{{"x2":10,"stroke":"red","markerEnd":"url(#m)","paintOrder":"markers"}}}}]}}"##)).unwrap();
        let Node::Group(root) = &nodes[0] else { panic!() };
        assert!(matches!(root.children[..], [Node::Group(_), Node::Path { .. }]), "{root:?}");
        assert_eq!(paint_order("stroke markers"), Some((true, 1)));
        assert_eq!(paint_order("markers stroke fill"), Some((true, 0)));
        assert_eq!(paint_order("fill fill"), None);
        // context-fill in what a <use> draws is the <use>'s; a gradient there stops.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"g","a":{"id":"c"},"c":[{"t":"rect","a":{"width":4,"height":4,"fill":"context-fill"}}]},{"t":"use","a":{"href":"#c","fill":"#f00"}}]}"##).unwrap();
        assert!(format!("{nodes:?}").contains("#ff0000ff"));
        let e = with(r##"{"t":"path","a":{"d":"M0 0L9 9","stroke":"url(#g)","markerEnd":"url(#m)"}}"##).unwrap_err();
        assert!(e.contains("context-stroke"), "{e}");
    }

    #[test]
    fn use_draws_what_it_names() {
        let nodes = draw(r##"{"t":"svg","c":[{"t":"symbol","a":{"id":"s","viewBox":"0 0 10 10"},"c":[{"t":"rect","a":{"width":10,"height":10}}]},
            {"t":"use","a":{"href":"#s","x":5,"y":6,"width":20,"height":20,"fill":"red"}}]}"##).unwrap();
        let Node::Group(root) = &nodes[0] else { panic!() };
        let Node::Group(moved) = &root.children[0] else { panic!() };
        assert_eq!(moved.matrix, Some([1.0, 0.0, 0.0, 1.0, 5.0, 6.0]));
        let Node::Group(fitted) = &moved.children[0] else { panic!() };
        assert_eq!(fitted.matrix.unwrap()[0], 2.0);
        let Node::Path { style, .. } = &fitted.children[0] else { panic!() };
        assert!(matches!(&style.fill, Some(Paint::Color(c)) if c == "#ff0000ff"));
        // Naming nothing draws nothing, as in Chromium; another file's
        // element isn't read yet.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"use","a":{"href":"#elsewhere"}}]}"##).unwrap();
        assert!(!format!("{nodes:?}").contains("Path"));
        let e = draw(r##"{"t":"svg","c":[{"t":"use","a":{"href":"icons.svg#star"}}]}"##).unwrap_err();
        assert!(e.contains("another file's"), "{e}");
        let e = draw(r##"{"t":"svg","c":[{"t":"g","a":{"id":"g"},"c":[{"t":"use","a":{"href":"#g"}}]}]}"##).unwrap_err();
        assert!(e.contains("refers to itself"), "{e}");
    }

    #[test]
    fn css_transforms_turn_about_their_origin() {
        // rotate: 90deg about the center of the element's own box.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"rect","s":{"rotate":"90deg","transformOrigin":"center","transformBox":"fill-box"},
            "a":{"x":10,"y":10,"width":20,"height":20}}]}"##).unwrap();
        let Node::Group(root) = &nodes[0] else { panic!() };
        let Node::Group(g) = &root.children[0] else { panic!() };
        let m = Affine::new(g.matrix.unwrap());
        let p = m * Point::new(10.0, 10.0);
        assert!((p.x - 30.0).abs() < 1e-9 && (p.y - 10.0).abs() < 1e-9, "{p:?}");
    }

    #[test]
    fn tspans_place_their_text() {
        fn texts(nodes: &[Node], out: &mut Vec<TextNode>) {
            for n in nodes {
                match n {
                    Node::Text(t) => out.push(t.clone()),
                    Node::Group(g) => texts(&g.children, out),
                    _ => {}
                }
            }
        }
        let font = r#""ngm:font":{"family":"Arial","size":20,"weight":400}"#;
        let lines = |anchor: &str| {
            let json = format!(
                r##"{{"t":"svg","c":[{{"t":"text","a":{{"x":100,"y":20,"textAnchor":"{anchor}"}},"s":{{{font}}},"c":[
                {{"t":"tspan","a":{{"x":100,"dy":24}},"s":{{{font}}},"c":["Wide line here"]}},
                {{"t":"tspan","a":{{"x":100,"dy":24}},"s":{{{font}}},"c":["Hi"]}},
                {{"t":"tspan","a":{{"x":300}},"s":{{{font}}}}},"!"]}}]}}"##
            );
            let mut out = Vec::new();
            texts(&draw(&json).unwrap(), &mut out);
            out
        };
        // A line each, 24 apart; the placed <tspan> with nothing in it
        // places nothing, so "!" follows "Hi".
        let start = lines("start");
        assert_eq!(start.len(), 2);
        assert!((start[1].y - start[0].y - 24.0).abs() < 1e-9);
        assert_eq!((start[0].x, start[1].x), (100.0, 100.0));
        assert_eq!(start[1].runs().iter().map(|s| s.text.as_str()).collect::<String>(), "Hi!");
        // Centered, each line on its own: the wider starts further left.
        let middle = lines("middle");
        assert!(middle[0].x < middle[1].x && middle[1].x < 100.0);
        // dx moves what follows too; y with no x starts where it was.
        let json = format!(
            r##"{{"t":"svg","c":[{{"t":"text","a":{{"x":10,"y":40}},"s":{{{font}}},"c":["A",{{"t":"tspan","a":{{"dx":30,"dy":-5}},"s":{{{font}}},"c":["B"]}},"C"]}}]}}"##
        );
        let mut out = Vec::new();
        texts(&draw(&json).unwrap(), &mut out);
        assert_eq!(out.len(), 2);
        assert!(out[1].x > out[0].x + 30.0 && (out[0].y - out[1].y - 5.0).abs() < 1e-9);
        assert_eq!(out[1].runs().iter().map(|s| s.text.as_str()).collect::<String>(), "BC");
        // Each character placed on its own still stops.
        let json = format!(r##"{{"t":"svg","c":[{{"t":"text","s":{{{font}}},"c":[{{"t":"tspan","a":{{"x":"1 2"}},"s":{{{font}}},"c":["ab"]}}]}}]}}"##);
        assert!(draw(&json).unwrap_err().contains("each character"));
    }

    #[test]
    fn xml_space_preserve_keeps_white_space() {
        // On a <text> or <tspan>, inherited by what is in it; tabs and
        // line breaks are spaces. On a <g> it is nothing (Blink takes it
        // only from text's own elements).
        let font = r#""ngm:font":{"family":"Arial","size":20,"weight":400}"#;
        let line = |outer: &str, inner: &str| {
            let json = format!(
                r##"{{"t":"svg","c":[{{"t":"g","a":{{{outer}}},"c":[{{"t":"text","a":{{"y":20{inner}}},"s":{{{font}}},"c":[" a  b\t",{{"t":"tspan","s":{{{font}}},"c":["c\n "]}},{{"t":"tspan","a":{{"xmlSpace":"default"}},"s":{{{font}}},"c":["  d  "]}}]}}]}}]}}"##
            );
            let nodes = draw(&json).unwrap();
            fn text(nodes: &[Node]) -> Option<&TextNode> {
                nodes.iter().find_map(|n| match n {
                    Node::Text(t) => Some(t),
                    Node::Group(g) => text(&g.children),
                    _ => None,
                })
            }
            text(&nodes).unwrap().runs().iter().map(|s| s.text.clone()).collect::<String>()
        };
        assert_eq!(line("", r#","xmlSpace":"preserve""#), " a  b c   d");
        assert_eq!(line(r#""xmlSpace":"preserve""#, ""), "a b c d");
        assert_eq!(line("", ""), "a b c d");
    }

    #[test]
    fn text_keeps_its_font_features() {
        // As the cascade hands them over (`Computed::features`): a chart's tabular figures.
        let nodes = draw(
            r##"{"t":"svg","c":[{"t":"text","a":{"x":10,"y":40},"s":{"fontVariantNumeric":"tabular-nums","ngm:font":{"family":"Arial","size":20,"weight":400,"features":"\"tnum\" 1","variations":"\"wght\" 550"}},"c":["1,117"]}]}"##,
        )
        .unwrap();
        fn text(nodes: &[Node]) -> Option<&TextNode> {
            nodes.iter().find_map(|n| match n {
                Node::Text(t) => Some(t),
                Node::Group(g) => text(&g.children),
                _ => None,
            })
        }
        let t = text(&nodes).expect("the text is drawn");
        let span = &t.runs()[0];
        assert_eq!(span.features.as_deref(), Some("\"tnum\" 1"));
        assert_eq!(span.variations.as_deref(), Some("\"wght\" 550"));
    }

    #[test]
    fn path_length_scales_dashes() {
        // A line 800 long said to be 10: dashes of 1 are 80 long, and the
        // offset is scaled with them.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"line","a":{"x1":0,"y1":10,"x2":800,"y2":10,"stroke":"#000","pathLength":10,"strokeDasharray":"1 1","strokeDashoffset":0.5}}]}"##).unwrap();
        fn first(nodes: &[Node]) -> Option<&Style> {
            nodes.iter().find_map(|n| match n {
                Node::Path { style, .. } => Some(style),
                Node::Group(g) => first(&g.children),
                _ => None,
            })
        }
        let style = first(&nodes).unwrap();
        assert_eq!(style.dash.as_deref(), Some(&[80.0, 80.0][..]));
        assert_eq!(style.dash_offset, 40.0);
        // A circle drawn on: one dash as long as the circle, 2πr.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"circle","a":{"cx":50,"cy":50,"r":40,"stroke":"#000","pathLength":1,"strokeDasharray":1,"strokeDashoffset":0.25}}]}"##).unwrap();
        let style = first(&nodes).unwrap();
        let around = 2.0 * std::f64::consts::PI * 40.0;
        assert!((style.dash.as_ref().unwrap()[0] - around).abs() < 0.01 && (style.dash_offset - around / 4.0).abs() < 0.01, "{style:?}");
        // A length of 0 leaves no dashes; a negative one is as none given.
        let el = |a: &str| serde_json::from_str::<Element>(&format!(r##"{{"t":"path","a":{{{a}}}}}"##)).unwrap();
        let path = BezPath::from_svg("M0 0H30V40Z").unwrap();
        assert_eq!(dash_scale(&el(r#""pathLength":0"#), &path), 0.0);
        assert_eq!(dash_scale(&el(r#""pathLength":-5"#), &path), 1.0);
        assert_eq!(dash_scale(&el(r#""fill":"none""#), &path), 1.0);
        // Every subpath counts, closed ones with the line that closes them: 30 + 40 + 50.
        assert!((dash_scale(&el(r#""pathLength":"12""#), &path) - 10.0).abs() < 1e-9);
        // A rounded rect's path starts on its top edge, after the corner.
        let nodes = draw(r##"{"t":"svg","c":[{"t":"rect","a":{"x":10,"y":20,"width":100,"height":60,"rx":15,"stroke":"#000"}}]}"##).unwrap();
        fn d(nodes: &[Node]) -> Option<&str> {
            nodes.iter().find_map(|n| match n {
                Node::Path { d, .. } => Some(d.as_str()),
                Node::Group(g) => d(&g.children),
                _ => None,
            })
        }
        assert!(d(&nodes).unwrap().starts_with("M25,20"), "{:?}", d(&nodes));
    }

    #[test]
    fn numbers_as_javascript_writes_them() {
        // Math.sin(Math.PI) and the like, put into a string.
        assert_eq!(number("1.2246467991473532e-16"), Some(1.2246467991473532e-16));
        assert_eq!(number("-3E+2"), Some(-300.0));
        assert_eq!(number("2e1px"), Some(20.0));
        assert_eq!(number("1.5pt"), Some(2.0));
        // Not exponents: a unit starting with e.
        assert_eq!(number("2em"), None);
        assert_eq!(number("2ex"), None);
        assert_eq!(number("e3"), None);
        let m = transform("translate(0 -136) rotate(40) scale(1.2246467991473532e-16)").unwrap();
        assert!(m.as_coeffs()[0].abs() < 1e-15);
        assert!(transform("rotate(0 9.429780353434621e-16 -16.520000000000003)").is_ok());
        assert!(transform("scale(1.2246467991473532e-16) rotate(52deg)").is_ok());
    }
}
