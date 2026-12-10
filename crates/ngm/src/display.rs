//! What a script hands over for each frame: a tree of nodes, as JSON.
//!
//! Coordinates are pixels with the origin at the top left. A group places its
//! children (translate, then rotate and scale about its origin) and may carry
//! effects, which need its children rasterized on their own first.

use serde::{Deserialize, Serialize};
use vello::kurbo::{Affine, BezPath, Point, Rect, Shape};
use vello::peniko::Color;

/// A path's data read, with its bounding box.
pub struct Parsed {
    pub path: BezPath,
    pub bounds: Rect,
}

/// `d` (SVG path data) read. Long ones are kept, on each thread: a map's
/// coastline or a pattern's copies are the same from frame to frame, and
/// a frame reads a path three times over (its group's bounds, its
/// clip's, to draw it); reading megabytes of numbers took most of a
/// frame.
pub fn path(d: &str) -> Result<std::rc::Rc<Parsed>, String> {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;
    let read = |d: &str| -> Result<Rc<Parsed>, String> {
        let path = BezPath::from_svg(d).map_err(|e| format!("path {:?}: {e}", if d.len() > 200 { &d[..d.char_indices().map(|(i, _)| i).take_while(|i| *i <= 200).last().unwrap_or(0)] } else { d }))?;
        let bounds = path.bounding_box();
        Ok(Rc::new(Parsed { path, bounds }))
    };
    if d.len() < 1024 {
        return read(d);
    }
    thread_local! {
        /// By a hash of the data: the data, to be sure of it, and what it reads as.
        static KEPT: RefCell<(HashMap<u64, (Box<str>, Rc<Parsed>)>, usize)> = RefCell::new((HashMap::new(), 0));
    }
    // FxHash's mixing, eight bytes at a time: megabytes in well under a millisecond.
    let mut key = 0x9E37_79B9_7F4A_7C15u64 ^ d.len() as u64;
    let mut eights = d.as_bytes().chunks_exact(8);
    for c in &mut eights {
        key = (key.rotate_left(5) ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
    for b in eights.remainder() {
        key = (key.rotate_left(5) ^ *b as u64).wrapping_mul(0x517C_C1B7_2722_0A95);
    }
    KEPT.with(|kept| {
        let mut kept = kept.borrow_mut();
        if let Some((data, parsed)) = kept.0.get(&key) {
            if **data == *d {
                return Ok(parsed.clone());
            }
        }
        let parsed = read(d)?;
        // No more than 64 MB of data's worth: then start over.
        if kept.1 + d.len() > 64 << 20 {
            kept.0.clear();
            kept.1 = 0;
        }
        kept.1 += d.len();
        kept.0.insert(key, (d.into(), parsed.clone()));
        Ok(parsed)
    })
}

/// The composition's fixed properties.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Meta {
    /// The composition's id (React compositions), and every id the
    /// entry registers.
    #[serde(default)]
    pub id: Option<String>,
    #[serde(default)]
    pub ids: Vec<String>,
    /// Input props, as JSON, given on the command line.
    #[serde(skip)]
    pub props: Option<String>,
    /// Drawn as Chromium draws it wherever that is known, whatever it
    /// costs (`--exact`): color filters as 8-bit layers, gradients
    /// dithered. Otherwise those are drawn the faster way, a level or so
    /// off where they are.
    #[serde(skip)]
    pub exact: bool,
    /// Drawn on nothing (`--transparent`): the composition's background
    /// left out, the frame's alpha kept for an output that holds it.
    #[serde(skip)]
    pub transparent: bool,
    pub width: u32,
    pub height: u32,
    /// Frames a second, as the composition gives it (29.97 too).
    pub fps: f64,
    pub frames: u64,
    #[serde(default)]
    pub background: Option<String>,
    #[serde(default)]
    pub finish: Finish,
    /// The props the component gets (defaults, input, calculateMetadata),
    /// as far as JSON can say them.
    #[serde(default, rename = "resolvedProps")]
    pub resolved_props: Option<serde_json::Value>,
}

impl Meta {
    /// The frame rate as whole numbers, frames a second being the first
    /// over the second: exactly what the composition gives where a
    /// denominator up to 1001 can say it (29.97 is 2997/100, 30000/1001
    /// stays that), else to a millionth of a frame.
    pub fn rate(&self) -> (u32, u32) {
        rate(self.fps)
    }
}

pub fn rate(fps: f64) -> (u32, u32) {
    for den in 1..=1001u32 {
        let num = (fps * den as f64).round();
        if num >= 1.0 && (num / den as f64 - fps).abs() <= fps * 1e-9 {
            return (num as u32, den);
        }
    }
    ((fps * 1e6).round().max(1.0) as u32, 1_000_000)
}

/// A grade applied to the whole picture as it is converted for the encoder,
/// in display (sRGB-encoded) values. The default changes nothing.
#[derive(Deserialize, Debug, Clone, Copy)]
#[serde(rename_all = "camelCase", default)]
pub struct Finish {
    pub contrast: f32,
    pub saturation: f32,
    /// How much the corners darken, 0 to 1.
    pub vignette: f32,
    /// Grain amplitude; the grain changes 24 times a second.
    pub grain: f32,
}

impl Default for Finish {
    fn default() -> Finish {
        Finish { contrast: 1.0, saturation: 1.0, vignette: 0.0, grain: 0.0 }
    }
}

fn one() -> f64 {
    1.0
}

/// A color, or a gradient: its stops go from 0 to 1 along the gradient,
/// and past them the end colors carry on, or with `repeat`, the stops
/// start over. Between stops, colors are mixed premultiplied (as CSS
/// does), or with `straight`, as they are (as a canvas does).
#[derive(Deserialize, Debug, Clone)]
#[serde(untagged)]
pub enum Paint {
    Color(String),
    /// From (x0, y0) to (x1, y1).
    Linear {
        linear: [f64; 4],
        stops: Vec<(f64, String)>,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        straight: bool,
    },
    /// Circles about (cx, cy), from radius `inner` to `r`.
    Radial {
        radial: [f64; 3],
        stops: Vec<(f64, String)>,
        #[serde(default)]
        inner: f64,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        straight: bool,
    },
    /// Around (cx, cy), from one angle to another (radians, clockwise
    /// from three o'clock).
    Sweep {
        sweep: [f64; 4],
        stops: Vec<(f64, String)>,
        #[serde(default)]
        repeat: bool,
        #[serde(default)]
        straight: bool,
    },
    /// From the circle (x0, y0, r0) to the circle (x1, y1, r1), as a
    /// canvas's radial gradient: [x0, y0, r0, x1, y1, r1].
    Conical {
        conical: [f64; 6],
        stops: Vec<(f64, String)>,
        #[serde(default)]
        straight: bool,
    },
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Style {
    #[serde(default)]
    pub fill: Option<Paint>,
    #[serde(default)]
    pub stroke: Option<Paint>,
    #[serde(default = "one")]
    pub stroke_width: f64,
    #[serde(default = "one")]
    pub opacity: f64,
    /// butt (default), round or square.
    #[serde(default)]
    pub cap: Option<String>,
    /// miter (default), round or bevel.
    #[serde(default)]
    pub join: Option<String>,
    /// How far a miter may reach, in stroke widths (4 if not given).
    #[serde(default)]
    pub miter: Option<f64>,
    /// Dash lengths, and how far into them the stroke starts.
    #[serde(default)]
    pub dash: Option<Vec<f64>>,
    #[serde(default)]
    pub dash_offset: f64,
    /// Fill with the even-odd rule instead of nonzero.
    #[serde(default)]
    pub even_odd: bool,
    /// A rect's solid fill blurred by a gaussian of this standard
    /// deviation, worked out where it is drawn (a box shadow); its corners
    /// one radius. 0: not blurred.
    #[serde(default)]
    pub blur: f64,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Node {
    Rect {
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        #[serde(default)]
        radius: f64,
        /// Per corner, clockwise from the top left; overrides `radius`.
        #[serde(default)]
        radii: Option<[f64; 4]>,
        #[serde(flatten)]
        style: Style,
    },
    Circle {
        cx: f64,
        cy: f64,
        r: f64,
        #[serde(flatten)]
        style: Style,
    },
    /// An SVG path string.
    Path {
        d: String,
        #[serde(flatten)]
        style: Style,
    },
    Text(TextNode),
    /// A picture file, stretched over the box; with `repeat`, copies of
    /// it side by side fill that box (x, y, width, height) instead.
    Image {
        src: String,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        #[serde(default = "one")]
        opacity: f64,
        #[serde(default)]
        repeat: Option<[f64; 4]>,
        /// Each pixel of the picture as a square, unblended
        /// (`image-rendering: pixelated`).
        #[serde(default)]
        pixelated: bool,
        /// Drawn only in this rectangle (a canvas's `drawImage` of a part
        /// of a picture: it is placed so that the part fills it).
        #[serde(default)]
        area: Option<[f64; 4]>,
        /// How a canvas samples it; None for a page's picture.
        #[serde(default)]
        smoothing: Option<Smoothing>,
        /// What a canvas draws it from: the picture halved this many times,
        /// made as Chromium's decode cache makes it for that quality (`low`
        /// scaled bilinearly, `medium` Skia's mipmaps, `none` nearest
        /// pixels; `canvas.js` `uploadFor`). None: chosen by its scale, as
        /// for a page's picture.
        #[serde(default)]
        upload: Option<(u32, Smoothing)>,
        /// Drawn without anti-aliasing, as a canvas's `drawImage` is
        /// unless the picture is turned or less than a pixel across: on
        /// the pixels whose centers are in its area; and on the sides
        /// marked (left, top, right, bottom: the picture's own edges, not
        /// where a part of it is cut out), each pixel of the edge by how
        /// much of it the area covers (measured in Chromium's canvas: a
        /// pixel covered 0.7 is 0.7, one covered 0.3 not drawn).
        #[serde(default)]
        snap: Option<[bool; 4]>,
    },
    Group(Group),
}

/// A canvas's `imageSmoothingQuality`, or `None` when
/// `imageSmoothingEnabled` is false.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Smoothing {
    None,
    Low,
    Medium,
    High,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct TextNode {
    pub text: String,
    /// The block's font-stretch, as a ratio of the normal width.
    #[serde(default)]
    pub stretch: Option<f32>,
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    #[serde(default = "default_size")]
    pub size: f32,
    #[serde(default = "default_weight")]
    pub weight: f32,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    /// Which edge `x` names: left (default), center or right.
    #[serde(default)]
    pub align: Option<String>,
    #[serde(default)]
    pub max_width: Option<f32>,
    #[serde(default)]
    pub letter_spacing: f32,
    /// Line height as a multiple of the size; None uses the font's own.
    #[serde(default)]
    pub line_height: Option<f32>,
    /// The line height as given (a length or a number), where it is
    /// known; laid out from this rather than `line_height`.
    #[serde(default)]
    pub leading: Option<Leading>,
    #[serde(default)]
    pub italic: bool,
    #[serde(default = "one")]
    pub opacity: f64,
    /// Drawn to be blurred (a text shadow's): Skia's mask filter leaves
    /// the glyphs' coverage as CoreGraphics gives it.
    #[serde(default)]
    pub blurred: bool,
    /// Runs of text styled their own way, laid out together; when given,
    /// they replace `text`, and each takes its defaults from the node.
    #[serde(default)]
    pub spans: Vec<Span>,
    /// At most this many lines, the last ending in an ellipsis if text
    /// is left (-webkit-line-clamp).
    #[serde(default)]
    pub clamp: Option<u32>,
    /// Lines wider than this end in an ellipsis instead (text-overflow).
    #[serde(default)]
    pub ellipsis: Option<f32>,
    /// text-indent, of the first line (or as `each_line` and `hanging`
    /// say).
    #[serde(default)]
    pub indent: Option<Indent>,
    /// text-wrap-style: where lines break when they wrap.
    #[serde(default)]
    pub wrap: WrapStyle,
    /// The inline elements the spans are in (`Span::inline`).
    #[serde(default)]
    pub inlines: Vec<Inline>,
    /// Vertical text set about its central baseline, with characters
    /// upright (`text-orientation: mixed` or `upright`); none for
    /// horizontal text and text all turned sideways.
    #[serde(default)]
    pub upright: Option<Upright>,
    /// A canvas's text, which Chromium shapes a word at a time: fullwidth
    /// punctuation isn't trimmed for a character of another word.
    #[serde(default)]
    pub words: bool,
    /// The room floats leave beside the text, band by band: each band's
    /// top and bottom, and the x and width of the room, in the text's own
    /// units from its top left corner. Elsewhere a line is the width.
    #[serde(default)]
    pub around: Vec<[f32; 4]>,
}

/// Which characters of vertical text stand upright.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Upright {
    /// Those whose Vertical_Orientation isn't R (`text-orientation:
    /// mixed`): CJK, kana, full-width forms; Latin letters and digits are
    /// turned.
    Mixed,
    /// All of them (`text-orientation: upright`).
    All,
}

/// An inline element text is in, as far as its box in the line goes:
/// its font and line height, its own `vertical-align` (against the
/// element it is in), and that element.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct Inline {
    pub size: f32,
    pub weight: f32,
    pub font: String,
    pub italic: bool,
    /// font-stretch, as a ratio of the normal width.
    #[serde(default)]
    pub stretch: Option<f32>,
    pub valign: VAlign,
    pub leading: Leading,
    pub parent: Option<usize>,
}

/// text-indent: pixels and a fraction of the width the text wraps in.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
pub struct Indent {
    #[serde(default)]
    pub px: f32,
    #[serde(default)]
    pub fraction: f32,
    #[serde(default)]
    pub each_line: bool,
    #[serde(default)]
    pub hanging: bool,
}

/// text-wrap-style, as Chromium does it: `balance` evens out a
/// paragraph's lines, `pretty` keeps a word from standing alone on its
/// last line.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "kebab-case")]
pub enum WrapStyle {
    #[default]
    Auto,
    Balance,
    Pretty,
}

/// Where a run's lines may break: word-break, overflow-wrap and
/// line-break.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "camelCase")]
pub struct Breaks {
    #[serde(default)]
    pub word: WordBreak,
    #[serde(default)]
    pub overflow: OverflowWrap,
    #[serde(default)]
    pub line: LineBreak,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "kebab-case")]
