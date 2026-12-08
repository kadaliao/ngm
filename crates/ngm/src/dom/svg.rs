//! Inline SVG as drawing nodes: shapes, groups, transforms, the painting
//! attributes (inherited as SVG inherits them), and gradients defined in
//! the same SVG.

use std::collections::HashMap;

use serde_json::Value;
use vello::kurbo::{Affine, BezPath, Circle, Ellipse, Line, Rect, RoundedRect, Shape};

use super::css::{self, Rgba};
use super::{DomNode, Element};
use crate::display::{Group, Node, Paint, Style};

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
    color: Rgba,
}

struct Gradient {
    linear: bool,
    /// x1 y1 x2 y2, or cx cy r (and fx fy, ignored).
    coords: Vec<f64>,
    user_space: bool,
    transform: Affine,
    stops: Vec<(f64, String)>,
}

/// An attribute, or the same property in the element's style.
fn prop(el: &Element, name: &str) -> Option<String> {
    let from_style = el.s.get(name).and_then(|v| match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    });
    from_style.or_else(|| el.attr(name))
}

fn number(v: &str) -> Option<f64> {
    v.trim().trim_end_matches("px").parse().ok()
}

/// A length that may be a percentage of `basis`.
fn len(el: &Element, name: &str, basis: f64) -> f64 {
    match prop(el, name) {
        Some(v) if v.trim().ends_with('%') => v.trim().trim_end_matches('%').parse::<f64>().unwrap_or(0.0) / 100.0 * basis,
        Some(v) => number(&v).unwrap_or(0.0),
        None => 0.0,
    }
}

/// SVG's transform attribute (unitless degrees, rotation about a point).
fn transform(v: &str) -> Affine {
    let mut m = Affine::IDENTITY;
    let mut rest = v.trim();
    while let Some(open) = rest.find('(') {
        let name = rest[..open].trim().trim_start_matches(',').trim();
        let Some(close) = rest[open..].find(')') else { break };
        let args: Vec<f64> = rest[open + 1..open + close].split(|c: char| c == ',' || c.is_whitespace()).filter_map(|p| p.parse().ok()).collect();
        let a = |i: usize| args.get(i).copied().unwrap_or(0.0);
        m *= match name {
            "translate" => Affine::translate((a(0), a(1))),
            "scale" => Affine::scale_non_uniform(a(0), args.get(1).copied().unwrap_or(a(0))),
            "rotate" if args.len() >= 3 => Affine::rotate_about(a(0).to_radians(), vello::kurbo::Point::new(a(1), a(2))),
            "rotate" => Affine::rotate(a(0).to_radians()),
            "skewX" => Affine::skew(a(0).to_radians().tan(), 0.0),
            "skewY" => Affine::skew(0.0, a(0).to_radians().tan()),
            "matrix" if args.len() == 6 => Affine::new([a(0), a(1), a(2), a(3), a(4), a(5)]),
            _ => Affine::IDENTITY,
        };
        rest = &rest[open + close + 1..];
    }
    m
}

fn collect_gradients(nodes: &[DomNode], out: &mut HashMap<String, Gradient>) {
    for n in nodes {
        let DomNode::Element(el) = n else { continue };
        let linear = el.t == "linearGradient";
        if linear || el.t == "radialGradient" {
            let Some(id) = el.attr("id") else { continue };
            let user_space = el.attr("gradientUnits").as_deref() == Some("userSpaceOnUse");
            let coord = |k: &str, d: f64| -> f64 {
                match prop(el, k) {
                    Some(v) if v.trim().ends_with('%') => v.trim().trim_end_matches('%').parse::<f64>().unwrap_or(0.0) / 100.0,
                    Some(v) => number(&v).unwrap_or(d),
                    None => d,
                }
            };
            let coords = if linear { vec![coord("x1", 0.0), coord("y1", 0.0), coord("x2", 1.0), coord("y2", 0.0)] } else { vec![coord("cx", 0.5), coord("cy", 0.5), coord("r", 0.5)] };
            let mut stops = Vec::new();
            for s in &el.c {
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
                stops.push((offset.clamp(0.0, 1.0), css::hex(c)));
            }
            let transform = el.attr("gradientTransform").map_or(Affine::IDENTITY, |v| transform(&v));
            out.insert(id, Gradient { linear, coords, user_space, transform, stops });
        }
        collect_gradients(&el.c, out);
    }
}

struct Lower {
    gradients: HashMap<String, Gradient>,
}

