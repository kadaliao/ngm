//! React's elements, as the runtime hands them over each frame, laid out
//! the way a browser would (CSS boxes, flexbox, grid, runs of text) and
//! turned into the display list the painter draws.
//!
//! What is covered is the part of CSS videos use: boxes with backgrounds
//! (colors, gradients, pictures), borders, rounded corners, shadows,
//! transforms, opacity, filters and clipping; text with inline styling;
//! pictures; and SVG. Style sheets (imported CSS files, Tailwind's output,
//! `<style>` elements) are cascaded onto the elements first, so class names
//! work as in a page.

pub mod css;
mod paint;
pub mod select;
pub mod sheet;
mod style;
mod svg;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use taffy::prelude::*;

use crate::display::{self, Node, TextNode};
use crate::text::Text;
use select::Tree;
use sheet::{Env, Sheet, Styles};
use style::{Computed, Display as Show, WhiteSpace};

/// One node of React's tree: text, or an element with its style
/// (`s`), the attributes the renderer reads (`a`) and children (`c`).
#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(untagged)]
pub enum DomNode {
    Text(String),
    Element(Element),
}

#[derive(Deserialize, Serialize, Debug, Clone)]
pub struct Element {
    pub t: String,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub s: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Map::is_empty")]
    pub a: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c: Vec<DomNode>,
}

/// The sounds a frame plays: each `<audio>` and `<video>` element's
/// source, time in the file, volume and rate, as the runtime set them.
pub fn media_cues(dom: &[DomNode]) -> Vec<(String, f64, f32, f64)> {
    fn walk(nodes: &[DomNode], out: &mut Vec<(String, f64, f32, f64)>) {
        for n in nodes {
            if let DomNode::Element(el) = n {
                if matches!(el.t.as_str(), "audio" | "video") {
                    let num = |k: &str| el.attr(k).and_then(|v| v.parse::<f64>().ok());
                    if let (Some(src), Some(time)) = (el.attr("src"), num("data-ngm-time")) {
                        out.push((src, time, num("data-ngm-volume").unwrap_or(1.0) as f32, num("data-ngm-rate").unwrap_or(1.0)));
                    }
                }
                walk(&el.c, out);
            }
        }
    }
    let mut out = Vec::new();
    walk(dom, &mut out);
    out
}

impl Element {
    fn attr(&self, name: &str) -> Option<String> {
        match self.a.get(name)? {
            Value::String(s) => Some(s.clone()),
            Value::Number(n) => Some(n.to_string()),
            _ => None,
        }
    }
}

/// Where pictures come from, and their sizes, known once per file.
pub struct Assets {
    /// What `staticFile()` names files in.
    pub public: PathBuf,
    sizes: Mutex<HashMap<String, (u32, u32)>>,
    /// The sheets of `<style>` elements, by their text.
    sheets: Mutex<HashMap<String, Arc<Sheet>>>,
}

impl Assets {
    pub fn new(public: PathBuf) -> Assets {
        Assets { public, sizes: Mutex::new(HashMap::new()), sheets: Mutex::new(HashMap::new()) }
    }

    fn sheet(&self, text: &str, env: Env) -> Arc<Sheet> {
        if let Some(s) = self.sheets.lock().unwrap().get(text) {
            return s.clone();
        }
        let s = Arc::new(Sheet::parse(text, env, &|_| None));
        self.sheets.lock().unwrap().insert(text.to_string(), s.clone());
        s
    }

    /// The file a `src` names.
    pub fn path(&self, src: &str) -> Result<String, String> {
        if let Some(name) = src.strip_prefix("ngm-static:") {
            return Ok(self.public.join(name.trim_start_matches('/')).to_string_lossy().into_owned());
        }
        if src.starts_with("http://") || src.starts_with("https://") || src.starts_with("data:") {
            return Err(format!("{src}: pictures from the network or data: URLs aren't supported yet; use staticFile() or import the file"));
        }
        let path = Path::new(src);
        if path.is_absolute() && path.is_file() {
            return Ok(src.to_string());
        }
        // `/logo.png`, as a Remotion project's public folder serves it.
        let public = self.public.join(src.trim_start_matches('/'));
        if public.is_file() {
            return Ok(public.to_string_lossy().into_owned());
        }
        Err(format!("{src}: no such file"))
    }