pub enum WordBreak {
    #[default]
    Normal,
    BreakAll,
    KeepAll,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "kebab-case")]
pub enum OverflowWrap {
    #[default]
    Normal,
    BreakWord,
    Anywhere,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LineBreak {
    #[default]
    Auto,
    Loose,
    Normal,
    Strict,
    Anywhere,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Span {
    pub text: String,
    #[serde(default)]
    pub size: Option<f32>,
    #[serde(default)]
    pub weight: Option<f32>,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub italic: Option<bool>,
    #[serde(default)]
    pub letter_spacing: Option<f32>,
    /// word-spacing: room added to each space, in pixels.
    #[serde(default)]
    pub word_spacing: f32,
    /// Where its lines may break.
    #[serde(default)]
    pub breaks: Breaks,
    /// OpenType features, as CSS writes them: `"tnum" 1, "liga" 0`.
    #[serde(default)]
    pub features: Option<String>,
    /// Variable fonts' axes (font-variation-settings): `"wght" 650`.
    #[serde(default)]
    pub variations: Option<String>,
    /// font-stretch, as a ratio of the normal width.
    #[serde(default)]
    pub stretch: Option<f32>,
    /// An outline drawn along the glyphs' edges (-webkit-text-stroke).
    #[serde(default)]
    pub stroke: Option<TextStroke>,
    /// Lines over, under and through the text (text-decoration), the
    /// innermost box's last.
    #[serde(default)]
    pub decorations: Vec<Decoration>,
    /// Room kept before and after the text, as an inline box's padding,
    /// border and margin take.
    #[serde(default)]
    pub before: f32,
    #[serde(default)]
    pub after: f32,
    /// A box standing in the line in place of text (an inline-block, a
    /// picture…): the text makes room for it, and whoever made the span
    /// draws it.
    #[serde(default, rename = "box")]
    pub atomic: Option<Atomic>,
    /// `vertical-align`: text or a box raised or lowered in its line.
    #[serde(default)]
    pub valign: VAlign,
    /// Its own line height, where it may not be its text's.
    #[serde(default)]
    pub leading: Option<Leading>,
    /// The inline element it is in (`TextNode::inlines`); for a box
    /// standing in the line, the one the box is in. Its vertical-align
    /// and its parents' then place it, rather than `valign`.
    #[serde(default)]
    pub inline: Option<usize>,
    /// `visibility: hidden`: it takes its room and nothing of it is
    /// drawn, its shadow neither.
    #[serde(default)]
    pub hidden: bool,
    /// Where it is drawn from where it is laid out: by the relatively
    /// positioned inline elements it is in.
    #[serde(default)]
    pub moved: (f32, f32),
    /// The positioned inline element it is in, painted with the
    /// positioned boxes (`paint::Layered`), not with the text around it:
    /// how many boxes come before it in the document, and its z-index.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layer: Option<(usize, i32)>,
    /// The soft hyphens `hyphens: auto` put in `text`, and the lines each
    /// may end (`dom::hyphenate`, parley's `HyphenPoint`).
    #[serde(default)]
    pub hyphen_points: Vec<HyphenPoint>,
}

/// A soft hyphen hyphenation put in a span's text: where it is in the
/// span's text; where its word starts and the lines it may end start, in
/// the paragraph's (its spans' texts one after another); whether the
/// word is the paragraph's last.
#[derive(Deserialize, Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct HyphenPoint {
    pub at: u32,
    pub word: u32,
    pub starts: Vec<u32>,
    pub last: bool,
}

/// A line height, as CSS computes it: the font's (`normal`), a multiple
/// of the font size (a number, inherited as a number), or pixels (a
/// length or percentage, inherited as the length).
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum Leading {
    Normal,
    Times(f32),
    Px(f32),
}

/// A line along the edges of glyphs, centered on them: with sharp
/// corners (miters up to 4 times its width) as Chromium draws
/// -webkit-text-stroke, or joined as a canvas's `strokeText` says.
#[derive(Deserialize, Debug, Clone, PartialEq)]
pub struct TextStroke {
    pub width: f32,
    pub color: String,
    /// Drawn before the fill (paint-order: stroke), so the fill covers
    /// its inner half.
    #[serde(default)]
    pub first: bool,
    /// How its corners are joined: miter (default), round or bevel.
    #[serde(default)]
    pub join: Option<String>,
    /// How far a miter may reach, in widths.
    #[serde(default = "four")]
    pub miter: f32,
}

fn four() -> f32 {
    4.0
}

impl TextStroke {
    /// How it is stroked (a synthetic bold adds `widen` to its width).
    pub fn style(&self, widen: f64) -> vello::kurbo::Stroke {
        let join = match self.join.as_deref() {
            Some("round") => vello::kurbo::Join::Round,
            Some("bevel") => vello::kurbo::Join::Bevel,
            _ => vello::kurbo::Join::Miter,
        };
        vello::kurbo::Stroke::new(self.width as f64 + widen).with_join(join).with_miter_limit(self.miter as f64)
    }

