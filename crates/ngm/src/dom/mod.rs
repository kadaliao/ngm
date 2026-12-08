//! React's elements, as the runtime hands them over each frame, laid out
//! the way a browser would (CSS boxes, flexbox, grid, runs of text) and
//! turned into the display list the painter draws.
//!
//! What is covered is the part of CSS videos use: boxes with backgrounds
//! (colors, gradients, pictures), borders, rounded corners, shadows,
//! transforms, opacity, filters and clipping; text with inline styling;
//! pictures; and SVG. Stylesheets and class names come from the runtime
//! already resolved into the same declarations.

pub mod css;
mod paint;
mod style;
mod svg;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Mutex;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use taffy::prelude::*;

use crate::display::{self, Node, TextNode};
use crate::text::Text;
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
}

impl Assets {
    pub fn new(public: PathBuf) -> Assets {
        Assets { public, sizes: Mutex::new(HashMap::new()) }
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
    /// A run of text and inline elements, as one block.
    Text(TextNode),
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

/// A piece of a run of text, before white space is collapsed.
struct Piece {
    text: String,
    style: Rc<Computed>,
}

struct Builder<'d, 'a> {
    items: Vec<Item<'d>>,
    taffy: TaffyTree<Measure>,
    assets: &'a Assets,
    viewport: (f32, f32),
}

const REPLACED: &[&str] = &["img", "svg", "video", "canvas", "iframe"];

impl<'d> Builder<'d, '_> {
    fn style(&self, el: &Element, parent: &Computed) -> Computed {
        let mut own = style::declarations(&el.s);
        // Width and height attributes are styles of the lowest rank.
        if matches!(el.t.as_str(), "svg" | "img" | "video" | "canvas") {
            for key in ["width", "height"] {
                if let Some(v) = el.attr(key) {
                    let v = if v.parse::<f32>().is_ok() { format!("{v}px") } else { v };
                    own.insert(0, (key.to_string(), v));
                }
            }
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
    /// nothing added) if it holds anything that must be a box.
    fn inline(&self, el: &'d Element, style: &Rc<Computed>, pieces: &mut Vec<Piece>) -> bool {
        if style.display != Show::Inline || style.has_box() || REPLACED.contains(&el.t.as_str()) {
            return false;
        }
        let start = pieces.len();
        if el.t == "br" {
            pieces.push(Piece { text: "\n".into(), style: Rc::new(Computed { white_space: WhiteSpace::Pre, ..(**style).clone() }) });
            return true;
        }
        let mut kids = Vec::new();
        self.children(&el.c, style, &mut kids);
        for k in kids {
            let ok = match k {
                Child::Text(t, s) => {
                    pieces.push(Piece { text: t.to_string(), style: s });
                    true
                }
                Child::Element(e, s) => self.inline(e, &s, pieces),
            };
            if !ok {
                pieces.truncate(start);
                return false;
            }
        }
        true
    }

    /// A run of text as one block; None if it is only white space.
    fn run(&mut self, pieces: Vec<Piece>, block: &Rc<Computed>) -> Result<Option<usize>, String> {
        let spans = spans(&pieces);
        if spans.iter().all(|s| s.text.trim().is_empty()) {
            return Ok(None);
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
        self.items.push(Item { kind: Kind::Text(node), style: block.clone(), node: taffy_node, children: Vec::new() });
        Ok(Some(i))
    }

    fn element(&mut self, el: &'d Element, style: Rc<Computed>) -> Result<usize, String> {
        let units = style.units(self.viewport);
        let mut layout = paint::layout_style(&style, &units);
        let tag = el.t.as_str();
        let (kind, measure) = match tag {
            "img" => {
                let src = el.attr("src").ok_or("<img> without src")?;
                let path = self.assets.path(&src)?;
                let (w, h) = self.assets.size(&path)?;
                (Kind::Image(el, path, (w, h)), Some(Measure::Natural(w as f32, h as f32)))
            }
            "svg" => {
                let (w, h) = svg::natural_size(el);
                (Kind::Svg(el), Some(Measure::Natural(w, h)))
            }
            "video" | "canvas" | "iframe" => (Kind::Box, Some(Measure::Natural(300.0, 150.0))),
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
                    Child::Text(t, s) => pieces.push(Piece { text: t.to_string(), style: s }),
                    Child::Element(e, s) => {
                        if flow && self.inline(e, &s, &mut pieces) {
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

/// The pieces of a run as spans: white space collapsed as each piece's
/// `white-space` says, text transformed, styles resolved.
fn spans(pieces: &[Piece]) -> Vec<display::Span> {
    let mut out: Vec<display::Span> = Vec::new();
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
        if text.is_empty() {
            continue;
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
        });
    }
    // Space at the end of the run collapses away too.
    if let Some(last) = out.iter_mut().rev().find(|s| !s.text.is_empty()) {
        if last.text.ends_with(' ') && pieces.last().is_some_and(|p| p.style.white_space != WhiteSpace::Pre && p.style.white_space != WhiteSpace::PreWrap) {
            last.text.pop();
        }
    }
    out.retain(|s| !s.text.is_empty());
    out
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
    let Kind::Text(node) = &item.kind else { return Size::ZERO };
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
pub fn lower(dom: &[DomNode], text: &mut Text, assets: &Assets, width: f32, height: f32) -> Result<Vec<Node>, String> {
    let mut b = Builder { items: Vec::new(), taffy: TaffyTree::new(), assets, viewport: (width, height) };
    b.taffy.disable_rounding();
    let root_style = Rc::new(Computed::root());
    let mut kids = Vec::new();
    b.children(dom, &root_style, &mut kids);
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
    let mut painter = paint::Lowering { items: &b.items, assets, taffy: &b.taffy, viewport: (width, height) };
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
        lower(&dom(json), &mut text, &assets, 400.0, 200.0).unwrap()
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
        let s = |t: &str| Piece { text: t.into(), style: Rc::new(Computed::root()) };
        let out = spans(&[s("  a \n b "), s(" c  ")]);
        let texts: Vec<&str> = out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["a b ", "c"]);
    }
}
