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

mod animate;
mod columns;
pub mod css;
mod generated;
mod html;
mod list;
mod marker;
mod paint;
pub use paint::{STYLED, TEXTS};
pub mod select;
pub mod sheet;
pub(crate) mod style;
mod support;
pub mod svg;
mod table;

use std::borrow::Cow;
use std::cell::RefCell;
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

pub use paint::canvas_filter;

/// One node of React's tree: text, or an element with its style
/// (`s`), the attributes the renderer reads (`a`) and children (`c`).
#[derive(Serialize, Debug, Clone)]
#[serde(untagged)]
pub enum DomNode {
    Text(String),
    Element(Element),
}

// A string is text, an object an element. Read as it comes: serde's
// `untagged` buffers each node's whole subtree before trying a variant,
// and did so again at every level below it.
impl<'de> Deserialize<'de> for DomNode {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<DomNode, D::Error> {
        struct V;
        impl<'de> serde::de::Visitor<'de> for V {
            type Value = DomNode;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("text or an element")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<DomNode, E> {
                Ok(DomNode::Text(v.to_string()))
            }
            fn visit_string<E: serde::de::Error>(self, v: String) -> Result<DomNode, E> {
                Ok(DomNode::Text(v))
            }
            fn visit_map<A: serde::de::MapAccess<'de>>(self, map: A) -> Result<DomNode, A::Error> {
                Element::deserialize(serde::de::value::MapAccessDeserializer::new(map)).map(DomNode::Element)
            }
        }
        d.deserialize_any(V)
    }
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
    /// A canvas's bitmap: `{w, h, n}`, its size and the nodes drawn on it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub v: Option<Value>,
    /// The clock CSS animations here and below run on: the seconds of the
    /// innermost sequence it is in, where that changes (`animate`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub k: Option<f64>,
    /// Its number, in a page sent to be measured (`measure`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub i: Option<u32>,
    /// For a `::before` or `::after`, made by `generated`: its style and
    /// where it comes from.
    #[serde(skip)]
    pub pseudo: Option<Box<generated::Pseudo>>,
}

/// An SVG element's presentation attributes for the font, as
/// declarations of the lowest rank (svg.rs reads the others itself): a
/// number is in px.
fn presentation(el: &Element) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (key, written) in [("fontFamily", "font-family"), ("fontSize", "font-size"), ("fontWeight", "font-weight"), ("fontStyle", "font-style"), ("fontStretch", "font-stretch"), ("letterSpacing", "letter-spacing"), ("wordSpacing", "word-spacing")] {
        if let Some(v) = el.attr(key).or_else(|| el.attr(written)) {
            let number = matches!(key, "fontSize" | "letterSpacing" | "wordSpacing") && v.trim().parse::<f64>().is_ok();
            out.push((key.to_string(), if number { format!("{}px", v.trim()) } else { v }));
        }
    }
    out
}

/// What ngm can't draw of an element as Chromium does, by what it is:
/// other pages, form controls, list markers, a native button.
fn unsupported_element(el: &Element, style: &Computed, own: &[(String, String)]) -> Result<(), String> {
    let why = match el.t.as_str() {
        "iframe" | "embed" | "object" | "frame" | "frameset" | "portal" | "fencedframe" => "ngm can't show another page or plugin yet",
        "input" | "textarea" | "select" | "progress" | "meter" => "ngm can't draw form controls yet; draw it with elements of your own",
        "details" => "ngm can't draw <details> yet (closed, it hides all but its <summary>)",
        "dialog" => "ngm can't draw an open <dialog> yet",
        "center" => "ngm can't do <center> yet; use text-align: center",
        "marquee" => "ngm can't draw <marquee>",
        "math" => "ngm can't lay out MathML yet (KaTeX hides its own when its stylesheet is imported: import \"katex/dist/katex.min.css\")",
        "font" if ["face", "color", "size"].iter().any(|a| el.attr(a).is_some()) => "ngm can't read <font>'s attributes; use CSS",
        "audio" | "video" if el.attr("controls").is_some() => "ngm can't draw a player's controls",
        // Unstyled, a button is drawn by the system (rounded, shaded);
        // a background or border of its own makes it a plain box.
        "button" => {
            let styled = own.iter().any(|(k, _)| k.starts_with("background") || (k.starts_with("border") && !k.contains("Radius")));
            if styled || style.get("appearance") == Some("none") {
                return Ok(());
            }
            "ngm can't draw a <button> as the system does; give it a background or a border, or `appearance: none`"
        }
        _ => return Ok(()),
    };
    Err(why.to_string())
}

/// Whether a box's width and height don't come from what it holds:
/// given as lengths or percentages, or (the width) a block stretched
/// across the block it is in.
fn fixed_size(style: &Computed, parent: &Computed) -> (bool, bool) {
    let given = |k: &str| style.get(k).is_some_and(|v| css::length(v).is_some_and(|l| !matches!(l, css::Length::Auto)));
    let stretched = style.display == Show::Block
        && !style.atomic
        && !matches!(style.get("position"), Some("absolute" | "fixed"))
        && matches!(parent.display, Show::Block);
    (given("width") || stretched, given("height"))
}

/// An element as an error names it: `<div id="x" class="a b">`.
fn describe(el: &Element) -> String {
    if let Some(p) = &el.pseudo {
        return format!("{}{}", p.of, el.t);
    }
    let mut s = format!("<{}", el.t);
    for (key, name) in [("id", "id"), ("className", "class"), ("class", "class")] {
        if let Some(v) = el.attr(key).filter(|v| !v.is_empty()) {
            s.push_str(&format!(" {name}=\"{v}\""));
        }
    }
    s.push('>');
    s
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
            // `hidden={true}`: there, as an empty attribute.
            Value::Bool(true) => Some(String::new()),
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
    /// Pictures that are SVG files, read; None for those that aren't.
    svgs: Mutex<HashMap<String, Option<Arc<svg::File>>>>,
}

impl Assets {
    pub fn new(public: PathBuf) -> Assets {
        Assets { public, sizes: Mutex::new(HashMap::new()), sheets: Mutex::new(HashMap::new()), svgs: Mutex::new(HashMap::new()) }
    }

    /// The picture at `path` as SVG, if it is an SVG file (by what is in
    /// it: a download or a data: URL has no extension).
    pub fn svg(&self, path: &str) -> Result<Option<Arc<svg::File>>, String> {
        if let Some(f) = self.svgs.lock().unwrap().get(path) {
            return Ok(f.clone());
        }
        let mut head = [0u8; 1024];
        let n = std::fs::File::open(path).and_then(|mut f| std::io::Read::read(&mut f, &mut head)).map_err(|e| format!("{path}: {e}"))?;
        let start = String::from_utf8_lossy(&head[..n]);
        let start = start.trim_start_matches('\u{feff}').trim_start();
        let file = if ["<?xml", "<svg", "<!--", "<!DOCTYPE"].iter().any(|p| start.starts_with(p)) && (start.contains("<svg") || n == head.len()) {
            let text = std::fs::read_to_string(path).map_err(|e| format!("{path}: {e}"))?;
            Some(Arc::new(svg::parse(&text).map_err(|e| format!("{path}: {e}"))?))
        } else {
            None
        };
        self.svgs.lock().unwrap().insert(path.to_string(), file.clone());
        Ok(file)
    }

    fn sheet(&self, text: &str, env: Env) -> Result<Arc<Sheet>, String> {
        if let Some(s) = self.sheets.lock().unwrap().get(text) {
            return Ok(s.clone());
        }
        // A sheet it imports that can't be had stops the frame: left out,
        // the fonts it brings would quietly be others.
        let failed = std::cell::RefCell::new(None);
        let import = |name: &str| match self.imported(name) {
            Ok(text) => Some(text),
            Err(e) => {
                failed.borrow_mut().get_or_insert(format!("style sheet {name}: {e}"));
                None
            }
        };
        let s = Arc::new(Sheet::parse(text, env, &import));
        if let Some(e) = failed.into_inner() {
            return Err(e);
        }
        self.sheets.lock().unwrap().insert(text.to_string(), s.clone());
        Ok(s)
    }

    /// A sheet of an SVG picture's own: Chromium loads nothing for a
    /// picture, so what it imports is left out.
    fn sheet_alone(&self, text: &str, env: Env) -> Arc<Sheet> {
        let key = format!("\u{0}{text}");
        if let Some(s) = self.sheets.lock().unwrap().get(&key) {
            return s.clone();
        }
        let s = Arc::new(Sheet::parse(text, env, &|_| None));
        self.sheets.lock().unwrap().insert(key, s.clone());
        s
    }

    /// The text of a sheet the page names (a `<style>`'s `@import`, a
    /// `<link>`): on the network, or a file found as a picture's is.
    fn imported(&self, name: &str) -> Result<String, String> {
        let url = match name.strip_prefix("//") {
            Some(rest) => format!("https://{rest}"),
            None => name.to_string(),
        };
        let path = self.path(&url)?;
        let text = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
        // A downloaded sheet's URLs are its server's; a file's are next to it.
        let remote = url.starts_with("http://") || url.starts_with("https://");
        Ok(if remote { text } else { crate::script::styles::absolute_urls(&text, Path::new(&path).parent().unwrap_or(Path::new("/"))) })
    }