    /// How far it can reach out of a glyph's outline: half its width, or
    /// at a miter up to its limit times that.
    pub fn reach(&self) -> f64 {
        let miters = matches!(self.join.as_deref(), None | Some("miter"));
        self.width as f64 / 2.0 * if miters { (self.miter as f64).max(1.0) } else { 1.0 }
    }
}

/// The size of a box in a line of text.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Atomic {
    /// Its margin box.
    pub width: f32,
    pub height: f32,
    /// Its baseline, from the top of its margin box; None is its bottom.
    #[serde(default)]
    pub baseline: Option<f32>,
    /// The narrowest it can be: what it adds to the min-content width of
    /// the text (0 for a picture sized by a percentage).
    #[serde(default)]
    pub min_width: f32,
}

/// The lines one box draws over its text and its in-flow descendants'
/// (text-decoration), resolved at that box: its color, thickness and
/// underline offset, and its font, from which the lines are placed.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Decoration {
    #[serde(default)]
    pub under: bool,
    #[serde(default)]
    pub over: bool,
    #[serde(default)]
    pub through: bool,
    #[serde(default)]
    pub style: LineStyle,
    pub color: String,
    #[serde(default)]
    pub thickness: Thickness,
    /// text-underline-offset in pixels; None is `auto`.
    #[serde(default)]
    pub offset: Option<f32>,
    /// text-decoration-skip-ink: underlines and overlines break around
    /// glyphs.
    #[serde(default = "yes")]
    pub skip_ink: bool,
    /// The box's font.
    pub size: f32,
    #[serde(default = "default_weight")]
    pub weight: f32,
    #[serde(default)]
    pub font: Option<String>,
    #[serde(default)]
    pub italic: bool,
    /// Which box draws the lines: a wavy line keeps its waves going
    /// across the box's runs on a line.
    #[serde(default)]
    pub id: u32,
    /// The box's `vertical-align` in its line: its baseline is the one
    /// an underline hangs from. None for a block, on its lines'.
    #[serde(default)]
    pub valign: Option<VAlign>,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum LineStyle {
    #[default]
    Solid,
    Double,
    Dotted,
    Dashed,
    Wavy,
}