    fn size(&self, path: &str) -> Result<(u32, u32), String> {
        if let Some(s) = self.sizes.lock().unwrap().get(path) {
            return Ok(*s);
        }
        let size = image::image_dimensions(path).map_err(|e| format!("{path}: {e}"))?;
        self.sizes.lock().unwrap().insert(path.to_string(), size);
        Ok(size)
    }
}

/// What a leaf's size comes from.
enum Measure {
    Text(usize),
    /// A natural size: pictures, SVG.
    Natural(f32, f32),
}

enum Kind<'d> {
    Box,
    /// A picture: its file and natural size.
    Image(&'d Element, String, (u32, u32)),
    Svg(&'d Element),
    /// A run of text and inline elements, as one block; and the inline
    /// elements in it drawn with backgrounds or borders (as indexes into
    /// `Builder::decos`), each with the spans it holds.
    Text(TextNode, Vec<(usize, Vec<usize>)>),
}

struct Item<'d> {
    kind: Kind<'d>,
    style: Rc<Computed>,
    node: NodeId,
    children: Vec<usize>,
}

/// A child once `display: contents` is seen through: text with the style
/// of the element around it, or an element with its own.
enum Child<'d> {
    Text(&'d str, Rc<Computed>),
    Element(&'d Element, Rc<Computed>),
}

/// A piece of a run of text, before white space is collapsed: its style,
/// the inline elements with boxes it is inside (outermost first), and the
/// room their edges take before and after it.
struct Piece {
    text: String,
    style: Rc<Computed>,
    decos: Rc<Vec<usize>>,
    before: f32,
    after: f32,
}

impl Piece {
    fn new(text: String, style: Rc<Computed>, decos: &Rc<Vec<usize>>) -> Piece {
        Piece { text, style, decos: decos.clone(), before: 0.0, after: 0.0 }
    }
}

struct Builder<'d, 'a> {
    items: Vec<Item<'d>>,
    taffy: TaffyTree<Measure>,
    assets: &'a Assets,
    viewport: (f32, f32),
    tree: Tree<'d>,
    styles: Styles,
    calcs: paint::Calcs,
    /// Inline elements drawn with a box of their own.
    decos: Vec<Rc<Computed>>,
}

const REPLACED: &[&str] = &["img", "svg", "video", "canvas", "iframe"];

impl<'d> Builder<'d, '_> {
    fn style(&self, el: &Element, parent: &Computed) -> Computed {
        let mut own = Vec::new();
        // Width and height attributes are styles of the lowest rank.
        if matches!(el.t.as_str(), "svg" | "img" | "video" | "canvas") {
            for key in ["width", "height"] {
                if let Some(v) = el.attr(key) {
                    let v = if v.parse::<f32>().is_ok() { format!("{v}px") } else { v };
                    own.push((key.to_string(), v));
                }
            }
        }
        let inline = style::declarations(&el.s);
        match self.tree.of(el) {
            Some(node) if !self.styles.is_empty() => own.extend(self.styles.cascade(&self.tree, node, inline)),
            _ => own.extend(inline),
        }
        Computed::of(parent, &el.t, &own, self.viewport)
    }

    fn children(&self, nodes: &'d [DomNode], parent: &Rc<Computed>, out: &mut Vec<Child<'d>>) {
        for n in nodes {
            match n {
                DomNode::Text(t) => out.push(Child::Text(t, parent.clone())),
                DomNode::Element(el) => {
                    let s = Rc::new(self.style(el, parent));
                    match s.display {
                        Show::None => {}
                        Show::Contents => self.children(&el.c, &s, out),
                        _ => out.push(Child::Element(el, s)),
                    }
                }
            }
        }
    }

    /// Adds `el`'s text and inline descendants to `pieces`; false (and
    /// nothing added) if it holds anything that must be a box. Inline
    /// elements with backgrounds, borders or padding stay in the line, as
    /// boxes drawn around their text.
    fn inline(&mut self, el: &'d Element, style: &Rc<Computed>, pieces: &mut Vec<Piece>, decos: &Rc<Vec<usize>>) -> bool {
        if style.display != Show::Inline || REPLACED.contains(&el.t.as_str()) {
            return false;
        }
        let boxed = style.has_box();
        if boxed && (style.positioned || ["transform", "filter", "boxShadow"].iter().any(|k| style.get(k).is_some_and(|v| v != "none"))) {
            return false;
        }
        let start = pieces.len();
        if el.t == "br" {
            pieces.push(Piece::new("\n".into(), Rc::new(Computed { white_space: WhiteSpace::Pre, ..(**style).clone() }), decos));
            return true;
        }
        let decos = if boxed {
            self.decos.push(style.clone());
            let mut d = (**decos).clone();
            d.push(self.decos.len() - 1);
            Rc::new(d)
        } else {
            decos.clone()
        };
        let mut kids = Vec::new();
        self.children(&el.c, style, &mut kids);
        for k in kids {
            let ok = match k {
                Child::Text(t, s) => {
                    pieces.push(Piece::new(t.to_string(), s, &decos));
                    true
                }
                Child::Element(e, s) => self.inline(e, &s, pieces, &decos),
            };
            if !ok {
                pieces.truncate(start);
                return false;
            }
        }
        if boxed {
            let u = style.units(self.viewport);
            let edge = |side: &str| -> f32 {
                let px = |k: String| style.get(&k).and_then(css::length).and_then(|l| l.px(&u, 0.0)).unwrap_or(0.0);
                let border = if matches!(style.get(&format!("border{side}Style")), None | Some("none" | "hidden")) { 0.0 } else { px(format!("border{side}Width")) };
                px(format!("margin{side}")) + border + px(format!("padding{side}"))
            };
            if pieces.len() == start {
                pieces.push(Piece::new(String::new(), style.clone(), &decos));
            }
            pieces[start].before += edge("Left");
            pieces.last_mut().unwrap().after += edge("Right");
        }
        true
    }

    /// A run of text as one block; None if it is only white space.
    fn run(&mut self, pieces: Vec<Piece>, block: &Rc<Computed>) -> Result<Option<usize>, String> {
        let (spans, span_decos) = spans(&pieces);
        if spans.iter().all(|s| s.text.trim().is_empty() && s.before == 0.0 && s.after == 0.0) {
            return Ok(None);
        }
        // Each boxed inline element, outermost first, with its spans.
        let mut decos: Vec<(usize, Vec<usize>)> = Vec::new();
        for (i, list) in span_decos.iter().enumerate() {
            for &d in list.iter() {
                match decos.iter_mut().find(|(x, _)| *x == d) {
                    Some((_, spans)) => spans.push(i),
                    None => decos.push((d, vec![i])),
                }
            }
        }
        let node = TextNode {
            text: String::new(),
            x: 0.0,
            y: 0.0,
            size: block.font_size,
            weight: block.font_weight,
            font: Some(block.font_family.to_string()),
            color: None,
            align: Some(match &*block.text_align {
                "center" | "-webkit-center" => "center",
                "right" | "end" | "-webkit-right" => "right",
                "justify" => "justify",
                _ => "left",
            }
            .to_string()),
            max_width: None,
            letter_spacing: block.letter_spacing,
            line_height: block.line_height,
            italic: block.italic,
            opacity: 1.0,
            spans,
        };
        let i = self.items.len();
        let taffy_node = self.taffy.new_leaf_with_context(Style::default(), Measure::Text(i)).map_err(|e| e.to_string())?;
        self.items.push(Item { kind: Kind::Text(node, decos), style: block.clone(), node: taffy_node, children: Vec::new() });
        Ok(Some(i))
    }

    fn element(&mut self, el: &'d Element, style: Rc<Computed>) -> Result<usize, String> {
        let units = style.units(self.viewport);
        let mut layout = paint::layout_style(&style, &units, &self.calcs);
        let tag = el.t.as_str();
        let (kind, measure) = match tag {
            "img" => {
                let src = el.attr("src").ok_or("<img> without src")?;
                let path = self.assets.path(&src)?;
                let (w, h) = self.assets.size(&path)?;
                (Kind::Image(el, path, (w, h)), Some(Measure::Natural(w as f32, h as f32)))
            }
            "video" => {
                // A frame of the file at the time the element says, drawn
                // like a picture.
                let src = el.attr("src").ok_or("<Video> without src")?;
                let path = crate::media::resolve(&src, &self.assets.public)?;
                let info = crate::media::info(&path)?;
                let time = el.attr("data-ngm-time").and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
                let (w, h) = (info.width, info.height);
                (Kind::Image(el, format!("ngm-video:{time}|{}", path.display()), (w, h)), Some(Measure::Natural(w as f32, h as f32)))
            }
            "svg" => {
                let (w, h) = svg::natural_size(el);
                (Kind::Svg(el), Some(Measure::Natural(w, h)))
            }
            "canvas" | "iframe" => (Kind::Box, Some(Measure::Natural(300.0, 150.0))),
            _ => (Kind::Box, None),
        };
        let i = self.items.len();
        let mut children = Vec::new();
        let node = if let Some(m) = measure {
            layout.item_is_replaced = true;
            if layout.aspect_ratio.is_none() {
                if let Measure::Natural(w, h) = m {
                    if w > 0.0 && h > 0.0 {
                        layout.aspect_ratio = Some(w / h);
                    }
                }
            }
            self.items.push(Item { kind, style: style.clone(), node: NodeId::from(0u64), children: Vec::new() });
            self.taffy.new_leaf_with_context(layout, m).map_err(|e| e.to_string())?
        } else {
            self.items.push(Item { kind, style: style.clone(), node: NodeId::from(0u64), children: Vec::new() });
            let mut kids = Vec::new();
            self.children(&el.c, &style, &mut kids);
            let flow = matches!(style.display, Show::Block | Show::Inline | Show::InlineBlock);
            let mut pieces: Vec<Piece> = Vec::new();
            for k in kids {
                match k {
                    Child::Text(t, s) => pieces.push(Piece::new(t.to_string(), s, &Rc::default())),
                    Child::Element(e, s) => {
                        if flow && self.inline(e, &s, &mut pieces, &Rc::default()) {
                            continue;
                        }
                        // Flex and grid items each stand alone; so do blocks.
                        if !pieces.is_empty() {
                            if let Some(t) = self.run(std::mem::take(&mut pieces), &style)? {
                                children.push(t);
                            }
                        }
                        children.push(self.element(e, s)?);
                    }
                }
            }
            if !pieces.is_empty() {
                if let Some(t) = self.run(pieces, &style)? {
                    children.push(t);
                }
            }
            let nodes: Vec<NodeId> = children.iter().map(|&c| self.items[c].node).collect();
            self.taffy.new_with_children(layout, &nodes).map_err(|e| e.to_string())?
        };
        self.items[i].node = node;
        self.items[i].children = children;
        Ok(i)
    }
}