    /// The file a `src` names.
    pub fn path(&self, src: &str) -> Result<String, String> {
        if let Some(name) = src.strip_prefix("ngm-static:") {
            return Ok(self.public.join(name.trim_start_matches('/')).to_string_lossy().into_owned());
        }
        // From the network, downloaded once and kept; a data: URL, as a file.
        if src.starts_with("http://") || src.starts_with("https://") {
            return crate::fetch::get(src).map(|p| p.to_string_lossy().into_owned());
        }
        if src.starts_with("data:") {
            return crate::fetch::data_file(src).map(|p| p.to_string_lossy().into_owned());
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

    /// The picture's size; errors name it by `src` (a data: URL cut short).
    pub fn size(&self, src: &str, path: &str) -> Result<(u32, u32), String> {
        if let Some(s) = self.sizes.lock().unwrap().get(path) {
            return Ok(*s);
        }
        // Read by what is in it: a download or a data: URL has no extension.
        let size = image::ImageReader::open(path)
            .and_then(|r| r.with_guessed_format())
            .map_err(|e| format!("{path}: {e}"))?
            .into_dimensions()
            .map_err(|e| {
                let name = if src.len() > 60 { format!("{}…", &src[..src.floor_char_boundary(60)]) } else { src.to_string() };
                format!("{name}: {e} (ngm draws PNG, JPEG, WebP, GIF and AVIF pictures)")
            })?;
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
    /// An `<svg>`, its elements' style sheet declarations in their `s`
    /// (`Builder::svg_styled`): a copy, child for child, of the element
    /// as written, which comes with it.
    Svg(Box<Element>, &'d Element),
    /// A picture that is an SVG file.
    Picture(Box<SvgPicture>),
    /// A canvas: its bitmap's size.
    Canvas(&'d Element, (u32, u32)),
    /// A run of text and inline elements, as one block; the inline
    /// elements in it drawn with backgrounds or borders (as indexes into
    /// `Builder::decos`), each with the spans it holds; and each span's
    /// style (None for a box standing in the line), for its text shadows.
    Text(TextNode, Vec<(usize, Vec<usize>)>, Vec<Option<Rc<Computed>>>),
    /// A list item's marker, standing in its first line: a box of no
    /// width outside it, or a shape at its start inside it.
    Marker(Box<Marker>),
}

/// What a marker standing in a line draws (`Builder::marker`).
struct Marker {
    /// The list item, for a marker outside it: the marker ends where the
    /// item's border box starts.
    li: Option<usize>,
    /// Its text (outside), or its shape.
    mark: Mark,
    /// A line of the marker's text, or of an "x" in its font: the line box
    /// it brings to the line, and the font a shape is sized by.
    line: TextNode,
}

enum Mark {
    Text(TextNode),
    Shape(list::Shape),
}

/// Where a list's items are in their numbering (`Builder::ordinal`).
#[derive(Clone, Copy)]
struct Numbering {
    last: i64,
    /// How many items have been numbered, and how many a reversed list
    /// with no `start` counted beforehand (its first number).
    numbered: i64,
    counted: Option<i64>,
}

/// An SVG file as a picture: a document of its own, styled by its own
/// sheets only (`Builder::svg_document`).
struct SvgDoc {
    svg: Element,
    /// Its `<svg>`'s computed style, and what lengths there are relative to.
    root: Computed,
    units: css::Units,
    /// Its natural width, height and proportions, those it has.
    natural: (Option<f64>, Option<f64>, Option<f64>),
}

/// An SVG file in an `<img>` (`Builder::svg_picture`).
struct SvgPicture {
    doc: Rc<SvgDoc>,
    /// The size it is fitted by (`object-fit`), or just its proportions.
    natural: (f64, f64),
}

struct Item<'d> {
    kind: Kind<'d>,
    style: Rc<Computed>,
    node: NodeId,
    children: Vec<usize>,
    /// For a box positioned against an ancestor further up than its
    /// parent: that ancestor (None: the page), which lays it out.
    cb: Option<Option<usize>>,
    /// For such a box with no inset on an axis: a stand-in left in the
    /// parent, where the box would have been (its static position), and
    /// which axes take their place from it.
    probe: Option<(NodeId, bool, bool)>,
    /// For a box standing in a line of text: the block the line is in.
    line_in: Option<usize>,
    /// The items made while laying it out are those before this one.
    end: usize,
    /// Its children are in `order`, not the document's (a flex or grid box).
    reordered: bool,
    /// The element it is in (for its `perspective`).
    parent: Option<usize>,
    /// The element's number in a page being measured (`Element::i`).
    of: Option<u32>,
    /// For a box out of the flow in a line of text (a child of the
    /// text's item): the span its static position is before, and whether
    /// it was block-level (`Text::caret`).
    caret: Option<(usize, bool)>,
    /// For one placed in a relatively positioned inline element: which
    /// (`Builder::inline_cbs`).
    inline_cb: Option<usize>,
    /// And if that element is a stacking context (a z-index), its layer
    /// (`Span::layer`): painted in it, by z-index about its text.
    context: Option<(usize, i32)>,
    /// For text beside floats: the room they leave (`TextNode::around`),
    /// as its last layout had it.
    around: std::cell::RefCell<Vec<[f32; 4]>>,
}

impl<'d> Item<'d> {
    fn new(kind: Kind<'d>, style: Rc<Computed>, node: NodeId) -> Item<'d> {
        Item { kind, style, node, children: Vec::new(), cb: None, probe: None, line_in: None, end: 0, reordered: false, parent: None, of: None, caret: None, inline_cb: None, context: None, around: Default::default() }
    }
}

/// A relatively positioned inline element as the containing block of
/// absolutely positioned boxes in it (`Builder::inline_cbs`): Blink's
/// `ComputeInlineContainerGeometry`, the padding box from its first
/// line's start to its last line's end. Its boxes are laid out in a node
/// of that size (`wrapper`, placed in `block`, sized once the lines are
/// laid out), and placed from where it is.
struct InlineCb {
    /// The item the element's lines are in.
    block: usize,
    inline: Rc<InlineEl>,
    wrapper: Option<NodeId>,
    /// The text the element is in, and where it is in its
    /// `TextNode::inlines`.
    at: Option<(usize, usize)>,
}

/// Whether a box's size depends on its containing block's (a
/// percentage), which for a box in a line is known only once the page is
/// laid out.
fn fluid(s: &Computed) -> bool {
    ["width", "maxWidth", "minWidth", "height", "maxHeight", "minHeight"].iter().any(|k| s.get(k).is_some_and(|v| v.contains('%')))
}

/// A child once `display: contents` is seen through: text with the style
/// of the element around it, or an element with its own.
enum Child<'d> {
    Text(Cow<'d, str>, Rc<Computed>),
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
    /// A box standing in the line (its item); `style` is then its parent's.
    atomic: Option<usize>,
    valign: display::VAlign,
    /// The opacity of the inline elements it is in (the box's own is the
    /// box's group's).
    alpha: f32,
    /// The inline element it is in (for a box, the one the box is in).
    inline: Option<Rc<InlineEl>>,
    /// A list marker: white space after it is collapsed as at the start
    /// of the line (measured in Chromium, inside markers too).
    marker: bool,
    /// A `<br>`: a line on its own even where white space is nothing.
    br: bool,
    /// A box out of the flow (its item): no text, only where it would
    /// have been.
    away: Option<usize>,
}

impl Piece {
    fn new(text: String, style: Rc<Computed>, decos: &Rc<Vec<usize>>) -> Piece {
        Piece { text, style, decos: decos.clone(), before: 0.0, after: 0.0, atomic: None, valign: display::VAlign::Baseline, alpha: 1.0, inline: None, marker: false, br: false, away: None }
    }
}

/// An inline element in a line of text, for its box there: its style,
/// its own vertical-align, and the inline element it is in.
struct InlineEl {
    style: Rc<Computed>,
    valign: display::VAlign,
    parent: Option<Rc<InlineEl>>,
    /// The element's number in a page being measured.
    of: Option<u32>,
    /// How far what is in it is drawn from where it is laid out: by its
    /// `position: relative` and that of the inline elements it is in.
    moved: (f32, f32),
    /// The positioned inline element it is (or is in): `Span::layer`.
    layer: Option<(usize, i32)>,
}

/// In `Builder::cbs`, from this up: absolutely positioned boxes are
/// placed in a relatively positioned inline element, `Builder::inline_cbs`
/// of the number less this.
const INLINE_CB: usize = usize::MAX / 2;

/// The numbered inline elements of a run of text (`Element::i`): where
/// each is in `TextNode::inlines`, its number and its style.
type InlinesOf = Vec<(usize, u32, Rc<Computed>)>;

/// An element's `vertical-align`.
/// The elements that hold list items as a list.
fn is_list(tag: &str) -> bool {
    matches!(tag, "ol" | "ul" | "menu")
}

/// Whether tree node `k` is an `<li>` that `list` holds (for counting a
/// reversed list's items; one hidden by its attribute doesn't count).
fn owned_item(tree: &Tree, k: usize, list: usize) -> bool {
    let n = &tree.nodes[k];
    n.tag == "li"
        && n.el.is_some_and(|e| e.attr("hidden").is_none())
        && std::iter::successors(n.parent, |&p| tree.nodes[p].parent).find(|&p| is_list(&tree.nodes[p].tag)).or(n.parent) == Some(list)
}

/// HTML's rules for parsing integers: white space, a sign, digits;
/// what follows the digits is ignored.
fn html_integer(v: &str) -> Option<i64> {
    let v = v.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']);
    let (sign, rest) = match v.strip_prefix('-') {
        Some(r) => (-1, r),
        None => (1, v.strip_prefix('+').unwrap_or(v)),
    };
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    digits.parse::<i64>().ok().map(|n| sign * n)
}

/// Whether a `::marker` takes property `k` (measured in Chromium: fonts,
/// color, text spacing, line height, text shadows and transforms do;
/// boxes, backgrounds, opacity, text-indent and vertical-align don't).
fn for_marker(k: &str) -> bool {
    k.starts_with("font")
        || k.starts_with("animation")
        || k.starts_with("transition")
        || k.starts_with("textEmphasis")
        || k.starts_with("--")
        || matches!(
            k,
            "color" | "content" | "direction" | "unicodeBidi" | "whiteSpace" | "whiteSpaceCollapse" | "textWrap" | "textWrapMode" | "letterSpacing" | "wordSpacing" | "lineHeight" | "textShadow" | "textTransform" | "textCombineUpright" | "tabSize"
        )
}

fn valign(s: &Computed, viewport: (f32, f32)) -> display::VAlign {
    use display::VAlign::*;
    match s.get("verticalAlign") {
        None | Some("baseline") => Baseline,
        Some("sub") => Sub,
        Some("super") => Super,
        Some("text-top") => TextTop,
        Some("text-bottom") => TextBottom,
        Some("middle") => Middle,
        Some("top") => Top,
        Some("bottom") => Bottom,
        Some(v) => {
            // A percentage is of the element's own line height.
            let line = s.line_height.unwrap_or(1.2) * s.font_size;
            css::length(v).and_then(|l| l.px(&s.units(viewport), line)).map_or(Baseline, Raise)
        }
    }
}

struct Builder<'d, 'a> {
    items: Vec<Item<'d>>,
    /// The elements' `::before` and `::after`.
    generated: &'d generated::Generated,
    taffy: TaffyTree<Measure>,
    assets: &'a Assets,
    viewport: (f32, f32),
    tree: Tree<'d>,
    styles: Styles,
    calcs: paint::Calcs,
    /// Inline elements drawn with a box of their own, and how far each is
    /// drawn from where it is laid out (`InlineEl::moved`).
    decos: Vec<Rc<Computed>>,
    deco_moved: Vec<(f32, f32)>,
    /// And the positioned inline element each is or is in (`Span::layer`).
    deco_layer: Vec<Option<(usize, i32)>>,
    /// The numbered inline elements of each run of text, by its item.
    inlines_of: HashMap<usize, InlinesOf>,
    /// Numbered elements with no box: not shown (`display: none`), or
    /// only their children's (`contents`).
    unboxed: RefCell<(Vec<u32>, Vec<u32>)>,
    /// The boxes absolutely positioned boxes are placed in, innermost
    /// last (None: the page), and whether fixed ones are placed there too.
    cbs: Vec<(Option<usize>, bool)>,
    /// Nodes to lay out in a containing block (None: the page) rather
    /// than in their parent.
    moved: HashMap<Option<usize>, Vec<NodeId>>,
    /// Boxes standing in lines of text: the text's item, the span, the
    /// box's item.
    atomics: Vec<(usize, usize, usize)>,
    /// Where inline boxes drawing text decorations sit in their lines
    /// (`vertical-align`, as raised by what they're in), by decoration.
    raised: HashMap<u32, display::VAlign>,
    /// Markers outside their list items waiting for a line: the marker's
    /// item, and the box whose next line of text takes it (the list item,
    /// or the block its first line is in).
    markers: Vec<(usize, usize)>,
    /// Each list's numbering, by the list (in the selector tree); and
    /// what it was before each change, so a line laid out again as boxes
    /// (`inline`) doesn't number its items twice.
    lists: HashMap<usize, Numbering>,
    numbered: Vec<(usize, Option<Numbering>)>,
    /// SVG files used as pictures, styled, by path.
    svg_docs: HashMap<String, Rc<SvgDoc>>,
    /// Where `::first-letter`s are: by the text whose start is one (a text
    /// node's, by its address, or a `::before`'s, by the element's), the
    /// letter's element and how many bytes of the text it takes.
    letters: RefCell<HashMap<usize, (&'d Element, usize)>>,
    /// Each `::first-letter` element's text, by its address.
    letter_text: RefCell<HashMap<usize, String>>,
    /// The tables, as laid out in their grids (`table.rs`).
    tables: Vec<table::Table>,
    /// Boxes whose least or greatest width is sized by what they hold
    /// (`min-width: max-content`…), by their item: `size_limits`.
    limits: Vec<usize>,
    /// Boxes laid out in columns (`columns`), by their item, and what
    /// they are called in errors.
    multicols: Vec<(usize, String)>,
    /// The table cell being made, by its element: one a table holds.
    cell_of_table: Option<*const Element>,
    /// Relatively positioned inline elements that absolutely positioned
    /// boxes are placed in.
    inline_cbs: Vec<InlineCb>,
    /// Set while a box out of the flow in a line is made (`away`).
    making_away: bool,
    /// Boxes out of the flow whose line had no text after all: the
    /// block takes them as children, a stand-in in its flow.
    loose: Vec<usize>,
}

/// How a search for a first letter goes on.
enum Letter {
    /// Nothing yet: on to what follows.
    Go,
    /// There is none.
    Stop,
    /// The text keyed so (`Builder::letters`) starts with one this long.
    At(usize, usize),
}

/// What a search for a first letter has seen: punctuation (and the first
/// text that held it), and whether inline content.
struct Seek {
    punct: generated::Punct,
    punct_at: Option<(usize, String, bool)>,
    inline: bool,
}

const REPLACED: &[&str] = &["img", "svg", "video", "canvas", "iframe"];

impl<'d> Builder<'d, '_> {
    /// `el`'s computed style; an error for what ngm can't draw of it.
    /// `el`'s style, as the `slot`th of `parent`'s children; the one
    /// worked out for the frame before where nothing it comes from changed
    /// (`Memo`).
    fn style(&self, el: &Element, parent: &Rc<Computed>, slot: usize) -> Result<Rc<Computed>, String> {
        let mut own = Vec::new();
        if let Some(p) = &el.pseudo {
            own.extend(p.decls.iter().cloned());
            let at = own.len();
            self.animate(el, &mut own, at, &el.t, parent, Some(p.origin), &self.tree, &self.styles)?;
            let style = Computed::of(parent, &el.t, &own, self.viewport);
            // With no content, no box: nothing to check (a first letter's
            // is the letter).
            if el.t != "::first-letter" && matches!(style.get("content").map(str::trim), None | Some("none" | "normal")) {
                return Ok(Rc::new(Computed { display: Show::None, ..style }));
            }
            return self.checked(el, style, &own, parent).map(Rc::new);
        }
        // What the browser's sheet does by attribute, as the lowest-ranked
        // declarations.
        let hidden = el.attr("hidden").is_some_and(|v| v != "until-found")
            || (el.t == "dialog" && el.attr("open").is_none())
            || (el.t == "input" && el.attr("type").is_some_and(|t| t.eq_ignore_ascii_case("hidden")));
        if hidden {
            own.push(("display".to_string(), "none".to_string()));
        }
        // The language, which hyphens: auto and quotes go by.
        if let Some(lang) = el.attr("lang") {
            own.push(("ngmLang".to_string(), lang));
        }
        if el.t == "abbr" && el.attr("title").is_some() {
            own.push(("textDecoration".to_string(), "underline dotted".to_string()));
        }
        // Lists in lists: no margins above and below; a <ul> in one list
        // has circles, in two or more squares.
        if matches!(el.t.as_str(), "ul" | "ol" | "menu" | "dir" | "dl")
            && let Some(node) = self.tree.of(el)
        {
            let tree = &self.tree;
            let up = || std::iter::successors(tree.nodes[node].parent, |&k| tree.nodes[k].parent).map(|k| tree.nodes[k].tag.as_str());
            if up().any(|t| matches!(t, "ul" | "ol" | "menu" | "dir" | "dl")) {
                own.push(("marginTop".to_string(), "0".to_string()));
                own.push(("marginBottom".to_string(), "0".to_string()));
            }
            if el.t == "ul" {
                match up().filter(|t| matches!(*t, "ul" | "ol")).count() {
                    0 => {}
                    1 => own.push(("listStyleType".to_string(), "circle".to_string())),
                    _ => own.push(("listStyleType".to_string(), "square".to_string())),
                }
            }
        }
        // A list's or item's `type`.
        if matches!(el.t.as_str(), "ol" | "ul" | "li")
            && let Some(t) = el.attr("type")
        {
            let ty = match t.trim() {
                "1" => Some("decimal"),
                "a" => Some("lower-alpha"),
                "A" => Some("upper-alpha"),
                "i" => Some("lower-roman"),
                "I" => Some("upper-roman"),
                t => ["disc", "circle", "square", "none"].into_iter().find(|k| k.eq_ignore_ascii_case(t)),
            };
            if let Some(ty) = ty {
                own.push(("listStyleType".to_string(), ty.to_string()));
            }
        }
        // Width and height attributes are styles of the lowest rank; a
        // canvas's are its bitmap's size, which is only its natural size.
        if el.t == "svg" {
            own.extend(presentation(el));
        }
        if matches!(el.t.as_str(), "svg" | "img" | "video") {
            for key in ["width", "height"] {
                if let Some(v) = el.attr(key) {
                    let v = if v.parse::<f32>().is_ok() { format!("{v}px") } else { v };
                    own.push((key.to_string(), v));
                }
            }
        }
        let inline = style::declarations(&el.s);
        let node = self.tree.of(el);
        let important = match node {
            Some(node) if !self.styles.is_empty() => {
                let before = own.len();
                let (cascaded, split) = self.styles.cascade_split(&self.tree, node, inline);
                own.extend(cascaded);
                before + split
            }
            _ => {
                own.extend(inline);
                own.len()
            }
        };
        // A link is one with somewhere to go.
        let tag = if el.t == "a" && el.attr("href").is_none() { "span" } else { el.t.as_str() };
        self.animate(el, &mut own, important, tag, parent, node, &self.tree, &self.styles)?;
        let key = (MEMO.with(|m| m.borrow().place(parent)), slot);
        if let Some(style) = MEMO.with(|m| m.borrow_mut().find(key, tag, &own, self.viewport, parent)) {
            // Its declarations passed with this parent; what the element
            // itself is (a form control, a generated first line) may not.
            if style.display != Show::None {
                self.element_checked(el, &style, &own)?;
            }
            return Ok(style);
        }
        let style = Rc::new(self.checked(el, Computed::of(parent, tag, &own, self.viewport), &own, parent)?);
        MEMO.with(|m| m.borrow_mut().keep(key, Kept { parent: parent.clone(), tag: tag.to_string(), own, viewport: self.viewport, style: style.clone() }));
        Ok(style)
    }

    /// A copy of `el`, an `<svg>` or an element in one, whose elements
    /// have their declarations from style sheets and inline styles in
    /// their `s`, `var()` filled in: svg.rs reads them before attributes,
    /// as SVG has it. `parent` is `el`'s computed style.
    /// CSS animations on them stop the render, as on other elements.
    /// The marker of list item `el` (item `i`, styled `style`), its
    /// number taken: a piece for its first line, and whether the marker
    /// is outside the item (a box of no width there, drawn before the
    /// item's start); None if it has none.
    fn marker(&mut self, el: &'d Element, style: &Rc<Computed>, i: usize) -> Result<Option<(Piece, bool)>, String> {
        let at = |e: String| format!("{e}, on {}", describe(el));
        let node = self.tree.of(el);
        let n = match node {
            Some(node) => self.ordinal(el, node),
            None => 1,
        };
        let (ty, image, position) = &*style.list_style;
        // ::marker's style: the browser's sheet's, then the page's sheets'
        // of what applies to a marker (Chromium leaves out the rest).
        let mut own: Vec<(String, String)> = [("fontVariantNumeric", "tabular-nums"), ("whiteSpace", "pre"), ("textTransform", "none")]
            .iter()
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        if let Some(node) = node {
            own.extend(self.styles.cascade_pseudo(&self.tree, node, select::PseudoElement::Marker).into_iter().filter(|(k, _)| for_marker(k)));
        }
        let ms = Computed::of(style, "::marker", &own, self.viewport);
        let mark = match ms.get("content").map(str::trim).unwrap_or("normal") {
            "normal" if image != "none" => return Err(at(format!("ngm can't draw a picture as a list marker yet (`list-style-image: {image}`)"))),
            "normal" => list::mark(ty, n, &self.styles.counter_styles()).map_err(at)?,
            "none" => None,
            v => Some(list::Mark::Text(match generated::only_strings(v) {
                Some(t) => t,
                // counter() and attr(), read as a ::before's are.
                None if node.is_some() && !v.contains("quote") => {
                    let counters = self.generated.markers.get(&(el as *const Element)).cloned();
                    let p = generated::Pseudo { decls: Vec::new(), origin: node.unwrap_or_default(), of: describe(el), quotes: Some(Vec::new()), lang: None, counters };
                    generated::text(v, None, &p, &self.tree).map_err(at)?.unwrap_or_default()
                }
                None => return Err(at(format!("ngm can't draw a ::marker with `content: {v}` yet; give it a string or counter()"))),
            })),
        };
        let Some(mark) = mark else { return Ok(None) };
        if node.is_none() {
            return Err(at("ngm can't draw a list marker on a pseudo-element yet".into()));
        }
        if [style.get("direction"), ms.get("direction")].contains(&Some("rtl")) {
            return Err(at("ngm can't draw list markers right to left yet".into()));
        }
        own.retain(|(k, _)| k != "content");
        let ms = Rc::new(self.checked(el, ms, &own, style)?);
        let outside = position != "inside";
        let text_of = |b: &Self, text: String| -> Result<TextNode, String> {
            let (mut spans, _, _, inlines, ..) = spans(&[Piece::new(text, ms.clone(), &Rc::default())], &b.raised)?;
            // Lines drawn across the item don't reach a marker outside it.
            for s in &mut spans {
                s.decorations.clear();
            }
            let mut node = text_node(spans, inlines, &ms, false);
            node.align = Some("right".into());
            Ok(node)
        };
        if let list::Mark::Text(t) = &mark {
            ms.spacing_trim.check(t).map_err(at)?;
        }
        let (mark, line) = match mark {
            list::Mark::Text(t) if !outside => {
                let mut p = Piece::new(t, ms.clone(), &Rc::default());
                p.marker = true;
                return Ok(Some((p, false)));
            }
            list::Mark::Text(t) => {
                let node = text_of(self, t)?;
                (Mark::Text(node.clone()), node)
            }
            list::Mark::Shape(shape) => (Mark::Shape(shape), text_of(self, "x".into())?),
        };
        let m = self.items.len();
        let leaf = self.taffy.new_leaf(Style::default()).map_err(|e| e.to_string())?;
        let mut item = Item::new(Kind::Marker(Box::new(Marker { li: outside.then_some(i), mark, line })), ms, leaf);
        item.end = m + 1;
        item.parent = Some(i);
        item.line_in = Some(i);
        self.items.push(item);
        let mut p = Piece::new(String::new(), style.clone(), &Rc::default());
        p.atomic = Some(m);
        p.marker = true;
        Ok(Some((p, outside)))
    }

    /// Puts the markers waiting for a line in box `i` at the start of
    /// `pieces`, if those make a line (or `force`).
    fn mark_line(&mut self, i: usize, pieces: &mut Vec<Piece>, style: &Rc<Computed>, force: bool) {
        let line = force || pieces.iter().any(|p| p.atomic.is_some() || p.before > 0.0 || p.after > 0.0 || !p.text.trim().is_empty());
        if !line || !self.markers.iter().any(|m| m.1 == i) {
            return;
        }
        let mut marks = Vec::new();
        self.markers.retain(|&(m, owner)| {
            if owner == i {
                marks.push(m);
            }
            owner != i
        });
        let marks = marks.into_iter().map(|m| {
            self.items[m].line_in = Some(i);
            let mut p = Piece::new(String::new(), style.clone(), &Rc::default());
            p.atomic = Some(m);
            p.marker = true;
            p
        });
        pieces.splice(0..0, marks.collect::<Vec<_>>());
    }

    /// The number of list item `el` (`node` in the selector tree), in the
    /// list that holds it (its nearest `<ol>`, `<ul>` or `<menu>`, or its
    /// parent if none): its `value`, or one on from the item before it in
    /// the list (one back if the list is `reversed`), or the list's
    /// `start` (for a reversed list, as many as its items).
    fn ordinal(&mut self, el: &Element, node: usize) -> i64 {
        let tree = &self.tree;
        let parent = tree.nodes[node].parent;
        let list = std::iter::successors(parent, |&k| tree.nodes[k].parent).find(|&k| is_list(&tree.nodes[k].tag)).or(parent).unwrap_or(node);
        let ol = tree.nodes[list].el.filter(|e| e.t == "ol");
        let reversed = ol.is_some_and(|e| e.attr("reversed").is_some());
        let value = if el.t == "li" { el.attr("value").and_then(|v| html_integer(&v)) } else { None };
        let start = ol.and_then(|e| e.attr("start")).and_then(|v| html_integer(&v));
        let was = self.lists.get(&list).copied();
        let counted = match was {
            Some(w) => w.counted,
            None if reversed && start.is_none() => Some((0..tree.nodes.len()).filter(|&k| owned_item(tree, k, list)).count() as i64),
            None => None,
        };
        let n = match (value, was) {
            (Some(v), _) => v,
            (None, Some(w)) => w.last + if reversed { -1 } else { 1 },
            (None, None) => start.or(counted).unwrap_or(1),
        };
        self.numbered.push((list, was));
        self.lists.insert(list, Numbering { last: n, numbered: was.map_or(0, |w| w.numbered) + 1, counted });
        n
    }

    /// `own` (an element's declarations, its important ones from
    /// `important` on) with what its CSS animations set at its clock put
    /// in before those: the cascade's animation origin.
    #[allow(clippy::too_many_arguments)]
    fn animate(&self, el: &Element, own: &mut Vec<(String, String)>, important: usize, tag: &str, parent: &Computed, node: Option<usize>, tree: &Tree, styles: &Styles) -> Result<(), String> {
        if !styles.animates() || !own.iter().any(|(k, _)| k.starts_with("animation") || k.starts_with("webkitAnimation")) {
            return Ok(());
        }
        let base = Computed::of(parent, tag, own, self.viewport);
        if base.display == Show::None {
            return Ok(());
        }
        let time = node.map_or(0.0, |n| tree.clock(n));
        let moving = animate::animated(&base, parent, time, &|n| styles.keyframes(n), self.viewport).map_err(|e| format!("{e}, on {}", describe(el)))?;
        own.splice(important..important, moving);
        Ok(())
    }

    fn svg_styled(&self, el: &Element, parent: &Computed) -> Result<Element, String> {
        self.svg_cascade(el, parent, &self.tree, &self.styles, false)
    }

    /// `svg_styled` in a document: the page's (`tree`, `styles`), or a
    /// picture's own (`picture`), where text isn't drawn yet and only
    /// pictures in data: URLs are (Chromium loads nothing else for one).
    fn svg_cascade(&self, el: &Element, parent: &Computed, tree: &Tree, styles: &Styles, picture: bool) -> Result<Element, String> {
        // Attributes as SVG writes them (`flood-opacity`, which React
        // passes on as it is) under the names React gives them
        // (`floodOpacity`), which are what svg.rs reads.
        let a = el.a.iter().map(|(k, v)| (if k.contains('-') && !k.starts_with("data-") && !k.starts_with("aria-") { svg::camel(k) } else { k.clone() }, v.clone()));
        // Its number stays, for what code measures in it (`svg::text_lengths`).
        let mut out = Element { t: el.t.clone(), s: el.s.clone(), a: a.collect(), c: Vec::with_capacity(el.c.len()), v: None, k: el.k, i: el.i, pseudo: None };
        for c in &el.c {
            out.c.push(match c {
                DomNode::Element(child) => {
                    let inline = style::declarations(&child.s);
                    let mut own = presentation(child);
                    let node = tree.of(child);
                    let important = match node {
                        Some(node) if !styles.is_empty() => {
                            let before = own.len();
                            let (cascaded, split) = styles.cascade_split(tree, node, inline);
                            own.extend(cascaded);
                            before + split
                        }
                        _ => {
                            own.extend(inline);
                            own.len()
                        }
                    };
                    // No HTML defaults: an <a> in an SVG isn't a link's color.
                    let tag = format!("svg:{}", child.t);
                    if picture {
                        // A picture's clock would be its own document's.
                        if styles.animates() && own.iter().any(|(k, v)| k.starts_with("animation") && v != "none") {
                            let base = Computed::of(parent, &tag, &own, self.viewport);
                            if base.get("animationName").is_some_and(|n| css::split(n, ',').iter().any(|n| styles.has_keyframes(n.trim()))) {
                                return Err(format!("ngm can't run CSS animations in an SVG picture yet; put the SVG in the page, on {}", describe(child)));
                            }
                        }
                    } else {
                        self.animate(child, &mut own, important, &tag, parent, node, tree, styles)?;
                    }
                    let computed = Computed::of(parent, &tag, &own, self.viewport);
                    if computed.display != Show::None {
                        if picture && matches!(child.t.as_str(), "text" | "tspan" | "textPath") {
                            return Err(format!("ngm can't draw text in an SVG picture yet (Chromium draws it without the page's fonts); outline it, or put the SVG in the page"));
                        }
                    }
                    let mut styled = self.svg_cascade(child, &computed, tree, styles, picture)?;
                    styled.s = computed.decls.iter().map(|(k, v)| (k.clone(), Value::String(v.clone()))).collect();
                    // Text is laid out in its font, as inherited.
                    if matches!(child.t.as_str(), "text" | "tspan" | "a" | "textPath") {
                        let font = serde_json::json!({
                            "family": &*computed.font_family,
                            "size": computed.font_size,
                            "weight": computed.font_weight,
                            "italic": computed.italic,
                            "stretch": computed.font_stretch,
                            "letterSpacing": computed.letter_spacing,
                            "wordSpacing": computed.word_spacing,
                            "transform": &*computed.text_transform,
                            "features": computed.features().map_err(|e| format!("{e}, on {}", describe(child)))?,
                            "variations": computed.variations(),
                        });
                        styled.s.insert("ngm:font".into(), font);
                    }
                    // A picture is found and measured now, as an <img>'s is.
                    if child.t == "image" && computed.display != Show::None {
                        let href = child.attr("href").or_else(|| child.attr("xlinkHref")).or_else(|| child.attr("xlink:href"));
                        if let Some(src) = href.filter(|h| !h.trim().is_empty() && (!picture || h.trim().starts_with("data:"))) {
                            let path = self.assets.path(&src).map_err(|e| format!("{e}, on {}", describe(child)))?;
                            let (w, h) = self.assets.size(&src, &path).map_err(|e| format!("{e}, on {}", describe(child)))?;
                            styled.s.insert("ngm:src".into(), Value::String(path));
                            styled.s.insert("ngm:size".into(), serde_json::json!([w, h]));
                        }
                    }
                    DomNode::Element(styled)
                }
                text => text.clone(),
            });
        }
        Ok(out)
    }

    /// An SVG file as an `<img>`'s picture (`style` the `<img>`'s): a
    /// document of its own, which nothing of the page's style reaches,
    /// styled by its own sheets.
    /// The SVG files `style` paints as background or mask pictures,
    /// styled for painting (`svg_docs`).
    fn svg_backgrounds(&mut self, el: &Element, style: &Computed) -> Result<(), String> {
        for key in ["backgroundImage", "maskImage"] {
            let Some(list) = style.get(key).filter(|v| *v != "none") else { continue };
            for layer in css::split(list, ',') {
                // What isn't a picture's url() is seen to when painted.
                let Ok(Some(css::Image::Url(src))) = paint::image_of(layer, style.color, "background-image") else { continue };
                let path = self.assets.path(&src).map_err(|e| format!("{e}, on {}", describe(el)))?;
                if let Some(file) = self.assets.svg(&path)? {
                    let name = if src.len() > 60 { format!("{}…", &src[..src.floor_char_boundary(60)]) } else { src.clone() };
                    self.svg_doc(&path, &file).map_err(|e| format!("{e}, in the SVG picture {name}, on {}", describe(el)))?;
                }
            }
        }
        Ok(())
    }

    /// The SVG file at `path`, styled (once a frame).
    fn svg_doc(&mut self, path: &str, file: &svg::File) -> Result<Rc<SvgDoc>, String> {
        if let Some(d) = self.svg_docs.get(path) {
            return Ok(d.clone());
        }
        let doc = Rc::new(self.svg_document(file)?);
        self.svg_docs.insert(path.to_string(), doc.clone());
        Ok(doc)
    }

    /// An SVG file as a picture: its elements cascaded with its own
    /// `<style>` sheets only (the page's rules, color and fonts don't reach
    /// it).
    fn svg_document(&self, file: &svg::File) -> Result<SvgDoc, String> {
        let env = Env { viewport: self.viewport };
        let styles = Styles::new(file.sheets.iter().map(|css| self.assets.sheet_alone(css, env)).collect());
        let nodes = [DomNode::Element(file.root.clone())];
        let tree = Tree::new(&nodes);
        let DomNode::Element(root) = &nodes[0] else { unreachable!() };
        let base = Computed::root_with(styles.registered.clone());
        let inline = style::declarations(&root.s);
        let mut own = presentation(root);
        match tree.of(root) {
            Some(node) => own.extend(styles.cascade(&tree, node, inline)),
            None => own.extend(inline),
        }
        let root_style = Computed::of(&base, "svg:svg", &own, self.viewport);
        let cx = support::Context { page: false, fixed: (false, false) };
        for key in ["animation", "webkitAnimation", "animationName", "webkitAnimationName"] {
            if let Some(v) = root_style.decls.get(key) {
                support::check(key, v, &cx)?;
            }
        }
        let mut svg = self.svg_cascade(root, &root_style, &tree, &styles, true)?;
        let natural = file.natural();
        // With no viewBox but a width and height, Chromium makes one of
        // them, and fits it without keeping proportions.
        if let (None, Some(w), Some(h)) = (svg.attr("viewBox"), natural.0, natural.1) {
            svg.a.insert("viewBox".into(), Value::String(format!("0 0 {w} {h}")));
            svg.a.insert("preserveAspectRatio".into(), Value::String("none".into()));
        }
        let units = root_style.units(self.viewport);
        Ok(SvgDoc { svg, root: root_style, units, natural })
    }

    /// An SVG document in an `<img>` styled `style`: the size it is laid
    /// out at.
    fn svg_picture(&self, style: &Computed, doc: Rc<SvgDoc>) -> Result<SvgPicture, String> {
        let (w, h, ratio) = doc.natural;
        let auto = |k: &str| style.get(k).is_none_or(|v| v == "auto");
        let natural = match (w, h, ratio) {
            (Some(w), Some(h), _) => (w, h),
            (Some(w), None, Some(r)) => (w, w / r),
            (None, Some(h), Some(r)) => (h * r, h),
            (Some(w), None, None) => (w, 150.0),
            (None, Some(h), None) => (300.0, h),
            (None, None, Some(r)) => {
                if auto("width") && auto("height") {
                    return Err("ngm can't size an SVG picture that has only proportions (a viewBox, but no width and height of its own) yet; give the <img> a width or height".into());
                }
                if matches!(style.get("objectFit"), Some("none" | "scale-down")) {
                    return Err("ngm can't fit an SVG picture that has only proportions by object-fit: none or scale-down yet".into());
                }
                (100.0 * r, 100.0)
            }
            (None, None, None) => (300.0, 150.0),
        };
        Ok(SvgPicture { doc, natural })
    }

    /// `style`, if ngm can draw it (or it isn't shown); an error naming
    /// what it can't draw otherwise.
    fn checked(&self, el: &Element, style: Computed, own: &[(String, String)], parent: &Computed) -> Result<Computed, String> {
        // What isn't shown can't be drawn wrong.
        if style.display != Show::None {
            self.element_checked(el, &style, own)?;
            let cx = support::Context { page: false, fixed: fixed_size(&style, parent) };
            // In order only to name the first that stops, the same one
            // every time.
            if style.decls.iter().any(|(k, v)| support::check_kept(k, v, &cx).is_err()) {
                let mut decls: Vec<_> = style.decls.iter().collect();
                decls.sort();
                for (k, v) in decls {
                    support::check_kept(k, v, &cx).map_err(|e| format!("{e}, on {}", describe(el)))?;
                }
            }
            paint::check_transform(&style, self.viewport).map_err(|e| format!("{e}, on {}", describe(el)))?;
        }
        Ok(style)
    }

    /// What stops a shown element whatever its declarations: a kind of
    /// element drawn with the system's look, a `::first-line` on it.
    fn element_checked(&self, el: &Element, style: &Computed, own: &[(String, String)]) -> Result<(), String> {
        if let Some(which) = self.generated.firsts.get(&(el as *const Element))
            && matches!(style.display, Show::Block | Show::InlineBlock)
        {
            return Err(format!("ngm can't draw `{which}` yet, on {}", describe(el)));
        }
        unsupported_element(el, style, own).map_err(|e| format!("{e}, on {}", describe(el)))
    }

    /// What `el` holds, in order: its `::before`, its children and its
    /// `::after`; for a `::before` or `::after`, the text its `content`
    /// gives.
    fn kids(&self, el: &'d Element, style: &Rc<Computed>, out: &mut Vec<Child<'d>>) -> Result<(), String> {
        if let Some(p) = &el.pseudo {
            if el.t == "::first-letter" {
                if let Some(t) = self.letter_text.borrow().get(&(el as *const Element as usize)) {
                    out.push(Child::Text(Cow::Owned(t.clone()), style.clone()));
                }
                return Ok(());
            }
            let text = generated::text(style.get("content").unwrap_or("normal"), style.quotes.as_deref(), p, &self.tree).map_err(|e| format!("{e}, on {}", describe(el)))?;
            if let Some(t) = text.filter(|t| !t.is_empty()) {
                self.text_child(el as *const Element as usize, Cow::Owned(t), style, out)?;
            }
            return Ok(());
        }
        // A block container's first letter, wherever in it that is.
        if let Some(letter) = self.generated.letters.get(&(el as *const Element))
            && matches!(style.display, Show::Block | Show::InlineBlock)
        {
            let mut seek = Seek { punct: generated::Punct::NotStarted, punct_at: None, inline: false };
            if let Letter::At(key, len) = self.seek(&el.c, self.generated.boxes.get(&(el as *const Element)), style, &mut seek, true)? {
                self.letters.borrow_mut().insert(key, (letter, len));
            }
        }
        self.with_generated(&el.c, self.generated.boxes.get(&(el as *const Element)), style, out)
    }

    /// A text child, `key` its address: with a first letter in it, that
    /// as its `::first-letter` element and the rest after it.
    fn text_child(&self, key: usize, text: Cow<'d, str>, style: &Rc<Computed>, out: &mut Vec<Child<'d>>) -> Result<(), String> {
        let found = self.letters.borrow().get(&key).copied();
        let Some((letter, len)) = found.filter(|(_, len)| *len > 0 && *len <= text.len()) else {
            out.push(Child::Text(text, style.clone()));
            return Ok(());
        };
        self.letter_text.borrow_mut().insert(letter as *const Element as usize, text[..len].to_string());
        let s = self.style(letter, style, usize::MAX)?;
        out.push(Child::Element(letter, s));
        if len < text.len() {
            out.push(Child::Text(
                match text {
                    Cow::Borrowed(t) => Cow::Borrowed(&t[len..]),
                    Cow::Owned(t) => Cow::Owned(t[len..].to_string()),
                },
                style.clone(),
            ));
        }
        Ok(())
    }

    /// Where the first letter of what `nodes` (after `pair`'s `::before`,
    /// before its `::after`) make is, as Blink finds it
    /// (`FirstLetterTextLayoutObject`): the first text of the first line,
    /// through inline elements and, before any inline content, into the
    /// first block (`top`: blocks are still looked into); passing over what
    /// isn't shown or is out of the flow; none past a picture, an
    /// inline-block, a line break, a flex or grid box, or a block with a
    /// first letter of its own.
    fn seek(&self, nodes: &'d [DomNode], pair: Option<&'d [Option<Element>; 2]>, parent: &Rc<Computed>, st: &mut Seek, top: bool) -> Result<Letter, String> {
        let [before, after] = match pair {
            Some([b, a]) => [b.as_ref(), a.as_ref()],
            None => [None, None],
        };
        if let Some(b) = before {
            let found = self.seek_generated(b, parent, st, top)?;
            if !matches!(found, Letter::Go) {
                return Ok(found);
            }
        }
        for (slot, n) in nodes.iter().enumerate() {
            let found = match n {
                DomNode::Text(t) => Self::seek_text(t.as_ptr() as usize, t, parent, st),
                DomNode::Element(child) => {
                    let s = self.style(child, parent, slot)?;
                    self.seek_element(child, &s, st, top)?
                }
            };
            if !matches!(found, Letter::Go) {
                return Ok(found);
            }
        }
        match after {
            Some(a) => self.seek_generated(a, parent, st, top),
            None => Ok(Letter::Go),
        }
    }

    /// A `::before` or `::after` in the search for a first letter.
    fn seek_generated(&self, el: &'d Element, parent: &Rc<Computed>, st: &mut Seek, top: bool) -> Result<Letter, String> {
        let s = self.style(el, parent, usize::MAX)?;
        if s.display == Show::None || matches!(s.get("position"), Some("absolute" | "fixed")) || s.float.is_some() {
            return Ok(Letter::Go);
        }
        if s.atomic || !matches!(s.display, Show::Inline | Show::Block | Show::Contents) || (s.display == Show::Block && (st.inline || !top)) {
            return Ok(Letter::Stop);
        }
        let Some(p) = &el.pseudo else { return Ok(Letter::Go) };
        let text = generated::text(s.get("content").unwrap_or("normal"), s.quotes.as_deref(), p, &self.tree).map_err(|e| format!("{e}, on {}", describe(el)))?.unwrap_or_default();
        Ok(match Self::seek_text(el as *const Element as usize, &text, &s, st) {
            Letter::Go if s.display == Show::Block => Letter::Stop,
            found => found,
        })
    }

    /// A text in the search for a first letter, `key` its address.
    fn seek_text(key: usize, text: &str, style: &Computed, st: &mut Seek) -> Letter {
        let preserve = matches!(style.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
        let n = generated::letter_length(text, preserve, &mut st.punct);
        if n > 0 {
            st.inline = true;
            if st.punct == generated::Punct::Started {
                // Only punctuation so far: the letter is to come.
                st.punct_at.get_or_insert_with(|| (key, text.to_string(), preserve));
                return Letter::Go;
            }
            // Punctuation in a text before is its first letter alone.
            return match st.punct_at.take() {
                Some((k, t, p)) => Letter::At(k, generated::letter_length(&t, p, &mut generated::Punct::NotStarted)),
                None => Letter::At(key, generated::letter_length(text, preserve, &mut generated::Punct::NotStarted)),
            };
        }
        if st.punct == generated::Punct::Finished { Letter::Stop } else { Letter::Go }
    }

    /// An element in the search for a first letter, `s` its style.
    fn seek_element(&self, el: &'d Element, s: &Rc<Computed>, st: &mut Seek, top: bool) -> Result<Letter, String> {
        let pair = self.generated.boxes.get(&(el as *const Element));
        if s.display == Show::None || matches!(s.get("position"), Some("absolute" | "fixed")) || s.get("float").is_some_and(|f| f != "none") {
            return Ok(Letter::Go);
        }
        if s.display == Show::Contents {
            return self.seek(&el.c, pair, s, st, top);
        }
        if el.t == "br" || s.atomic || REPLACED.contains(&el.t.as_str()) {
            return Ok(Letter::Stop);
        }
        if s.display == Show::Inline {
            st.inline = true;
            return self.seek(&el.c, pair, s, st, false);
        }
        // A block: looked into while nothing inline came before it.
        if s.display != Show::Block || st.inline || !top || el.t == "button" || self.generated.letters.contains_key(&(el as *const Element)) {
            return Ok(Letter::Stop);
        }
        Ok(match self.seek(&el.c, pair, s, st, true)? {
            Letter::Go => Letter::Stop,
            found => found,
        })
    }

    /// `nodes`, after the `::before` of `pair` and before its `::after`.
    fn with_generated(&self, nodes: &'d [DomNode], pair: Option<&'d [Option<Element>; 2]>, style: &Rc<Computed>, out: &mut Vec<Child<'d>>) -> Result<(), String> {
        let [before, after] = match pair {
            Some([b, a]) => [b.as_ref(), a.as_ref()],
            None => [None, None],
        };
        if let Some(b) = before {
            self.pseudo_child(b, style, out)?;
        }
        self.children(nodes, style, out)?;
        if let Some(a) = after {
            self.pseudo_child(a, style, out)?;
        }
        Ok(())
    }

    fn pseudo_child(&self, el: &'d Element, parent: &Rc<Computed>, out: &mut Vec<Child<'d>>) -> Result<(), String> {
        let s = self.style(el, parent, usize::MAX)?;
        self.note_unboxed(el, s.display);
        match s.display {
            Show::None => {}
            Show::Contents => self.kids(el, &s, out)?,
            _ => out.push(Child::Element(el, s)),
        }
        Ok(())
    }

    /// Notes a numbered element that has no box (`unboxed`).
    fn note_unboxed(&self, el: &Element, display: Show) {
        if let Some(i) = el.i {
            match display {
                Show::None => self.unboxed.borrow_mut().0.push(i),
                Show::Contents => self.unboxed.borrow_mut().1.push(i),
                _ => {}
            }
        }
    }

    fn children(&self, nodes: &'d [DomNode], parent: &Rc<Computed>, out: &mut Vec<Child<'d>>) -> Result<(), String> {
        for (slot, n) in nodes.iter().enumerate() {
            match n {
                DomNode::Text(t) => self.text_child(t.as_ptr() as usize, Cow::Borrowed(t), parent, out)?,
                DomNode::Element(el) => {
                    let s = self.style(el, parent, slot)?;
                    self.note_unboxed(el, s.display);
                    match s.display {
                        Show::None => {}
                        Show::Contents => self.kids(el, &s, out)?,
                        _ => out.push(Child::Element(el, s)),
                    }
                }
            }
        }
        Ok(())
    }

    /// Adds `el`'s text and inline descendants to `pieces`; false (and
    /// nothing added) if it holds anything that must be a box. Inline
    /// elements with backgrounds, borders or padding stay in the line, as
    /// boxes drawn around their text.
    /// `around` is the style of what holds `el`, `raised` its
    /// `vertical-align`, `alpha` the opacity of the inline elements
    /// around it, and `block` the item the line is in.
    #[allow(clippy::too_many_arguments)]
    fn inline(&mut self, el: &'d Element, style: &Rc<Computed>, around: &Rc<Computed>, raised: display::VAlign, alpha: f32, block: usize, pieces: &mut Vec<Piece>, decos: &Rc<Vec<usize>>, within: Option<&Rc<InlineEl>>) -> Result<bool, String> {
        // An inline element of another writing mode is an inline-block.
        let inline_level = style.atomic || style.display == Show::Inline;
        if inline_level && (style.writing != around.writing || (style.atomic && style.writing.vertical())) {
            return Err(format!("ngm can't set vertical text in a line of text yet (`writing-mode: {}` on {}); make it a block, or position it", style.get("writingMode").unwrap_or("vertical-rl"), describe(el)));
        }
        if style.display == Show::Inline && style.writing.vertical() && style.orientation != around.orientation {
            return Err(format!(
                "ngm can't change `text-orientation` within a line of vertical text yet (`text-orientation: {}` on {})",
                style.get("textOrientation").unwrap_or("mixed"),
                describe(el)
            ));
        }
        // Out of the flow: a box of its own, placed from where it would
        // have been in the line (its static position, `Text::caret`).
        // In vertical text it is laid out as a box after the text.
        if style.float.is_some() {
            if within.is_some() {
                return Err(format!("ngm can't float {} inside an inline element yet; put it straight in the block, before the text", describe(el)));
            }
            return Ok(false);
        }
        if matches!(style.get("position"), Some("absolute" | "fixed")) {
            if around.writing.vertical() {
                return Ok(false);
            }
            let a = self.away(el, style.clone(), block)?;
            let mut p = Piece::new(String::new(), around.clone(), decos);
            p.away = Some(a);
            p.inline = within.cloned();
            pieces.push(p);
            return Ok(true);
        }
        if style.atomic || (style.display == Show::Inline && REPLACED.contains(&el.t.as_str())) {
            // A box of its own, standing in the line like a character.
            let a = self.element(el, style.clone(), Some(block))?;
            self.items[a].line_in = Some(block);
            let mut p = Piece::new(String::new(), around.clone(), decos);
            p.atomic = Some(a);
            p.valign = valign(style, self.viewport);
            p.inline = within.cloned();
            pieces.push(p);
            return Ok(true);
        }
        if style.display != Show::Inline {
            return Ok(false);
        }
        // A transform doesn't apply to an inline element (CSS Transforms:
        // it isn't transformable), and Chromium draws it where it is.
        if style.get("boxShadow").is_some_and(|v| v != "none") {
            return Err(format!("ngm can't draw a box shadow on an inline element yet ({}); make it `display: inline-block`", describe(el)));
        }
        if style.get("backdropFilter").is_some_and(|v| v != "none") {
            return Err(format!("ngm can't draw a backdrop filter on an inline element yet ({}); make it `display: inline-block`", describe(el)));
        }
        let boxed = style.has_box();
        // `position: relative` moves what it holds where it is drawn, not
        // where it is laid out.
        let relative = style.get("position") == Some("relative");
        let moved = {
            let (x, y) = within.map_or((0.0, 0.0), |w| w.moved);
            if relative {
                let u = style.units(self.viewport);
                let px = |k: &str, name: &str| -> Result<Option<f32>, String> {
                    match style.get(k).map(str::trim).filter(|v| *v != "auto") {
                        None => Ok(None),
                        Some(v) if v.contains('%') => Err(format!("ngm can't move an inline element by a percentage yet (`{name}: {v}` on {}); use a length", describe(el))),
                        Some(v) => Ok(css::length(v).and_then(|l| l.px(&u, 0.0))),
                    }
                };
                let dx = match px("left", "left")? {
                    Some(l) => l,
                    None => -px("right", "right")?.unwrap_or(0.0),
                };
                let dy = match px("top", "top")? {
                    Some(t) => t,
                    None => -px("bottom", "bottom")?.unwrap_or(0.0),
                };
                (x + dx, y + dy)
            } else {
                (x, y)
            }
        };
        let start = pieces.len();
        let mark = (self.items.len(), self.atomics.len(), self.numbered.len(), self.inline_cbs.len());
        if el.t == "br" {
            let mut p = Piece::new("\n".into(), Rc::new(Computed { white_space: WhiteSpace::Pre, ..(**style).clone() }), decos);
            p.inline = within.cloned();
            p.br = true;
            pieces.push(p);
            return Ok(true);
        }
        let own = valign(style, self.viewport);
        // Positioned, it is painted with the positioned boxes, after those
        // before it in the document.
        let layer = if relative { Some((self.items.len(), style.z_index.unwrap_or(0))) } else { within.and_then(|w| w.layer) };
        let me = Rc::new(InlineEl { style: style.clone(), valign: own, parent: within.cloned(), of: el.i, moved, layer });
        let raised = match own {
            display::VAlign::Baseline => raised,
            own => own,
        };
        // An underline hangs from the baseline of the box drawing it.
        if let Some(d) = style.decorations.last()
            && around.decorations.last().is_none_or(|a| a.id != d.id)
        {
            self.raised.insert(d.id, raised);
        }
        let decos = if boxed {
            self.svg_backgrounds(el, style)?;
            self.decos.push(style.clone());
            self.deco_moved.push(moved);
            self.deco_layer.push(layer);
            let mut d = (**decos).clone();
            d.push(self.decos.len() - 1);
            Rc::new(d)
        } else {
            decos.clone()
        };
        let alpha = alpha * style.opacity;
        let mut kids = Vec::new();
        self.kids(el, style, &mut kids)?;
        if relative {
            self.inline_cbs.push(InlineCb { block, inline: me.clone(), wrapper: None, at: None });
            self.cbs.push((Some(INLINE_CB + self.inline_cbs.len() - 1), false));
        }
        for k in kids {
            let ok = match k {
                Child::Text(t, s) => {
                    s.spacing_trim.check(&t).map_err(|e| format!("{e}, on {}", describe(el)))?;
                    let mut p = Piece::new(t.into_owned(), s, &decos);
                    p.valign = raised;
                    p.alpha = alpha;
                    p.inline = Some(me.clone());
                    pieces.push(p);
                    true
                }
                Child::Element(e, s) => match self.inline(e, &s, style, raised, alpha, block, pieces, &decos, Some(&me)) {
                    Ok(ok) => ok,
                    Err(e) => {
                        if relative {
                            self.cbs.pop();
                        }
                        return Err(e);
                    }
                },
            };
            if !ok {
                if relative {
                    self.cbs.pop();
                }
                // Laid out as a box after all: what was made for the line
                // inside it goes.
                pieces.truncate(start);
                for item in &self.items[mark.0..] {
                    if let Some(cb) = item.cb
                        && let Some(list) = self.moved.get_mut(&cb)
                    {
                        list.retain(|n| *n != item.node);
                    }
                }
                self.items.truncate(mark.0);
                self.atomics.truncate(mark.1);
                self.inline_cbs.truncate(mark.3);
                self.markers.retain(|m| m.0 < mark.0);
                for (list, was) in self.numbered.drain(mark.2..).rev() {
                    match was {
                        Some(w) => self.lists.insert(list, w),
                        None => self.lists.remove(&list),
                    };
                }
                return Ok(false);
            }
        }
        if relative {
            self.cbs.pop();
        }
        // The room its margins, borders and padding take before and after
        // what it holds (margins whether or not it draws a box).
        let margins = ["marginLeft", "marginRight"].iter().any(|k| style.get(k).and_then(css::length).is_some_and(|l| l != css::Length::Px(0.0) && l != css::Length::Auto));
        if boxed || margins {
            let u = style.units(self.viewport);
            let edge = |side: &str| -> f32 {
                let px = |k: String| style.get(&k).and_then(css::length).and_then(|l| l.px(&u, 0.0)).unwrap_or(0.0);
                let border = if matches!(style.get(&format!("border{side}Style")), None | Some("none" | "hidden")) { 0.0 } else { px(format!("border{side}Width")) };
                px(format!("margin{side}")) + border + px(format!("padding{side}"))
            };
            // On text: a box out of the flow has none, so the room goes on
            // a piece of no text before (or after) it, inside the edges.
            let room = || {
                let mut p = Piece::new(String::new(), style.clone(), &decos);
                p.inline = Some(me.clone());
                p
            };
            if pieces.len() == start || pieces[start].away.is_some() {
                pieces.insert(start, room());
            }
            if pieces.last().is_some_and(|p| p.away.is_some()) {
                pieces.push(room());
            }
            pieces[start].before += edge("Left");
            pieces.last_mut().unwrap().after += edge("Right");
        }
        Ok(true)
    }

    /// A run of text as one block; None if it is only white space that
    /// collapses. White space that is kept (`pre`, `pre-wrap`, a line
    /// break in `pre-line`) is a line in a block (`flow`); straight in a
    /// flex or grid box it is nothing (CSS: such a run isn't rendered),
    /// but a `<br>` there is a line. `first`: its first line is its
    /// block's (text-indent).
    fn run(&mut self, pieces: Vec<Piece>, block: &Rc<Computed>, first: bool, flow: bool) -> Result<Option<usize>, String> {
        let kept = pieces.iter().any(|p| {
            let preserved = match p.style.white_space {
                WhiteSpace::Pre | WhiteSpace::PreWrap => !p.text.is_empty(),
                WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap => p.text.contains('\n'),
                WhiteSpace::Normal | WhiteSpace::NoWrap => false,
            };
            p.atomic.is_none() && (p.br || flow && preserved)
        });
        let (spans, span_decos, atomics, inlines, span_styles, inlines_of, aways, seen) = spans(&pieces, &self.raised)?;
        if !kept && spans.iter().all(|s| s.text.trim().is_empty() && s.before == 0.0 && s.after == 0.0 && s.atomic.is_none()) {
            // Boxes out of the flow go to the block, a stand-in each in
            // its flow.
            self.loose.extend(aways.iter().map(|a| a.0));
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
        let node = text_node(spans, inlines, block, first);
        let i = self.items.len();
        if !inlines_of.is_empty() {
            self.inlines_of.insert(i, inlines_of);
        }
        // A block's text, so that it is in its block formatting context
        // and wraps around the floats there.
        let taffy_node = self.taffy.new_leaf_with_context(Style { display: taffy::Display::Block, ..Style::default() }, Measure::Text(i)).map_err(|e| e.to_string())?;
        self.items.push(Item::new(Kind::Text(node, decos, span_styles), block.clone(), taffy_node));
        // The boxes in the lines are drawn with the text.
        for (span, a) in atomics {
            self.atomics.push((i, span, a));
            self.items[i].children.push(a);
        }
        // And placed from it, those out of the flow.
        for (a, span) in aways {
            let block_level = self.items[a].style.get("display").is_some_and(|d| !d.starts_with("inline"));
            self.items[a].caret = Some((span, block_level));
            self.items[i].children.push(a);
        }
        for cb in &mut self.inline_cbs {
            if cb.at.is_none()
                && let Some(&k) = seen.get(&Rc::as_ptr(&cb.inline))
            {
                cb.at = Some((i, k));
            }
        }
        Ok(Some(i))
    }

    /// Lays out `el`, out of the flow in a line of text in item `block`.
    fn away(&mut self, el: &'d Element, style: Rc<Computed>, block: usize) -> Result<usize, String> {
        self.making_away = true;
        let a = self.element(el, style, Some(block));
        self.making_away = false;
        a
    }

    /// Lays out `el`, a child of item `parent` (None: the page).
    fn element(&mut self, el: &'d Element, style: Rc<Computed>, parent: Option<usize>) -> Result<usize, String> {
        let away = std::mem::take(&mut self.making_away);
        // A table's parts are laid out by the table they are in
        // (`table`); one elsewhere would be in a table CSS makes round it.
        if !matches!(style.part, table::Part::None | table::Part::Table) && self.cell_of_table.take() != Some(el as *const Element) {
            return Err(format!("ngm can't lay out {} outside a table yet (`display: {}`); put it in one (`display: table`), or use flex or grid", describe(el), style.get("display").unwrap_or("table-cell")));
        }
        let units = style.units(self.viewport);
        // The box an absolutely positioned one is placed in.
        let cb = match style.get("position") {
            Some("absolute") => self.cbs.last().map(|c| c.0),
            Some("fixed") => self.cbs.iter().rev().find(|c| c.1).map(|c| c.0),
            _ => None,
        }
        .filter(|cb| *cb != parent);
        // Out of the flow in a line: the text's item lays out nothing, so
        // the block the line is in lays it out when it is the containing
        // block.
        let cb = if away { cb.or(Some(parent)) } else { cb };
        // In a relatively positioned inline element: laid out in a node
        // as big as that (`InlineCb`), placed from the block it is in.
        let inline_cb = match cb {
            Some(Some(v)) if v >= INLINE_CB => Some(v - INLINE_CB),
            _ => None,
        };
        let cb = match inline_cb {
            Some(k) => Some(Some(self.inline_cbs[k].block)),
            None => cb,
        };
        self.svg_backgrounds(el, &style)?;
        let mut layout = paint::layout_style(&style, &units, &self.calcs);
        let tag = el.t.as_str();
        let (kind, measure) = match tag {
            "img" => {
                let src = el.attr("src").ok_or("<img> without src")?;
                let path = self.assets.path(&src)?;
                match self.assets.svg(&path)? {
                    Some(file) => {
                        let name = if src.len() > 60 { format!("{}…", &src[..src.floor_char_boundary(60)]) } else { src.clone() };
                        let picture = self.svg_doc(&path, &file).and_then(|doc| self.svg_picture(&style, doc)).map_err(|e| format!("{e}, in the SVG picture {name}, on {}", describe(el)))?;
                        let (w, h) = picture.natural;
                        (Kind::Picture(Box::new(picture)), Some(Measure::Natural(w as f32, h as f32)))
                    }
                    None => {
                        let (w, h) = self.assets.size(&src, &path)?;
                        (Kind::Image(el, path, (w, h)), Some(Measure::Natural(w as f32, h as f32)))
                    }
                }
            }
            "video" => {
                // A frame of the file at the time the element says, drawn
                // like a picture.
                let src = el.attr("src").ok_or("<Video> without src")?;
                let path = crate::media::resolve(&src, &self.assets.public)?;
                let info = crate::media::info(&path)?;
                let time = el.attr("data-ngm-time").and_then(|t| t.parse::<f64>().ok()).unwrap_or(0.0);
                // Whose decoding its frames look like: Remotion's
                // <OffthreadVideo>, or Chromium's <video>.
                let decode = if el.attr("data-ngm-decode").as_deref() == Some("offthread") { "offthread" } else { "browser" };
                let (w, h) = (info.width, info.height);
                (Kind::Image(el, format!("ngm-video:{time}|{decode}|{}", path.display()), (w, h)), Some(Measure::Natural(w as f32, h as f32)))
            }
            "svg" => {
                let (w, h) = svg::natural_size(el);
                let styled = self.svg_styled(el, &style).map_err(|e| format!("{e} in {}", describe(el)))?;
                (Kind::Svg(Box::new(styled), el), Some(Measure::Natural(w, h)))
            }
            "canvas" => {
                // As big as its bitmap: the width and height it was given
                // (as attributes, or set from a script), 300 by 150 if not.
                let given = |key: &str, fallback: u32| {
                    let from_script = el.v.as_ref().and_then(|v| v.get(key)).and_then(Value::as_u64).map(|v| v as u32);
                    from_script.unwrap_or_else(|| {
                        let a = el.attr(if key == "w" { "width" } else { "height" });
                        a.and_then(|a| {
                            let digits: String = a.trim_start_matches([' ', '\t', '\n', '\r', '\x0c']).trim_start_matches('+').chars().take_while(char::is_ascii_digit).collect();
                            digits.parse().ok()
                        })
                        .unwrap_or(fallback)
                    })
                };
                let (w, h) = (given("w", 300), given("h", 150));
                (Kind::Canvas(el, (w, h)), Some(Measure::Natural(w as f32, h as f32)))
            }
            "iframe" => (Kind::Box, Some(Measure::Natural(300.0, 150.0))),
            _ => (Kind::Box, None),
        };
        let i = self.items.len();
        if ["minWidth", "maxWidth"].iter().any(|k| style.get(k).is_some_and(|v| size_keyword(v).is_some())) {
            self.limits.push(i);
        }
        // Columns: a block's content laid out in them (`columns`). Flex
        // and grid boxes and inline elements have none.
        if matches!(kind, Kind::Box) && measure.is_none() && columns::Spec::of(&style, units).is_some() {
            let name = describe(el);
            let cant = |what: &str| Err(format!("ngm can't lay out columns {what} yet (on {name}); put them in a block"));
            if style.display == Show::InlineBlock {
                return cant("in an inline-block");
            }
            if style.part != table::Part::None {
                return cant("in a table's part");
            }
            if style.display == Show::Block {
                if style.writing.vertical() {
                    return cant("in vertical writing");
                }
                if style.get("direction") == Some("rtl") {
                    return cant("right to left");
                }
                if let Some(v) = style.get("columnHeight").filter(|v| *v != "auto" && css::length(v).is_some()) {
                    return Err(format!("ngm can't lay out columns of a set height yet (`column-height: {v}` on {name}); use `height`"));
                }
                if style.get("columnWrap") == Some("wrap") {
                    return Err(format!("ngm can't wrap columns into rows yet (`column-wrap: wrap` on {name}); use a grid of blocks"));
                }
                layout.display = taffy::Display::FlowRoot;
                self.multicols.push((i, name));
            }
        }
        let vertical = style.writing.vertical() && matches!(kind, Kind::Box);
        if vertical {
            if matches!(style.display, Show::Flex | Show::Grid) {
                return Err(format!("ngm can't lay out a flex or grid box in vertical writing yet (`writing-mode: {}` on {}); put the text in a block", style.get("writingMode").unwrap_or("vertical-rl"), describe(el)));
            }
            // Across its lines, a block in a block is as wide as they
            // stack, not as the block it is in (CSS's orthogonal flows).
            let in_flow = !matches!(style.get("position"), Some("absolute" | "fixed"));
            let in_block = parent.is_none_or(|p| matches!(self.items[p].style.display, Show::Block | Show::InlineBlock | Show::Inline));
            if in_flow && in_block && layout.size.width == Dimension::auto() {
                layout.size.width = Dimension::fit_content();
            }
        }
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
            self.items.push(Item::new(kind, style.clone(), NodeId::from(0u64)));
            self.items[i].of = el.i;
            self.taffy.new_leaf_with_context(layout, m).map_err(|e| e.to_string())?
        } else {
            self.items.push(Item::new(kind, style.clone(), NodeId::from(0u64)));
            self.items[i].of = el.i;
            // Boxes positioned inside this one, absolutely (any positioned
            // box) or fixed too (a transformed or filtered one).
            let fixed_cb = paint::contains_fixed(&style);
            let cb_here = style.positioned || fixed_cb;
            if cb_here {
                self.cbs.push((Some(i), fixed_cb));
            }
            let mut kids = Vec::new();
            self.kids(el, &style, &mut kids)?;
            if style.part == table::Part::Table {
                children = self.table(el, &style, i, kids, &mut layout)?;
                kids = Vec::new();
            }
            let flow = matches!(style.display, Show::Block | Show::Inline | Show::InlineBlock);
            let mut pieces: Vec<Piece> = Vec::new();
            // A list item's marker: inside it, the first thing in its
            // first line; outside, waiting for the first line of text in
            // it or in the blocks it starts with.
            let mut own_marker = false;
            if style.get("display") == Some("list-item") {
                match self.marker(el, &style, i)? {
                    Some((p, false)) => pieces.push(p),
                    Some((p, true)) => {
                        self.markers.push((p.atomic.expect("a marker's box"), i));
                        own_marker = true;
                    }
                    None => {}
                }
            }
            // Boxes out of the flow don't end a line of text around them.
            let mut out_of_flow = Vec::new();
            for k in kids {
                match k {
                    Child::Text(t, s) => {
                        s.spacing_trim.check(&t).map_err(|e| format!("{e}, on {}", describe(el)))?;
                        pieces.push(Piece::new(t.into_owned(), s, &Rc::default()));
                    }
                    Child::Element(e, s) => {
                        if flow && self.inline(e, &s, &style, display::VAlign::Baseline, 1.0, i, &mut pieces, &Rc::default(), None)? {
                            continue;
                        }
                        // A <br> straight in a flex or grid box is text: it
                        // breaks the line of the text around it (one item),
                        // and alone it is an item a line tall.
                        if !flow && e.t == "br" && s.display != Show::None {
                            let mut p = Piece::new("\n".into(), Rc::new(Computed { white_space: WhiteSpace::Pre, ..(*style).clone() }), &Rc::default());
                            p.br = true;
                            pieces.push(p);
                            continue;
                        }
                        let away = matches!(s.get("position"), Some("absolute" | "fixed"));
                        // A float comes before the text that wraps around
                        // it: one after text on its line would have to be
                        // placed from that line.
                        if flow && s.float.is_some() && pieces.iter().any(|p| !p.text.trim().is_empty() || p.atomic.is_some() || p.br || p.away.is_some()) {
                            return Err(format!("ngm can't float {} after text in its line yet; put it before the text it is beside", describe(e)));
                        }
                        if s.float.is_some() && style.writing.vertical() {
                            return Err(format!("ngm can't float {} in vertical text yet; use flex or grid", describe(e)));
                        }
                        if s.float.is_some() && s.get("shapeOutside").is_some_and(|v| v != "none") {
                            return Err(format!("ngm can't wrap text around a shape yet (`shape-outside: {}` on {})", s.get("shapeOutside").unwrap_or(""), describe(e)));
                        }
                        if flow && !pieces.is_empty() && away {
                            out_of_flow.push(self.element(e, s, Some(i))?);
                            continue;
                        }
                        // Flex and grid items each stand alone; so do blocks.
                        if !pieces.is_empty() {
                            let first = !flow || children.iter().all(|c: &usize| matches!(self.items[*c].style.get("position"), Some("absolute" | "fixed")) || self.items[*c].style.float.is_some());
                            self.mark_line(i, &mut pieces, &style, false);
                            if let Some(t) = self.run(std::mem::take(&mut pieces), &style, first, flow)? {
                                children.push(t);
                            }
                            children.append(&mut self.loose);
                        }
                        children.append(&mut out_of_flow);
                        // A marker still waiting goes to the block its
                        // first line may be in, and comes back if not.
                        if !away && self.markers.iter().any(|m| m.1 == i) {
                            let plain = s.display == Show::Block && !s.positioned && !REPLACED.contains(&e.t.as_str()) && s.get("transform").is_none_or(|t| t == "none");
                            if !plain {
                                return Err(format!("ngm can't place a list marker beside {} yet; give the list item text first, or use `list-style-position: inside`", describe(e)));
                            }
                            let next = self.items.len();
                            self.markers.iter_mut().filter(|m| m.1 == i).for_each(|m| m.1 = next);
                            let c = self.element(e, s, Some(i))?;
                            self.markers.iter_mut().filter(|m| m.1 == c).for_each(|m| m.1 = i);
                            children.push(c);
                        } else {
                            children.push(self.element(e, s, Some(i))?);
                        }
                    }
                }
            }
            // A list item with nothing in it has a line for its marker.
            let empty = own_marker && children.is_empty() && out_of_flow.is_empty() && pieces.iter().all(|p| p.text.trim().is_empty() && p.atomic.is_none());
            if !pieces.is_empty() || empty {
                let first = !flow || children.iter().all(|c: &usize| matches!(self.items[*c].style.get("position"), Some("absolute" | "fixed")) || self.items[*c].style.float.is_some());
                self.mark_line(i, &mut pieces, &style, empty);
                if let Some(t) = self.run(pieces, &style, first, flow)? {
                    children.push(t);
                }
                children.append(&mut self.loose);
            }
            if own_marker && self.markers.iter().any(|m| m.1 == i) {
                return Err(format!("ngm can't place the list marker of {} yet: it has no line of text", describe(el)));
            }
            children.append(&mut out_of_flow);
            // A flex or grid box lays out and paints its items in `order`
            // (text and what is positioned absolutely count as 0).
            if matches!(style.display, Show::Flex | Show::Grid) {
                let order = |c: &usize| {
                    let it = &self.items[*c];
                    match (&it.kind, it.style.get("position")) {
                        (Kind::Text(..), _) | (_, Some("absolute" | "fixed")) => 0,
                        _ => it.style.get("order").and_then(|o| o.trim().parse::<i32>().ok()).unwrap_or(0),
                    }
                };
                children.sort_by_key(order);
                self.items[i].reordered = true;
            }
            if cb_here {
                self.cbs.pop();
            }
            let mut nodes = self.laid_out(&children);
            nodes.extend(self.moved.remove(&Some(i)).unwrap_or_default());
            self.taffy.new_with_children(layout, &nodes).map_err(|e| e.to_string())?
        };
        self.items[i].node = node;
        self.items[i].children = children;
        self.items[i].end = self.items.len();
        self.items[i].parent = parent;
        if vertical {
            self.vertical(i, el)?;
        }
        if let Some(cb) = cb {
            // Laid out in its containing block, painted where it is.
            match inline_cb {
                Some(k) => {
                    let wrapper = match self.inline_cbs[k].wrapper {
                        Some(w) => w,
                        None => {
                            let w = self.taffy.new_leaf(Style { display: taffy::Display::Block, ..Default::default() }).map_err(|e| e.to_string())?;
                            self.inline_cbs[k].wrapper = Some(w);
                            w
                        }
                    };
                    self.taffy.add_child(wrapper, node).map_err(|e| e.to_string())?;
                    self.items[i].inline_cb = Some(k);
                    let inline = &self.inline_cbs[k].inline;
                    if inline.style.z_index.is_some() {
                        self.items[i].context = inline.layer;
                    }
                }
                None => self.moved.entry(cb).or_default().push(node),
            }
            self.items[i].cb = Some(cb);
            let auto = |a: &str, b: &str| [a, b].iter().all(|k| matches!(style.get(k), None | Some("auto")));
            let (sx, sy) = (auto("left", "right"), auto("top", "bottom"));
            if sx || sy {
                let mut probe = paint::layout_style(&style, &units, &self.calcs);
                probe.inset = taffy::Rect { left: LengthPercentageAuto::auto(), right: LengthPercentageAuto::auto(), top: LengthPercentageAuto::auto(), bottom: LengthPercentageAuto::auto() };
                probe.display = taffy::Display::Block;
                let probe = self.taffy.new_leaf(probe).map_err(|e| e.to_string())?;
                self.items[i].probe = Some((probe, sx, sy));
            }
        }
        Ok(i)
    }

    /// A box in vertical writing, as far as ngm sets it: its text, laid
    /// out across the box's height and turned a quarter (`paint`). What
    /// would be set otherwise stops the render.
    fn vertical(&mut self, i: usize, el: &Element) -> Result<(), String> {
        let style = self.items[i].style.clone();
        let mode = style.get("writingMode").unwrap_or("vertical-rl").to_string();
        let cant = |what: &str| Err(format!("ngm can't {what} in vertical writing yet (`writing-mode: {mode}` on {})", describe(el)));
        if style.get("backgroundClip") == Some("text") {
            return cant("clip a background to text");
        }
        if style.get("textCombineUpright").is_some_and(|v| !matches!(v.trim(), "none" | "initial" | "unset")) {
            return cant("combine characters upright (`text-combine-upright`)");
        }
        for c in self.items[i].children.clone() {
            let child = &self.items[c];
            let Kind::Text(node, decos, _) = &child.kind else {
                if matches!(child.style.get("position"), Some("absolute" | "fixed")) {
                    continue;
                }
                return cant("lay out boxes inside text (here a child box); only text and inline elements");
            };
            if !decos.is_empty() {
                return cant("draw inline elements with backgrounds, borders or padding");
            }
            if node.spans.iter().any(|s| s.atomic.is_some()) {
                return cant("set boxes in lines of text");
            }
            if node.spans.iter().any(|s| !s.decorations.is_empty()) {
                return cant("draw text decorations");
            }
            // As tall as the box, where that is known: the lines are as
            // long as it.
            let node = child.node;
            let mut s = self.taffy.style(node).map_err(|e| e.to_string())?.clone();
            s.size.height = Dimension::percent(1.0);
            self.taffy.set_style(node, s).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// The Taffy nodes of `children` that their parent lays out: boxes
    /// placed in a containing block further up leave a stand-in, if any.
    fn laid_out(&self, children: &[usize]) -> Vec<NodeId> {
        children
            .iter()
            .filter_map(|&c| {
                let item = &self.items[c];
                match item.cb {
                    None => Some(item.node),
                    Some(_) => item.probe.map(|p| p.0),
                }
            })
            .collect()
    }
}

/// The text of each `<style>` element; a `<link rel="stylesheet">` is a
/// sheet that imports the one it names.
fn collect_style_elements(dom: &[DomNode], f: &mut dyn FnMut(&str)) {
    for n in dom {
        if let DomNode::Element(el) = n {
            if el.t == "link" {
                let attr = |k: &str| match el.a.get(k) {
                    Some(Value::String(s)) => Some(s.trim()),
                    _ => None,
                };
                let rel = attr("rel").unwrap_or("");
                let is = |word: &str| rel.split_ascii_whitespace().any(|t| t.eq_ignore_ascii_case(word));
                let off = el.a.get("disabled").is_some_and(|v| !matches!(v, Value::Bool(false) | Value::Null));
                if let (true, false, false, Some(href)) = (is("stylesheet"), is("alternate"), off, attr("href").filter(|h| !h.is_empty())) {
                    let href = href.replace('\\', "\\\\").replace('"', "\\\"");
                    f(&format!("@import \"{href}\" {};", attr("media").unwrap_or("")));
                }
            } else if el.t == "style" {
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

/// Spans, the boxed inline elements each is in, and the boxes standing in
/// the line (span, item).
/// Spans, the boxed inline elements each is in, the boxes standing in
/// the line, the inline elements, the spans' styles, the numbered inline
/// elements; the boxes out of the flow, each with the span it is before;
/// and where each inline element is in the inline elements.
type Spans = (Vec<display::Span>, Vec<Rc<Vec<usize>>>, Vec<(usize, usize)>, Vec<display::Inline>, Vec<Option<Rc<Computed>>>, InlinesOf, Vec<(usize, usize)>, HashMap<*const InlineEl, usize>);

/// Where inline element `e` is in `table`, added (after the element it
/// is in) if it isn't yet; numbered ones noted in `of`.
fn inline_index(e: &Rc<InlineEl>, table: &mut Vec<display::Inline>, seen: &mut HashMap<*const InlineEl, usize>, of: &mut InlinesOf) -> usize {
    if let Some(&i) = seen.get(&Rc::as_ptr(e)) {
        return i;
    }
    let parent = e.parent.as_ref().map(|p| inline_index(p, table, seen, of));
    let s = &e.style;
    table.push(display::Inline { size: s.font_size, weight: s.font_weight, font: s.font_family.to_string(), italic: s.italic, stretch: Some(s.font_stretch), valign: e.valign, leading: s.leading, parent });
    seen.insert(Rc::as_ptr(e), table.len() - 1);
    if let Some(i) = e.of {
        of.push((table.len() - 1, i, e.style.clone()));
    }
    table.len() - 1
}

/// The pieces of a run as spans: white space collapsed as each piece's
/// `white-space` says, text transformed, styles resolved; and with each
/// span, the boxed inline elements it is in; and which spans are boxes
/// standing in the line, with their items.
fn spans(pieces: &[Piece], raised: &HashMap<u32, display::VAlign>) -> Result<Spans, String> {
    let mut out: Vec<display::Span> = Vec::new();
    let mut decos: Vec<Rc<Vec<usize>>> = Vec::new();
    let mut boxes: Vec<Option<usize>> = Vec::new();
    let mut styles: Vec<Option<Rc<Computed>>> = Vec::new();
    let mut inlines = Vec::new();
    let mut seen = HashMap::new();
    let mut of = Vec::new();
    let mut aways = Vec::new();
    // Whether the text so far ends in collapsible space (or is empty).
    let mut after_space = true;
    for p in pieces {
        let s = &p.style;
        // Out of the flow: nothing in the line, and no end to its spaces.
        if let Some(a) = p.away {
            aways.push((a, out.len()));
            continue;
        }
        if let Some(a) = p.atomic {
            // Sized once it is laid out (`lower`).
            out.push(display::Span {
                text: "\u{FFFC}".into(),
                size: Some(s.font_size),
                weight: Some(s.font_weight),
                font: Some(s.font_family.to_string()),
                italic: Some(s.italic),
                atomic: Some(display::Atomic { width: 0.0, height: 0.0, baseline: None, min_width: 0.0 }),
                // Its span stands for the element it is in, with that
                // element's line height: of the block's (`normal`), a box
                // in a span with `line-height: 1.2` raised the line.
                leading: Some(s.leading),
                valign: p.valign,
                inline: p.inline.as_ref().map(|e| inline_index(e, &mut inlines, &mut seen, &mut of)),
                moved: p.inline.as_ref().map_or((0.0, 0.0), |e| e.moved),
            layer: p.inline.as_ref().and_then(|e| e.layer),
                ..Default::default()
            });
            decos.push(p.decos.clone());
            boxes.push(Some(a));
            styles.push(None);
            after_space &= p.marker;
            continue;
        }
        let collapse_spaces = matches!(s.white_space, WhiteSpace::Normal | WhiteSpace::NoWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
        let keep_newlines = matches!(s.white_space, WhiteSpace::Pre | WhiteSpace::PreWrap | WhiteSpace::PreLine | WhiteSpace::PreLineNoWrap);
        // Spaces collapse across an inline box's edges, its padding and
        // margins too (measured: `a <span style="padding: 0 10px"></span> b`
        // has one space).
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
        // White space after a marker is collapsed as at the line's start.
        after_space |= p.marker;
        let text = match &*s.text_transform {
            "uppercase" => text.to_uppercase(),
            "lowercase" => text.to_lowercase(),
            "capitalize" => capitalize(&text),
            _ => text,
        };
        if text.is_empty() && p.before == 0.0 && p.after == 0.0 {
            continue;
        }
        // A soft hyphen is no place to break with `hyphens: none`.
        let text = if s.hyphens != style::Hyphens::None { text } else { text.replace('\u{AD}', "") };
        let fill = s.text_fill.unwrap_or(s.color);
        // Text that isn't visible keeps its room: drawn in no color,
        // with no stroke and no lines.
        let shown = if s.visible { p.alpha } else { 0.0 };
        out.push(display::Span {
            text,
            hidden: !s.visible,
            size: Some(s.font_size),
            weight: Some(s.font_weight),
            font: Some(s.font_family.to_string()),
            color: Some(css::hex([fill[0], fill[1], fill[2], fill[3] * shown])),
            italic: Some(s.italic),
            letter_spacing: Some(s.letter_spacing),
            word_spacing: s.word_spacing,
            leading: Some(s.leading),
            breaks: display::Breaks { overflow: if s.break_word { display::OverflowWrap::Anywhere } else { s.breaks.overflow }, ..s.breaks },
            features: s.features()?,
            variations: s.variations(),
            stretch: Some(s.font_stretch),
            stroke: (s.stroke_width > 0.0 && s.visible).then(|| {
                let c = s.stroke_color.unwrap_or(s.color);
                display::TextStroke { width: s.stroke_width, color: css::hex([c[0], c[1], c[2], c[3] * p.alpha]), first: s.stroke_first, join: None, miter: 4.0 }
            }),
            decorations: s
                .decorations
                .iter()
                .filter(|_| s.visible)
                .map(|d| display::Decoration {
                    under: d.under,
                    over: d.over,
                    through: d.through,
                    style: d.style,
                    color: css::hex([d.color[0], d.color[1], d.color[2], d.color[3] * p.alpha]),
                    thickness: d.thickness,
                    offset: d.offset,
                    skip_ink: d.skip_ink,
                    size: d.size,
                    weight: d.weight,
                    font: Some(d.font.to_string()),
                    italic: d.italic,
                    id: d.id,
                    valign: raised.get(&d.id).copied(),
                })
                .collect(),
            before: p.before,
            after: p.after,
            valign: p.valign,
            inline: p.inline.as_ref().map(|e| inline_index(e, &mut inlines, &mut seen, &mut of)),
            moved: p.inline.as_ref().map_or((0.0, 0.0), |e| e.moved),
            layer: p.inline.as_ref().and_then(|e| e.layer),
            ..Default::default()
        });
        decos.push(p.decos.clone());
        boxes.push(None);
        styles.push(Some(p.style.clone()));
    }
    // Space at the end of the run collapses away too.
    if let Some(last) = out.iter_mut().rev().find(|s| !s.text.is_empty()) {
        if last.text.ends_with(' ') && pieces.last().is_some_and(|p| p.style.white_space != WhiteSpace::Pre && p.style.white_space != WhiteSpace::PreWrap) {
            last.text.pop();
        }
    }
    // A line break at the very end ends the last line; it doesn't start
    // another (`x<br>` is one line, `<br><br>` two).
    if let Some(last) = out.iter_mut().rev().find(|s| !s.text.is_empty()) {
        if last.text.ends_with('\n') {
            last.text.pop();
        }
    }
    let keep: Vec<bool> = out.iter().map(|s| !s.text.is_empty() || s.before > 0.0 || s.after > 0.0).collect();
    for a in &mut aways {
        a.1 = keep[..a.1].iter().filter(|k| **k).count();
    }
    let mut k = keep.iter();
    out.retain(|_| *k.next().unwrap());
    let mut k = keep.iter();
    decos.retain(|_| *k.next().unwrap());
    let mut k = keep.iter();
    boxes.retain(|_| *k.next().unwrap());
    let mut k = keep.iter();
    styles.retain(|_| *k.next().unwrap());
    hyphenate(&mut out, &styles);
    let atomics = boxes.iter().enumerate().filter_map(|(span, a)| a.map(|a| (span, a))).collect();
    Ok((out, decos, atomics, inlines, styles, of, aways, seen))
}

/// `hyphens: auto` as Blink has it on macOS: each word (from one line
/// break opportunity to the next, without the spaces after it) of a span
/// that hyphenates gets a soft hyphen where its language breaks it
/// (`crate::hyphen`, with the language and limits of the span it starts
/// in), each in the span the character before it is in, if that one
/// hyphenates too. Blink hyphenates what is left of a word on a line
/// starting inside it as a word of its own (`ShapingLineBreaker`'s
/// `Hyphenate` takes the line's start for the word's), which can have
/// other places (pho-to-syn-the-sis, then tosyn-the-sis), and the
/// paragraph's last word only on a line it starts (`ShouldHyphenate`),
/// unless it is the only one: which lines each soft hyphen may end is
/// kept on the spans for the line breaker (`Span::hyphen_points`).
fn hyphenate(out: &mut [display::Span], styles: &[Option<Rc<Computed>>]) {
    let auto = |k: usize| styles[k].as_ref().is_some_and(|s| s.hyphens == style::Hyphens::Auto);
    if !(0..out.len()).any(auto) {
        return;
    }
    let mut text = String::new();
    let mut starts = Vec::with_capacity(out.len() + 1);
    for s in out.iter() {
        starts.push(text.len());
        text.push_str(&s.text);
    }
    // The span byte `b` is in.
    let span_at = |b: usize| starts.partition_point(|&s| s <= b) - 1;
    // Blink's breakable spaces (`IsBreakableSpace`, other space separators).
    let space = |c: char| matches!(c, ' ' | '\t' | '\n') || (!matches!(c, '\u{A0}' | '\u{202F}' | '\u{2007}') && c.is_whitespace() && !c.is_control());
    let segmenter = icu_segmenter::LineSegmenter::new_for_non_complex_scripts(Default::default());
    let breaks: Vec<usize> = segmenter.segment_str(&text).collect();
    let words: Vec<(usize, usize)> = breaks
        .windows(2)
        .map(|w| (w[0], w[0] + text[w[0]..w[1]].trim_end_matches(space).len()))
        .filter(|(a, e)| e > a)
        .collect();
    let Some(&last) = words.last() else { return };
    let last_counts = words.len() > 1;
    // Each soft hyphen, by where it goes in the text: its word's start,
    // the line starts it may end a line from, whether the word is last.
    let mut put: std::collections::BTreeMap<usize, (usize, Vec<usize>, bool)> = Default::default();
    for &(a, e) in &words {
        let k = span_at(a);
        if !auto(k) || text[a..e].contains('\u{FFFC}') {
            continue;
        }
        let Some(style) = &styles[k] else { continue };
        let lang = style.lang.as_deref().filter(|l| !l.is_empty()).unwrap_or(crate::hyphen::DEFAULT_LANG);
        // From the word's start, then from each place found, what is left.
        let mut from = vec![a];
        let mut seen = std::collections::HashSet::from([a]);
        while let Some(s) = from.pop() {
            for &p in crate::hyphen::points(&text[s..e], lang, style.hyphen_limits).iter() {
                let at = s + p;
                if !auto(span_at(at - 1)) {
                    continue;
                }
                put.entry(at).or_insert_with(|| (a, Vec::new(), last_counts && (a, e) == last)).1.push(s);
                if seen.insert(at) {
                    from.push(at);
                }
            }
        }
    }
    if put.is_empty() {
        return;
    }
    // Where a byte of the text is once the soft hyphens are in: before
    // each, two more.
    let places: Vec<usize> = put.keys().copied().collect();
    let moved = |b: usize| b + 2 * places.partition_point(|&p| p < b);
    // A line starting after a soft hyphen starts after it.
    let line_start = |s: usize, word: usize| if s == word { moved(s) } else { moved(s) + 2 };
    for (k, span) in out.iter_mut().enumerate() {
        let (lo, hi) = (starts[k], starts.get(k + 1).copied().unwrap_or(text.len()));
        let mine: Vec<(&usize, &(usize, Vec<usize>, bool))> = put.range(lo + 1..=hi).filter(|(at, _)| span_at(*at - 1) == k).collect();
        if mine.is_empty() {
            continue;
        }
        let old = std::mem::take(&mut span.text);
        let mut new = String::with_capacity(old.len() + 2 * mine.len());
        let mut from = 0;
        for (&at, (word, from_starts, last)) in mine {
            let off = at - lo;
            new.push_str(&old[from..off]);
            span.hyphen_points.push(display::HyphenPoint {
                at: new.len() as u32,
                word: moved(*word) as u32,
                starts: from_starts.iter().map(|&s| line_start(s, *word) as u32).collect(),
                last: *last,
            });
            new.push('\u{AD}');
            from = off;
        }
        new.push_str(&old[from..]);
        span.text = new;
    }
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
    let Kind::Text(node, ..) = &item.kind else { return Size::ZERO };
    // At its narrowest, a box in the text is at its narrowest too.
    let narrowest;
    let node = if known.width.is_none() && available.width == AvailableSpace::MinContent && node.spans.iter().any(|s| s.atomic.is_some_and(|a| a.min_width < a.width)) {
        let mut n = node.clone();
        for s in &mut n.spans {
            if let Some(a) = &mut s.atomic {
                a.width = a.min_width;
            }
        }
        narrowest = n;
        &narrowest
    } else {
        node
    };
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

/// How big a text item in vertical writing is: its lines run down the
/// box (or up), so its height is the length they are laid out to and its
/// width how far they stack. That length is the height given, else the
/// room there is, the initial containing block's (the viewport's) where
/// that isn't known, as Chromium has it for a box across the flow of the
/// one it is in; within it, as long as the text needs (fit-content).
fn measure_vertical(text: &mut Text, item: &Item, viewport: (f32, f32), known: Size<Option<f32>>, available: Size<AvailableSpace>, axis: taffy::RequestedAxis) -> Size<f32> {
    let Kind::Text(node, ..) = &item.kind else { return Size::ZERO };
    let wraps = item.style.white_space.wraps();
    // Lengths of text are LayoutUnits, rounded up to 1/64 px. It shows
    // where the lines start at the bottom (sideways-lr, or turned).
    let up = |w: f32| (w * 64.0).ceil() / 64.0;
    let longest = up(text.measure(node, None).0);
    let length = match (known.height, available.height) {
        (Some(h), _) => h,
        _ if !wraps => longest,
        // Its narrowest height is its longest word's; how wide it is,
        // at its narrowest too, is of its lines as long as there is room
        // for (Chromium's min- and max-content widths are the same).
        (None, AvailableSpace::MinContent) if axis == taffy::RequestedAxis::Vertical => up(text.measure(node, Some(0.0)).0),
        (None, room) => {
            let room = match room {
                AvailableSpace::Definite(h) => h,
                _ => viewport.1,
            };
            longest.min(room.max(up(text.measure(node, Some(0.0)).0)))
        }
    };
    // A hair more, so the lines break as they will when drawn.
    let (_, across) = text.measure(node, if wraps { Some(length + 0.01) } else { None });
    Size { width: known.width.unwrap_or(across), height: length }
}

fn measure_natural(known: Size<Option<f32>>, w: f32, h: f32) -> Size<f32> {
    match (known.width, known.height) {
        (Some(kw), Some(kh)) => Size { width: kw, height: kh },
        (Some(kw), None) => Size { width: kw, height: if w > 0.0 { kw * h / w } else { h } },
        (None, Some(kh)) => Size { width: if h > 0.0 { kh * w / h } else { w }, height: kh },
        (None, None) => Size { width: w, height: h },
    }
}

/// Styles worked out for the frame before, to be used again (the same
/// `Rc`) where nothing they come from changed: the element's tag and
/// declarations (inline and from the sheets), the viewport, and its
/// parent's style, the same `Rc` (so it too was used again). Kept by the
/// parent's address and the element's place among its children; each
/// entry holds its parent, so no other style can take that address.
/// Where most of the page stands still it spares 4 to 8% of a render's
/// work; under an element that changes, nothing is kept.
#[derive(Default)]
struct Memo {
    /// By where the element is: its parent's place and which child it is.
    last: FxHashMap<(u64, usize), Kept>,
    now: FxHashMap<(u64, usize), Kept>,
    /// This frame's styles' places, by their addresses: the place a
    /// parent's style is at, for its children's keys.
    places: FxHashMap<usize, u64>,
    /// The body's style, from html's and body's declarations and the
    /// viewport.
    page: Option<([Vec<(String, String)>; 2], (f32, f32), Rc<Computed>)>,
}

struct Kept {
    /// The parent's style it was made under (or one alike for it).
    parent: Rc<Computed>,
    tag: String,
    own: Vec<(String, String)>,
    viewport: (f32, f32),
    style: Rc<Computed>,
}

type FxHashMap<K, V> = HashMap<K, V, rustc_hash::FxBuildHasher>;

thread_local! {
    static MEMO: std::cell::RefCell<Memo> = std::cell::RefCell::default();
}

impl Memo {
    fn next_frame(&mut self) {
        self.last = std::mem::take(&mut self.now);
        self.places.clear();
    }

    /// Where the element whose style is `style` is, for its children's
    /// keys: the same place from frame to frame. A style not placed (the
    /// body's) is its address.
    fn place(&self, style: &Rc<Computed>) -> u64 {
        let at = Rc::as_ptr(style) as usize;
        self.places.get(&at).copied().unwrap_or(at as u64)
    }

    /// The style kept for `key` (this frame's, else the last's), if it
    /// came from the same tag, declarations and viewport, under a parent
    /// whose style is alike for it (`Computed::inherits_alike`): a box
    /// that moves or fades each frame doesn't make what is in it styled
    /// again.
    fn find(&mut self, key: (u64, usize), tag: &str, own: &[(String, String)], viewport: (f32, f32), parent: &Rc<Computed>) -> Option<Rc<Computed>> {
        // `inherit` on a property that isn't inherited reads the parent's
        // declarations too.
        let reads = own.iter().any(|(_, v)| v.trim() == "inherit");
        let same = |k: &Kept| k.tag == tag && k.viewport == viewport && k.own == own && (Rc::ptr_eq(&k.parent, parent) || (k.parent.inherits_alike(parent) && (!reads || k.parent.decls == parent.decls)));
        if let Some(k) = self.now.get(&key) {
            return same(k).then(|| k.style.clone());
        }
        let mut k = self.last.remove(&key).filter(same)?;
        k.parent = parent.clone();
        let style = k.style.clone();
        self.placed(&style, key);
        self.now.insert(key, k);
        Some(style)
    }

    fn keep(&mut self, key: (u64, usize), kept: Kept) {
        self.placed(&kept.style, key);
        self.now.insert(key, kept);
    }

    fn placed(&mut self, style: &Rc<Computed>, key: (u64, usize)) {
        use std::hash::{BuildHasher, Hash, Hasher};
        let mut h = rustc_hash::FxBuildHasher.build_hasher();
        key.hash(&mut h);
        self.places.insert(Rc::as_ptr(style) as usize, h.finish());
    }

    /// The body's style kept, if it came from the same declarations,
    /// viewport and registered properties.
    fn body(&self, registered: &Arc<std::collections::HashMap<String, sheet::Registered>>, own: &[Vec<(String, String)>; 2], viewport: (f32, f32)) -> Option<Rc<Computed>> {
        let (o, v, body) = self.page.as_ref()?;
        (o == own && *v == viewport && (Arc::ptr_eq(&body.registry, registered) || *body.registry == **registered)).then(|| body.clone())
    }
}

/// Lays out one frame's elements in a `width` by `height` viewport and
/// turns them into drawing nodes.
pub fn lower(dom: &[DomNode], text: &mut Text, assets: &Assets, styles: &Styles, width: f32, height: f32) -> Result<Vec<Node>, String> {
    match lay(dom, text, assets, styles, width, height, false)? {
        Laid::Nodes(nodes) => Ok(nodes),
        Laid::Measured(_) => unreachable!("lowered"),
    }
}

/// The boxes of the elements of `dom` numbered (`Element::i`), laid out
/// as the page would be: what a script's `getBoundingClientRect()` and
/// the like read.
pub fn measure(dom: &[DomNode], text: &mut Text, assets: &Assets, styles: &Styles, width: f32, height: f32) -> Result<paint::Page, String> {
    match lay(dom, text, assets, styles, width, height, true)? {
        Laid::Measured(boxes) => Ok(boxes),
        Laid::Nodes(_) => unreachable!("measured"),
    }
}

enum Laid {
    Nodes(Vec<Node>),
    Measured(paint::Page),
}

fn lay(dom: &[DomNode], text: &mut Text, assets: &Assets, styles: &Styles, width: f32, height: f32, measuring: bool) -> Result<Laid, String> {
    // HTML given as a string becomes elements first.
    let expanded = html::expand(dom);
    let dom = expanded.as_deref().unwrap_or(dom);
    // Lengths in `ch` and `ex` are of a font, which the text engine
    // knows and styles are made without: the fonts they were wanted in
    // (`style::wanted_fonts`) are measured, and the page lowered again.
    // Once for each such font and size in a render.
    for _ in 0..8 {
        let out = lower_once(dom, text, assets, styles, width, height, measuring);
        let wanted = style::wanted_fonts();
        if wanted.is_empty() {
            return out;
        }
        for key in wanted {
            let units = text.font_units(&key.family, f32::from_bits(key.size), f32::from_bits(key.weight), key.italic, f32::from_bits(key.stretch));
            style::learn_font(key, units);
        }
        MEMO.with(|m| *m.borrow_mut() = Memo::default());
    }
    lower_once(dom, text, assets, styles, width, height, measuring)
}

fn lower_once(dom: &[DomNode], text: &mut Text, assets: &Assets, styles: &Styles, width: f32, height: f32, measuring: bool) -> Result<Laid, String> {
    let env = Env { viewport: (width, height) };
    // <style> elements add to the page's sheets.
    let mut inline_sheets = Vec::new();
    let mut texts = Vec::new();
    collect_style_elements(dom, &mut |css| texts.push(css.to_string()));
    for css in &texts {
        inline_sheets.push(assets.sheet(css, env)?);
    }
    // Their @font-face rules add fonts, as the page's do.
    let faces: Vec<crate::fonts::Face> = inline_sheets
        .iter()
        .flat_map(|sheet| sheet.font_faces.iter())
        .filter_map(|decls| crate::fonts::Face::from_decls(decls.iter().map(|d| (d.name.as_str(), d.value.as_str())), None))
        .collect();
    if !faces.is_empty() {
        text.add_faces(faces, &assets.public)?;
    }
    let styles = if inline_sheets.is_empty() { styles.clone() } else { styles.with(inline_sheets) };
    let tree = Tree::new(dom);
    let generated = generated::generate(dom, &tree, &styles, describe)?;
    let mut b = Builder {
        items: Vec::new(),
        generated: &generated,
        taffy: TaffyTree::new(),
        assets,
        viewport: (width, height),
        tree,
        styles,
        calcs: paint::Calcs::default(),
        decos: Vec::new(),
        deco_moved: Vec::new(),
        deco_layer: Vec::new(),
        inlines_of: HashMap::new(),
        unboxed: RefCell::default(),
        raised: HashMap::new(),
        cbs: vec![(None, true)],
        moved: HashMap::new(),
        atomics: Vec::new(),
        markers: Vec::new(),
        lists: HashMap::new(),
        numbered: Vec::new(),
        svg_docs: HashMap::new(),
        letters: RefCell::default(),
        letter_text: RefCell::default(),
        tables: Vec::new(),
        limits: Vec::new(),
        multicols: Vec::new(),
        cell_of_table: None,
        inline_cbs: Vec::new(),
        making_away: false,
        loose: Vec::new(),
    };
    b.taffy.disable_rounding();
    MEMO.with(|m| m.borrow_mut().next_frame());
    // The page's html and body, for what they pass down.
    let page = |b: &Builder, own: &[(String, String)], tag: &str, parent: &Computed| -> Result<Computed, String> {
        let style = Computed::of(parent, tag, own, (width, height));
        if style.get("animationName").is_some_and(|n| css::split(n, ',').iter().any(|n| b.styles.has_keyframes(n.trim()))) {
            return Err(format!("ngm can't run CSS animations on <{tag}> yet; put them on an element in the composition"));
        }
        let cx = support::Context { page: true, fixed: fixed_size(&style, parent) };
        for (k, v) in &style.decls {
            support::check(k, v, &cx).map_err(|e| format!("{e}, on <{tag}>"))?;
        }
        Ok(style)
    };
    let page_own = [select::HTML, select::BODY].map(|node| b.styles.cascade(&b.tree, node, Vec::new()));
    let body = match MEMO.with(|m| m.borrow().body(&b.styles.registered, &page_own, (width, height))) {
        Some(body) => body,
        None => {
            let root_style = Computed::root_with(b.styles.registered.clone());
            let html = page(&b, &page_own[0], "html", &root_style)?;
            let body = Rc::new(page(&b, &page_own[1], "body", &html)?);
            MEMO.with(|m| m.borrow_mut().page = Some((page_own, (width, height), body.clone())));
            body
        }
    };
    let mut kids = Vec::new();
    b.with_generated(dom, Some(&generated.body), &body, &mut kids)?;
    let mut top = Vec::new();
    for k in kids {
        if let Child::Element(e, s) = k {
            top.push(b.element(e, s, None)?);
        }
    }
    // A reversed list counts down from the number of its items, which
    // were counted as <li> elements before their styles were known.
    for (&list, n) in &b.lists {
        if n.counted.is_some_and(|c| c != n.numbered) {
            let el = b.tree.nodes[list].el.map_or_else(|| "a list".to_string(), describe);
            return Err(format!("ngm can't number the reversed list {el} yet: not all of its <li> elements are shown list items; give it `start`"));
        }
    }
    let mut nodes = b.laid_out(&top);
    nodes.extend(b.moved.remove(&None).unwrap_or_default());
    let root = b
        .taffy
        .new_with_children(Style { display: taffy::Display::Block, size: Size { width: length(width), height: length(height) }, ..Default::default() }, &nodes)
        .map_err(|e| e.to_string())?;
    // Boxes standing in lines of text first, the innermost first: the
    // lines make room for them. Each is as wide as its content (CSS's
    // shrink-to-fit, for a line wide enough).
    // Tables' columns are sized from what their cells hold before the
    // page too, in the same order: a table in a box in a line, or a box
    // in a line in a table, is ready before what holds it. So are least
    // and greatest widths sized by content, after a table's columns.
    let mut order: Vec<usize> = (0..b.atomics.len()).collect();
    order.sort_by_key(|&k| std::cmp::Reverse(b.atomics[k].2));
    let mut ready: Vec<(usize, u8, usize)> = b
        .atomics
        .iter()
        .enumerate()
        .map(|(k, a)| (a.2, 2, k))
        .chain(b.tables.iter().enumerate().map(|(t, table)| (table.item, 0, t)))
        .chain(b.limits.iter().map(|&i| (i, 1, i)))
        .chain(b.multicols.iter().map(|&(i, _)| (i, 3, i)))
        .collect();
    ready.sort_by_key(|&(item, kind, _)| (std::cmp::Reverse(item), kind));
    for &(_, kind, k) in &ready {
        if kind == 0 {
            b.size_table(text, k)?;
            continue;
        }
        if kind == 1 {
            b.size_limits(text, k)?;
            continue;
        }
        if kind == 3 {
            columns::size(&mut b, text, k)?;
            continue;
        }
        let (t, span, a) = b.atomics[k];
        // A percentage is of the block the line is in, known only once the
        // page is laid out (below); till then the box is as narrow as can
        // be.
        let min = if fluid(&b.items[a].style) { None } else { Some(lay_atomic(&mut b, text, a, AvailableSpace::MinContent, None)?.width) };
        let mut atomic = lay_atomic(&mut b, text, a, AvailableSpace::MaxContent, None)?;
        atomic.min_width = min.unwrap_or(0.0).min(atomic.width);
        if let Kind::Text(node, ..) = &mut b.items[t].kind {
            node.spans[span].atomic = Some(atomic);
        }
    }
    let lay_page = |b: &mut Builder, text: &mut Text| -> Result<(), String> {
        let items = &b.items;
        let viewport = b.viewport;
        b.taffy
            .compute_layout_with_measure(root, Size { width: AvailableSpace::Definite(width), height: AvailableSpace::Definite(height) }, |inputs, _id, ctx, style, floats| {
                leaf(text, items, viewport, inputs, ctx, style, floats)
            })
            .map_err(|e| e.to_string())
    };
    lay_page(&mut b, text)?;
    // Columns: what is in them laid out as wide as one.
    let narrowed = columns::narrow(&mut b)?;
    if !narrowed.is_empty() {
        lay_page(&mut b, text)?;
    }
    // Boxes sized by a percentage, or wider than their line, laid out
    // again within it, outermost first; then the page again.
    let mut again = false;
    for &k in order.iter().rev() {
        let (t, span, a) = b.atomics[k];
        let line = b.taffy.layout(b.items[t].node).map_err(|e| e.to_string())?.size.width;
        let Kind::Text(node, ..) = &b.items[t].kind else { continue };
        let Some(was) = node.spans[span].atomic else { continue };
        let fluid = fluid(&b.items[a].style);
        if !fluid && was.width <= line + 0.01 {
            continue;
        }
        // The block's height, when it is set.
        let tall = match b.items[a].line_in {
            Some(p) if b.items[p].style.get("height").is_some_and(|v| v != "auto") => {
                let l = b.taffy.layout(b.items[p].node).map_err(|e| e.to_string())?;
                Some(l.size.height - l.padding.top - l.padding.bottom - l.border.top - l.border.bottom)
            }
            _ => None,
        };
        let mut atomic = lay_atomic(&mut b, text, a, AvailableSpace::Definite(line), tall)?;
        atomic.min_width = was.min_width;
        if atomic != was {
            if let Kind::Text(node, ..) = &mut b.items[t].kind {
                node.spans[span].atomic = Some(atomic);
            }
            b.taffy.mark_dirty(b.items[t].node).map_err(|e| e.to_string())?;
            again = true;
        }
    }
    if again {
        lay_page(&mut b, text)?;
    }
    // Then broken into columns, and the boxes holding them as tall.
    let columns = if narrowed.is_empty() { HashMap::new() } else { columns::balance(&mut b, text, narrowed, &lay_page)? };
    let (statics, wrapped) = out_of_flow_in_lines(&mut b, text)?;
    if std::env::var_os("NGM_DEBUG_LAYOUT").is_some() {
        fn dump(b: &Builder, i: usize, depth: usize) {
            let item = &b.items[i];
            let l = b.taffy.layout(item.node).unwrap();
            let what = match &item.kind {
                Kind::Box => "box".to_string(),
                Kind::Image(..) => "img".to_string(),
                Kind::Svg(..) => "svg".to_string(),
                Kind::Picture(_) => "img (svg)".to_string(),
                Kind::Marker(_) => "marker".to_string(),
                Kind::Canvas(..) => "canvas".to_string(),
                Kind::Text(n, ..) => format!("text {:?}", n.spans.iter().map(|s| s.text.as_str()).collect::<String>().chars().take(30).collect::<String>()),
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
    // Where the lines put the boxes in them, from the text's parent.
    let mut boxes = HashMap::new();
    for &(t, span, a) in &b.atomics {
        let lt = *b.taffy.layout(b.items[t].node).map_err(|e| e.to_string())?;
        let Kind::Text(node, ..) = &b.items[t].kind else { continue };
        let area = vello::kurbo::Rect::new(lt.location.x as f64, lt.location.y as f64, (lt.location.x + lt.size.width) as f64, (lt.location.y + lt.size.height) as f64);
        let placed = paint::placed(&b.items[t], node, area);
        if let Some((_, r)) = text.boxes(&placed).into_iter().find(|(s, _)| *s == span) {
            let m = b.taffy.layout(b.items[a].node).map_err(|e| e.to_string())?.margin;
            let (dx, dy) = node.spans[span].moved;
            boxes.insert(a, (r.x0 as f32 + m.left + dx, r.y0 as f32 + m.top + dy));
        }
    }
    // Each table cell's content where its `vertical-align` puts it.
    let (shift, _) = table::aligned(&b, text)?;
    let places = places(&b, &top, &boxes, &shift, &statics, &wrapped)?;
    let tables = table::painted(&b)?;
    let seq = sequence(&b.items);
    let defs = defs(dom, &b.items);
    let mut painter = paint::Lowering { items: &b.items, assets, taffy: &b.taffy, viewport: (width, height), text, decos: &b.decos, places: &places, seq: &seq, contexts: Vec::new(), origin: (0.0, 0.0), lefts: vec![0.0; b.items.len()], svgs: &b.svg_docs, defs: &defs, tables: &tables, deco_moved: &b.deco_moved, deco_layer: &b.deco_layer, columns: &columns };
    if measuring {
        let boxes = painter.measure(&top, &b.inlines_of)?;
        let texts = if TEXTS.get() { painter.text_lengths()? } else { Vec::new() };
        let (none, contents) = b.unboxed.take();
        return Ok(Laid::Measured(paint::Page { boxes, none, contents, texts }));
    }
    painter.page(&top).map(Laid::Nodes)
}

/// The `<filter>` elements with an id under `nodes`, the first of each id.
/// The elements with an id in the page's `<svg>`s, the first of each in
/// the document: in an `<svg>` that is shown, its styled copy; in one
/// that isn't (`display: none`, or in something that is), as written.
/// What `url(#id)` and `<use>` name, in any `<svg>` or on a box: Chromium
/// looks the whole document up, and filters in a hidden `<svg>` still
/// apply.
fn defs<'a>(dom: &'a [DomNode], items: &'a [Item<'_>]) -> svg::Defs<'a> {
    /// Each element of `from` with an id, to its counterpart in `copy`.
    fn pair<'a>(from: &'a Element, copy: &'a Element, home: svg::Home<'a>, out: &mut HashMap<*const Element, (&'a Element, svg::Home<'a>)>) {
        if from.attr("id").is_some() {
            out.insert(from, (copy, home));
        }
        for (a, b) in from.c.iter().zip(&copy.c) {
            if let (DomNode::Element(a), DomNode::Element(b)) = (a, b) {
                pair(a, b, home, out);
            }
        }
    }
    fn walk<'a>(nodes: &'a [DomNode], in_svg: bool, copies: &HashMap<*const Element, (&'a Element, svg::Home<'a>)>, out: &mut svg::Defs<'a>) {
        for n in nodes {
            let DomNode::Element(el) = n else { continue };
            let inside = in_svg || el.t == "svg";
            if inside {
                if let Some(id) = el.attr("id") {
                    out.by_id.entry(id).or_insert_with(|| copies.get(&(el as *const Element)).copied().unwrap_or((el, svg::Home::Hidden)));
                }
            }
            walk(&el.c, inside, copies, out);
        }
    }
    let mut copies = HashMap::new();
    for item in items {
        if let Kind::Svg(copy, from) = &item.kind {
            pair(from, copy, svg::Home::Shown { svg: copy, color: item.style.color, style: &item.style.decls }, &mut copies);
        }
    }
    let mut out = svg::Defs::default();
    walk(dom, false, &copies, &mut out);
    out
}

/// The text of a block made of `spans`; `first`: its first line is the
/// block's (text-indent).
fn text_node(spans: Vec<display::Span>, inlines: Vec<display::Inline>, block: &Computed, first: bool) -> TextNode {
    TextNode {
        text: String::new(),
        stretch: Some(block.font_stretch),
        x: 0.0,
        y: 0.0,
        size: block.font_size,
        weight: block.font_weight,
        font: Some(block.font_family.to_string()),
        color: None,
        align: Some(
            match &*block.text_align {
                "center" | "-webkit-center" => "center",
                "right" | "end" | "-webkit-right" => "right",
                "justify" => "justify",
                _ => "left",
            }
            .to_string(),
        ),
        max_width: None,
        letter_spacing: block.letter_spacing,
        line_height: block.line_height,
        leading: Some(block.leading),
        italic: block.italic,
        opacity: 1.0,
        blurred: false,
        spans,
        // -webkit-line-clamp, on a vertical -webkit-box.
        clamp: (block.get("display") == Some("-webkit-box") && block.get("webkitBoxOrient") == Some("vertical"))
            .then(|| block.get("webkitLineClamp").or(block.get("lineClamp")).and_then(css::number))
            .flatten()
            .filter(|n| *n >= 1.0)
            .map(|n| n as u32),
        ellipsis: None,
        indent: block.indent.filter(|_| first),
        wrap: block.wrap_style,
        inlines,
        upright: match (block.writing, block.orientation) {
            (style::Writing::VerticalRl | style::Writing::VerticalLr, style::Orientation::Mixed) => Some(display::Upright::Mixed),
            (style::Writing::VerticalRl | style::Writing::VerticalLr, style::Orientation::Upright) => Some(display::Upright::All),
            _ => None,
        },
        words: false,
        around: Vec::new(),
    }
}

/// Each item's place in the document as a flex or grid box's `order` has
/// it, which positioned boxes are painted in (the items' own indexes are
/// the document's order). A flex or grid box's children each made the
/// items from their index to their `end`, so those runs are put in order.
fn sequence(items: &[Item]) -> Vec<usize> {
    fn walk(items: &[Item], from: usize, to: usize, seq: &mut [usize], next: &mut usize) {
        let mut k = from;
        while k < to {
            seq[k] = *next;
            *next += 1;
            let it = &items[k];
            if it.reordered {
                for &c in &it.children {
                    let end = if matches!(items[c].kind, Kind::Text(..)) { c + 1 } else { items[c].end };
                    walk(items, c, end, seq, next);
                }
                k = it.end.max(k + 1);
            } else {
                k += 1;
            }
        }
    }
    let mut seq = vec![0; items.len()];
    walk(items, 0, items.len(), &mut seq, &mut 0);
    seq
}

/// Boxes out of the flow in lines of text, once the page is laid out:
/// where each would have been (its static position, from the text's
/// parent: Blink's `PlaceOutOfFlowObjects`), and, for those placed in a
/// relatively positioned inline element, where that is in the block its
/// lines are in, their node laid out at its size.
#[allow(clippy::type_complexity)]
fn out_of_flow_in_lines(b: &mut Builder, text: &mut Text) -> Result<(HashMap<usize, (f32, f32)>, HashMap<usize, (f32, f32)>), String> {
    let mut statics = HashMap::new();
    let area_of = |b: &Builder, t: usize| -> Result<vello::kurbo::Rect, String> {
        let lt = b.taffy.layout(b.items[t].node).map_err(|e| e.to_string())?;
        Ok(vello::kurbo::Rect::new(lt.location.x as f64, lt.location.y as f64, (lt.location.x + lt.size.width) as f64, (lt.location.y + lt.size.height) as f64))
    };
    for t in 0..b.items.len() {
        let Kind::Text(node, ..) = &b.items[t].kind else { continue };
        let carets: Vec<(usize, usize, bool)> = b.items[t].children.iter().filter_map(|&a| b.items[a].caret.map(|(k, block)| (a, k, block))).collect();
        if carets.is_empty() {
            continue;
        }
        let area = area_of(b, t)?;
        let placed = paint::placed(&b.items[t], node, area);
        for (a, k, block) in carets {
            // A block-level one is on the next line, if anything comes
            // before it on its own, at the line's start.
            let at = match text.caret(&placed, k) {
                Some((_, top, bottom, before)) if block => (area.x0, if before { bottom } else { top }),
                Some((x, top, _, _)) => (x, top),
                None => (area.x0, area.y0),
            };
            statics.insert(a, (at.0 as f32, at.1 as f32));
        }
    }
    let mut wrapped = HashMap::new();
    for k in 0..b.inline_cbs.len() {
        let Some(wrapper) = b.inline_cbs[k].wrapper else { continue };
        let inline = b.inline_cbs[k].inline.clone();
        let s = &inline.style;
        let u = s.units(b.viewport);
        // Its first line's padding box's start to its last's end.
        let mut rect = None;
        if let Some((t, e)) = b.inline_cbs[k].at
            && let Kind::Text(node, ..) = &b.items[t].kind
        {
            let placed = paint::placed(&b.items[t], node, area_of(b, t)?);
            let fragments = text.fragments(&placed);
            let within = |span: usize| {
                let mut at = placed.spans[span].inline;
                while let Some(x) = at {
                    if x == e {
                        return true;
                    }
                    at = placed.inlines[x].parent;
                }
                false
            };
            let own = |span: usize| within(span) && placed.spans[span].size.unwrap_or(placed.size) == s.font_size;
            let lines = paint::inline_lines(&fragments, within, own, s, &u);
            if let (Some(first), Some(last)) = (lines.first(), lines.last()) {
                let px = |k: &str| s.get(k).and_then(css::length).and_then(|l| l.px(&u, 0.0)).unwrap_or(0.0) as f64;
                let bw = |side: &str| if matches!(s.get(&format!("border{side}Style")), None | Some("none" | "hidden")) { 0.0 } else { px(&format!("border{side}Width")) };
                let (x0, y0) = (first.x0 + bw("Left"), first.y0 + bw("Top"));
                let (x1, y1) = (last.x1 - bw("Right"), last.y1 - bw("Bottom"));
                rect = Some(vello::kurbo::Rect::new(x0, y0, x1.max(x0), y1.max(y0)));
            }
        }
        // With no text: no room, where what is out of the flow in it
        // would have been.
        let mine: Vec<usize> = (0..b.items.len()).filter(|&i| b.items[i].inline_cb == Some(k)).collect();
        let rect = rect.unwrap_or_else(|| {
            let (x, y) = mine.iter().find_map(|i| statics.get(i)).copied().unwrap_or((0.0, 0.0));
            vello::kurbo::Rect::new(x as f64, y as f64, x as f64, y as f64)
        });
        // Moved as the element is, what it holds too.
        let (dx, dy) = inline.moved;
        let (x, y) = (rect.x0 as f32 + dx, rect.y0 as f32 + dy);
        for &i in &mine {
            wrapped.insert(i, (x, y));
            if let Some(p) = statics.get_mut(&i) {
                *p = (p.0 + dx, p.1 + dy);
            }
        }
        let size = Size { width: rect.width() as f32, height: rect.height() as f32 };
        b.taffy.set_style(wrapper, Style { display: taffy::Display::Block, size: Size { width: length(size.width), height: length(size.height) }, ..Default::default() }).map_err(|e| e.to_string())?;
        let items = &b.items;
        let viewport = b.viewport;
        b.taffy
            .compute_layout_with_measure(wrapper, Size { width: AvailableSpace::Definite(size.width), height: AvailableSpace::Definite(size.height) }, |inputs, _id, ctx, style, floats| leaf(text, items, viewport, inputs, ctx, style, floats))
            .map_err(|e| e.to_string())?;
    }
    Ok((statics, wrapped))
}

/// Where each box laid out in a containing block further up than its
/// parent is, from its parent, and each box in a line of text (`boxes`),
/// from the text's parent; others are where Taffy put them. Boxes out of
/// the flow in lines take their static position from `statics`, and
/// those in an inline element's node are placed from its corner
/// (`wrapped`).
fn places(b: &Builder, top: &[usize], boxes: &HashMap<usize, (f32, f32)>, shift: &HashMap<usize, f32>, statics: &HashMap<usize, (f32, f32)>, wrapped: &HashMap<usize, (f32, f32)>) -> Result<Vec<Option<(f32, f32)>>, String> {
    struct Maps<'m> {
        boxes: &'m HashMap<usize, (f32, f32)>,
        shift: &'m HashMap<usize, f32>,
        statics: &'m HashMap<usize, (f32, f32)>,
        wrapped: &'m HashMap<usize, (f32, f32)>,
    }
    /// `dy`: how far what is in the flow of the parent moves down (a table
    /// cell's content, by its `vertical-align`).
    fn walk(b: &Builder, i: usize, parent: (f32, f32), dy: f32, at: &mut [(f32, f32)], out: &mut [Option<(f32, f32)>], maps: &Maps) -> Result<(), String> {
        let (boxes, shift) = (maps.boxes, maps.shift);
        let item = &b.items[i];
        let l = b.taffy.layout(item.node).map_err(|e| e.to_string())?.location;
        if let Some(&p) = boxes.get(&i) {
            at[i] = (parent.0 + p.0, parent.1 + p.1 + dy);
            out[i] = Some((p.0, p.1 + dy));
        } else {
            // From the page: boxes between a containing block and what it
            // holds aren't transformed (a transform makes one).
            at[i] = match item.cb {
                None => (parent.0 + l.x, parent.1 + l.y + dy),
                Some(None) => (l.x, l.y),
                Some(Some(cb)) => {
                    let w = maps.wrapped.get(&i).copied().unwrap_or((0.0, 0.0));
                    (at[cb].0 + w.0 + l.x, at[cb].1 + w.1 + l.y)
                }
            };
            if dy != 0.0 && item.cb.is_none() {
                out[i] = Some((l.x, l.y + dy));
            }
        }
        if item.cb.is_some() {
            let mut p = (at[i].0 - parent.0, at[i].1 - parent.1);
            if let Some((probe, sx, sy)) = item.probe {
                // In a line, its margin box where the line had it.
                let stand_in = match maps.statics.get(&i) {
                    Some(&(x, y)) => {
                        let m = b.taffy.layout(item.node).map_err(|e| e.to_string())?.margin;
                        (x + m.left, y + m.top)
                    }
                    None => {
                        let l = b.taffy.layout(probe).map_err(|e| e.to_string())?.location;
                        (l.x, l.y)
                    }
                };
                if sx {
                    p.0 = stand_in.0;
                }
                if sy {
                    p.1 = stand_in.1 + dy;
                }
            }
            at[i] = (parent.0 + p.0, parent.1 + p.1);
            out[i] = Some(p);
        }
        // Text is drawn where its parent is; so are the boxes in it.
        let (inside, dy) = if matches!(item.kind, Kind::Text(..)) { (parent, dy) } else { (at[i], shift.get(&i).copied().unwrap_or(0.0)) };
        for &c in &item.children {
            walk(b, c, inside, dy, at, out, maps)?;
        }
        Ok(())
    }
    let mut at = vec![(0.0, 0.0); b.items.len()];
    let mut out = vec![None; b.items.len()];
    let maps = Maps { boxes, shift, statics, wrapped };
    for &i in top {
        walk(b, i, (0.0, 0.0), 0.0, &mut at, &mut out, &maps)?;
    }
    Ok(out)
}

/// Lays out item `a`, a box standing in a line of text, on its own within
/// `room` (and `tall`, the height of the block the line is in, if known):
/// its size and baseline, for the line.
/// The sizing keywords `min-width` and `max-width` can be.
#[derive(Clone, Copy, PartialEq, Debug)]
enum SizeKeyword {
    MinContent,
    MaxContent,
    FitContent,
    Stretch,
}

fn size_keyword(v: &str) -> Option<SizeKeyword> {
    Some(match v.trim() {
        "min-content" | "-webkit-min-content" => SizeKeyword::MinContent,
        "max-content" | "-webkit-max-content" => SizeKeyword::MaxContent,
        "fit-content" | "-webkit-fit-content" => SizeKeyword::FitContent,
        "stretch" | "-webkit-fill-available" => SizeKeyword::Stretch,
        _ => return None,
    })
}

impl Builder<'_, '_> {
    /// Item `i`'s least and greatest widths where they are sized by what
    /// it holds: its narrowest and widest (measured with no width of its
    /// own), and for `fit-content` and `stretch`, what its containing
    /// block leaves it, worked out as Taffy resolves the percentage.
    fn size_limits(&mut self, text: &mut Text, i: usize) -> Result<(), String> {
        let (narrowest, widest, style) = self.widths(text, i)?;
        // Taffy adds padding and borders to a content box's limits.
        let edges = if style.box_sizing == taffy::BoxSizing::ContentBox { widest.padding.left + widest.padding.right + widest.border.left + widest.border.right } else { 0.0 };
        let (min, max) = (narrowest.size.width.min(widest.size.width) - edges, widest.size.width - edges);
        let s = self.items[i].style.clone();
        let u = s.units(self.viewport);
        // What the containing block leaves it: its width less the margins.
        let margin = |k: &str| match s.get(k).map(str::trim) {
            None | Some("auto") => "0px".to_string(),
            Some(v) => v.to_string(),
        };
        let room = format!("100% - ({}) - ({}) - {edges}px", margin("marginLeft"), margin("marginRight"));
        let value = |k: &str| -> Option<LengthPercentageAuto> {
            Some(match size_keyword(s.get(k)?)? {
                SizeKeyword::MinContent => LengthPercentageAuto::length(min),
                SizeKeyword::MaxContent => LengthPercentageAuto::length(max),
                SizeKeyword::FitContent => self.calcs.lpa(&format!("clamp({min}px, {room}, {max}px)"), &u)?,
                SizeKeyword::Stretch => self.calcs.lpa(&format!("calc({room})"), &u)?,
            })
        };
        let mut style = style;
        if let Some(v) = value("minWidth") {
            style.min_size.width = v;
        }
        if let Some(v) = value("maxWidth") {
            style.max_size.width = v;
        }
        self.taffy.set_style(self.items[i].node, style).map_err(|e| e.to_string())
    }

    /// Box `i` laid out on its own with no width of its own, at its
    /// narrowest and widest, and its style as it was (put back).
    fn widths(&mut self, text: &mut Text, i: usize) -> Result<(taffy::Layout, taffy::Layout, Style), String> {
        let node = self.items[i].node;
        let style = self.taffy.style(node).map_err(|e| e.to_string())?.clone();
        let mut probe = style.clone();
        probe.size.width = Dimension::auto();
        probe.min_size.width = LengthPercentageAuto::auto();
        probe.max_size.width = LengthPercentageAuto::auto();
        self.taffy.set_style(node, probe).map_err(|e| e.to_string())?;
        let mut laid = |b: &mut Builder, room: AvailableSpace| -> Result<taffy::Layout, String> {
            let items = &b.items;
            let viewport = b.viewport;
            b.taffy
                .compute_layout_with_measure(node, Size { width: room, height: AvailableSpace::MaxContent }, |inputs, _id, ctx, style, floats| leaf(text, items, viewport, inputs, ctx, style, floats))
                .map_err(|e| e.to_string())?;
            b.taffy.layout(node).map(|l| *l).map_err(|e| e.to_string())
        };
        let narrowest = laid(self, AvailableSpace::MinContent)?;
        let widest = laid(self, AvailableSpace::MaxContent)?;
        self.taffy.set_style(node, style.clone()).map_err(|e| e.to_string())?;
        Ok((narrowest, widest, style))
    }
}

fn lay_atomic(b: &mut Builder, text: &mut Text, a: usize, room: AvailableSpace, tall: Option<f32>) -> Result<display::Atomic, String> {
    // A marker brings its own line box to the line, as a line of its
    // text has it; outside the item, only the part above the baseline
    // (measured in Chromium: a bigger marker raises the line, its descent
    // and leading below don't lower it), and it takes no room. A shape
    // inside is the bullet and 2px, less 1px before it and with 1em
    // after it.
    if let Kind::Marker(m) = &b.items[a].kind {
        let (_, height) = text.measure(&m.line, None);
        let baseline = text.baselines(&m.line).map_or(height, |(first, _)| first as f32);
        let (width, height) = match (&m.mark, m.li) {
            (Mark::Shape(_), None) => {
                let ascent = text.font_metrics(&m.line).map_or(0.0, |f| f.0).round() as i64;
                (list::bullet(ascent).0 as f32 + 1.0 + b.items[a].style.font_size, height)
            }
            _ => (0.0, baseline),
        };
        return Ok(display::Atomic { width, height, baseline: Some(baseline), min_width: width });
    }
    let node = b.items[a].node;
    let items = &b.items;
    let viewport = b.viewport;
    let height = tall.map_or(AvailableSpace::MaxContent, AvailableSpace::Definite);
    b.taffy
        .compute_layout_with_measure(node, Size { width: room, height }, |inputs, _id, ctx, style, floats| leaf(text, items, viewport, inputs, ctx, style, floats))
        .map_err(|e| e.to_string())?;
    let l = *b.taffy.layout(node).map_err(|e| e.to_string())?;
    let m = l.margin;
    let baseline = baseline(b, text, a)?.map(|y| y + m.top);
    Ok(display::Atomic { width: l.size.width + m.left + m.right, height: l.size.height + m.top + m.bottom, baseline, min_width: 0.0 })
}

/// Lays out a leaf: text, or something with a natural size.
fn leaf(text: &mut Text, items: &[Item], viewport: (f32, f32), inputs: taffy::LayoutInput, ctx: Option<&mut Measure>, style: &Style, floats: Option<&taffy::BlockContext>) -> taffy::LayoutOutput {
    let run = match &ctx {
        Some(Measure::Text(i)) => Some(*i),
        _ => None,
    };
    // Text beside floats is laid out in the room they leave (the bands
    // below its top), at the width it is given.
    let around = floats.filter(|f| f.has_floats()).map(|f| f.float_bands()).unwrap_or_default();
    if let (Some(i), taffy::RunMode::PerformLayout) = (run, inputs.run_mode) {
        *items[i].around.borrow_mut() = around.clone();
    }
    let mut out = taffy::compute_leaf_layout(inputs, style, paint::calc_value, |known, available| match ctx {
        Some(Measure::Text(i)) if items[*i].style.writing.vertical() => measure_vertical(text, &items[*i], viewport, known, available, inputs.axis),
        Some(Measure::Text(i))
            if !around.is_empty()
                && let Some(width) = known.width.or(match available.width {
                    AvailableSpace::Definite(w) => Some(w),
                    _ => None,
                }) =>
        {
            // At the width it is given (laid out, known only as the room).
            let Kind::Text(node, ..) = &items[*i].kind else { return Size::ZERO };
            let node = TextNode { around: around.clone(), ..node.clone() };
            let limit = Some(width).filter(|_| items[*i].style.white_space.wraps());
            let (_, h) = text.measure(&node, limit);
            Size { width, height: known.height.unwrap_or(h) }
        }
        Some(Measure::Text(i)) => measure_text(text, &items[*i], known, available),
        Some(Measure::Natural(w, h)) => measure_natural(known, *w, *h),
        None => Size::ZERO,
    });
    // Text has baselines: its first line's and its last's, which a
    // flex or grid line aligns by (not by its bottom edge).
    if let (Some(i), taffy::RunMode::PerformLayout) = (run, inputs.run_mode)
        && !items[i].style.writing.vertical()
        && let Kind::Text(node, ..) = &items[i].kind
    {
        let placed = paint::placed(&items[i], node, vello::kurbo::Rect::new(0.0, 0.0, out.size.width as f64, out.size.height as f64));
        if let Some((first, last)) = text.baselines(&placed) {
            out.baselines = taffy::Baselines { first: Some(first as f32), last: Some(last as f32) };
        }
    }
    out
}

/// The baseline of item `a`, a box in a line of text, from the top of its
/// border box; None for its bottom edge. A picture's is its bottom; an
/// inline-block's that of its last line (if its content isn't clipped);
/// an inline flex or grid box's that of its first.
fn baseline(b: &Builder, text: &mut Text, a: usize) -> Result<Option<f32>, String> {
    let item = &b.items[a];
    if !matches!(item.kind, Kind::Box) {
        return Ok(None);
    }
    let s = &item.style;
    let last = !matches!(s.display, Show::Flex | Show::Grid);
    let clipped = ["overflow", "overflowX", "overflowY"].iter().any(|k| s.get(k).is_some_and(|v| v != "visible"));
    if last && clipped {
        return Ok(None);
    }
    find_baseline(b, text, a, last).map(|y| y.map(|y| y as f32))
}

/// The first or last baseline of what item `i` holds, from the top of its
/// border box. A table's is its first row's.
fn find_baseline(b: &Builder, text: &mut Text, i: usize, last: bool) -> Result<Option<f64>, String> {
    fn find(b: &Builder, text: &mut Text, i: usize, last: bool) -> Result<Option<f64>, String> {
        let item = &b.items[i];
        if b.tables.iter().any(|t| t.item == i) {
            return table::baseline(b, text, i);
        }
        if let Kind::Text(node, ..) = &item.kind {
            let l = b.taffy.layout(item.node).map_err(|e| e.to_string())?;
            let placed = paint::placed(item, node, vello::kurbo::Rect::new(0.0, 0.0, l.size.width as f64, l.size.height as f64));
            return Ok(text.baselines(&placed).map(|(first, end)| if last { end } else { first }));
        }
        let mut kids: Vec<usize> = item.children.iter().copied().filter(|&c| b.items[c].cb.is_none()).collect();
        if last {
            kids.reverse();
        }
        for c in kids {
            if let Some(y) = find(b, text, c, last)? {
                let at = b.taffy.layout(b.items[c].node).map_err(|e| e.to_string())?.location;
                return Ok(Some(at.y as f64 + y));
            }
        }
        Ok(None)
    }
    find(b, text, i, last)
}

/// The first baseline of what a table cell holds, from its top.
fn first_baseline(b: &Builder, text: &mut Text, i: usize) -> Result<Option<f64>, String> {
    find_baseline(b, text, i, false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vello::kurbo::Affine;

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
    fn styles_kept_from_the_frame_before_change_nothing() {
        // Frames in a row: each lowered after the one before (styles kept
        // from it where nothing they come from changed) must come out as
        // it does alone.
        let frames = [
            r##"[{"t":"div","s":{"color":"red","fontSize":20,"opacity":0.5,"--w":"10px"},"c":[{"t":"span","s":{"marginLeft":3},"c":["Hi"]},{"t":"div","s":{"width":"2em","height":"var(--w)","background":"currentcolor"}}]}]"##,
            // The parent moves and fades: its children are as they were.
            r##"[{"t":"div","s":{"color":"red","fontSize":20,"opacity":0.7,"transform":"translateX(4px)","--w":"10px"},"c":[{"t":"span","s":{"marginLeft":3},"c":["Hi"]},{"t":"div","s":{"width":"2em","height":"var(--w)","background":"currentcolor"}}]}]"##,
            // What they inherit changes: color, size, a custom property.
            r##"[{"t":"div","s":{"color":"blue","fontSize":30,"opacity":0.7,"--w":"20px"},"c":[{"t":"span","s":{"marginLeft":3},"c":["Hi"]},{"t":"div","s":{"width":"2em","height":"var(--w)","background":"currentcolor"}}]}]"##,
            // An element put before them: each is a place further on.
            r##"[{"t":"div","s":{"color":"blue","fontSize":30,"--w":"20px"},"c":[{"t":"div","s":{"width":5,"height":5,"background":"green"}},{"t":"span","s":{"marginLeft":3},"c":["Hi"]},{"t":"div","s":{"width":"2em","height":"var(--w)","background":"currentcolor"}}]}]"##,
            // A flex box: its children are blockified; `initial` and `inherit`.
            r##"[{"t":"div","s":{"display":"flex","color":"blue","fontSize":30},"c":[{"t":"span","s":{"color":"initial"},"c":["A"]},{"t":"span","s":{"fontSize":"inherit"},"c":["B"]}]}]"##,
            r##"[{"t":"div","s":{"display":"block","color":"blue","fontSize":30},"c":[{"t":"span","s":{"color":"initial"},"c":["A"]},{"t":"span","s":{"fontSize":"inherit"},"c":["B"]}]}]"##,
            // A <style> element: its rules, then others.
            r##"[{"t":"style","c":["p { color: green; --w: 3px }"]},{"t":"p","c":[{"t":"span","s":{"width":"var(--w)"},"c":["C"]}]}]"##,
            r##"[{"t":"style","c":["p { color: purple; --w: 4px }"]},{"t":"p","c":[{"t":"span","s":{"width":"var(--w)"},"c":["C"]}]}]"##,
        ];
        let forget = || MEMO.with(|m| *m.borrow_mut() = Memo::default());
        for i in 0..frames.len() {
            forget();
            let alone = format!("{:?}", lowered(frames[i]));
            for before in 0..frames.len() {
                forget();
                lowered(frames[before]);
                assert_eq!(format!("{:?}", lowered(frames[i])), alone, "frame {i} after frame {before}");
            }
        }
    }

    #[test]
    fn linked_and_imported_sheets_are_read() {
        // A <link rel="stylesheet"> and a <style>'s @import bring in the
        // sheet they name, here a file in public/; one that can't be had
        // stops the frame.
        let public = std::env::temp_dir().join(format!("ngm-linked-{}", std::process::id()));
        std::fs::create_dir_all(&public).unwrap();
        std::fs::write(public.join("a.css"), "div { width: 40px; height: 30px; background: #ff0000 }").unwrap();
        let assets = Assets::new(public.clone());
        let lowered = |json: &str| {
            MEMO.with(|m| *m.borrow_mut() = Memo::default());
            lower(&dom(json), &mut Text::default(), &assets, &Styles::default(), 400.0, 200.0).map(|nodes| format!("{nodes:?}"))
        };
        let styled = lowered(r##"[{"t":"style","c":["div { width: 40px; height: 30px; background: #ff0000 }"]},{"t":"div"}]"##).unwrap();
        let plain = lowered(r##"[{"t":"div"}]"##).unwrap();
        assert_ne!(styled, plain);
        for sheet in [
            r##"{"t":"link","a":{"rel":"stylesheet","href":"/a.css"}}"##,
            r##"{"t":"link","a":{"rel":"preload StyleSheet","href":"ngm-static:a.css","media":"screen"}}"##,
            r##"{"t":"style","c":["@import url(/a.css);"]}"##,
            r##"{"t":"style","c":["@import '/a.css' (min-width: 100px);"]}"##,
        ] {
            assert_eq!(lowered(&format!(r##"[{sheet},{{"t":"div"}}]"##)).unwrap(), styled, "{sheet}");
        }
        for none in [
            r##"{"t":"link","a":{"rel":"alternate stylesheet","href":"/a.css"}}"##,
            r##"{"t":"link","a":{"rel":"stylesheet","href":"/a.css","disabled":true}}"##,
            r##"{"t":"link","a":{"rel":"stylesheet","href":"/a.css","media":"print"}}"##,
            r##"{"t":"link","a":{"rel":"icon","href":"/a.css"}}"##,
            r##"{"t":"link","a":{"rel":"stylesheet"}}"##,
        ] {
            assert_eq!(lowered(&format!(r##"[{none},{{"t":"div"}}]"##)).unwrap(), plain, "{none}");
        }
        let error = lowered(r##"[{"t":"link","a":{"rel":"stylesheet","href":"/b.css"}},{"t":"div"}]"##).unwrap_err();
        assert!(error.contains("style sheet /b.css") && error.contains("no such file"), "{error}");
        std::fs::remove_dir_all(&public).ok();
    }

    #[test]
    fn an_svgs_own_style_is_put_on_its_box_once() {
        // Groups faded, with effects, turned, clipping.
        fn count(nodes: &[Node], out: &mut [usize; 4]) {
            for n in nodes {
                let Node::Group(g) = n else { continue };
                out[0] += (g.opacity < 1.0) as usize;
                out[1] += !g.effects.is_empty() as usize;
                out[2] += g.matrix.is_some_and(|m| m[1].abs() > 1e-9) as usize;
                out[3] += g.clip.is_some() as usize;
                count(&g.children, out);
            }
        }
        let of = |style: &str| {
            let mut out = [0; 4];
            count(&lowered(&format!(r##"[{{"t":"svg","a":{{"width":100,"height":100}},"s":{{{style}}},"c":[{{"t":"rect","a":{{"x":-20,"width":50,"height":50,"fill":"red"}}}}]}}]"##)), &mut out);
            out
        };
        // Once each, by the page: opacity 0.5 isn't 0.25, 20deg isn't 40.
        assert_eq!(of(r#""opacity":0.5,"transform":"rotate(20deg)","filter":"blur(2px)""#), [1, 1, 1, 1]);
        // A viewport clips unless its overflow is visible.
        assert_eq!(of(r#""width":100"#), [0, 0, 0, 1]);
        assert_eq!(of(r#""overflow":"visible""#), [0, 0, 0, 0]);
    }

    #[test]
    fn svg_attributes_as_svg_writes_them() {
        // `stroke-width` and `flood-opacity`, as React passes them on, are
        // `strokeWidth` and `floodOpacity`; data- attributes stay.
        fn find(nodes: &[Node], out: &mut Vec<(f64, usize)>) {
            for n in nodes {
                match n {
                    Node::Group(g) => {
                        out.extend(g.effects.iter().map(|_| (-1.0, 0)));
                        find(&g.children, out)
                    }
                    Node::Path { style, .. } => out.push((style.stroke_width, 0)),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        find(&lowered(r##"[{"t":"svg","a":{"width":100,"height":100},"c":[{"t":"filter","a":{"id":"f","color-interpolation-filters":"sRGB"},"c":[{"t":"feFlood","a":{"flood-opacity":0}},{"t":"feMerge","c":[{"t":"feMergeNode"},{"t":"feMergeNode","a":{"in":"SourceGraphic"}}]}]},{"t":"line","a":{"x2":50,"stroke":"red","stroke-width":7,"data-x-y":1}},{"t":"rect","a":{"width":5,"height":5,"filter":"url(#f)"}}]}]"##), &mut out);
        // The line's stroke; the rect left as it is by a transparent flood under it.
        assert_eq!(out.iter().filter(|(w, _)| *w == 7.0).count(), 1, "{out:?}");
        assert!(!out.iter().any(|(w, _)| *w < 0.0), "{out:?}");
    }

    #[test]
    fn round_box_shadows_are_worked_out_where_drawn() {
        fn shadows(nodes: &[Node], out: &mut Vec<(f64, f64, f64, f64, f64)>, effects: &mut usize) {
            for n in nodes {
                match n {
                    Node::Group(g) => {
                        *effects += g.effects.len();
                        shadows(&g.children, out, effects);
                    }
                    Node::Rect { x, y, radius, style, .. } if style.blur > 0.0 => out.push((*x, *y, *radius, style.blur, style.opacity)),
                    _ => {}
                }
            }
        }
        let run = |radius: &str| {
            let nodes = lowered(&format!(r##"[{{"t":"div","s":{{"position":"absolute","left":40,"top":30,"width":100,"height":50,"borderRadius":"{radius}","background":"#fff","boxShadow":"4px 6px 20px 2px #00000080"}}}}]"##));
            let (mut out, mut effects) = (Vec::new(), 0);
            shadows(&nodes, &mut out, &mut effects);
            (out, effects)
        };
        // One radius: a blurred rect (blur / 2 a standard deviation),
        // grown by the spread and moved by the offset, in the box's own
        // space; no effect layer.
        let (out, effects) = run("10px");
        assert_eq!(effects, 0);
        assert_eq!(out, vec![(-2.0 + 4.0, -2.0 + 6.0, 12.0, 10.0, 1.0)]);
        // Corners of different radii are still blurred in a layer.
        let (out, effects) = run("10px 0 10px 0");
        assert!(out.is_empty());
        assert_eq!(effects, 1);
    }

    #[test]
    fn what_ngm_cant_draw_stops_the_frame() {
        let lower = |json: &str| {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(json), &mut text, &assets, &Styles::default(), 400.0, 200.0).map(|_| ())
        };
        // The example in the guide, the README and the skill.
        let err = lower(r##"[{"t":"div","a":{"className":"card"},"s":{"display":"grid","gridTemplateColumns":"subgrid"}}]"##).unwrap_err();
        assert_eq!(err, "ngm can't do `grid-template-columns: subgrid` yet, on <div class=\"card\">");
        let err = lower(r##"[{"t":"div","a":{"className":"card"},"s":{"columnCount":"2","columnSpan":"all"}}]"##).unwrap_err();
        assert_eq!(err, "ngm can't do `column-span: all` yet, on <div class=\"card\">");
        let nested = r##"[{"t":"div","s":{"columnCount":"2"},"c":[{"t":"div","a":{"className":"inner"},"s":{"columns":"2"}}]}]"##;
        assert!(lower(nested).unwrap_err().contains("columns in columns"));
        assert!(lower(r##"[{"t":"div","s":{"font":"menu"}}]"##).unwrap_err().contains("`font: menu`"));
        // Not shown, not drawn wrong.
        assert!(lower(r##"[{"t":"div","s":{"display":"none","float":"left"}}]"##).is_ok());
        // 3D comes out flat, as Chromium has it, or in perspective; what
        // passes behind the viewer stops.
        assert!(lower(r##"[{"t":"div","s":{"transform":"rotateY(60deg) rotateX(20deg)"}}]"##).is_ok());
        assert!(lower(r##"[{"t":"div","s":{"width":50,"height":50,"transform":"perspective(500px) rotateY(30deg)"}}]"##).is_ok());
        let under = |t: &str| lower(&format!(r##"[{{"t":"div","s":{{"perspective":"100px"}},"c":[{{"t":"div","s":{{"width":300,"height":50,"background":"red","transform":"{t}"}}}}]}}]"##));
        assert!(under("rotate(30deg) scale(2)").is_ok());
        assert!(under("rotateY(30deg)").is_ok());
        assert!(under("rotateY(80deg)").unwrap_err().contains("passes behind the viewer"));
        // What Chromium drops (misspelled, a function it doesn't know)
        // is dropped, never an error.
        for (k, v) in [("transform", "wobble(2)"), ("display", "flexx"), ("float", "lefft"), ("textDecorationColor", "redd"), ("animation", "spin 1s 2s 3s")] {
            assert!(lower(&format!(r##"[{{"t":"div","s":{{"{k}":"{v}"}}}}]"##)).is_ok(), "{k}: {v}");
        }
        assert!(lower(r##"[{"t":"div","s":{"transform":"ROTATE(10deg)scale(2)"}}]"##).is_ok());
        // Elements Chromium draws with the system's look stop; styled, or
        // not shown, they don't.
        let el = |json: &str| lower(json);
        assert!(el(r##"[{"t":"button","c":["Go"]}]"##).unwrap_err().contains("<button>"));
        assert!(el(r##"[{"t":"button","s":{"background":"#222","color":"white"},"c":["Go"]}]"##).is_ok());
        assert!(el(r##"[{"t":"button","s":{"appearance":"none"},"c":["Go"]}]"##).is_ok());
        assert!(el(r##"[{"t":"input"}]"##).unwrap_err().contains("form controls"));
        assert!(el(r##"[{"t":"input","a":{"type":"hidden"}}]"##).is_ok());
        assert!(el(r##"[{"t":"div","a":{"hidden":true},"c":[{"t":"input"}]}]"##).is_ok());
        assert!(el(r##"[{"t":"dialog","c":["x"]}]"##).is_ok());
        assert!(el(r##"[{"t":"dialog","a":{"open":true},"c":["x"]}]"##).is_err());
        assert!(el(r##"[{"t":"video","a":{"controls":true}}]"##).unwrap_err().contains("controls"));
        assert!(el(r##"[{"t":"ul","c":[{"t":"li","c":["one"]}]}]"##).is_ok());
        assert!(el(r##"[{"t":"a","c":["no href: plain text"]}]"##).is_ok());
        // What it takes and ngm can't read stops.
        assert!(lower(r##"[{"t":"div","s":{"transform":"matrix(calc(1), 0, 0, 1, 0, 0)"}}]"##).unwrap_err().starts_with("ngm can't read `transform: matrix(calc(1)"));
        assert!(lower(r##"[{"t":"div","s":{"textDecoration":"underline wavy red 3px","textUnderlineOffset":"4px"}}]"##).is_ok());
        let e = lower(r##"[{"t":"div","s":{"textDecoration":"spelling-error"}}]"##).unwrap_err();
        assert!(e.contains("text-decoration-line"), "{e}");
        let e = lower(r##"[{"t":"div","s":{"textDecoration":"underline","textUnderlinePosition":"under"}}]"##).unwrap_err();
        assert!(e.contains("text-underline-position"), "{e}");
        assert!(lower(r##"[{"t":"div","s":{"float":"none","cursor":"pointer","transition":"all 1s"}}]"##).is_ok());
        // Least and greatest sizes are lengths in Taffy; sizes take the
        // keywords.
        let e = lower(r##"[{"t":"div","s":{"minHeight":"min-content"}}]"##).unwrap_err();
        assert!(e.contains("min-height: min-content"), "{e}");
        assert!(lower(r##"[{"t":"div","s":{"width":"fit-content","height":"max-content","wordBreak":"break-all","textWrap":"balance","textIndent":"2em hanging"}}]"##).is_ok());
        assert!(lower(r##"[{"t":"div","s":{"wordSpacing":"10%"},"c":["x"]}]"##).unwrap_err().contains("word-spacing"));
        // Grids Taffy can't lay out.
        let e = lower(r##"[{"t":"div","s":{"display":"grid","gridTemplateColumns":"subgrid"}}]"##).unwrap_err();
        assert!(e.contains("grid-template-columns: subgrid"), "{e}");
        assert!(lower(r##"[{"t":"div","s":{"display":"grid","gridTemplateColumns":"[a] repeat(auto-fill, minmax(10px, 1fr)) [b]","gridColumn":"a / span 2"}}]"##).is_ok());
    }

    #[test]
    fn order_lays_out_and_paints_items() {
        // Positioned items too are painted in order: the first goes over
        // the second, which it follows.
        let nodes = lowered(r##"[{"t":"div","s":{"display":"flex"},"c":[
            {"t":"div","s":{"order":1,"width":10,"height":10,"background":"#ff0000","position":"relative"}},
            {"t":"div","s":{"width":20,"height":10,"marginRight":-10,"background":"#00ff00","position":"relative"}}]}]"##);
        let r = rects(&nodes);
        assert_eq!(r.iter().map(|(c, x, _)| (c.as_str(), *x)).collect::<Vec<_>>(), [("#00ff00ff", 0.0), ("#ff0000ff", 10.0)], "{r:?}");
    }

    #[test]
    fn boxes_in_perspective() {
        // A box turned under its parent's perspective is drawn flat, in a
        // group that projects it; its opacity goes with the projection.
        let nodes = lowered(r##"[{"t":"div","s":{"perspective":"500px","width":200,"height":100},"c":[
            {"t":"div","s":{"width":200,"height":100,"background":"#f00","opacity":0.5,"transform":"rotateY(40deg)"}}]}]"##);
        fn find(nodes: &[Node]) -> Option<&display::Group> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) if g.project.is_some() => Some(g),
                Node::Group(g) => find(&g.children),
                _ => None,
            })
        }
        let g = find(&nodes).expect("a group in perspective");
        assert_eq!(g.opacity, 0.5);
        let h = g.project.unwrap();
        // The middle stays where it was; the near edge grows.
        let at = |x: f64, y: f64| {
            let w = h[6] * x + h[7] * y + h[8];
            ((h[0] * x + h[1] * y + h[2]) / w, (h[3] * x + h[4] * y + h[5]) / w)
        };
        let (cx, cy) = at(100.0, 50.0);
        assert!((cx - 100.0).abs() < 1e-6 && (cy - 50.0).abs() < 1e-6, "{cx} {cy}");
        let (_, top_left) = at(0.0, 0.0);
        let (_, top_right) = at(200.0, 0.0);
        assert!(top_left < -0.5 && top_right > 0.5, "{top_left} {top_right}");
    }

    #[test]
    fn boxes_in_one_3d_space() {
        // preserve-3d: the nearer box is drawn last whatever the document
        // says; a back turned to the viewer and hidden isn't drawn.
        let nodes = lowered(r##"[{"t":"div","s":{"perspective":"800px"},"c":[{"t":"div","s":{"position":"relative","width":100,"height":100,"transformStyle":"preserve-3d","transform":"rotateY(20deg)"},"c":[
            {"t":"div","s":{"position":"absolute","inset":0,"background":"#ff0000","transform":"translateZ(40px)"}},
            {"t":"div","s":{"position":"absolute","inset":0,"background":"#0000ff","transform":"translateZ(-40px)"}},
            {"t":"div","s":{"position":"absolute","inset":0,"background":"#00ff00","backfaceVisibility":"hidden","transform":"rotateY(180deg)"}}]}]}]"##);
        let colors: Vec<String> = rects(&nodes).into_iter().map(|r| r.0).collect();
        assert_eq!(colors, ["#0000ffff", "#ff0000ff"]);
        // Boxes that cut through each other stop.
        let lower = |json: &str| {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(json), &mut text, &assets, &Styles::default(), 400.0, 200.0).map(|_| ())
        };
        let e = lower(r##"[{"t":"div","s":{"position":"relative","width":100,"height":100,"transformStyle":"preserve-3d"},"c":[
            {"t":"div","s":{"position":"absolute","inset":0,"background":"red","transform":"rotateY(30deg)"}},
            {"t":"div","s":{"position":"absolute","inset":0,"background":"blue","transform":"rotateY(-30deg)"}}]}]"##).unwrap_err();
        assert!(e.contains("cut through each other"), "{e}");
    }

    #[test]
    fn svg_files_as_backgrounds() {
        fn circles(nodes: &[Node], clipped: bool, out: &mut Vec<bool>) {
            for n in nodes {
                match n {
                    Node::Group(g) => circles(&g.children, clipped || g.clip.as_ref().is_some_and(|c| c.width < 30.0), out),
                    Node::Path { .. } => out.push(clipped),
                    _ => {}
                }
            }
        }
        let tiles = |circle: &str| {
            let svg = format!("<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'>{circle}</svg>").replace('<', "%3C").replace('>', "%3E");
            let nodes = lowered(&format!(r##"[{{"t":"div","s":{{"width":40,"height":20,"backgroundImage":"url(\"data:image/svg+xml,{svg}\")"}}}}]"##));
            let mut out = Vec::new();
            circles(&nodes, false, &mut out);
            out
        };
        // Four by two copies; cut to their tiles only when the drawing
        // reaches out of them.
        assert_eq!(tiles("<circle cx='5' cy='5' r='3'/>"), vec![false; 8]);
        assert_eq!(tiles("<circle cx='0' cy='0' r='3'/>"), vec![true; 8]);
    }

    #[test]
    fn list_markers() {
        // The text drawn, in order, and the shapes (D disc, C circle, S square).
        let all = |json: &str| {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(json), &mut text, &assets, &Styles::default(), 400.0, 300.0).map(|nodes| {
                fn walk(nodes: &[Node], out: &mut Vec<String>) {
                    for n in nodes {
                        match n {
                            Node::Group(g) => walk(&g.children, out),
                            Node::Text(t) => out.push(t.runs().iter().map(|r| r.text.replace('\u{FFFC}', "")).collect()),
                            Node::Circle { style, .. } => out.push(if style.fill.is_some() { "D" } else { "C" }.into()),
                            Node::Rect { width, .. } if *width < 20.0 => out.push("S".into()),
                            _ => {}
                        }
                    }
                }
                let mut out = Vec::new();
                walk(&nodes, &mut out);
                out.join("|")
            })
        };
        let li = |t: &str| format!(r##"{{"t":"li","c":["{t}"]}}"##);
        let ol = |a: &str, items: &[String]| format!(r##"[{{"t":"ol","a":{{{a}}},"c":[{}]}}]"##, items.join(","));
        // Numbered from `start`, `value` setting one and those after.
        let valued = r##"{"t":"li","a":{"value":"10"},"c":["b"]}"##.to_string();
        assert_eq!(all(&ol(r#""start":"3""#, &[li("a"), valued, li("c")])).unwrap(), "a|3. |b|10. |c|11. ");
        // Reversed: down from as many as there are.
        assert_eq!(all(&ol(r#""reversed":true"#, &[li("a"), li("b"), li("c")])).unwrap(), "a|3. |b|2. |c|1. ");
        // Inside, the number is text in the line; white space after it
        // goes, as at the line's start.
        assert_eq!(all(r##"[{"t":"ol","s":{"listStylePosition":"inside"},"c":[{"t":"li","c":[" a"]}]}]"##).unwrap(), "1. a");
        // Discs, then circles and squares in lists in lists.
        let nested = r##"[{"t":"ul","c":[{"t":"li","c":["a",{"t":"ul","c":[{"t":"li","c":["b",{"t":"ol","c":[{"t":"li","c":["c",{"t":"ul","c":[{"t":"li","c":["d"]}]}]}]}]}]}]}]}]"##;
        assert_eq!(all(nested).unwrap(), "a|D|b|C|c|1. |d|S");
        // An item with nothing in it still has its marker; one that
        // starts with a block has it on the block's first line.
        assert_eq!(all(&ol("", &[r#"{"t":"li"}"#.to_string(), li("b")])).unwrap(), "|1. |b|2. ");
        assert_eq!(all(&ol("", &[r##"{"t":"li","c":[{"t":"p","c":["p"]},"q"]}"##.to_string()])).unwrap(), "p|1. |q");
        // ::marker's content and the `type` attribute.
        let sheet = r##"{"t":"style","c":["li::marker{content:'> ';color:red}"]}"##;
        assert_eq!(all(&format!(r##"[{sheet},{{"t":"ul","c":[{}]}}]"##, li("a"))).unwrap(), "a|> ");
        assert_eq!(all(&ol(r#""type":"I","start":"4""#, &[li("a")])).unwrap(), "a|IV. ");
        // What ngm can't draw stops.
        let styled = |s: &str| all(&format!(r##"[{{"t":"ul","s":{{{s}}},"c":[{}]}}]"##, li("a")));
        assert!(styled(r#""listStyleImage":"url(x.png)""#).unwrap_err().contains("list-style-image"));
        let chinese = format!(r##"[{{"t":"ol","a":{{"start":"10"}},"s":{{"listStyleType":"simp-chinese-informal"}},"c":[{}]}}]"##, li("a"));
        assert_eq!(all(&chinese).unwrap(), "a|十、");
        assert!(styled(r#""listStyleType":"disclosure-open""#).unwrap_err().contains("disclosure-open"));
        assert!(styled(r#""listStyleType":"none","listStyleImage":"none""#).is_ok());
        assert!(styled(r#""counterReset":"list-item 3""#).unwrap_err().contains("counter-reset"));
        assert!(styled(r#""counterReset":"section 3","counterIncrement":"list-item 2 3""#).is_ok());
        let flex_first = r##"[{"t":"ul","c":[{"t":"li","c":[{"t":"div","s":{"display":"flex"},"c":["x"]}]}]}]"##;
        assert!(all(flex_first).unwrap_err().contains("beside"));
        assert!(all(flex_first.replace("\"ul\"", "\"ul\",\"s\":{\"listStyle\":\"none\"}").as_str()).is_ok());
        let hidden = r##"{"t":"li","s":{"display":"none"},"c":["x"]}"##.to_string();
        assert!(all(&ol(r#""reversed":true"#, &[li("a"), hidden])).unwrap_err().contains("reversed list"));
    }

    #[test]
    fn first_letters() {
        let spans = |css: &str, body: &str| -> Result<String, String> {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            let json = format!(r##"[{{"t":"style","c":["{css}"]}},{body}]"##);
            lower(&dom(&json), &mut text, &assets, &Styles::default(), 400.0, 200.0).map(|nodes| {
                fn walk(nodes: &[Node], out: &mut Vec<String>) {
                    for n in nodes {
                        match n {
                            Node::Group(g) => walk(&g.children, out),
                            // Each span, red ones marked.
                            Node::Text(t) => out.extend(t.spans.iter().map(|s| if s.color.as_deref() == Some("#ff0000ff") { format!("[{}]", s.text) } else { s.text.clone() })),
                            _ => {}
                        }
                    }
                }
                let mut out = Vec::new();
                walk(&nodes, &mut out);
                out.join("|")
            })
        };
        let red = "p::first-letter, div::first-letter, li::first-letter{color:red}";
        // With the punctuation around it (the spaces before it collapse).
        assert_eq!(spans(red, r##"{"t":"p","c":[" \u201cHi.\u201d there"]}"##).unwrap(), "[\u{201c}H]|i.\u{201d} there");
        // Through a span, into the first block (not the second), in what ::before adds.
        assert_eq!(spans(".o::first-letter{color:red}", r##"{"t":"div","a":{"className":"o"},"c":[{"t":"p","c":[{"t":"b","c":["ab"]}]},{"t":"p","c":["cd"]}]}"##).unwrap(), "[a]|b|cd");
        assert_eq!(spans(&format!("{red} p::before{{content:'xy'}}"), r##"{"t":"p","c":["z"]}"##).unwrap(), "[x]|y|z");
        // None in a flex box, after an inline-block or a line break, or
        // past text before a block.
        assert_eq!(spans(red, r##"{"t":"div","s":{"display":"flex"},"c":["ab"]}"##).unwrap(), "ab");
        assert!(!spans(red, r##"{"t":"p","c":[{"t":"span","s":{"display":"inline-block"},"c":["x"]},"ab"]}"##).unwrap().contains('['));
        assert!(!spans(red, r##"{"t":"p","c":[{"t":"br"},"ab"]}"##).unwrap().contains('['));
        assert_eq!(spans(".o::first-letter{color:red}", r##"{"t":"div","a":{"className":"o"},"c":[" ",{"t":"span"}," ",{"t":"p","c":["b"]}]}"##).unwrap(), "b");
        // Each list item's (after its marker).
        assert_eq!(spans(red, r##"{"t":"ul","c":[{"t":"li","c":["ab"]},{"t":"li","c":["cd"]}]}"##).unwrap(), "\u{fffc}|[a]|b|\u{fffc}|[c]|d");
        // What Chromium passes over there, and what stops.
        assert_eq!(spans("p::first-letter{color:red;display:block;position:absolute}", r##"{"t":"p","c":["ab"]}"##).unwrap(), "[a]|b");
        // A floated one is a box beside the text (a drop cap), painted
        // after the flow.
        assert_eq!(spans("p::first-letter{float:left;color:red}", r##"{"t":"p","c":["ab"]}"##).unwrap(), "b|[a]");
    }

    #[test]
    fn generated_content() {
        let all = |json: &str| {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(json), &mut text, &assets, &Styles::default(), 400.0, 200.0).map(|nodes| {
                fn walk(nodes: &[Node], out: &mut Vec<String>) {
                    for n in nodes {
                        match n {
                            Node::Group(g) => walk(&g.children, out),
                            Node::Text(t) => out.push(t.runs().iter().map(|r| r.text.as_str()).collect()),
                            _ => {}
                        }
                    }
                }
                let mut out = Vec::new();
                walk(&nodes, &mut out);
                out.join("|")
            })
        };
        let sheet = |css: &str, body: &str| format!(r##"[{{"t":"style","c":["{css}"]}},{body}]"##);
        let el = r##"{"t":"div","a":{"className":"a","data-n":"7"},"c":["mid"]}"##;
        assert_eq!(all(&sheet(".a::before{content:'<' attr(data-n)} .a::after{content:'>'}", el)).unwrap(), "<7mid>");
        assert_eq!(all(&sheet(".a::before{content:'x'} .a::before{content:none} .a::after{content:'y';display:none}", el)).unwrap(), "mid");
        // A <q> is quoted, nested ones with single marks.
        assert_eq!(all(r##"[{"t":"q","c":["a ",{"t":"q","c":["b"]}," c"]}]"##).unwrap(), "\u{201c}a \u{2018}b\u{2019} c\u{201d}");
        // A block ::before is a box of its own, before the text.
        assert_eq!(all(&sheet(".a::before{content:'top';display:block}", el)).unwrap(), "top|mid");
        // Counters: a name in no scope is 0; reset, incremented, set; in
        // their scopes; display: none counts nothing.
        assert_eq!(all(&sheet(".a::before{content:counter(x)}", el)).unwrap(), "0mid");
        let list = r##"{"t":"div","a":{"className":"l"},"c":[{"t":"p","c":["a"]},{"t":"p","a":{"className":"no"},"c":["b"]},{"t":"p","c":["c"]},{"t":"p","a":{"className":"set"},"c":["d"]}]}"##;
        let css = ".l{counter-reset:n 4} .l p::before{counter-increment:n 2;content:counter(n, upper-roman) ' '} .no{display:none} .set{counter-set:n 40}";
        assert_eq!(all(&sheet(css, list)).unwrap(), "VI a|VIII c|XLII d");
        let nested = r##"{"t":"ol","c":[{"t":"li","c":["a",{"t":"ol","c":[{"t":"li","c":["b"]}]}]},{"t":"li","c":["c"]}]}"##;
        let css = "li{list-style:none} li::before{content:counters(list-item, '.') ' '}";
        assert_eq!(all(&sheet(css, nested)).unwrap(), "1 a|1.1 b|2 c");
        // Each ::before with none in scope makes its own.
        let loose = r##"{"t":"div","c":[{"t":"p","c":["a"]},{"t":"p","c":["b"]}]}"##;
        assert_eq!(all(&sheet("p::before{counter-increment:k;content:counter(k)}", loose)).unwrap(), "1a|1b");
        // What ngm can't draw stops.
        assert_eq!(all(&sheet(".a::before{content:counter(x, cjk-heavenly-stem)}", el)).unwrap(), "〇mid");
        assert_eq!(all(&sheet(".a::before{content:counter(x, no-such-style)}", el)).unwrap(), "0mid");
        assert!(all(&sheet("@counter-style thumbs{system:cyclic;symbols:'+'} .a::before{content:counter(x, thumbs)}", el)).unwrap_err().contains("@counter-style"));
        assert!(all(&sheet(".a{counter-reset:var(--n)} .a::before{content:counter(x)}", el)).unwrap_err().contains("var(--n)"));
        assert!(all(&sheet(".a::first-line{color:red}", el)).unwrap_err().contains("::first-line"));
        assert!(all(&sheet(".a::before{content:'';float:left}", el)).is_ok());
        // ...but not what isn't a box.
        assert!(all(&sheet(".a::before{content:none;float:left}", el)).is_ok());
    }

    #[test]
    fn text_takes_the_opacity_of_inline_elements_only() {
        // A box's own opacity is its group's; its text isn't faded again.
        fn colors(nodes: &[Node], out: &mut Vec<String>) {
            for n in nodes {
                match n {
                    Node::Group(g) => colors(&g.children, out),
                    Node::Text(t) => out.extend(t.runs().iter().filter_map(|r| r.color.clone())),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        colors(&lowered(r##"[{"t":"div","s":{"opacity":0.5,"color":"#000"},"c":["a ",{"t":"span","s":{"opacity":0.5},"c":["b ",{"t":"b","s":{"opacity":0.5},"c":["c"]}]}]}]"##), &mut out);
        assert_eq!(out, ["#000000ff", "#00000080", "#00000040"]);
    }

    #[test]
    fn text_indent_is_of_the_first_line() {
        // An element's first line only: not the text after a block in it,
        // which is a line of its own; but each of a flex box's runs, and a
        // block inside that takes it on.
        fn indents(nodes: &[Node], out: &mut Vec<(String, Option<f32>)>) {
            for n in nodes {
                match n {
                    Node::Group(g) => indents(&g.children, out),
                    Node::Text(t) => out.push((t.runs()[0].text.clone(), t.indent.map(|i| i.px))),
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        indents(&lowered(r##"[{"t":"div","s":{"textIndent":30},"c":["A",{"t":"div","c":["B"]},"C"]},
            {"t":"div","s":{"display":"flex","flexDirection":"column","textIndent":"2em","fontSize":10},"c":[{"t":"div","c":["D"]},"E"]},
            {"t":"div","s":{"textIndent":30},"c":[{"t":"span","s":{"position":"absolute"},"c":["F"]},"G"]}]"##), &mut out);
        out.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(out, [("A", Some(30.0)), ("B", Some(30.0)), ("C", None), ("D", Some(20.0)), ("E", Some(20.0)), ("F", Some(30.0)), ("G", Some(30.0))].map(|(t, i)| (t.to_string(), i)));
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
        let (out, ..) = spans(&[s("  a \n b "), s(" c  ")], &HashMap::new()).unwrap();
        let texts: Vec<&str> = out.iter().map(|s| s.text.as_str()).collect();
        assert_eq!(texts, ["a b ", "c"]);
    }

    #[test]
    fn text_wraps_around_floats() {
        // A float 100px wide and 50 tall, then text in 20px lines: the
        // three lines beside it start after it, the rest at the block's
        // edge. After text in its line, or in an inline element, a float
        // stops the frame.
        let mut text = Text::default();
        let assets = Assets::new(PathBuf::from("/nonexistent"));
        let words = "aaa bbb ccc ddd eee fff ggg hhh iii jjj kkk lll mmm nnn ooo ppp qqq rrr sss ttt uuu vvv www xxx yyy zzz";
        let page = |kids: &str| format!(r##"[{{"t":"div","s":{{"width":200,"fontFamily":"Helvetica","fontSize":16,"lineHeight":"20px"}},"c":[{kids}]}}]"##);
        let float = r##"{"t":"div","s":{"float":"left","width":100,"height":50}}"##;
        let nodes = lower(&dom(&page(&format!(r##"{float},"{words}""##))), &mut text, &assets, &Styles::default(), 400.0, 400.0).unwrap();
        fn find(nodes: &[Node]) -> Option<&TextNode> {
            nodes.iter().find_map(|n| match n {
                Node::Text(t) => Some(t),
                Node::Group(g) => find(&g.children),
                _ => None,
            })
        }
        let t = find(&nodes).expect("the text").clone();
        let mut starts: Vec<(usize, f64)> = Vec::new();
        for f in text.fragments(&t) {
            match starts.iter_mut().find(|(l, _)| *l == f.line) {
                Some((_, x)) => *x = x.min(f.x0),
                None => starts.push((f.line, f.x0)),
            }
        }
        assert!(starts.len() > 4, "{starts:?}");
        for (line, x) in starts {
            assert_eq!(x.round(), if line < 3 { 100.0 } else { 0.0 }, "line {line}");
        }
        let err = lower(&dom(&page(&format!(r##""Some text",{float}"##))), &mut text, &assets, &Styles::default(), 400.0, 400.0).unwrap_err();
        assert!(err.contains("after text in its line"), "{err}");
        let err = lower(&dom(&page(&format!(r##"{{"t":"span","c":[{float}]}},"text""##))), &mut text, &assets, &Styles::default(), 400.0, 400.0).unwrap_err();
        assert!(err.contains("inside an inline element"), "{err}");
    }

    #[test]
    fn backdrops_are_what_is_drawn_before_within_their_root() {
        // A bar, then a box with a backdrop filter, in a faded element:
        // that element is the backdrop root, so the backdrop is the bar
        // alone (not the page), brought into the box's units.
        let mut nodes = lowered(
            r##"[{"t":"div","s":{"position":"absolute","left":20,"top":20,"width":200,"height":100,"opacity":0.5},"c":[
                {"t":"div","s":{"position":"absolute","left":0,"top":0,"width":100,"height":100,"background":"#00f"}},
                {"t":"div","s":{"position":"absolute","left":30,"top":0,"width":100,"height":100,"backdropFilter":"blur(10px)"}}]}]"##,
        );
        let page = Node::Rect { x: 0.0, y: 0.0, width: 400.0, height: 200.0, radius: 0.0, radii: None, style: display::Style { fill: Some(display::Paint::Color("#fff".into())), stroke: None, stroke_width: 1.0, opacity: 1.0, cap: None, join: None, miter: None, dash: None, dash_offset: 0.0, even_odd: false, blur: 0.0 } };
        display::backdrops(&mut nodes, Some(page)).unwrap();
        fn marker(nodes: &[Node]) -> Option<&display::Group> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) if g.mirror.is_some() => Some(g),
                Node::Group(g) => marker(&g.children),
                _ => None,
            })
        }
        let m = marker(&nodes).expect("the backdrop");
        assert!(m.backdrop.is_empty() && matches!(m.effects[..], [display::Effect::Blur { .. }]));
        assert_eq!(m.mirror, Some([0.0, 0.0, 100.0, 100.0]));
        let under = group(&m.children[0]);
        // The box is 30px into the root: what is under it is moved back.
        assert_eq!(under.transform().as_coeffs()[4], -30.0);
        fn rects(nodes: &[Node], out: &mut Vec<f64>) {
            for n in nodes {
                match n {
                    Node::Rect { width, .. } => out.push(*width),
                    Node::Group(g) => rects(&g.children, out),
                    _ => {}
                }
            }
        }
        let mut drawn = Vec::new();
        rects(&under.children, &mut drawn);
        assert_eq!(drawn, [100.0], "the bar, and not the page");
    }

    #[test]
    fn background_layers_blend_among_themselves() {
        // The top layer blends with the one under it and the color, in a
        // group of their own: not with what is behind the box.
        let nodes = lowered(
            r##"[{"t":"div","s":{"width":20,"height":10,"backgroundColor":"#f80",
                 "backgroundImage":"linear-gradient(red, blue), linear-gradient(white, black)",
                 "backgroundBlendMode":"screen, normal"}}]"##,
        );
        fn find(nodes: &[Node]) -> Option<&display::Group> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) if g.isolate => Some(g),
                Node::Group(g) => find(&g.children),
                _ => None,
            })
        }
        let layers = find(&nodes).expect("an isolated group of the layers");
        // The color and the bottom gradient as they are, the top one blended.
        assert_eq!(layers.children.len(), 3);
        assert!(!matches!(&layers.children[1], Node::Group(g) if g.blend.is_some()));
        assert_eq!(group(&layers.children[2]).blend.as_deref(), Some("screen"));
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
    fn svg_filters_on_boxes() {
        use display::Effect;
        // Each group with effects: they, and whether in linear light; and
        // the clips there are.
        fn found(nodes: &[Node], out: &mut (Vec<(Vec<Effect>, bool)>, Vec<[f64; 4]>)) {
            for n in nodes {
                let Node::Group(g) = n else { continue };
                if !g.effects.is_empty() {
                    out.0.push((g.effects.clone(), g.linear));
                }
                if let Some(c) = &g.clip {
                    out.1.push([c.x, c.y, c.width, c.height]);
                }
                found(&g.children, out);
            }
        }
        let page = |svg: &str, primitives: &str, filter: &str| {
            let json = format!(
                r##"[{{"t":"svg","a":{{"width":0,"height":0}},"s":{{{svg}}},"c":[{{"t":"filter","a":{{"id":"f","y":"-20%","height":"140%"}},"c":[{primitives}]}}]}},
                     {{"t":"div","s":{{"width":100,"height":50,"background":"red","filter":"{filter}"}}}}]"##
            );
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(&json), &mut text, &assets, &Styles::default(), 400.0, 200.0).map(|nodes| {
                let mut out = (Vec::new(), Vec::new());
                found(&nodes, &mut out);
                out
            })
        };
        let blur = r#"{"t":"feGaussianBlur","a":{"stdDeviation":"0 6"}}"#;
        // A blur down the page only, in linear light, cut to the filter's
        // region about the border box.
        let (effects, clips) = page("", blur, "url(#f)").unwrap();
        assert!(matches!(&effects[..], [(e, true)] if matches!(&e[..], [Effect::BlurBy { x, y }] if *x == 0.0 && *y == 12.0)), "{effects:?}");
        assert!(clips.iter().any(|c| (c[0] + 10.0).abs() < 1e-6 && (c[1] + 10.0).abs() < 1e-6 && (c[2] - 120.0).abs() < 1e-6 && (c[3] - 70.0).abs() < 1e-6), "{clips:?}");
        // From an <svg> that isn't shown: applied, with no style, so in
        // sRGB; one that needs a style for its color isn't applied.
        let (effects, _) = page(r#""display":"none""#, blur, "url(#f)").unwrap();
        assert!(matches!(&effects[..], [(_, false)]), "{effects:?}");
        let shadow = r##"{"t":"feDropShadow","a":{"dx":3,"dy":4,"stdDeviation":2,"floodColor":"#ff0000"}}"##;
        assert_eq!(page("", shadow, "url(#f)").unwrap().0.len(), 1);
        assert!(page(r#""display":"none""#, shadow, "url(#f)").unwrap().0.is_empty());
        // Naming nothing: drawn as it is.
        assert!(page("", blur, "url(#nope)").unwrap().0.is_empty());
        // In a list: each on what the ones before made; after one that
        // left its work in linear light, the functions are in it too.
        let (effects, _) = page("", blur, "grayscale(1) url(#f) blur(2px)").unwrap();
        assert_eq!(effects.len(), 3, "{effects:?}");
        assert!(matches!(&effects[0], (e, true) if matches!(&e[..], [Effect::Blur { .. }])), "{effects:?}");
        assert!(matches!(&effects[1], (e, true) if matches!(&e[..], [Effect::BlurBy { .. }])), "{effects:?}");
        assert!(matches!(&effects[2], (e, false) if matches!(&e[..], [Effect::Color { .. }])), "{effects:?}");
        let (effects, _) = page("", blur, "url(#nope) blur(2px)").unwrap();
        assert!(matches!(&effects[..], [(e, false)] if matches!(&e[..], [Effect::Blur { .. }])), "{effects:?}");
        assert!(page("", blur, "url(other.svg#f)").unwrap_err().contains("another file"));
    }

    #[test]
    fn visibility_is_each_spans() {
        fn spans(nodes: &[Node], out: &mut Vec<(String, bool, String)>) {
            for n in nodes {
                match n {
                    Node::Group(g) => spans(&g.children, out),
                    Node::Text(t) => out.extend(t.spans.iter().map(|s| (s.text.clone(), s.hidden, s.color.clone().unwrap_or_default()))),
                    _ => {}
                }
            }
        }
        let of = |json: &str| {
            let mut out = Vec::new();
            spans(&lowered(json), &mut out);
            out
        };
        // A hidden word keeps its room and isn't drawn.
        let s = of(r##"[{"t":"div","s":{"color":"#ff0000"},"c":["a",{"t":"span","s":{"visibility":"hidden"},"c":["b"]}]}]"##);
        assert_eq!(s.len(), 2, "{s:?}");
        assert!(!s[0].1 && s[0].2.ends_with("ff") && s[1].1 && s[1].2.ends_with("00"), "{s:?}");
        // A visible one in a hidden block is.
        let s = of(r##"[{"t":"div","s":{"visibility":"hidden"},"c":["a",{"t":"span","s":{"visibility":"visible"},"c":["b"]}]}]"##);
        assert!(s.len() == 2 && s[0].1 && !s[1].1, "{s:?}");
        // All hidden: no text at all.
        assert!(of(r##"[{"t":"div","s":{"visibility":"hidden"},"c":["a",{"t":"span","c":["b"]}]}]"##).is_empty());
    }

    #[test]
    fn a_filtered_word_stays_in_its_line() {
        let nodes = lowered(r##"[{"t":"div","s":{"width":300,"fontSize":20},"c":["one ",{"t":"span","s":{"filter":"blur(2px)"},"c":["two"]}," three"]}]"##);
        let t = texts(&nodes);
        let two = t.iter().find(|t| t.0 == "two").unwrap_or_else(|| panic!("{t:?}"));
        // After "one", on the first line (as a block it was a line down).
        assert!(two.1 > 20.0 && two.2 < 10.0, "{t:?}");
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

    /// Every rect's top left in the page, in paint order, by color.
    fn rects(nodes: &[Node]) -> Vec<(String, f64, f64)> {
        fn walk(nodes: &[Node], m: Affine, out: &mut Vec<(String, f64, f64)>) {
            for n in nodes {
                match n {
                    Node::Group(g) => walk(&g.children, m * g.transform(), out),
                    Node::Rect { x, y, style, .. } => {
                        if let Some(display::Paint::Color(c)) = &style.fill {
                            let p = m * vello::kurbo::Point::new(*x, *y);
                            out.push((c.clone(), p.x, p.y));
                        }
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(nodes, Affine::IDENTITY, &mut out);
        out
    }

    #[test]
    fn containing_blocks() {
        // The blue box is placed in the positioned box, past the one
        // between; the red one has no insets across, so it stays where
        // the flow put it.
        let nodes = lowered(
            r##"[{"t":"div","s":{"position":"relative","marginLeft":10,"width":300,"height":150,"background":"#000"},
                 "c":[{"t":"div","s":{"marginLeft":20,"padding":5,"height":50,"background":"#111"},
                       "c":[{"t":"div","s":{"position":"absolute","right":0,"bottom":0,"width":"10%","height":10,"background":"#00f"}},
                            {"t":"div","s":{"position":"absolute","top":100,"width":10,"height":10,"background":"#f00"}}]}]},
                {"t":"div","s":{"transform":"translateX(50px)","marginTop":10},
                 "c":[{"t":"div","s":{"position":"fixed","left":0,"top":0,"width":5,"height":5,"background":"#0f0"}}]}]"##,
        );
        let r = rects(&nodes);
        let at = |c: &str| r.iter().find(|x| x.0 == c).map(|x| (x.1, x.2)).unwrap();
        assert_eq!(at("#0000ffff"), (10.0 + 300.0 - 30.0, 140.0));
        assert_eq!(at("#ff0000ff"), (10.0 + 20.0 + 5.0, 100.0));
        // Fixed in a transformed box: placed in it.
        assert_eq!(at("#00ff00ff"), (50.0, 160.0));
    }

    #[test]
    fn stacking_contexts() {
        // Green has z-index 2 inside a box that isn't a stacking context:
        // it goes over red (z-index 1) in the box after.
        let nodes = lowered(
            r##"[{"t":"div","s":{"position":"absolute","inset":0},
                 "c":[{"t":"div","s":{"position":"absolute","zIndex":2,"width":10,"height":10,"background":"#0f0"}}]},
                {"t":"div","s":{"position":"absolute","inset":0},
                 "c":[{"t":"div","s":{"position":"absolute","zIndex":1,"width":10,"height":10,"background":"#f00"}},
                      {"t":"div","s":{"position":"relative","zIndex":-1,"width":10,"height":10,"background":"#00f"}}]},
                {"t":"div","s":{"width":10,"height":10,"background":"#fff"}}]"##,
        );
        let order: Vec<String> = rects(&nodes).into_iter().map(|r| r.0).collect();
        assert_eq!(order, ["#0000ffff", "#ffffffff", "#ff0000ff", "#00ff00ff"]);
    }

    #[test]
    fn clips_apply_from_the_containing_block_up() {
        let nodes = lowered(
            r##"[{"t":"div","s":{"position":"relative"},
                 "c":[{"t":"div","s":{"overflow":"hidden","width":10,"height":10},
                       "c":[{"t":"div","s":{"position":"absolute","width":50,"height":50,"background":"#f00"}}]}]}]"##,
        );
        fn clipped(nodes: &[Node], inside: bool) -> Option<bool> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) => clipped(&g.children, inside || g.clip.is_some()),
                Node::Rect { .. } => Some(inside),
                _ => None,
            })
        }
        assert_eq!(clipped(&nodes, false), Some(false));
    }

    #[test]
    fn percentage_sized_pictures_dont_widen_columns() {
        // Each canvas would be 200 wide by its proportions; with `width:
        // 100%` it adds nothing to its column's minimum (as in Chromium),
        // directly in the grid or in a flex column in it.
        for item in [
            r##"{"t":"canvas","s":{"width":"100%","height":100}}"##,
            r##"{"t":"div","s":{"display":"flex","flexDirection":"column"},"c":[{"t":"canvas","s":{"width":"100%","height":100}}]}"##,
            r##"{"t":"div","c":[{"t":"canvas","s":{"display":"block","width":"100%","height":100}}]}"##,
        ] {
            let json = format!(
                r##"[{{"t":"div","s":{{"display":"grid","gridTemplateColumns":"repeat(3, 1fr)","width":300}},
                     "c":[{item},{{"t":"div","s":{{"height":10,"background":"#f00"}}}}]}}]"##
            );
            let r = rects(&lowered(&json));
            assert_eq!(r.iter().find(|x| x.0 == "#ff0000ff").map(|x| x.1), Some(100.0), "{item}");
        }
    }

    #[test]
    fn pictures_stretch_in_flex_lines() {
        // A picture or canvas with no size of its own across a flex line is
        // stretched over it, and its other size follows its proportions,
        // as in Chromium; in a grid it keeps its own size. (Its background
        // is painted snapped: 214.29 high is 214.)
        let canvas = r##"{"t":"canvas","a":{"width":280,"height":200},"s":{"background":"#f00"STYLE}}"##;
        for (container, style, size) in [
            (r##""display":"flex","flexDirection":"column","width":300"##, "", (300.0, 214.0)),
            (r##""display":"flex","flexDirection":"column","width":300"##, r##","height":100"##, (300.0, 100.0)),
            (r##""display":"flex","height":300"##, "", (420.0, 300.0)),
            (r##""display":"flex","flexDirection":"column","width":300"##, r##","width":280"##, (280.0, 200.0)),
            (r##""display":"flex","flexDirection":"column","width":200"##, "", (200.0, 143.0)),
            (r##""display":"grid","width":300,"gridTemplateColumns":"300px""##, "", (280.0, 200.0)),
        ] {
            let json = format!(r##"[{{"t":"div","s":{{{container}}},"c":[{}]}}]"##, canvas.replace("STYLE", style));
            fn red(nodes: &[Node]) -> Option<(f64, f64)> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => red(&g.children),
                    Node::Rect { width, height, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => Some((*width, *height)),
                    _ => None,
                })
            }
            let got = red(&lowered(&json));
            assert!(got.is_some_and(|(w, h)| (w - size.0).abs() < 0.01 && (h - size.1).abs() < 0.01), "{container} {style}: {got:?}");
        }
    }

    #[test]
    fn css_animations_run_on_the_stamped_clock() {
        // An element's clock is the nearest time stamped on it or above it
        // (a sequence's); the animated value goes between the author's
        // declarations and the important ones.
        fn red(nodes: &[Node]) -> Option<f64> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) => red(&g.children),
                Node::Rect { width, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => Some(*width),
                _ => None,
            })
        }
        let sheet = r##"{"t":"style","c":["@keyframes w { from { width: 0 } to { width: 100px } } .i { width: 7px !important }"]}"##;
        let bar = r##"{"t":"div","s":{"height":10,"width":3,"background":"#f00","animation":"w 2s linear CLASS"}}"##;
        for (outer, inner, extra, width) in [
            ("", "", "", 0.0),
            (r##","k":1"##, "", "", 50.0),
            (r##","k":1"##, r##","k":1.5"##, "", 75.0),
            // Not started yet, and no backwards fill: the author's width.
            (r##","k":1"##, "", "1.5s", 3.0),
            (r##","k":1"##, "", "1.5s backwards", 0.0),
            (r##","k":3"##, "", "", 3.0),
            (r##","k":3"##, "", "forwards", 100.0),
            (r##","k":3"##, "", "infinite alternate", 50.0),
            // Paused: the time is 0, a negative delay a moment in it.
            (r##","k":3"##, "", "-0.5s paused", 25.0),
        ] {
            let inner_bar = format!(r##"{{"t":"div"{inner},"c":[{}]}}"##, bar.replace("CLASS", extra));
            let json = format!(r##"[{sheet},{{"t":"div"{outer},"c":[{inner_bar}]}}]"##);
            assert_eq!(red(&lowered(&json)), Some(width), "{outer} {inner} {extra}");
        }
        let important = format!(r##"[{sheet},{{"t":"div","k":1,"a":{{"className":"i"}},"s":{{"height":10,"background":"#f00","animation":"w 2s linear"}}}}]"##);
        assert_eq!(red(&lowered(&important)), Some(7.0));
    }

    #[test]
    fn letter_spacing_is_between_characters_only() {
        // Not after a box standing in the line, nor after the room an
        // inline element's padding takes (Chromium spaces characters).
        let width = |inside: &str| {
            fn red(nodes: &[Node]) -> Option<f64> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => red(&g.children),
                    Node::Rect { width, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => Some(*width),
                    _ => None,
                })
            }
            let json = format!(r##"[{{"t":"div","c":[{{"t":"div","s":{{"display":"inline-block","background":"#ff0000","letterSpacing":30,"whiteSpace":"nowrap"}},"c":[{inside}]}}]}}]"##);
            red(&lowered(&json)).unwrap()
        };
        let boxed = r##"{"t":"span","s":{"display":"inline-block","width":20,"height":20}}"##;
        assert_eq!(width(&format!("{boxed},{boxed}")), 40.0);
        let plain = width(r##"{"t":"span","c":["AB"]}"##);
        let padded = width(r##"{"t":"span","s":{"padding":"0 20px"},"c":["AB"]}"##);
        assert!((padded - plain - 40.0).abs() < 0.01, "{plain} {padded}");
        // The letters in a box are spaced by what it inherits.
        let letters = width(r##"{"t":"span","s":{"display":"inline-block"},"c":["A"]},{"t":"span","s":{"display":"inline-block"},"c":["B"]}"##);
        assert!((letters - plain).abs() < 0.01, "{plain} {letters}");
    }

    #[test]
    fn line_breaks_and_kept_white_space_make_lines() {
        // The height of a box of 20px lines, by what is in it.
        let height = |style: &str, inside: &str| {
            fn red(nodes: &[Node]) -> Option<f64> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => red(&g.children),
                    Node::Rect { height, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => Some(*height),
                    _ => None,
                })
            }
            let json = format!(r##"[{{"t":"div","s":{{"width":300}},"c":[{{"t":"div","s":{{"background":"#ff0000","lineHeight":"20px"{style}}},"c":[{inside}]}}]}}]"##);
            red(&lowered(&json)).unwrap_or(0.0)
        };
        let br = r##"{"t":"br"}"##;
        // A break at the end ends the last line; it starts no other.
        assert_eq!(height("", &format!(r##""x",{br}"##)), 20.0);
        assert_eq!(height("", br), 20.0);
        assert_eq!(height("", &format!("{br},{br}")), 40.0);
        assert_eq!(height("", &format!(r##""x",{br},{br},"y""##)), 60.0);
        assert_eq!(height(r##","whiteSpace":"pre""##, r##""x\n""##), 20.0);
        assert_eq!(height(r##","whiteSpace":"pre""##, r##""\n\n""##), 40.0);
        assert_eq!(height(r##","whiteSpace":"pre-line""##, r##""\n""##), 20.0);
        // White space that is kept is a line; collapsing, nothing.
        assert_eq!(height(r##","whiteSpace":"pre""##, r##""   ""##), 20.0);
        assert_eq!(height(r##","whiteSpace":"pre-wrap""##, r##"{"t":"span","c":[" "]}"##), 20.0);
        assert_eq!(height("", r##""   ""##), 0.0);
        // In a flex box a <br> breaks the text around it, one item, and is
        // a line alone; white space straight in it is nothing, kept or not.
        let flex = r##","display":"flex""##;
        assert_eq!(height(flex, &format!(r##""One",{br},"Two""##)), 40.0);
        assert_eq!(height(flex, br), 20.0);
        assert_eq!(height(r##","display":"flex","whiteSpace":"pre""##, r##""   ""##), 0.0);
        assert_eq!(height(r##","display":"flex","whiteSpace":"pre""##, r##"{"t":"span","c":[" "]}"##), 20.0);
    }

    #[test]
    fn words_are_hyphenated_as_blink_does() {
        // How many 20px lines a paragraph of Helvetica takes.
        let lines = |width: u32, style: &str, inside: &str| {
            fn red(nodes: &[Node]) -> Option<f64> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => red(&g.children),
                    Node::Rect { height, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => Some(*height),
                    _ => None,
                })
            }
            let json = format!(r##"[{{"t":"div","s":{{"width":{width}}},"c":[{{"t":"div","a":{{"lang":"en"}},"s":{{"background":"#ff0000","lineHeight":"20px","fontSize":20,"fontFamily":"Helvetica"{style}}},"c":[{inside}]}}]}}]"##);
            red(&lowered(&json)).unwrap_or(0.0) / 20.0
        };
        let auto = r##","hyphens":"auto""##;
        // Not without `hyphens: auto`; soft hyphens written in the text
        // break unless it is `none`.
        assert_eq!(lines(70, "", r##""photosynthesis""##), 1.0);
        assert_eq!(lines(70, "", r##""photo\u00adsynthesis""##), 2.0);
        assert_eq!(lines(70, r##","hyphens":"none""##, r##""photo\u00adsynthesis""##), 1.0);
        // A line starting inside a word hyphenates what is left as a word:
        // pho-, then tosyn-the-sis (photo-syn-the-sis as a whole word).
        assert_eq!(lines(48, auto, r##""photosynthesis""##), 4.0);
        // The paragraph's last word only on a line it starts: a, photo-,
        // synthe-, sis (not a pho-, tosyn-, thesis).
        assert_eq!(lines(70, auto, r##""a photosynthesis""##), 4.0);
        // Capitalized English words aren't hyphenated: at min-content the
        // widest is Extraordinary, and hyphenation fits in it.
        assert_eq!(lines(400, r##","hyphens":"auto","width":"min-content""##, r##""Extraordinary hyphenation""##), 2.0);
    }

    #[test]
    fn columns_are_balanced_as_blink_balances_them() {
        // How tall a multi-column box of boxes is (its red background).
        let height = |style: &str, boxes: &[u32]| {
            fn red(nodes: &[Node]) -> Option<f64> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => red(&g.children),
                    Node::Rect { height, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => Some(*height),
                    _ => None,
                })
            }
            let kids: Vec<String> = boxes.iter().map(|h| format!(r##"{{"t":"div","s":{{"height":{h},"marginBottom":12,"breakInside":"avoid"}}}}"##)).collect();
            let json = format!(r##"[{{"t":"div","s":{{"width":360,"background":"#ff0000"{style}}},"c":[{}]}}]"##, kids.join(","));
            red(&lowered(&json)).unwrap_or(0.0)
        };
        // Two to a column: the content shared out evenly, margins and all
        // (Blink's first guess; a margin at a column's end is cut off).
        assert_eq!(height(r##","columnCount":3"##, &[50, 50, 50, 50, 50, 50]), 124.0);
        // Measured in Chromium: seven cards of different heights in three
        // columns, the shortest that holds them.
        assert_eq!(height(r##","columns":3,"columnGap":12"##, &[60, 110, 40, 90, 70, 50, 80]), 224.0);
        // As many as 100px columns fit (with 1em gaps), here 3.
        assert_eq!(height(r##","columnWidth":100"##, &[50, 50, 50, 50, 50, 50]), 124.0);
        // A height given is kept; column-fill: auto fills it in turn.
        assert_eq!(height(r##","columnCount":3,"height":80,"columnFill":"auto""##, &[50, 50, 50]), 80.0);
    }

    #[test]
    fn image_rendering_is_inherited() {
        // pixelated and crisp-edges draw a picture's pixels as squares
        // (Chromium samples the nearest); -webkit-optimize-contrast is auto.
        fn bitmap(nodes: &[Node]) -> Option<bool> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) if g.bitmap.is_some() => Some(g.pixelated),
                Node::Group(g) => bitmap(&g.children),
                _ => None,
            })
        }
        let canvas = r##"{"t":"canvas","a":{"width":4,"height":4},"v":{"w":4,"h":4,"n":[{"k":"rect","x":0,"y":0,"width":1,"height":1,"fill":"#000000ff"}]}}"##;
        for (outer, inner, pixelated) in [("pixelated", "", true), ("crisp-edges", "", true), ("-webkit-optimize-contrast", "", false), ("pixelated", r#","s":{"imageRendering":"auto"}"#, false)] {
            let json = format!(r#"[{{"t":"div","s":{{"imageRendering":"{outer}"}},"c":[{}]}}]"#, canvas.replace(r#""a":{"width":4,"height":4}"#, &format!(r#""a":{{"width":4,"height":4}}{inner}"#)));
            assert_eq!(bitmap(&lowered(&json)), Some(pixelated), "{outer} {inner}");
        }
    }

    #[test]
    fn painted_edges_snap_to_pixels() {
        // Chromium paints a box's background, borders, shadows, outline,
        // overflow clip and pictures with each edge rounded to the page's
        // pixels, where the box is in the page; a transform moves the
        // snapped box (translateX(0.5px) leaves it between pixels).
        let json = r##"[{"t":"div","s":{"paddingLeft":10.3,"paddingTop":10.6},"c":[
            {"t":"div","s":{"width":20.4,"height":10.5,"background":"#f00"}},
            {"t":"div","s":{"marginLeft":0.4,"width":20,"height":10,"background":"#0f0","transform":"translateX(0.5px)"}}]}]"##;
        fn found(nodes: &[Node], m: Affine, fill: &str) -> Option<vello::kurbo::Rect> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) => found(&g.children, m * g.transform(), fill),
                Node::Rect { x, y, width, height, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == fill) => {
                    Some(m.transform_rect_bbox(vello::kurbo::Rect::new(*x, *y, x + width, y + height)))
                }
                _ => None,
            })
        }
        let nodes = lowered(json);
        let red = found(&nodes, Affine::IDENTITY, "#ff0000ff").unwrap();
        assert!((red.x0 - 10.0).abs() < 1e-3 && (red.y0 - 11.0).abs() < 1e-3 && (red.x1 - 31.0).abs() < 1e-3 && (red.y1 - 21.0).abs() < 1e-3, "{red:?}");
        let green = found(&nodes, Affine::IDENTITY, "#00ff00ff").unwrap();
        assert!((green.x0 - 11.5).abs() < 1e-3 && (green.x1 - 31.5).abs() < 1e-3, "{green:?}");
    }

    #[test]
    fn vertical_text_is_turned() {
        // Each text node's transform on the page, and each box filled red.
        fn walk(nodes: &[Node], m: Affine, text: &mut Vec<Affine>, red: &mut Vec<vello::kurbo::Rect>) {
            for n in nodes {
                match n {
                    Node::Group(g) => walk(&g.children, m * g.transform(), text, red),
                    Node::Text(t) => text.push(m * Affine::translate((t.x, t.y))),
                    Node::Rect { x, y, width, height, style, .. } if matches!(&style.fill, Some(display::Paint::Color(c)) if c == "#ff0000ff") => {
                        red.push(m.transform_rect_bbox(vello::kurbo::Rect::new(*x, *y, x + width, y + height)));
                    }
                    _ => {}
                }
            }
        }
        let at = |json: &str| {
            let (mut text, mut red) = (Vec::new(), Vec::new());
            walk(&lowered(json), Affine::IDENTITY, &mut text, &mut red);
            (text, red)
        };
        let label = |mode: &str| format!(r##"[{{"t":"div","s":{{"position":"absolute","left":10,"top":20,"writingMode":"{mode}","fontSize":20,"lineHeight":"30px","backgroundColor":"red"}},"c":["Label"]}}]"##);
        // Down the page, the tops of the letters to the right: the line
        // starts at the box's top right.
        let (text, red) = at(&label("vertical-rl"));
        let k = text[0].as_coeffs();
        assert_eq!([k[0], k[1], k[2], k[3]], [0.0, 1.0, -1.0, 0.0], "{k:?}");
        assert_eq!((k[4], k[5]), (40.0, 20.0));
        // As wide as the line, as tall as the text.
        assert_eq!((red[0].width(), red[0].x0), (30.0, 10.0));
        assert!(red[0].height() > 30.0 && red[0].height() < 80.0, "{red:?}");
        // Up the page from its bottom left.
        let (text, _) = at(&label("sideways-lr"));
        let k = text[0].as_coeffs();
        assert_eq!([k[0], k[1], k[2], k[3], k[4]], [0.0, -1.0, 1.0, 0.0, 10.0], "{k:?}");
        assert!(k[5] > 50.0, "{k:?}");
        // In a block, as wide as its line, not as the block.
        let (_, red) = at(r##"[{"t":"div","s":{"width":300},"c":[{"t":"div","s":{"writingMode":"vertical-rl","fontSize":20,"lineHeight":"30px","backgroundColor":"red"},"c":["Label"]}]}]"##);
        assert_eq!(red[0].width(), 30.0, "{red:?}");
        // Given a height, the lines are as long and stack leftward.
        let (_, red) = at(r##"[{"t":"div","s":{"writingMode":"vertical-rl","height":60,"fontSize":20,"lineHeight":"30px","backgroundColor":"red"},"c":["one two three"]}]"##);
        assert!(red[0].width() >= 60.0 && red[0].height() == 60.0, "{red:?}");
        // What it would set otherwise stops the frame.
        let fails = |json: &str| {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(json), &mut text, &assets, &Styles::default(), 400.0, 200.0).unwrap_err()
        };
        assert!(fails(r##"[{"t":"div","s":{"writingMode":"vertical-rl"},"c":["a",{"t":"span","s":{"textOrientation":"upright"},"c":["b"]}]}]"##).contains("text-orientation"));
        assert!(fails(r##"[{"t":"div","s":{"writingMode":"vertical-rl","display":"flex"},"c":["a"]}]"##).contains("flex"));
        assert!(fails(r##"[{"t":"div","s":{"writingMode":"vertical-rl"},"c":[{"t":"div","c":["a"]}]}]"##).contains("boxes"));
        assert!(fails(r##"[{"t":"div","c":["a ",{"t":"span","s":{"writingMode":"vertical-rl"},"c":["b"]}]}]"##).contains("line of text"));
        assert!(fails(r##"[{"t":"div","s":{"writingMode":"vertical-lr","height":40,"fontSize":20},"c":["one two three"]}]"##).contains("vertical-lr"));
        // Turned as the rest, those characters can be set.
        assert_eq!(at(r##"[{"t":"div","s":{"writingMode":"vertical-rl","textOrientation":"sideways"},"c":["漢字"]}]"##).0.len(), 1);
        // Upright, each advances an em down the line (its vertical
        // advance), and Latin letters stand too with `upright`.
        let upright = |orientation: &str, text: &str| {
            let (_, red) = at(&format!(
                r##"[{{"t":"div","s":{{"position":"absolute","writingMode":"vertical-rl","textOrientation":"{orientation}","fontFamily":"PingFang SC","fontSize":20,"lineHeight":"30px","backgroundColor":"red"}},"c":["{text}"]}}]"##
            ));
            (red[0].width(), red[0].height())
        };
        assert_eq!(upright("mixed", "漢字。"), (30.0, 60.0));
        assert_eq!(upright("upright", "漢AB"), (30.0, 60.0));
        assert!(upright("mixed", "漢AB").1 < 50.0);
    }

    /// Each text node's first span, and where the text's box starts on the
    /// page.
    fn texts(nodes: &[Node]) -> Vec<(String, f64, f64)> {
        fn walk(nodes: &[Node], m: Affine, out: &mut Vec<(String, f64, f64)>) {
            for n in nodes {
                match n {
                    Node::Group(g) => walk(&g.children, m * g.transform(), out),
                    Node::Text(t) => {
                        let p = m * vello::kurbo::Point::new(t.x, t.y);
                        out.push((t.runs()[0].text.clone(), p.x, p.y));
                    }
                    _ => {}
                }
            }
        }
        let mut out = Vec::new();
        walk(nodes, Affine::IDENTITY, &mut out);
        out
    }

    #[test]
    fn math_with_percentages_in_sizes() {
        // min(), max() and clamp() of a percentage aren't a line in it,
        // and a box with nothing in it resolves calc() too (as a leaf, it
        // had no tree to ask: a calc() max width made it 0 wide).
        fn widths(nodes: &[Node], out: &mut Vec<f64>) {
            for n in nodes {
                match n {
                    Node::Group(g) => widths(&g.children, out),
                    Node::Rect { width, .. } => out.push(*width),
                    _ => {}
                }
            }
        }
        let bar = |k: &str, v: &str| format!(r##"{{"t":"div","s":{{"background":"#f00","height":30,"{k}":"{v}"}}}}"##);
        let json = format!(
            r##"[{{"t":"div","s":{{"width":380}},"c":[{},{},{},{},{}]}}]"##,
            bar("maxWidth", "calc(90% - 10px)"),
            bar("width", "min(90%, 250px)"),
            bar("maxWidth", "max(10%, 250px)"),
            bar("width", "clamp(100px, 50%, 150px)"),
            bar("maxWidth", "min(90%, 400px)"),
        );
        let mut w = Vec::new();
        widths(&lowered(&json), &mut w);
        assert_eq!(w, [332.0, 250.0, 250.0, 150.0, 342.0]);
    }

    #[test]
    fn sizes_by_content_in_least_and_greatest_widths() {
        fn widths(nodes: &[Node], out: &mut Vec<f64>) {
            for n in nodes {
                match n {
                    Node::Group(g) => widths(&g.children, out),
                    Node::Rect { width, .. } => out.push(*width),
                    _ => {}
                }
            }
        }
        let width = |json: &str| {
            let mut w = Vec::new();
            widths(&lowered(json), &mut w);
            w[0]
        };
        let text = |s: &str| format!(r##"[{{"t":"div","s":{{"width":300,"fontSize":20}},"c":[{{"t":"div","s":{{"background":"#f00",{s}}},"c":["Two words"]}}]}}]"##);
        let widest = width(&text(r#""maxWidth":"max-content""#));
        let narrowest = width(&text(r#""maxWidth":"min-content""#));
        assert!(widest > narrowest && widest < 300.0, "{widest} {narrowest}");
        // fit-content is the widest within the room left.
        assert_eq!(width(&text(r#""maxWidth":"fit-content""#)), widest);
        // A least width keeps a box from being as narrow as it is told.
        assert_eq!(width(&text(r#""width":10,"minWidth":"min-content""#)), narrowest);
        // stretch: the containing block less the margins.
        assert_eq!(width(&text(r#""width":10,"minWidth":"stretch","marginRight":40"#)), 260.0);
    }

    #[test]
    fn relatively_positioned_inline_elements_stay_in_the_line() {
        // A span moved by `top` and `left` is drawn as the paragraph's text
        // again, moved, not laid out as a block on a line of its own.
        let t = texts(&lowered(r##"[{"t":"div","s":{"fontSize":20},"c":["A ",{"t":"span","s":{"position":"relative","top":-4,"left":3},"c":["B"]}," C"]}]"##));
        assert_eq!(t.len(), 2, "{t:?}");
        assert_eq!(t[0].0, t[1].0, "{t:?}");
        assert_eq!((t[1].1 - t[0].1, t[1].2 - t[0].2), (3.0, -4.0), "{t:?}");
        // It is painted with the positioned boxes, in document order: over
        // an absolutely positioned box before it (an outline drawn as a
        // copy of the text behind it), under one after it.
        fn order(nodes: &[Node], out: &mut Vec<String>) {
            for n in nodes {
                match n {
                    Node::Group(g) => order(&g.children, out),
                    Node::Rect { style, .. } => out.extend(style.fill.iter().filter_map(|f| if let display::Paint::Color(c) = f { Some(c.clone()) } else { None })),
                    Node::Text(t) if t.runs().iter().any(|r| r.text.contains('B')) => out.push("B".into()),
                    _ => {}
                }
            }
        }
        let boxed = |color: &str| format!(r##"{{"t":"span","s":{{"position":"absolute","left":0,"top":0,"width":10,"height":10,"background":"{color}"}}}}"##);
        let json = format!(r##"[{{"t":"div","s":{{"fontSize":20}},"c":[{},{{"t":"span","s":{{"position":"relative"}},"c":["B"]}},{}]}}]"##, boxed("#f00"), boxed("#00f"));
        let mut seen = Vec::new();
        order(&lowered(&json), &mut seen);
        assert_eq!(seen, ["#ff0000ff", "B", "#0000ffff"]);
    }

    #[test]
    fn boxes_out_of_the_flow_in_lines() {
        // A box positioned absolutely in a line is where it would have
        // been: after the text before it, at the line's top, and the span
        // around it stays in the line (it was made a block). A block-level
        // one goes to the next line, at its start.
        let mark = |color: &str, extra: &str| format!(r##"{{"t":"span","s":{{"position":"absolute","width":10,"height":10,"background":"{color}"{extra}}}}}"##);
        let json = format!(
            r##"[{{"t":"div","s":{{"position":"relative","fontSize":20,"lineHeight":"30px","width":400}},"c":["Hi ",{{"t":"span","c":["you",{},"!"]}},{}," x"]}}]"##,
            mark("#f00", ""),
            mark("#00f", r#","display":"block""#)
        );
        let nodes = lowered(&json);
        let (r, t) = (rects(&nodes), texts(&nodes));
        let red = r.iter().find(|x| x.0 == "#ff0000ff").unwrap();
        let blue = r.iter().find(|x| x.0 == "#0000ffff").unwrap();
        // One line of text, with "you" in it after "Hi ".
        assert!(t.iter().all(|x| (x.2 - t[0].2).abs() < 0.01), "{t:?}");
        assert!(red.1 > 40.0 && red.1 < 70.0 && red.2 == 0.0, "{red:?} {t:?}");
        assert_eq!((blue.1, blue.2), (0.0, 30.0));
        // In a relatively positioned span: placed in its box (its first
        // line's padding box start to its last's end), moved with it.
        let json = r##"[{"t":"div","s":{"fontSize":20,"lineHeight":"30px","width":400},"c":["Hi ",{"t":"span","s":{"position":"relative","left":5,"paddingLeft":4},"c":["word",{"t":"span","s":{"position":"absolute","left":0,"right":0,"bottom":-2,"height":2,"background":"#0f0"}}]}]}]"##;
        let nodes = lowered(json);
        let green = rects(&nodes).into_iter().find(|x| x.0 == "#00ff00ff").unwrap();
        let hi = texts(&lowered(r##"[{"t":"div","s":{"fontSize":20,"lineHeight":"30px"},"c":["Hi x"]}]"##));
        assert!(green.1 > 20.0 && green.1 < 40.0, "{green:?} {hi:?}");
        // Below the span's content area (its font's ascent and descent,
        // centered in the line), not the line's.
        assert!(green.2 > 25.0 && green.2 < 30.0, "{green:?}");
    }

    #[test]
    fn inline_blocks_stand_in_lines() {
        // Words in inline-blocks flow along lines and wrap, and sit on the
        // baseline the text around them does.
        let word = |w: &str| format!(r##"{{"t":"span","s":{{"display":"inline-block","marginRight":10}},"c":["{w}"]}}"##);
        let words: Vec<String> = ["one", "two", "three", "four", "five", "six"].iter().map(|w| word(w)).collect();
        let json = format!(r##"[{{"t":"div","s":{{"width":200,"fontSize":20}},"c":["Hi ",{}]}}]"##, words.join(","));
        let t = texts(&lowered(&json));
        let at = |w: &str| t.iter().find(|x| x.0.starts_with(w)).map(|x| (x.1, x.2)).unwrap();
        let (hi, one, two) = (at("Hi"), at("one"), at("two"));
        assert!(one.0 > hi.0 && two.0 > one.0, "{t:?}");
        assert_eq!(hi.1, one.1, "{t:?}");
        assert_eq!(one.1, two.1, "{t:?}");
        // Not all on the first line.
        assert!(at("six").1 > one.1 + 15.0, "{t:?}");
    }

    #[test]
    fn flex_items_align_by_their_texts_baselines() {
        // Not by their bottom edges: a line made taller by bigger text or
        // a padded inline-block keeps its baseline where the text has it.
        let json = r##"[{"t":"div","s":{"display":"flex","alignItems":"baseline","fontSize":28},"c":[
            {"t":"div","c":["H"]},
            {"t":"div","c":["H ",{"t":"span","s":{"fontSize":40},"c":["big"]}]},
            {"t":"div","c":["H ",{"t":"span","s":{"display":"inline-block","padding":6},"c":["x"]}]}]}]"##;
        let nodes = lowered(json);
        let mut text = Text::default();
        let mut baselines = Vec::new();
        fn walk(nodes: &[Node], m: Affine, text: &mut Text, out: &mut Vec<f64>) {
            for n in nodes {
                match n {
                    Node::Group(g) => walk(&g.children, m * g.transform(), text, out),
                    Node::Text(t) if t.runs()[0].text.starts_with('H') => out.push(m.translation().y + text.baselines(t).unwrap().0),
                    _ => {}
                }
            }
        }
        walk(&nodes, Affine::IDENTITY, &mut text, &mut baselines);
        assert_eq!(baselines.len(), 3, "{baselines:?}");
        assert!(baselines.iter().all(|b| (b - baselines[0]).abs() < 0.01), "{baselines:?}");
    }

    #[test]
    fn pictures_in_lines() {
        // An inline picture sits on the baseline: the line is taller than
        // the picture by the font's descent, as in a browser.
        let nodes = lowered(r##"[{"t":"div","s":{"fontSize":20,"background":"#f00"},"c":[{"t":"canvas","s":{"width":50,"height":40}}]}]"##);
        fn height(nodes: &[Node]) -> Option<f64> {
            nodes.iter().find_map(|n| match n {
                Node::Group(g) => height(&g.children),
                Node::Rect { height, .. } => Some(*height),
                _ => None,
            })
        }
        let h = height(&nodes).unwrap();
        assert!(h > 42.0 && h < 50.0, "{h}");
        // A box in a span stands for that span in the line, with its line
        // height, not the block's: 61px of box, 17px below the baseline,
        // in a 60px span 10px tall, is a line 61px tall (as KaTeX's struts
        // are), not one the span's font at its normal line height raises.
        let nodes = lowered(r##"[{"t":"div","s":{"fontSize":10,"fontFamily":"Arial","background":"#f00"},"c":[{"t":"span","s":{"fontSize":60,"lineHeight":"10px"},
             "c":[{"t":"span","s":{"display":"inline-block","width":20,"height":61,"verticalAlign":-17}}]}]}]"##);
        assert_eq!(height(&nodes), Some(61.0));
        // A percentage width is of the line, and adds nothing to the
        // narrowest the column can be.
        let json = r##"[{"t":"div","s":{"display":"grid","gridTemplateColumns":"repeat(3, 1fr)","width":300},
             "c":[{"t":"div","c":[{"t":"canvas","s":{"width":"100%","height":"auto"}}]},{"t":"div","s":{"height":10,"background":"#f00"}}]}]"##;
        let r = rects(&lowered(json));
        assert_eq!(r.iter().find(|x| x.0 == "#ff0000ff").map(|x| x.1), Some(100.0));
    }

    #[test]
    fn clip_paths() {
        fn clip_of(style: &str) -> Result<Option<display::Clip>, String> {
            let json = format!(r##"[{{"t":"div","s":{{"width":100,"height":50,"padding":5,"background":"#f00",{style}}}}}]"##);
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            let nodes = lower(&dom(&json), &mut text, &assets, &Styles::default(), 400.0, 200.0)?;
            fn find(nodes: &[Node]) -> Option<display::Clip> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => g.clip.clone().or_else(|| find(&g.children)),
                    _ => None,
                })
            }
            Ok(find(&nodes))
        }
        let bounds = |style: &str| {
            let c = clip_of(style).unwrap().expect("a clip");
            assert!(c.path.is_some(), "{style}");
            [c.x, c.y, c.width, c.height].map(|v| (v * 100.0).round() / 100.0)
        };
        // The border box is 100 by 50.
        assert_eq!(bounds(r#""clipPath":"inset(10px 20px round 4px)""#), [20.0, 10.0, 60.0, 30.0]);
        assert_eq!(bounds(r#""clipPath":"circle(closest-side at 30px 30px)""#), [10.0, 10.0, 40.0, 40.0]);
        assert_eq!(bounds(r#""clipPath":"ellipse(20% 50% at left top)""#), [-20.0, -25.0, 40.0, 50.0]);
        assert_eq!(bounds(r#""clipPath":"polygon(50% 0, 100% 100%, 0 100%)""#), [0.0, 0.0, 100.0, 50.0]);
        assert_eq!(bounds(r#""clipPath":"inset(0) content-box""#), [5.0, 5.0, 90.0, 40.0]);
        assert_eq!(bounds(r#""WebkitClipPath":"path('M 0 0 L 10 0 L 10 10 Z')""#), [0.0, 0.0, 10.0, 10.0]);
        assert!(clip_of(r#""clipPath":"polygon(evenodd, 0 0, 10px 0, 0 10px)""#).unwrap().unwrap().even_odd);
        assert!(clip_of(r#""clipPath":"none""#).unwrap().is_none());
        // What ngm can't clip to stops the render.
        for bad in [r#""clipPath":"url(#shape)""#, r#""clipPath":"star(5)""#, r#""clipPath":"polygon(0 0, 10px)""#] {
            let err = clip_of(bad).unwrap_err();
            assert!(err.contains("clip-path"), "{bad}: {err}");
        }
    }

    #[test]
    fn svg_pictures_are_documents_of_their_own() {
        use base64::Engine;
        let picture = |svg: &str, img: &str| -> Result<String, String> {
            let src = format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg));
            let json = format!(r##"[{{"t":"style","c":["rect {{ fill: #ff0000 }} body {{ color: #ff00ff }}"]}},{{"t":"img","a":{{"src":"{src}"}},"s":{{{img}}}}}]"##);
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            lower(&dom(&json), &mut text, &assets, &Styles::default(), 400.0, 200.0).map(|nodes| format!("{nodes:?}"))
        };
        // Its own sheet and style attributes; the page's rules and color don't reach it.
        let svg = r##"<?xml version="1.0"?>
            <svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="40" height="20">
              <style>.a { fill: #00ff00 }</style>
              <defs><rect id="r" width="5" height="5"/></defs>
              <rect class="a" width="10" height="10"/>
              <rect style="fill: #0000ff; stroke-width: 2" x="10" width="10" height="10"/>
              <use xlink:href="#r" x="30" fill="currentColor"/>
            </svg>"##;
        let out = picture(svg, "").unwrap();
        assert!(out.contains("#00ff00ff") && out.contains("#0000ffff") && out.contains("#000000ff"), "{out}");
        assert!(!out.contains("#ff0000") && !out.contains("#ff00ff"), "{out}");
        // Laid out at its natural size: 40 by 20, or by its proportions.
        let size = |img: &str| {
            let mut text = Text::default();
            let assets = Assets::new(PathBuf::from("/nonexistent"));
            let src = format!("data:image/svg+xml;base64,{}", base64::engine::general_purpose::STANDARD.encode(svg));
            let json = format!(r##"[{{"t":"img","a":{{"src":"{src}"}},"s":{{"position":"absolute",{img}}}}}]"##);
            let nodes = lower(&dom(&json), &mut text, &assets, &Styles::default(), 400.0, 200.0).unwrap();
            fn clip(nodes: &[Node]) -> Option<[f64; 2]> {
                nodes.iter().find_map(|n| match n {
                    Node::Group(g) => g.clip.as_ref().map(|c| [c.width, c.height]).or_else(|| clip(&g.children)),
                    _ => None,
                })
            }
            clip(&nodes).unwrap()
        };
        assert_eq!(size(r#""top":0"#), [40.0, 20.0]);
        assert_eq!(size(r#""width":80"#), [80.0, 40.0]);
        // What it can't draw stops the render, naming the picture.
        let text = r#"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><text y="10">Hi</text></svg>"#;
        assert!(picture(text, "").unwrap_err().contains("text in an SVG picture"));
        let proportions = r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 40 20"><rect width="5" height="5"/></svg>"#;
        assert!(picture(proportions, "").unwrap_err().contains("only proportions"));
        assert!(picture(proportions, r#""width":80"#).is_ok());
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