/// text-decoration-thickness.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum Thickness {
    #[default]
    Auto,
    FromFont,
    Px(f32),
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "kebab-case")]
pub enum VAlign {
    #[default]
    Baseline,
    Sub,
    Super,
    TextTop,
    TextBottom,
    Middle,
    Top,
    Bottom,
    /// Raised by this many pixels (lowered when negative).
    Raise(f32),
}

impl TextNode {
    /// The runs to lay out: the spans, or the whole text as one.
    pub fn runs(&self) -> Vec<Span> {
        if !self.spans.is_empty() {
            return self.spans.clone();
        }
        vec![Span { text: self.text.clone(), ..Span::default() }]
    }
}

fn default_size() -> f32 {
    32.0
}

fn default_weight() -> f32 {
    400.0
}

#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "camelCase")]
pub struct Group {
    #[serde(default)]
    pub x: f64,
    #[serde(default)]
    pub y: f64,
    /// Degrees, clockwise.
    #[serde(default)]
    pub rotate: f64,
    #[serde(default = "one")]
    pub scale: f64,
    /// The point rotation and scale keep in place, in the group's own units.
    #[serde(default)]
    pub origin_x: f64,
    #[serde(default)]
    pub origin_y: f64,
    #[serde(default = "one")]
    pub opacity: f64,
    #[serde(default)]
    pub effects: Vec<Effect>,
    /// Its color filters (`render::fold`), in order, on display values.
    /// Applied to what it holds as one picture, as Chromium applies them
    /// to a layer: in floating point, clamped after each, the result held
    /// in 8 bits.
    #[serde(skip)]
    pub colors: Vec<ColorStep>,
    /// Replaces x, y, rotate, scale and the origin: [a, b, c, d, e, f].
    #[serde(default)]
    pub matrix: Option<[f64; 6]>,
    /// Seen in perspective: a 3×3 matrix, by rows, taking a point of the
    /// group's (x, y, 1) to its parent's (X, Y, W), at (X / W, Y / W).
    /// Applies after `matrix`. W must be positive over what the group
    /// holds; such a group has no clip, mask or effects of its own (put
    /// them on a group inside it).
    #[serde(default)]
    pub project: Option<[f64; 9]>,
    /// Draws only inside (or, with `exclude`, outside) this shape, in the
    /// group's own units.
    #[serde(default)]
    pub clip: Option<Clip>,
    /// Shows the children only where these nodes cover (by their alpha,
    /// or with `luminance`, by how light they are), as CSS's `mask-image`
    /// and `background-clip: text` do.
    #[serde(default)]
    pub mask: Option<Vec<Node>>,
    #[serde(default)]
    pub luminance: bool,
    /// How the group, drawn on its own, goes onto what is under it: a
    /// CSS `mix-blend-mode` (`multiply`, `screen`, ...), or a Porter-Duff
    /// operator (`source-in`, `source-out`, `xor`, ...). None draws it over.
    #[serde(default)]
    pub blend: Option<String>,
    /// Drawn on its own first, so blending inside it sees only what is in
    /// it (CSS's stacking contexts, `isolation: isolate`).
    #[serde(default)]
    pub isolate: bool,
    /// A canvas's bitmap, [width, height]: the children are drawn into a
    /// picture this big, a pixel to a unit (and clipped to it), which is
    /// then put in place (by `matrix`, and `project`) as a picture is,
    /// read bilinearly.
    #[serde(default)]
    pub bitmap: Option<[f64; 2]>,
    /// A canvas's bitmap repeated over this area of its own units, [x, y,
    /// width, height] (a canvas's pattern): read wrapped around both ways.
    #[serde(default)]
    pub tiles: Option<[f64; 4]>,
    /// Its effects work on linear values, as an SVG filter's do
    /// (color-interpolation-filters: linearRGB); otherwise on the
    /// sRGB-encoded ones, as CSS's filters do in Chromium.
    #[serde(default)]
    pub linear: bool,
    /// The bitmap's pixels as squares, unblended (`image-rendering:
    /// pixelated`).
    #[serde(default)]
    pub pixelated: bool,
    /// A box's `backdrop-filter`: until `backdrops` fills it in, a group
    /// of nothing that stands where the box's backdrop is drawn (under
    /// its background, inside its opacity), with these effects.
    #[serde(default)]
    pub backdrop: Vec<Effect>,
    /// The outermost group of a box with a backdrop filter: what is under
    /// it is drawn without the groups around it from here in.
    #[serde(default)]
    pub holds_backdrop: bool,
    /// Its effects read the content past this rectangle of its own units,
    /// [x0, y0, x1, y1], as the content inside it mirrored there (a
    /// backdrop filter's edges, as Skia's mirror tiling has them).
    #[serde(default)]
    pub mirror: Option<[f64; 4]>,
    #[serde(default)]
    pub children: Vec<Node>,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Clip {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    /// Per corner, clockwise from the top left.
    #[serde(default)]
    pub radii: [f64; 4],
    #[serde(default)]
    pub exclude: bool,
    /// A shape of its own (SVG path data) instead of the rounded box,
    /// which is then its bounds; filled even-odd with `even_odd`.
    #[serde(default)]
    pub path: Option<String>,
    #[serde(default)]
    pub even_odd: bool,
}

#[test]
fn long_paths_are_read_once() {
    let long: String = (0..400).map(|i| format!("M{i} 0L{i} 10")).collect();
    assert!(long.len() >= 1024);
    let (a, b) = (path(&long).unwrap(), path(&long).unwrap());
    assert!(std::rc::Rc::ptr_eq(&a, &b));
    assert_eq!(a.bounds, Rect::new(0.0, 0.0, 399.0, 10.0));
    // Another of the same length is another path.
    let other = long.replacen("M0 0", "M0 5", 1);
    assert_eq!(path(&other).unwrap().bounds, Rect::new(0.0, 0.0, 399.0, 10.0));
    assert!(!std::rc::Rc::ptr_eq(&a, &path(&other).unwrap()));
    assert!(path("nonsense").is_err());
}

impl Group {
    /// A group that only holds `children`.
    pub fn of(children: Vec<Node>) -> Group {
        Group {
            x: 0.0,
            y: 0.0,
            rotate: 0.0,
            scale: 1.0,
            origin_x: 0.0,
            origin_y: 0.0,
            opacity: 1.0,
            effects: Vec::new(),
            colors: Vec::new(),
            matrix: None,
            project: None,
            clip: None,
            mask: None,
            luminance: false,
            blend: None,
            isolate: false,
            bitmap: None,
            tiles: None,
            linear: false,
            pixelated: false,
            backdrop: Vec::new(),
            holds_backdrop: false,
            mirror: None,
            children,
        }
    }