/// The text of each `<style>` element.
fn collect_style_elements(dom: &[DomNode], f: &mut dyn FnMut(&str)) {
    for n in dom {
        if let DomNode::Element(el) = n {
            if el.t == "style" {
                let css: String = el.c.iter().filter_map(|c| if let DomNode::Text(t) = c { Some(t.as_str()) } else { None }).collect();
                let css = match el.a.get("dangerouslySetInnerHTML") {
                    Some(Value::String(s)) => s.clone(),
                    _ => css,
                };
                if !css.trim().is_empty() {
                    f(&css);
                }
            } else {
                collect_style_elements(&el.c, f);
            }
        }
    }
}

/// The pieces of a run as spans: white space collapsed as each piece's
/// `white-space` says, text transformed, styles resolved; and with each
/// span, the boxed inline elements it is in.
fn spans(pieces: &[Piece]) -> (Vec<display::Span>, Vec<Rc<Vec<usize>>>) {
    let mut out: Vec<display::Span> = Vec::new();
    let mut decos: Vec<Rc<Vec<usize>>> = Vec::new();
    // Whether the text so far ends in collapsible space (or is empty).
    let mut after_space = true;
    for p in pieces {
        let s = &p.style;
        let collapse_spaces = matches!(s.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine);
        let keep_newlines = matches!(s.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine);
        let mut text = String::with_capacity(p.text.len());
        for c in p.text.chars() {
            if c == '\n' && keep_newlines {
                // A line break drops the spaces before it.
                if collapse_spaces && text.ends_with(' ') {
                    text.pop();
                }
                text.push('\n');
                after_space = true;
            } else if c.is_whitespace() && collapse_spaces && c != '\u{a0}' {
                if !after_space {
                    text.push(' ');
                    after_space = true;
                }
            } else {
                text.push(c);
                after_space = false;
            }
        }
        let text = match &*s.text_transform {
            "uppercase" => text.to_uppercase(),
            "lowercase" => text.to_lowercase(),
            "capitalize" => capitalize(&text),
            _ => text,
        };
        if text.is_empty() && p.before == 0.0 && p.after == 0.0 {
            continue;
        }
        if p.before > 0.0 {
            // Room before an inline box ends a run of spaces like text does.
            after_space = false;
        }
        let fill = s.text_fill.unwrap_or(s.color);
        out.push(display::Span {
            text,
            size: Some(s.font_size),
            weight: Some(s.font_weight),
            font: Some(s.font_family.to_string()),
            color: Some(css::hex([fill[0], fill[1], fill[2], fill[3] * s.opacity])),
            italic: Some(s.italic),
            letter_spacing: Some(s.letter_spacing),
            underline: s.underline,
            strike: s.strike,
            before: p.before,
            after: p.after,
        });
        decos.push(p.decos.clone());
    }
    // Space at the end of the run collapses away too.
    if let Some(last) = out.iter_mut().rev().find(|s| !s.text.is_empty()) {
        if last.text.ends_with(' ') && pieces.last().is_some_and(|p| p.style.white_space != WhiteSpace::Pre && p.style.white_space != WhiteSpace::PreWrap) {
            last.text.pop();
        }
    }
    let keep: Vec<bool> = out.iter().map(|s| !s.text.is_empty() || s.before > 0.0 || s.after > 0.0).collect();
    let mut k = keep.iter();
    out.retain(|_| *k.next().unwrap());
    let mut k = keep.iter();
    decos.retain(|_| *k.next().unwrap());
    (out, decos)
}