impl Lower {
    /// A fill or stroke value as a paint for a shape with bounding box `bbox`.
    fn paint(&self, value: &str, opacity: f64, color: Rgba, bbox: Rect) -> Option<Paint> {
        let value = value.trim();
        if value == "none" || value.is_empty() {
            return None;
        }
        if let Some(id) = value.strip_prefix("url(").and_then(|v| v.strip_suffix(')')) {
            let id = id.trim().trim_matches(|c| c == '"' || c == '\'').trim_start_matches('#');
            let g = self.gradients.get(id)?;
            // Bounding-box units map 0..1 onto the shape's box.
            let to_user = if g.user_space { g.transform } else { Affine::new([bbox.width(), 0.0, 0.0, bbox.height(), bbox.x0, bbox.y0]) * g.transform };
            let stops = g.stops.iter().map(|(o, c)| (*o, fade(c, opacity))).collect();
            return Some(if g.linear {
                let p0 = to_user * vello::kurbo::Point::new(g.coords[0], g.coords[1]);
                let p1 = to_user * vello::kurbo::Point::new(g.coords[2], g.coords[3]);
                Paint::Linear { linear: [p0.x, p0.y, p1.x, p1.y], stops }
            } else {
                let c = to_user * vello::kurbo::Point::new(g.coords[0], g.coords[1]);
                let scale = to_user.as_coeffs();
                let r = g.coords[2] * ((scale[0].abs() + scale[3].abs()) / 2.0);
                Paint::Radial { radial: [c.x, c.y, r], stops }
            });
        }
        let mut c = if value.eq_ignore_ascii_case("currentcolor") { color } else { css::color(value)? };
        c[3] *= opacity as f32;
        Some(Paint::Color(css::hex(c)))
    }

    fn style(&self, p: &Paints, bbox: Rect) -> Style {
        Style {
            fill: p.fill.as_deref().and_then(|f| self.paint(f, p.fill_opacity, p.color, bbox)),
            stroke: p.stroke.as_deref().and_then(|s| self.paint(s, p.stroke_opacity, p.color, bbox)),
            stroke_width: p.stroke_width,
            opacity: 1.0,
            cap: p.cap.clone(),
            join: p.join.clone(),
            dash: p.dash.clone(),
            dash_offset: p.dash_offset,
            even_odd: p.even_odd,
        }
    }

    fn element(&self, el: &Element, inherited: &Paints, viewport: (f64, f64), out: &mut Vec<Node>) {
        let mut p = inherited.clone();
        if prop(el, "display").as_deref() == Some("none") || prop(el, "visibility").as_deref() == Some("hidden") {
            return;
        }
        if let Some(v) = prop(el, "color").and_then(|v| css::color(&v)) {
            p.color = v;
        }
        if let Some(v) = prop(el, "fill") {
            p.fill = Some(v);
        }
        if let Some(v) = prop(el, "stroke") {
            p.stroke = Some(v);
        }
        if let Some(v) = prop(el, "strokeWidth").and_then(|v| number(&v)) {
            p.stroke_width = v;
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
            let d: Vec<f64> = v.split(|c: char| c == ',' || c.is_whitespace()).filter_map(number).collect();
            p.dash = if d.is_empty() { None } else if d.len() % 2 == 1 { Some([d.clone(), d].concat()) } else { Some(d) };
        }
        if let Some(v) = prop(el, "strokeDashoffset").and_then(|v| number(&v)) {
            p.dash_offset = v;
        }
        if let Some(v) = prop(el, "fillRule") {
            p.even_odd = v == "evenodd";
        }
        let (vw, vh) = viewport;
        let shape: Option<BezPath> = match el.t.as_str() {
            "path" => prop(el, "d").and_then(|d| BezPath::from_svg(&d).ok()),
            "rect" => {
                let (x, y, w, h) = (len(el, "x", vw), len(el, "y", vh), len(el, "width", vw), len(el, "height", vh));
                let rx = prop(el, "rx").map(|_| len(el, "rx", vw));
                let ry = prop(el, "ry").map(|_| len(el, "ry", vh));
                let r = rx.or(ry).unwrap_or(0.0).min(w / 2.0).min(h / 2.0);
                (w > 0.0 && h > 0.0).then(|| if r > 0.0 { RoundedRect::new(x, y, x + w, y + h, r).to_path(0.1) } else { Rect::new(x, y, x + w, y + h).to_path(0.1) })
            }
            "circle" => {
                let r = len(el, "r", (vw.hypot(vh)) / 2f64.sqrt());
                (r > 0.0).then(|| Circle::new((len(el, "cx", vw), len(el, "cy", vh)), r).to_path(0.1))
            }
            "ellipse" => {
                let (rx, ry) = (len(el, "rx", vw), len(el, "ry", vh));
                (rx > 0.0 && ry > 0.0).then(|| Ellipse::new((len(el, "cx", vw), len(el, "cy", vh)), (rx, ry), 0.0).to_path(0.1))
            }
            "line" => Some(Line::new((len(el, "x1", vw), len(el, "y1", vh)), (len(el, "x2", vw), len(el, "y2", vh))).to_path(0.1)),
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
        };
        let mut children = Vec::new();
        if let Some(path) = shape {
            // Lines have no inside to fill.
            if el.t == "line" {
                p.fill = None;
            }
            let style = self.style(&p, path.bounding_box());
            if style.fill.is_some() || style.stroke.is_some() {
                children.push(Node::Path { d: path.to_svg(), style });
            }
        } else if matches!(el.t.as_str(), "g" | "svg" | "a" | "switch") {
            let mut inner_viewport = viewport;
            let mut place = Affine::IDENTITY;
            if el.t == "svg" {
                // A nested viewport.
                let (x, y) = (len(el, "x", vw), len(el, "y", vh));
                let (w, h) = (prop(el, "width").map_or(vw, |_| len(el, "width", vw)), prop(el, "height").map_or(vh, |_| len(el, "height", vh)));
                place = Affine::translate((x, y)) * fit(el, w, h);
                inner_viewport = view_box(el).map_or((w, h), |v| (v.2, v.3));
            }
            for c in &el.c {
                if let DomNode::Element(child) = c {
                    self.element(child, &p, inner_viewport, &mut children);
                }
            }
            if place != Affine::IDENTITY && !children.is_empty() {
                children = vec![Node::Group(Group { matrix: Some(place.as_coeffs()), ..plain(children) })];
            }
        }
        if children.is_empty() {
            return;
        }
        let mut g = plain(children);
        if let Some(t) = prop(el, "transform") {
            g.matrix = Some(transform(&t).as_coeffs());
        }
        g.opacity = prop(el, "opacity").and_then(|v| v.parse().ok()).unwrap_or(1.0);
        if g.matrix.is_none() && g.opacity >= 1.0 {
            out.extend(g.children);
        } else {
            out.push(Node::Group(g));
        }
    }
}