    /// A copy of it holding `children` instead of its own.
    pub fn shell(&self, children: Vec<Node>) -> Group {
        Group {
            x: self.x,
            y: self.y,
            rotate: self.rotate,
            scale: self.scale,
            origin_x: self.origin_x,
            origin_y: self.origin_y,
            opacity: self.opacity,
            effects: self.effects.clone(),
            colors: self.colors.clone(),
            matrix: self.matrix,
            project: self.project,
            clip: self.clip.clone(),
            mask: self.mask.clone(),
            luminance: self.luminance,
            blend: self.blend.clone(),
            isolate: self.isolate,
            bitmap: self.bitmap,
            tiles: self.tiles,
            linear: self.linear,
            pixelated: self.pixelated,
            backdrop: self.backdrop.clone(),
            holds_backdrop: self.holds_backdrop,
            mirror: self.mirror,
            children,
        }
    }

    /// Whether it is drawn flat into a cell and then put in place by the
    /// effects pass: in perspective, or a canvas's bitmap.
    pub fn flat(&self) -> bool {
        self.project.is_some() || self.bitmap.is_some()
    }

    /// Whether blending inside it stops at it: what it holds is drawn on
    /// its own and put down as one picture.
    pub fn isolates(&self) -> bool {
        self.isolate || self.blend.is_some() || self.mask.is_some() || self.opacity < 1.0 || !self.effects.is_empty() || !self.colors.is_empty()
    }