fn capitalize(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut start = true;
    for c in s.chars() {
        if start && c.is_alphabetic() {
            out.extend(c.to_uppercase());
        } else {
            out.push(c);
        }
        start = c.is_whitespace() || c == '-';
    }
    out
}

/// How big a text item is, laid out as `known` and `available` allow.
fn measure_text(text: &mut Text, item: &Item, known: Size<Option<f32>>, available: Size<AvailableSpace>) -> Size<f32> {
    let Kind::Text(node, _) = &item.kind else { return Size::ZERO };
    let limit = match (known.width, available.width) {
        (Some(w), _) => Some(w),
        (None, AvailableSpace::Definite(w)) => Some(w),
        (None, AvailableSpace::MinContent) => Some(0.0),
        (None, AvailableSpace::MaxContent) => None,
    };
    let limit = if item.style.white_space.wraps() { limit } else { None };
    // A hair more than the text needs, so laying it out again at the
    // width it was given breaks it the same way.
    let (w, h) = text.measure(node, limit);
    Size { width: known.width.unwrap_or(w + 0.01), height: known.height.unwrap_or(h) }
}

fn measure_natural(known: Size<Option<f32>>, w: f32, h: f32) -> Size<f32> {
    match (known.width, known.height) {
        (Some(kw), Some(kh)) => Size { width: kw, height: kh },
        (Some(kw), None) => Size { width: kw, height: if w > 0.0 { kw * h / w } else { h } },
        (None, Some(kh)) => Size { width: if h > 0.0 { kh * w / h } else { w }, height: kh },
        (None, None) => Size { width: w, height: h },
    }
}