fn plain(children: Vec<Node>) -> Group {
    Group { x: 0.0, y: 0.0, rotate: 0.0, scale: 1.0, origin_x: 0.0, origin_y: 0.0, opacity: 1.0, effects: Vec::new(), matrix: None, clip: None, mask: None, children }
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

/// An `<svg>` element drawn into its content box `b`; `color` is what
/// currentColor means.
pub fn lower(el: &Element, b: Rect, color: Rgba, style: &HashMap<String, String>) -> Result<Vec<Node>, String> {
    let mut gradients = HashMap::new();
    collect_gradients(&el.c, &mut gradients);
    let l = Lower { gradients };
    let p = Paints {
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
        color,
    };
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
    let viewport = view_box(el).map_or((b.width(), b.height()), |v| (v.2, v.3));
    let mut out = Vec::new();
    l.element(&root, &p, viewport, &mut out);
    let place = Affine::translate((b.x0, b.y0)) * fit(el, b.width(), b.height());
    Ok(vec![Node::Group(Group { matrix: Some(place.as_coeffs()), ..plain(out) })])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon() {
        let el: Element = serde_json::from_str(
            r##"{"t":"svg","a":{"width":24,"height":24,"viewBox":"0 0 24 24","fill":"none","stroke":"currentColor","strokeWidth":2,"strokeLinecap":"round"},
                "c":[{"t":"circle","a":{"cx":12,"cy":12,"r":10}},{"t":"path","a":{"d":"M12 6v6l4 2"}}]}"##,
        )
        .unwrap();
        assert_eq!(natural_size(&el), (24.0, 24.0));
        let nodes = lower(&el, Rect::new(0.0, 0.0, 48.0, 48.0), [1.0, 0.0, 0.0, 1.0], &HashMap::new()).unwrap();
        let Node::Group(g) = &nodes[0] else { panic!() };
        assert_eq!(g.matrix.unwrap()[0], 2.0);
        assert_eq!(g.children.len(), 2);
        let Node::Path { style, .. } = &g.children[0] else { panic!() };
        assert!(style.fill.is_none());
        assert!(matches!(&style.stroke, Some(Paint::Color(c)) if c == "#ff0000ff"));
        assert_eq!(style.cap.as_deref(), Some("round"));
    }
}