    pub fn transform(&self) -> Affine {
        if let Some(m) = self.matrix {
            return Affine::new(m);
        }
        let origin = Point::new(self.origin_x, self.origin_y).to_vec2();
        Affine::translate((self.x, self.y))
            * Affine::translate(origin)
            * Affine::rotate(self.rotate.to_radians())
            * Affine::scale(self.scale)
            * Affine::translate(-origin)
    }
}

/// Puts in each backdrop filter's place (`Group::backdrop`) what was drawn
/// before it, filtered, as Chromium draws a `backdrop-filter`: everything
/// before the box within its backdrop root (the nearest group around it
/// that has opacity, effects, a mask, blending, a `clip-path`, is in
/// perspective, or holds a backdrop itself; else the frame, `page` under
/// it all), cut to the box (`mirror`: its edges mirrored for the
/// effects), worked on, and drawn where the box's backdrop goes, inside
/// its opacity, clips and mask. In document order, so one backdrop sees
/// the ones before it. A box in perspective, or in a box in perspective,
/// is an error: what is behind it would have to be projected back.
pub fn backdrops(nodes: &mut Vec<Node>, page: Option<Node>) -> Result<(), String> {
    fn find(nodes: &[Node], path: &mut Vec<usize>) -> bool {
        for (i, n) in nodes.iter().enumerate() {
            let Node::Group(g) = n else { continue };
            path.push(i);
            if !g.backdrop.is_empty() || find(&g.children, path) {
                return true;
            }
            path.pop();
        }
        false
    }
    fn at<'a>(nodes: &'a [Node], path: &[usize]) -> &'a Group {
        let Node::Group(g) = &nodes[path[0]] else { unreachable!("paths lead through groups") };
        if path.len() == 1 { g } else { at(&g.children, &path[1..]) }
    }
    fn at_mut<'a>(nodes: &'a mut [Node], path: &[usize]) -> &'a mut Group {
        let Node::Group(g) = &mut nodes[path[0]] else { unreachable!("paths lead through groups") };
        if path.len() == 1 { g } else { at_mut(&mut g.children, &path[1..]) }
    }
    // Where a filled-in backdrop draws in the frame (its box), for one
    // whose units are taken there by `t`.
    fn drawn_at(g: &Group, t: Affine) -> Option<Rect> {
        let [x0, y0, x1, y1] = g.mirror?;
        (g.backdrop.is_empty() && !g.effects.is_empty()).then(|| (t * g.transform()).transform_rect_bbox(Rect::new(x0, y0, x1, y1)))
    }
    // `nodes`, whose units `t` takes into the frame, without the backdrops
    // in them that draw nowhere near `near` (a backdrop holds a copy of
    // what is before it, so a page of them would hold copies of copies).
    fn copy(nodes: &[Node], t: Affine, near: Rect) -> Vec<Node> {
        let mut out = Vec::with_capacity(nodes.len());
        for n in nodes {
            match n {
                Node::Group(g) if g.flat() => out.push(n.clone()),
                Node::Group(g) => match drawn_at(g, t) {
                    Some(r) if !r.overlaps(near) => {}
                    Some(_) => out.push(n.clone()),
                    None => out.push(Node::Group(g.shell(copy(&g.children, t * g.transform(), near)))),
                },
                _ => out.push(n.clone()),
            }
        }
        out
    }
    // What is drawn before `path` in `list`: the nodes before it, and the
    // group it goes through with what is before it in there.
    fn before(list: &[Node], path: &[usize], t: Affine, near: Rect) -> Vec<Node> {
        let i = path[0];
        let mut out = copy(&list[..i], t, near);
        if path.len() > 1 {
            if let Node::Group(g) = &list[i] {
                out.push(Node::Group(g.shell(before(&g.children, &path[1..], t * g.transform(), near))));
            }
        }
        out
    }
    let roots = |g: &Group| {
        g.opacity < 1.0 || !g.effects.is_empty() || !g.colors.is_empty() || g.mask.is_some() || g.blend.is_some() || g.flat() || g.holds_backdrop || g.clip.as_ref().is_some_and(|c| c.path.is_some())
    };
    let mut path = Vec::new();
    while find(nodes, &mut path) {
        if (1..path.len()).any(|d| at(nodes, &path[..d]).flat()) {
            return Err("ngm can't draw a `backdrop-filter` on a box in perspective, or inside one, yet: turn it in 2D (`rotate()`, `scale()`), or leave the backdrop filter off while it turns in 3D".into());
        }
        // The groups around the marker, outermost first: `path[..d]` leads
        // to each. Those of the box itself (from its outermost) don't count.
        let own = (1..path.len()).rev().find(|&d| at(nodes, &path[..d]).holds_backdrop).unwrap_or(path.len());
        let root = (1..own).rev().find(|&d| roots(at(nodes, &path[..d])));
        let (list, rest): (&[Node], &[usize]) = match root {
            Some(d) => (&at(nodes, &path[..d]).children, &path[d..]),
            None => (nodes, &path[..]),
        };
        // From the frame to the root's units, and from those to the marker's.
        let start = root.unwrap_or(0) + 1;
        let outside = (1..start).fold(Affine::IDENTITY, |t, d| t * at(nodes, &path[..d]).transform());
        let into = (start..=path.len()).fold(Affine::IDENTITY, |t, d| t * at(nodes, &path[..d]).transform());
        // What the backdrop can read: its box, and as far as its effects
        // reach from it (in the marker's units, made the frame's).
        let marker = at(nodes, &path);
        let frame = outside * into;
        let reach: f64 = marker.backdrop.iter().map(Effect::reach).sum::<f64>() * frame.as_coeffs()[..4].iter().fold(0.0f64, |m, v| m.max(v.abs())) * 2.0 + 2.0;
        let near = marker.mirror.map_or(Rect::ZERO, |[x0, y0, x1, y1]| frame.transform_rect_bbox(Rect::new(x0, y0, x1, y1))).inflate(reach, reach);
        let mut drawn = before(list, rest, outside, near);
        if root.is_none() {
            drawn.splice(0..0, page.clone());
        }
        let mut under = Group::of(drawn);
        under.matrix = Some(into.inverse().as_coeffs());
        let marker = at_mut(nodes, &path);
        marker.effects = std::mem::take(&mut marker.backdrop);
        marker.children = vec![Node::Group(under)];
        path.clear();
    }
    Ok(())
}