/// Lays out one frame's elements in a `width` by `height` viewport and
/// turns them into drawing nodes.
pub fn lower(dom: &[DomNode], text: &mut Text, assets: &Assets, styles: &Styles, width: f32, height: f32) -> Result<Vec<Node>, String> {
    let env = Env { viewport: (width, height) };
    // <style> elements add to the page's sheets.
    let mut inline_sheets = Vec::new();
    collect_style_elements(dom, &mut |css| inline_sheets.push(assets.sheet(css, env)));
    let styles = if inline_sheets.is_empty() { styles.clone() } else { styles.with(inline_sheets) };
    let tree = Tree::new(dom);
    let mut b = Builder { items: Vec::new(), taffy: TaffyTree::new(), assets, viewport: (width, height), tree, styles, calcs: paint::Calcs::default(), decos: Vec::new() };
    b.taffy.disable_rounding();
    let root_style = Rc::new(Computed::root_with(b.styles.registered.clone()));
    // The page's html and body, for what they pass down.
    let page = |b: &Builder, node: usize, tag: &str, parent: &Computed| {
        let own = b.styles.cascade(&b.tree, node, Vec::new());
        Computed::of(parent, tag, &own, (width, height))
    };
    let html = page(&b, select::HTML, "html", &root_style);
    let body = Rc::new(page(&b, select::BODY, "body", &html));
    let mut kids = Vec::new();
    b.children(dom, &body, &mut kids);
    let mut top = Vec::new();
    for k in kids {
        if let Child::Element(e, s) = k {
            top.push(b.element(e, s)?);
        }
    }
    let nodes: Vec<NodeId> = top.iter().map(|&i| b.items[i].node).collect();
    let root = b
        .taffy
        .new_with_children(Style { display: taffy::Display::Block, size: Size { width: length(width), height: length(height) }, ..Default::default() }, &nodes)
        .map_err(|e| e.to_string())?;
    let items = &b.items;
    b.taffy
        .compute_layout_with_measure(root, Size { width: AvailableSpace::Definite(width), height: AvailableSpace::Definite(height) }, |inputs, _id, ctx, style| {
            taffy::compute_leaf_layout(inputs, style, |_, _| 0.0, |known, available| match ctx {
                Some(Measure::Text(i)) => measure_text(text, &items[*i], known, available),
                Some(Measure::Natural(w, h)) => measure_natural(known, *w, *h),
                None => Size::ZERO,
            })
        })
        .map_err(|e| e.to_string())?;
    if std::env::var_os("NGM_DEBUG_LAYOUT").is_some() {
        fn dump(b: &Builder, i: usize, depth: usize) {
            let item = &b.items[i];
            let l = b.taffy.layout(item.node).unwrap();
            let what = match &item.kind {
                Kind::Box => "box".to_string(),
                Kind::Image(..) => "img".to_string(),
                Kind::Svg(_) => "svg".to_string(),
                Kind::Text(n, _) => format!("text {:?}", n.spans.iter().map(|s| s.text.as_str()).collect::<String>().chars().take(30).collect::<String>()),
            };
            let s = &item.style;
            eprintln!(
                "{:indent$}{what} at {:.1},{:.1} size {:.1}x{:.1} font {} lh {:?} pad {:.1},{:.1}",
                "",
                l.location.x,
                l.location.y,
                l.size.width,
                l.size.height,
                s.font_size,
                s.line_height,
                l.padding.top,
                l.padding.bottom,
                indent = depth * 2
            );
            for &c in &item.children {
                dump(b, c, depth + 1);
            }
        }
        for &t in &top {
            dump(&b, t, 0);
        }
    }
    let mut painter = paint::Lowering { items: &b.items, assets, taffy: &b.taffy, viewport: (width, height), text, decos: &b.decos };
    let mut out = Vec::new();
    for i in paint::stacking(&b.items, &top) {
        painter.item(i, &mut out)?;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dom(json: &str) -> Vec<DomNode> {
        serde_json::from_str(json).unwrap()
    }

    fn lowered(json: &str) -> Vec<Node> {
        let mut text = Text::default();
        let assets = Assets::new(PathBuf::from("/nonexistent"));
        lower(&dom(json), &mut text, &assets, &Styles::default(), 400.0, 200.0).unwrap()
    }

    fn group(n: &Node) -> &display::Group {
        let Node::Group(g) = n else { panic!("not a group: {n:?}") };
        g
    }

    #[test]
    fn flex_centers() {
        let nodes = lowered(
            r##"[{"t":"div","s":{"position":"absolute","inset":0,"display":"flex","justifyContent":"center","alignItems":"center"},
                 "c":[{"t":"div","s":{"width":100,"height":50,"backgroundColor":"red"}}]}]"##,
        );
        let outer = group(&nodes[0]);
        let inner = group(&outer.children[0]);
        let m = inner.matrix.unwrap();
        assert_eq!((m[4], m[5]), (150.0, 75.0));
        let Node::Rect { width, height, style, .. } = &inner.children[0] else { panic!() };
        assert_eq!((*width, *height), (100.0, 50.0));
        assert!(matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff"));
    }

    #[test]
    fn text_runs() {
        let nodes = lowered(r##"[{"t":"div","s":{"fontSize":20,"color":"white"},"c":["Hello ",{"t":"b","c":["big"]}," world"]}]"##);
        let g = group(&nodes[0]);
        let Node::Text(t) = &g.children[0] else { panic!("{:?}", g.children) };
        let texts: Vec<&str> = t.spans.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["Hello ", "big", " world"]);
        assert_eq!(t.spans[1].weight, Some(700.0));
    }

    #[test]
    fn whitespace_collapses() {
        let s = |t: &str| Piece::new(t.into(), Rc::new(Computed::root()), &Rc::default());
        let (out, _) = spans(&[s("  a \n b "), s(" c  ")]);
        let texts: Vec<&str> = out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["a b ", "c"]);
    }

    #[test]
    fn blending_and_isolation() {
        let nodes = lowered(
            r##"[{"t":"div","s":{"isolation":"isolate","background":"#fff"},
                 "c":[{"t":"div","s":{"width":10,"height":10,"background":"red","mixBlendMode":"multiply"}}]},
                {"t":"div","s":{"transform":"rotate(1deg)"},
                 "c":[{"t":"div","s":{"width":10,"height":10,"background":"red"}}]}]"##,
        );
        let outer = group(&nodes[0]);
        assert!(outer.isolate);
        assert_eq!(group(&outer.children[1]).blend.as_deref(), Some("multiply"));
        // Nothing inside blends: no need to draw it on its own.
        assert!(!group(&nodes[1]).isolate);
    }

    #[test]
    fn masks() {
        let nodes = lowered(
            r##"[{"t":"div","s":{"width":100,"height":50,"background":"red","filter":"blur(2px)",
                 "maskImage":"linear-gradient(black, transparent), linear-gradient(90deg, black, transparent)","maskComposite":"intersect"}}]"##,
        );
        let g = group(&nodes[0]);
        let mask = g.mask.as_ref().unwrap();
        // The bottom layer, then the top one put on it.
        assert_eq!(mask.len(), 2);
        assert_eq!(group(&mask[1]).blend.as_deref(), Some("source-in"));
        // The mask goes on the blurred picture.
        assert!(g.effects.is_empty());
        assert!(!group(&g.children[0]).effects.is_empty());
    }

    #[test]
    fn what_cant_be_drawn_is_an_error() {
        let mut text = Text::default();
        let assets = Assets::new(PathBuf::from("/nonexistent"));
        let dom = dom(r##"[{"t":"div","s":{"width":10,"height":10,"backgroundImage":"cross-fade(url(a.png), url(b.png))"}}]"##);
        let err = lower(&dom, &mut text, &assets, &Styles::default(), 400.0, 200.0).unwrap_err();
        assert!(err.contains("background-image") && err.contains("cross-fade"), "{err}");
    }
}