/// Whether something in `nodes` blends with what is under it outside any
/// group that isolates it.
pub fn blends(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Group(g) => g.blend.is_some() || (!g.isolates() && blends(&g.children)),
        _ => false,
    })
}

/// Radii are about two standard deviations, as with CSS shadows.
#[derive(Deserialize, Serialize, Debug, Clone)]
#[serde(tag = "k", rename_all = "lowercase")]
pub enum Effect {
    Blur {
        radius: f64,
    },
    /// A blur of its own amount each way (an feGaussianBlur with two
    /// deviations: a rolling digit blurred down the page only; or a blur
    /// on a box scaled more one way than the other). Each as `Blur`'s
    /// radius.
    BlurBy {
        x: f64,
        y: f64,
    },
    Shadow {
        #[serde(default)]
        x: f64,
        #[serde(default)]
        y: f64,
        blur: f64,
        color: String,
        /// The shadow alone, without the content that casts it.
        #[serde(default)]
        only: bool,
        /// Not where the content is: cut out by its alpha made all or
        /// nothing, as a Figma export's shadow is (feComposite out of its
        /// `hardAlpha`), so it doesn't show through what is translucent.
        #[serde(default)]
        cut: bool,
        /// What casts it made thicker or thinner first (an feMorphology
        /// of its alpha before the blur: an outline, a spread).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        morph: Option<Morph>,
        /// Cast by the layer as it was, not by what the effects before
        /// it made, and put under that: one of several shadows under one
        /// picture (an SVG filter's; Figma's stacked shadows).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        source: bool,
        /// Inside the content, over it: where its alpha made all or
        /// nothing is and that alpha, moved and blurred, isn't (Figma's
        /// inner shadow, feComposite arithmetic).
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        inner: bool,
        /// Cast by the layer as it was, its alpha made all or nothing
        /// (Figma's `hardAlpha`): translucent content casts as if opaque.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        hard: bool,
        /// What casts it displaced (after `morph`, before the blur): a
        /// sticker's torn white border.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        displace: Option<Box<Displacement>>,
    },
    /// Each pixel's color through a matrix: rows for red, green and blue,
    /// each [r, g, b, offset], on display (sRGB-encoded) values, or linear
    /// ones in a group that says so (`Group::linear`); and alpha scaled by
    /// `opacity`. What CSS's color filters come to.
    Color {
        matrix: [f64; 12],
        #[serde(default = "one")]
        opacity: f64,
    },
    Glow {
        radius: f64,
        #[serde(default)]
        color: Option<String>,
        #[serde(default = "one")]
        strength: f64,
        /// The content made thicker or thinner before it is blurred.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        morph: Option<Morph>,
        /// As a shadow's.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        source: bool,
    },
    /// SVG's feMorphology.
    Morph(Morph),
    /// Each pixel's channels through tables of 256 bytes, unpremultiplied:
    /// red, green and blue through `rgb`, alpha through `alpha` (None
    /// leaves them), as Blink's FilterEffects make a canvas's
    /// `brightness()`, `contrast()`, `invert()` and `opacity()`. `red`,
    /// `green` and `blue` are a channel's own, in place of `rgb` (SVG's
    /// feComponentTransfer); in linear light in a group that says so.
    Table {
        #[serde(default)]
        rgb: Option<Transfer>,
        #[serde(default)]
        alpha: Option<Transfer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        red: Option<Transfer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        green: Option<Transfer>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        blue: Option<Transfer>,
    },
    /// SVG's feDisplacementMap.
    Displace(Displacement),
}

/// SVG's feDisplacementMap: each pixel taken from where the map moves it,
/// `x` across and `y` down (in the group's units) times the map's channel
/// (0 red to 3 alpha, `channels` for each way) less a half, from the
/// nearest pixel. The map is a filter's picture (`map`, a
/// `noise::Picture`'s name, its values unencoded) over `at` (x, y, width,
/// height in the group's units).
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
pub struct Displacement {
    pub x: f64,
    pub y: f64,
    pub channels: [u8; 2],
    pub map: String,
    pub at: [f64; 4],
}

impl Displacement {
    /// How far it can move the content.
    pub fn reach(&self) -> f64 {
        self.x.abs().max(self.y.abs()) / 2.0 + 1.0
    }
}

/// Each channel (premultiplied) the most (`dilate`) or the least of it
/// within `x` across and `y` down either way, in the group's units:
/// SVG's feMorphology. Skia rounds them to whole pixels where it runs,
/// and takes at most 256.
#[derive(Deserialize, Serialize, Debug, Clone, Copy, PartialEq)]
pub struct Morph {
    pub x: f64,
    pub y: f64,
    pub dilate: bool,
}

impl Morph {
    /// How far it can reach past the content.
    pub fn reach(&self) -> f64 {
        if self.dilate { self.x.max(self.y).max(0.0) } else { 0.0 }
    }
}

/// A component transfer function (SVG's feComponentTransfer), with the
/// parameters in single precision, as Blink keeps them.
#[derive(Deserialize, Serialize, Debug, Clone, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Transfer {
    Linear { slope: f32, intercept: f32 },
    Table { values: Vec<f32> },
    Discrete { values: Vec<f32> },
    Gamma { amplitude: f32, exponent: f32, offset: f32 },
}

impl Transfer {
    /// Its table, as Blink makes it (`fe_component_transfer.cc`), each
    /// value clamped and truncated to a byte: a line in single precision
    /// (`slope * i + 255 * intercept` of floats; 1.3 × 10 makes 13, not
    /// 12.99), a table and a gamma curve in double, a step's value
    /// (255 × it) in single. A table or steps of no values change nothing.
    pub fn bytes(&self) -> [u8; 256] {
        let byte = |v: f64| v.clamp(0.0, 255.0) as u8;
        std::array::from_fn(|i| match self {
            Transfer::Linear { slope, intercept } => byte((slope * i as f32 + 255.0 * intercept) as f64),
            Transfer::Discrete { values } => {
                let n = values.len();
                if n == 0 {
                    return i as u8;
                }
                let k = (((i * n) as f64 / 255.0) as usize).min(n - 1);
                byte((255.0 * values[k]) as f64)
            }
            Transfer::Gamma { amplitude, exponent, offset } => byte(255.0 * (*amplitude as f64 * (i as f64 / 255.0).powf(*exponent as f64) + *offset as f64)),
            Transfer::Table { values } => {
                let n = values.len();
                if n == 0 {
                    return i as u8;
                }
                let c = i as f64 / 255.0;
                let k = (c * (n - 1) as f64) as usize;
                let (v1, v2) = (values[k] as f64, values[(k + 1).min(n - 1)] as f64);
                byte(255.0 * (v1 + (c * (n - 1) as f64 - k as f64) * (v2 - v1)))
            }
        })
    }
}

/// A step of a layer's color filters (`Group::colors`).
#[derive(Debug, Clone, PartialEq)]
pub enum ColorStep {
    /// Rows for red, green and blue of [r, g, b, offset], then a scale for
    /// alpha; the result clamped.
    Matrix([f64; 13]),
    /// Tables of bytes, read at the channel's nearest byte; None leaves
    /// the channels.
    Table { rgb: Option<[u8; 256]>, alpha: Option<[u8; 256]> },
}

/// A table effect's four tables, red, green, blue and alpha (the
/// identity where it has none); None for another effect.
pub fn tables(e: &Effect) -> Option<[[u8; 256]; 4]> {
    let Effect::Table { rgb, alpha, red, green, blue } = e else { return None };
    let same: [u8; 256] = std::array::from_fn(|i| i as u8);
    let of = |t: Option<&Transfer>| t.map_or(same, Transfer::bytes);
    Some([of(red.as_ref().or(rgb.as_ref())), of(green.as_ref().or(rgb.as_ref())), of(blue.as_ref().or(rgb.as_ref())), of(alpha.as_ref())])
}

/// The displacement an effect makes or casts with.
pub fn displacement(e: &Effect) -> Option<&Displacement> {
    match e {
        Effect::Displace(d) => Some(d),
        Effect::Shadow { displace: Some(d), .. } => Some(d),
        _ => None,
    }
}

impl Effect {
    /// How far past the content this effect can paint.
    pub fn reach(&self) -> f64 {
        match self {
            Effect::Blur { radius } => radius * 1.5,
            Effect::Glow { radius, morph, .. } => radius * 1.5 + morph.map_or(0.0, |m| m.reach()),
            Effect::BlurBy { x, y } => x.max(*y) * 1.5,
            Effect::Shadow { x, y, blur, morph, displace, .. } => blur * 1.5 + x.abs().max(y.abs()) + morph.map_or(0.0, |m| m.reach()) + displace.as_ref().map_or(0.0, |d| d.reach()),
            Effect::Morph(m) => m.reach(),
            Effect::Displace(d) => d.reach(),
            Effect::Color { .. } | Effect::Table { .. } => 0.0,
        }
    }
}

/// `#rgb`, `#rgba`, `#rrggbb`, `#rrggbbaa`, or a few names.
pub fn color(s: &str) -> Result<Color, String> {
    let named = match s {
        "white" => Some([255, 255, 255, 255]),
        "black" => Some([0, 0, 0, 255]),
        "transparent" => Some([0, 0, 0, 0]),
        _ => None,
    };
    if let Some([r, g, b, a]) = named {
        return Ok(Color::from_rgba8(r, g, b, a));
    }
    let hex = s.strip_prefix('#').ok_or_else(|| format!("not a color: {s:?}"))?;
    let digit = |c: u8| -> Result<u8, String> {
        (c as char).to_digit(16).map(|d| d as u8).ok_or_else(|| format!("not a color: {s:?}"))
    };
    let b = hex.as_bytes();
    let (r, g, bl, a) = match b.len() {
        3 | 4 => {
            let v = |i: usize| digit(b[i]).map(|d| d * 17);
            (v(0)?, v(1)?, v(2)?, if b.len() == 4 { v(3)? } else { 255 })
        }
        6 | 8 => {
            let v = |i: usize| Ok::<u8, String>(digit(b[i])? * 16 + digit(b[i + 1])?);
            (v(0)?, v(2)?, v(4)?, if b.len() == 8 { v(6)? } else { 255 })
        }
        _ => return Err(format!("not a color: {s:?}")),
    };
    Ok(Color::from_rgba8(r, g, bl, a))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_rates_as_ratios() {
        assert_eq!(rate(30.0), (30, 1));
        assert_eq!(rate(29.97), (2997, 100));
        assert_eq!(rate(23.976), (2997, 125));
        assert_eq!(rate(30000.0 / 1001.0), (30000, 1001));
        assert_eq!(rate(1.0 / 3.0), (1, 3));
        assert_eq!(rate(0.5), (1, 2));
    }

    #[test]
    fn colors() {
        assert_eq!(color("#fff").unwrap().to_rgba8().to_u8_array(), [255, 255, 255, 255]);
        assert_eq!(color("#11223380").unwrap().to_rgba8().to_u8_array(), [0x11, 0x22, 0x33, 0x80]);
        assert!(color("red").is_err());
    }

    #[test]
    fn nodes() {
        let json = r##"[{"k":"rect","x":1,"y":2,"width":3,"height":4,"fill":"#000"},
            {"k":"group","x":5,"effects":[{"k":"shadow","y":18,"blur":36,"color":"#0009"}],
             "children":[{"k":"text","text":"hi","size":40}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        assert_eq!(nodes.len(), 2);
        let Node::Group(g) = &nodes[1] else { panic!() };
        assert_eq!(g.effects[0].reach(), 36.0 * 1.5 + 18.0);
    }
}

