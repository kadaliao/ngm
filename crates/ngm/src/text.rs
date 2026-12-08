//! Text shaped with parley from the system's fonts, cached by everything that
//! changes the shape, so a title held on screen is shaped once.

use std::borrow::Cow;
use std::ops::Range;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parley::{Alignment, AlignmentOptions, FontContext, FontFamily, FontFeatures, FontStyle, FontVariations, FontWeight, InlineBox, VerticalAlign, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty};

use crate::display::{Atomic, Decoration, LineStyle, Thickness, VAlign};
use vello::kurbo::{Affine, BezPath, Circle, Join, PathEl, Point, Rect, Shape, Stroke};
use vello::peniko::{Color, Fill, StyleRef};
use vello::{Glyph, Scene};

use crate::display::TextNode;

const DEFAULT_FONT: &str = "system-ui, Helvetica Neue, Helvetica, Arial, sans-serif";
/// Past this many layouts the cache starts over: changing text (a counter)
/// must not grow it without end.
const CACHE_LIMIT: usize = 4096;

#[derive(Hash, PartialEq, Eq)]
struct RunKey {
    text: String,
    size: u32,
    weight: u32,
    font: Option<String>,
    italic: bool,
    spacing: u32,
    features: Option<String>,
    before: u32,
    after: u32,
    atomic: Option<[u32; 3]>,
    valign: (u8, u32),
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    runs: Vec<RunKey>,
    max_width: Option<u32>,
    align: u8,
    line_height: Option<u32>,
    /// The block's font: size, weight, family.
    strut: (u32, u32, Option<String>),
    /// Cut short: -webkit-line-clamp, text-overflow's width.
    clamp: Option<u32>,
    ellipsis: Option<u32>,
}

/// A run with the node's defaults filled in.
#[derive(Clone)]
struct Run {
    text: String,
    size: f32,
    weight: f32,
    font: String,
    italic: bool,
    spacing: f32,
    features: Option<String>,
    before: f32,
    after: f32,
    atomic: Option<Atomic>,
    valign: VAlign,
}

/// The character an inline box stands on in the text.
const BOX: char = '\u{FFFC}';

/// The inline boxes of run `i`: room before it, the box it is, room after
/// it. (`fragments` finds a box's run from its id.)
fn box_id(i: usize, which: u64) -> u64 {
    i as u64 * 4 + which
}

fn vertical(v: VAlign) -> VerticalAlign {
    match v {
        VAlign::Baseline => VerticalAlign::BASELINE,
        VAlign::Sub => VerticalAlign::SUB,
        VAlign::Super => VerticalAlign::SUPER,
        VAlign::TextTop => VerticalAlign::TEXT_TOP,
        VAlign::TextBottom => VerticalAlign::TEXT_BOTTOM,
        VAlign::Middle => VerticalAlign::MIDDLE,
        VAlign::Top => VerticalAlign::TOP,
        VAlign::Bottom => VerticalAlign::BOTTOM,
        VAlign::Raise(px) => VerticalAlign::length(px),
    }
}

fn valign_key(v: VAlign) -> (u8, u32) {
    match v {
        VAlign::Baseline => (0, 0),
        VAlign::Sub => (1, 0),
        VAlign::Super => (2, 0),
        VAlign::TextTop => (3, 0),
        VAlign::TextBottom => (4, 0),
        VAlign::Middle => (5, 0),
        VAlign::Top => (6, 0),
        VAlign::Bottom => (7, 0),
        VAlign::Raise(px) => (8, px.to_bits()),
    }
}

fn runs(node: &TextNode) -> Vec<Run> {
    node.runs()
        .into_iter()
        .map(|s| Run {
            text: s.text,
            size: s.size.unwrap_or(node.size),
            weight: s.weight.unwrap_or(node.weight),
            font: s.font.or_else(|| node.font.clone()).unwrap_or_else(|| DEFAULT_FONT.to_string()),
            italic: s.italic.unwrap_or(node.italic),
            spacing: s.letter_spacing.unwrap_or(node.letter_spacing),
            features: s.features,
            before: s.before,
            after: s.after,
            atomic: s.atomic,
            valign: s.valign,
        })
        .collect()
}

/// Lays out runs as one paragraph, within `max_width`: the layout, and
/// where each run is in its text.
fn build(fonts: &mut FontContext, layouts: &mut LayoutContext<u32>, runs: &[Run], node: &TextNode, max_width: Option<f32>, align: u8) -> (Layout<u32>, Vec<Range<usize>>) {
    // Room before and after a run is an inline box on a character of its
    // own.
    let mut text = String::new();
    let mut ranges = Vec::with_capacity(runs.len());
    let mut boxes = Vec::new();
    for (i, r) in runs.iter().enumerate() {
        let start = text.len();
        if r.before > 0.0 {
            boxes.push(InlineBox { id: box_id(i, 0), index: text.len(), width: r.before, height: 0.0, baseline: None, vertical_align: VerticalAlign::BASELINE });
            text.push(BOX);
        }
        if let Some(a) = r.atomic {
            // Aligned in the line by the style around it: the span's own,
            // which is its parent's.
            boxes.push(InlineBox { id: box_id(i, 1), index: text.len(), width: a.width, height: a.height, baseline: a.baseline, vertical_align: vertical(r.valign) });
            text.push(BOX);
        } else {
            text.push_str(&r.text);
        }
        if r.after > 0.0 {
            boxes.push(InlineBox { id: box_id(i, 2), index: text.len(), width: r.after, height: 0.0, baseline: None, vertical_align: VerticalAlign::BASELINE });
            text.push(BOX);
        }
        ranges.push(start..text.len());
    }
    let mut builder = layouts.ranged_builder(fonts, &text, 1.0, true);
    // None is CSS's `normal`: the font's own ascent, descent and gap.
    let line_height = node.line_height.map_or(LineHeight::MetricsRelative(1.0), LineHeight::FontSizeRelative);
    builder.push_default(StyleProperty::LineHeight(line_height));
    // Each line's strut, as CSS has it: the block's own font.
    builder.push_default(StyleProperty::FontSize(node.size));
    builder.push_default(StyleProperty::FontWeight(FontWeight::new(node.weight)));
    builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(node.font.clone().unwrap_or_else(|| DEFAULT_FONT.to_string())))));
    for b in boxes {
        builder.push_inline_box(b);
    }
    for (i, r) in runs.iter().enumerate() {
        let range = ranges[i].clone();
        builder.push(StyleProperty::Brush(i as u32), range.clone());
        builder.push(StyleProperty::FontSize(r.size), range.clone());
        builder.push(StyleProperty::FontWeight(FontWeight::new(r.weight)), range.clone());
        builder.push(StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(r.font.clone()))), range.clone());
        // font-optical-sizing: auto, as browsers do: fonts with an optical
        // size axis (SF Pro, Inter…) get the size drawn.
        builder.push(StyleProperty::FontVariations(FontVariations::Source(Cow::Owned(format!("\"opsz\" {}", r.size)))), range.clone());
        if r.spacing != 0.0 {
            builder.push(StyleProperty::LetterSpacing(r.spacing), range.clone());
        }
        if r.italic {
            builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
        }
        if let Some(f) = &r.features {
            builder.push(StyleProperty::FontFeatures(FontFeatures::Source(Cow::Owned(f.clone()))), range.clone());
        }
        if r.atomic.is_none() && r.valign != VAlign::Baseline {
            builder.push(StyleProperty::VerticalAlign(vertical(r.valign)), range.clone());
        }
    }
    let mut layout = builder.build(&text);
    let alignment = match align {
        1 => Alignment::Center,
        2 => Alignment::End,
        3 => Alignment::Justify,
        _ => Alignment::Start,
    };
    layout.set_alignment(alignment, AlignmentOptions::default());
    layout.break_all_lines(max_width);
    (layout, ranges)
}

const ELLIPSIS: &str = "\u{2026}";

/// The runs cut short, where the text says (None if it needn't be): the
/// lines after the first `clamp` dropped and the last one kept ending in
/// an ellipsis (-webkit-line-clamp), and lines wider than `fit` cut to
/// end in one (text-overflow). `dots` is the ellipsis's width. A line is
/// cut between characters, at the last that leaves room for it within
/// `fit`, or the width the text wraps in.
fn truncate(layout: &Layout<u32>, runs: &[Run], ranges: &[Range<usize>], clamp: Option<usize>, fit: Option<f32>, wrap: Option<f32>, dots: f32) -> Option<Vec<Run>> {
    let lines: Vec<_> = layout.lines().collect();
    let clamped = clamp.is_some_and(|n| n > 0 && lines.len() > n);
    let shown = if clamped { clamp.unwrap_or(0) } else { lines.len() };
    // Each line kept: the part of the text kept, and whether an ellipsis
    // ends it.
    let mut kept: Vec<(Range<usize>, bool)> = Vec::with_capacity(shown);
    let mut changed = clamped;
    // Where a box stands in the text.
    let box_at = |id: u64| {
        let (i, which) = ((id / 4) as usize, id % 4);
        let r = &ranges[i];
        match which {
            0 => r.start,
            1 => r.start + if runs[i].before > 0.0 { BOX.len_utf8() } else { 0 },
            _ => r.end - BOX.len_utf8(),
        }
    };
    for (k, line) in lines[..shown].iter().enumerate() {
        let range = line.text_range();
        let last = clamped && k + 1 == shown;
        // Spaces at the end of a line hang: they overflow nothing.
        let m = line.metrics();
        let over = fit.is_some_and(|w| m.advance - m.hanging_advance > w + 0.01);
        if !last && !over {
            kept.push((range, false));
            continue;
        }
        changed = true;
        let room = fit.or(wrap).unwrap_or(f32::INFINITY) - dots;
        let mut end = range.start;
        'items: for item in line.items() {
            match item {
                PositionedLayoutItem::GlyphRun(g) => {
                    let mut x = g.offset();
                    for c in g.run().visual_clusters() {
                        x += c.advance();
                        if x > room + 0.01 {
                            break 'items;
                        }
                        end = end.max(c.text_range().end);
                    }
                }
                PositionedLayoutItem::InlineBox(b) => {
                    if b.x + b.width > room + 0.01 {
                        break 'items;
                    }
                    end = end.max(box_at(b.id) + BOX.len_utf8());
                }
            }
        }
        // A clamped line that fits whole ends in the ellipsis after its
        // last word, not its spaces.
        if !over {
            let text: String = runs.iter().zip(ranges).filter(|(_, r)| r.start < end && r.end > range.start).map(|(run, r)| run_text(run, r, range.start..end)).collect();
            end -= text.len() - text.trim_end().len();
        }
        kept.push((range.start..end, true));
    }
    if !changed {
        return None;
    }
    // The runs again, each with what is kept of it; the ellipsis goes in
    // the run of the last character kept on its line (or the line's first).
    let mut out: Vec<Run> = runs.iter().map(|r| Run { text: String::new(), before: 0.0, after: 0.0, atomic: None, ..r.clone() }).collect();
    for (line, ends) in &kept {
        let mut owner = None;
        for (i, (run, r)) in runs.iter().zip(ranges).enumerate() {
            if r.end <= line.start || r.start >= line.end.max(line.start + 1) {
                continue;
            }
            owner.get_or_insert(i);
            let o = &mut out[i];
            if run.before > 0.0 && line.contains(&r.start) {
                o.before = run.before;
            }
            if run.after > 0.0 && line.contains(&(r.end - BOX.len_utf8())) && line.end >= r.end {
                o.after = run.after;
            }
            if run.atomic.is_some() {
                let at = box_at(box_id(i, 1));
                if line.contains(&at) && line.end >= at + BOX.len_utf8() {
                    o.atomic = run.atomic;
                    o.text = run.text.clone();
                }
            } else {
                let part = run_text(run, r, line.clone());
                if !part.is_empty() {
                    owner = Some(i);
                }
                o.text.push_str(&part);
            }
        }
        if *ends {
            let i = owner.unwrap_or(0);
            if out[i].atomic.is_some() {
                // Text and a box can't share a run: the ellipsis in a run
                // of its own would shift every span after it.
                continue;
            }
            out[i].text.push_str(ELLIPSIS);
            // A line cut short before its own break keeps the break.
            let full = lines.iter().find(|l| l.text_range().start == line.start).map(|l| l.text_range());
            if let Some(full) = full
                && line.end < full.end
                && !clamped
            {
                let tail: String = runs.iter().zip(ranges).map(|(run, r)| run_text(run, r, line.end..full.end)).collect();
                if tail.ends_with('\n') {
                    out[i].text.push('\n');
                }
            }
        }
    }
    Some(out)
}

/// The part of a run's own text within `within` (bytes of the paragraph).
fn run_text(run: &Run, r: &Range<usize>, within: Range<usize>) -> String {
    if run.atomic.is_some() {
        return String::new();
    }
    let start = r.start + if run.before > 0.0 { BOX.len_utf8() } else { 0 };
    let (a, b) = (within.start.max(start), within.end.min(start + run.text.len()));
    if a >= b {
        return String::new();
    }
    run.text.get(a - start..b - start).unwrap_or("").to_string()
}

pub struct Text {
    fonts: FontContext,
    layouts: LayoutContext<u32>,
    cache: HashMap<Key, Layout<u32>>,
    /// The web fonts added, by key.
    registered: HashSet<String>,
    /// Faces fetched only once text needs them: those for a part of
    /// Unicode, as a browser does (a CJK font comes in a hundred pieces).
    pending: Vec<crate::fonts::Face>,
    public: std::path::PathBuf,
    /// Runs (font and text) already checked against `pending`.
    checked: HashSet<(String, String)>,
    /// A font that text needed and that couldn't be had: the frame fails
    /// rather than come out in another font.
    failed: Option<String>,
    /// The ascent and underline thickness of boxes' fonts, by font.
    box_fonts: HashMap<(String, u32, u32, bool), (f64, f64)>,
}

/// Chromium on macOS gives Times, Helvetica and Courier 15% more ascent
/// than the fonts say, "to closely match the vertical metrics of their
/// Microsoft counterparts" (Blink's font_metrics.cc): their lines are taller
/// and the text sits lower. Copies of the three with that ascent in `hhea`
/// join the system's families ahead of the originals (the generic serif,
/// sans-serif and monospace are these families too).
fn chromium_mac_fonts() -> &'static [Arc<Vec<u8>>] {
    static FONTS: std::sync::OnceLock<Vec<Arc<Vec<u8>>>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        ["Times", "Helvetica", "Courier"]
            .iter()
            .filter_map(|name| std::fs::read(format!("/System/Library/Fonts/{name}.ttc")).ok())
            .filter_map(|mut data| raise_ascent(&mut data).then(|| Arc::new(data)))
            .collect()
    })
}

/// Adds 15% of ascent + descent to the ascent of every face in a font file
/// (a collection or a single font); false if it isn't one.
fn raise_ascent(data: &mut [u8]) -> bool {
    let u16_at = |d: &[u8], i: usize| d.get(i..i + 2).map(|b| u16::from_be_bytes([b[0], b[1]]));
    let u32_at = |d: &[u8], i: usize| d.get(i..i + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let faces: Vec<usize> = if data.starts_with(b"ttcf") {
        let n = u32_at(data, 8).unwrap_or(0) as usize;
        (0..n).filter_map(|i| u32_at(data, 12 + 4 * i).map(|o| o as usize)).collect()
    } else {
        vec![0]
    };
    let mut done = HashSet::new();
    for face in faces {
        let Some(tables) = u16_at(data, face + 4) else { return false };
        let hhea = (0..tables as usize)
            .map(|i| face + 12 + 16 * i)
            .find(|&r| data.get(r..r + 4) == Some(b"hhea"))
            .and_then(|r| u32_at(data, r + 8));
        let Some(at) = hhea.map(|o| o as usize) else { return false };
        if !done.insert(at) || data.len() < at + 8 {
            continue;
        }
        let ascent = i16::from_be_bytes([data[at + 4], data[at + 5]]) as f32;
        let descent = i16::from_be_bytes([data[at + 6], data[at + 7]]) as f32;
        let raised = (ascent + ((ascent - descent) * 0.15).round()).min(i16::MAX as f32) as i16;
        data[at + 4..at + 6].copy_from_slice(&raised.to_be_bytes());
    }
    !done.is_empty()
}

impl Default for Text {
    fn default() -> Text {
        let mut fonts = FontContext::new();
        if cfg!(target_os = "macos") {
            for data in chromium_mac_fonts() {
                let data: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
                fonts.collection.register_fonts(parley::fontique::Blob::new(data), None);
            }
        }
        Text {
            fonts,
            layouts: LayoutContext::new(),
            cache: HashMap::new(),
            registered: HashSet::new(),
            pending: Vec::new(),
            public: std::path::PathBuf::new(),
            checked: HashSet::new(),
            failed: None,
            box_fonts: HashMap::new(),
        }
    }
}

fn align_code(align: Option<&str>) -> u8 {
    match align {
        Some("center") => 1,
        Some("right") | Some("end") => 2,
        Some("justify") => 3,
        _ => 0,
    }
}

impl Text {
    /// Adds the faces of `@font-face` rules and `FontFace`s: those for a
    /// part of Unicode wait until text has a character in it; the others
    /// are fetched now. `public` is where `staticFile()` names files.
    pub fn add_faces(&mut self, faces: Vec<crate::fonts::Face>, public: &std::path::Path) -> Result<(), String> {
        self.public = public.to_path_buf();
        let (lazy, now): (Vec<_>, Vec<_>) = faces.into_iter().partition(|f| crate::fonts::unicode_ranges(&f.unicode_range).is_some_and(|r| r != [(0, 0x10FFFF)]));
        self.pending.extend(lazy);
        self.checked.clear();
        if !now.is_empty() {
            let loaded = crate::fonts::load(&now, public)?;
            self.register(&loaded);
        }
        Ok(())
    }

    /// Fetches the waiting faces `runs` need: of a family they name, for a
    /// character they have.
    fn fetch_needed(&mut self, runs: &[Run]) {
        if self.pending.is_empty() {
            return;
        }
        let new: Vec<&Run> = runs.iter().filter(|r| !self.checked.contains(&(r.font.clone(), r.text.clone()))).collect();
        if new.is_empty() {
            return;
        }
        if self.checked.len() > CACHE_LIMIT {
            self.checked.clear();
        }
        for r in &new {
            self.checked.insert((r.font.clone(), r.text.clone()));
        }
        let runs = new;
        let mut needed = Vec::new();
        self.pending.retain(|f| {
            let ranges = crate::fonts::unicode_ranges(&f.unicode_range).unwrap_or_default();
            let wanted = runs.iter().any(|r| {
                r.font.split(',').any(|name| name.trim().trim_matches(|c| c == '"' || c == '\'').eq_ignore_ascii_case(&f.family))
                    && r.text.chars().any(|c| ranges.iter().any(|(a, b)| (*a..=*b).contains(&(c as u32))))
            });
            if wanted {
                needed.push(f.clone());
            }
            !wanted
        });
        if needed.is_empty() {
            return;
        }
        match crate::fonts::load(&needed, &self.public) {
            Ok(loaded) => self.register(&loaded),
            Err(e) => {
                self.failed.get_or_insert(e);
            }
        }
    }

    /// The font that text needed and couldn't get since the last call.
    pub fn take_error(&mut self) -> Option<String> {
        self.failed.take()
    }

    /// Adds web fonts, as `@font-face` would: each joins its family (one
    /// the system has too), ahead of the faces already there.
    pub fn register(&mut self, faces: &[crate::fonts::Loaded]) {
        use parley::fontique::{Blob, FontInfoOverride, UnicodeRangeSet};
        let mut added = false;
        for f in faces {
            if !self.registered.insert(f.key.clone()) {
                continue;
            }
            let ranges = f.ranges.as_ref().map(|r| UnicodeRangeSet::new(r.iter().map(|(a, b)| *a..=*b)));
            let style = f.style.map(|s| match s {
                1 => FontStyle::Italic,
                2 => FontStyle::Oblique(None),
                _ => FontStyle::Normal,
            });
            let data: Arc<dyn AsRef<[u8]> + Send + Sync> = f.data.clone();
            self.fonts.collection.register_fonts(
                Blob::new(data),
                Some(FontInfoOverride {
                    family_name: Some(&f.family),
                    weight: f.weight.map(FontWeight::new),
                    style,
                    unicode_range: ranges.as_ref(),
                    ..Default::default()
                }),
            );
            added = true;
        }
        if added {
            // Text laid out before may now be in another font.
            self.cache.clear();
        }
    }

    /// The layout of `node` within `max_width` (None: lines break only
    /// where the text says).
    fn layout_within(&mut self, node: &TextNode, max_width: Option<f32>) -> &Layout<u32> {
        let runs = runs(node);
        self.fetch_needed(&runs);
        let key = Key {
            runs: runs
                .iter()
                .map(|r| RunKey {
                    text: r.text.clone(),
                    size: r.size.to_bits(),
                    weight: r.weight.to_bits(),
                    font: Some(r.font.clone()),
                    italic: r.italic,
                    spacing: r.spacing.to_bits(),
                    features: r.features.clone(),
                    before: r.before.to_bits(),
                    after: r.after.to_bits(),
                    atomic: r.atomic.map(|a| [a.width.to_bits(), a.height.to_bits(), a.baseline.map_or(u32::MAX, f32::to_bits)]),
                    valign: valign_key(r.valign),
                })
                .collect(),
            max_width: max_width.map(f32::to_bits),
            align: align_code(node.align.as_deref()),
            line_height: node.line_height.map(f32::to_bits),
            strut: (node.size.to_bits(), node.weight.to_bits(), node.font.clone()),
            clamp: node.clamp,
            ellipsis: node.ellipsis.map(f32::to_bits),
        };
        if self.cache.len() >= CACHE_LIMIT && !self.cache.contains_key(&key) {
            self.cache.clear();
        }
        let (fonts, layouts) = (&mut self.fonts, &mut self.layouts);
        let align = key.align;
        self.cache.entry(key).or_insert_with(|| {
            let (layout, ranges) = build(fonts, layouts, &runs, node, max_width, align);
            if node.clamp.is_none() && node.ellipsis.is_none() {
                return layout;
            }
            // The ellipsis, in the block's font.
            let dots = [Run { text: ELLIPSIS.into(), size: node.size, weight: node.weight, font: node.font.clone().unwrap_or_else(|| DEFAULT_FONT.to_string()), italic: node.italic, spacing: 0.0, features: None, before: 0.0, after: 0.0, atomic: None, valign: VAlign::Baseline }];
            let room = build(fonts, layouts, &dots, node, None, 0).0.width();
            match truncate(&layout, &runs, &ranges, node.clamp.map(|n| n as usize), node.ellipsis, max_width, room) {
                Some(cut) => build(fonts, layouts, &cut, node, max_width, align).0,
                None => layout,
            }
        })
    }

    fn layout(&mut self, node: &TextNode) -> &Layout<u32> {
        self.layout_within(node, node.max_width)
    }

    /// Where the text's box sits in its parent's units: `x` names the edge
    /// `align` says, `y` the top.
    fn origin(&mut self, node: &TextNode) -> (f64, f64, f64, f64) {
        let align = align_code(node.align.as_deref());
        let layout = self.layout(node);
        let (w, h) = (node.max_width.unwrap_or(layout.width()) as f64, layout.height() as f64);
        let x = match align {
            1 => node.x - w / 2.0,
            2 => node.x - w,
            _ => node.x,
        };
        (x, node.y, w, h)
    }

    /// The size of the text laid out within `max_width` (None: on as few
    /// lines as its breaks allow): the widest line, and the height of all
    /// lines. A `max_width` of 0 gives the narrowest it can be.
    pub fn measure(&mut self, node: &TextNode, max_width: Option<f32>) -> (f32, f32) {
        let layout = self.layout_within(node, max_width);
        if max_width == Some(0.0) {
            return (layout.calculate_content_widths().min, layout.height());
        }
        (layout.width(), layout.height())
    }

    /// Where each span's text (with the room before and after it) is: one
    /// rectangle per line it is on, in its parent's units, from the top of
    /// the font's ascent to the bottom of its descent.
    pub fn fragments(&mut self, node: &TextNode) -> Vec<(usize, Rect)> {
        let (x, y, _, _) = self.origin(node);
        let layout = self.layout(node);
        let mut out: Vec<(usize, Rect)> = Vec::new();
        for line in layout.lines() {
            let m = line.metrics();
            let mut parts: Vec<(usize, f64, f64)> = Vec::new();
            let (mut top, mut bottom) = (f64::MAX, f64::MIN);
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        let rm = run.run().font_metrics();
                        let base = run.baseline() as f64;
                        top = top.min(base - rm.ascent as f64);
                        bottom = bottom.max(base + rm.descent.abs() as f64);
                        let x0 = run.offset() as f64;
                        parts.push((run.style().brush as usize, x0, x0 + run.advance() as f64));
                    }
                    PositionedLayoutItem::InlineBox(b) => {
                        parts.push(((b.id / 4) as usize, b.x as f64, (b.x + b.width) as f64));
                    }
                }
            }
            if top > bottom {
                top = m.block_min_coord as f64;
                bottom = m.block_max_coord as f64;
            }
            // A span's pieces on a line make one fragment.
            let start = out.len();
            for (span, x0, x1) in parts {
                match out[start..].iter_mut().find(|(s, _)| *s == span) {
                    Some((_, r)) => {
                        r.x0 = r.x0.min(x + x0);
                        r.x1 = r.x1.max(x + x1);
                    }
                    None => out.push((span, Rect::new(x + x0, y + top, x + x1, y + bottom))),
                }
            }
        }
        out
    }

    /// Where the boxes standing in the text are (`Span::atomic`), by
    /// span, in the text's parent's units: their margin boxes.
    pub fn boxes(&mut self, node: &TextNode) -> Vec<(usize, Rect)> {
        let (x, y, _, _) = self.origin(node);
        let layout = self.layout(node);
        let mut out = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::InlineBox(b) = item
                    && b.id % 4 == 1
                {
                    let (bx, by) = (x + b.x as f64, y + b.y as f64);
                    out.push(((b.id / 4) as usize, Rect::new(bx, by, bx + b.width as f64, by + b.height as f64)));
                }
            }
        }
        out
    }

    /// The baselines of the text's first and last lines, in its parent's
    /// units; None for no lines.
    pub fn baselines(&mut self, node: &TextNode) -> Option<(f64, f64)> {
        let (_, y, _, _) = self.origin(node);
        let layout = self.layout(node);
        let first = layout.lines().next()?.metrics().baseline as f64;
        let last = layout.lines().last()?.metrics().baseline as f64;
        Some((y + first, y + last))
    }

    /// The box the text covers, in its parent's units.
    pub fn bounds(&mut self, node: &TextNode) -> Rect {
        let (x, y, w, h) = self.origin(node);
        Rect::new(x, y, x + w, y + h)
    }

    /// The ascent and the underline thickness of the font a box drawing
    /// text decorations has.
    fn box_metrics(&mut self, d: &Decoration) -> (f64, f64) {
        let key = (d.font.clone().unwrap_or_else(|| DEFAULT_FONT.to_string()), d.size.to_bits(), d.weight.to_bits(), d.italic);
        if let Some(m) = self.box_fonts.get(&key) {
            return *m;
        }
        let node = TextNode {
            text: "x".into(),
            x: 0.0,
            y: 0.0,
            size: d.size,
            weight: d.weight,
            font: d.font.clone(),
            color: None,
            align: None,
            max_width: None,
            letter_spacing: 0.0,
            line_height: None,
            italic: d.italic,
            opacity: 1.0,
            spans: Vec::new(),
            clamp: None,
            ellipsis: None,
        };
        let layout = self.layout(&node);
        let m = layout
            .lines()
            .flat_map(|l| l.items().collect::<Vec<_>>())
            .find_map(|item| match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    let m = run.run().font_metrics();
                    Some((m.ascent as f64, m.underline_size as f64))
                }
                _ => None,
            })
            .unwrap_or((d.size as f64 * 0.8, 0.0));
        self.box_fonts.insert(key, m);
        m
    }

    /// Draws the text in `color`, or each span in its own, and the lines
    /// its boxes draw over, under and through it.
    pub fn draw(&mut self, scene: &mut Scene, node: &TextNode, transform: Affine, color: Color, opacity: f32) -> Result<(), String> {
        let spans = node.runs();
        let colors: Vec<Color> = spans
            .iter()
            .map(|s| s.color.as_deref().map(crate::display::color).transpose().map(|c| c.unwrap_or(color).multiply_alpha(opacity)))
            .collect::<Result<_, _>>()?;
        // The fonts of the boxes drawing lines, before the layout is
        // borrowed.
        let mut fonts: HashMap<u32, (f64, f64)> = HashMap::new();
        for d in spans.iter().flat_map(|s| &s.decorations) {
            if !fonts.contains_key(&d.id) {
                let m = self.box_metrics(d);
                fonts.insert(d.id, m);
            }
        }
        let (x, y, _, _) = self.origin(node);
        let transform = transform * Affine::translate((x, y));
        // Lines are whole pixels where the text isn't turned or scaled.
        let snap = match transform.as_coeffs() {
            [a, b, c, d, tx, ty] if a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 => Some((tx, ty)),
            _ => None,
        };
        let layout = self.layout(node);
        for line in layout.lines() {
            let lm = line.metrics();
            // Where each box's lines start on the line: its waves run on
            // across its runs.
            let mut starts: HashMap<u32, f64> = HashMap::new();
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    for d in spans.get(run.style().brush as usize).map_or(&[][..], |s| &s.decorations[..]) {
                        let e = starts.entry(d.id).or_insert(f64::MAX);
                        *e = e.min(run.offset() as f64);
                    }
                }
            }
            // White space hanging at the end isn't decorated.
            let end = (lm.offset + lm.advance - lm.hanging_advance) as f64;
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let r = run.run();
                let i = run.style().brush as usize;
                let lines = match spans.get(i) {
                    Some(span) if !span.decorations.is_empty() => {
                        let at = Decorated { line_baseline: lm.baseline as f64, end, snap, fonts: &fonts, starts: &starts, opacity };
                        at.lines(&run, span)?
                    }
                    _ => Vec::new(),
                };
                // Underlines and overlines go under the text, lines
                // through it over.
                let mut ink = None;
                for l in lines.iter().filter(|l| l.kind != Kind::Through) {
                    l.draw(scene, transform, &run, &mut ink);
                }
                let paint = colors.get(i).copied().unwrap_or(color);
                let coords: Vec<i16> = r.normalized_coords().iter().map(|c| c.to_bits()).collect();
                let glyphs: Vec<Glyph> = run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y }).collect();
                let draw = |scene: &mut Scene, style: StyleRef<'_>, brush: Color| {
                    scene
                        .draw_glyphs(r.font())
                        .font_size(r.font_size())
                        .transform(transform)
                        .normalized_coords(&coords)
                        .brush(brush)
                        .draw(style, glyphs.iter().copied());
                };
                // -webkit-text-stroke: over the fill, or under it.
                let stroke = match spans.get(i).and_then(|s| s.stroke.as_ref()) {
                    Some(st) => Some((st, crate::display::color(&st.color)?.multiply_alpha(opacity))),
                    None => None,
                };
                let outline = stroke.map(|(st, _)| Stroke::new(st.width as f64).with_join(Join::Miter).with_miter_limit(4.0));
                if let (Some((st, c)), Some(k)) = (stroke, &outline)
                    && st.first
                {
                    draw(scene, k.into(), c);
                }
                draw(scene, Fill::NonZero.into(), paint);
                if let (Some((st, c)), Some(k)) = (stroke, &outline)
                    && !st.first
                {
                    draw(scene, k.into(), c);
                }
                for l in lines.iter().filter(|l| l.kind == Kind::Through) {
                    l.draw(scene, transform, &run, &mut ink);
                }
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind {
    Under,
    Over,
    Through,
}

/// What a run's decorations are placed from: its line, the fonts of the
/// boxes drawing them, and where on the line each box's lines start.
struct Decorated<'a> {
    line_baseline: f64,
    /// The end of the line's text, hanging white space left out.
    end: f64,
    /// The text's offset on the page, when lines snap to whole pixels.
    snap: Option<(f64, f64)>,
    fonts: &'a HashMap<u32, (f64, f64)>,
    starts: &'a HashMap<u32, f64>,
    opacity: f32,
}

/// One line of a decoration over a run, as Chromium places it.
#[derive(Debug)]
struct DecoLine {
    kind: Kind,
    style: LineStyle,
    color: Color,
    x0: f64,
    x1: f64,
    /// Its top edge.
    y: f64,
    /// Its thickness as drawn, and as given (`thick`; a wave's, and where
    /// the lines are placed from).
    t: f64,
    thick: f64,
    /// Where the box's lines start on the line: the phase of a wave.
    start: f64,
    skip_ink: bool,
    /// The text's offset on the page, when lines snap to whole pixels.
    snap: Option<(f64, f64)>,
}

impl Decorated<'_> {
    fn lines(&self, run: &parley::GlyphRun<'_, u32>, span: &crate::display::Span) -> Result<Vec<DecoLine>, String> {
        let font = run.run().font_metrics();
        let ascent = (font.ascent as f64).round();
        let base = run.baseline() as f64;
        let snap = |v: f64| match self.snap {
            Some((_, ty)) => (v + ty).round() - ty,
            None => v,
        };
        let snap_x = |v: f64| match self.snap {
            Some((tx, _)) => (v + tx).round() - tx,
            None => v,
        };
        let x0 = run.offset() as f64;
        let x1 = (x0 + run.advance() as f64).min(self.end.max(x0));
        if x1 <= x0 {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        for d in &span.decorations {
            let (box_ascent, box_underline) = self.fonts.get(&d.id).copied().unwrap_or((d.size as f64 * 0.8, 0.0));
            let auto = || {
                let v = (d.size as f64 / 10.0).max(1.0);
                (v, v.floor())
            };
            // Chromium floors a thickness from the font, and rounds one
            // given.
            let (thick, t) = match d.thickness {
                Thickness::Auto => auto(),
                Thickness::FromFont if box_underline > 0.0 => (box_underline.max(1.0), box_underline.floor().max(1.0)),
                Thickness::FromFont => auto(),
                Thickness::Px(v) => (v as f64, (v as f64).round().max(1.0)),
            };
            let color = crate::display::color(&d.color)?.multiply_alpha(self.opacity);
            let start = snap_x(self.starts.get(&d.id).copied().unwrap_or(x0));
            let (x0, x1) = (snap_x(x0), snap_x(x1));
            let mut add = |kind: Kind, y: f64| out.push(DecoLine { kind, style: d.style, color, x0, x1, y, t, thick, start, skip_ink: d.skip_ink && kind != Kind::Through, snap: self.snap });
            if d.under {
                // From the baseline of the box drawing it, whatever text
                // inside it is raised.
                let from = match d.valign {
                    None | Some(VAlign::Baseline) => self.line_baseline,
                    Some(v) if v == span.valign => base,
                    Some(_) => return Err("ngm can't draw an underline over text raised apart from the box that draws it (vertical-align) yet".into()),
                };
                add(Kind::Under, snap(from + d.offset.map_or((thick / 2.0).ceil(), |o| o as f64)));
            }
            if d.over {
                add(Kind::Over, snap(base - ascent) - t);
            }
            if d.through {
                // Two thirds of the way down the box's ascent, from the top
                // of this text's.
                let box_ascent = box_ascent.round();
                add(Kind::Through, snap(base - ascent + (2.0 * box_ascent / 3.0 - thick / 2.0).round()));
            }
        }
        Ok(out)
    }
}

impl DecoLine {
    /// The second line of a double line: below, or above for an
    /// overline.
    fn second(&self) -> f64 {
        let gap = (self.thick + 1.5).floor();
        if self.kind == Kind::Over { self.y - gap } else { self.y + gap }
    }

    /// A wave's middle, and how far it swings either side of it.
    fn wave(&self) -> (f64, f64, f64) {
        // A wave as long as 4 × (thickness + 0.75), on whole pixels.
        let period = 2.0 * (2.0 * self.thick).floor() + 3.0;
        let swing = 0.866 * period / 4.0 - 0.35;
        // Clear of the text by its thickness and a pixel, from the top of
        // the line it stands for; through the text, on that top.
        let middle = match self.kind {
            Kind::Under => self.y + self.thick + 1.0,
            Kind::Over => self.y - self.thick - 1.0,
            Kind::Through => self.y,
        };
        (middle, swing, period)
    }

    /// Dots and dashes are a stroke as wide as given, on the rows of a line
    /// that width rounded: their middle, and that width (whose dots and
    /// dashes they are).
    fn dashes(&self) -> (f64, f64) {
        let w = self.thick.round().max(1.0);
        let ty = self.snap.map_or(0.0, |s| s.1);
        let middle = (self.y + self.thick / 2.0 + ty).floor() - ty;
        (if w % 2.0 == 1.0 { middle + 0.5 } else { middle }, w)
    }

    /// The rows the line covers.
    fn band(&self) -> (f64, f64) {
        match self.style {
            LineStyle::Dotted | LineStyle::Dashed => {
                let (m, _) = self.dashes();
                (m - self.thick / 2.0, m + self.thick / 2.0)
            }
            LineStyle::Double => {
                let y2 = self.second();
                (self.y.min(y2), self.y.max(y2) + self.t)
            }
            LineStyle::Wavy => {
                let (m, a, _) = self.wave();
                (m - a - self.thick / 2.0, m + a + self.thick / 2.0)
            }
            _ => (self.y, self.y + self.t),
        }
    }

    fn draw(&self, scene: &mut Scene, transform: Affine, run: &parley::GlyphRun<'_, u32>, ink: &mut Option<Vec<BezPath>>) {
        let (top, bottom) = self.band();
        // Where the line breaks around glyphs (text-decoration-skip-ink).
        let mut keep = vec![(self.x0, self.x1)];
        if self.skip_ink {
            let glyphs = ink.get_or_insert_with(|| outlines(run));
            let dilate = self.thick.min(13.0);
            for g in glyphs.iter() {
                if let Some((a, b)) = crossing(g, top, bottom) {
                    let (a, b) = (a - dilate, b + dilate);
                    keep = keep.into_iter().flat_map(|(l, r)| [(l, r.min(a)), (l.max(b), r)]).filter(|(l, r)| r > l).collect();
                }
            }
            if keep.is_empty() {
                return;
            }
        }
        let clipped = keep.len() != 1 || keep[0] != (self.x0, self.x1);
        let mut fill = BezPath::new();
        let mut rect = |x0: f64, y: f64, x1: f64, h: f64| fill.extend(Rect::new(x0, y, x1, y + h).path_elements(0.1));
        let t = self.t;
        let len = self.x1 - self.x0;
        let mut needs_clip = clipped;
        let mut wave = None;
        match self.style {
            LineStyle::Solid => rect(self.x0, self.y, self.x1, t),
            LineStyle::Double => {
                rect(self.x0, self.y, self.x1, t);
                rect(self.x0, self.second(), self.x1, t);
            }
            // Square dots a dot apart from the start up to 3px; round ones
            // beyond, spaced to end on a dot.
            LineStyle::Dotted => {
                let (middle, w) = self.dashes();
                let (top, h) = (middle - self.thick / 2.0, self.thick);
                if w <= 3.0 {
                    let mut x = self.x0;
                    while x < self.x1 {
                        rect(x, top, (x + w).min(self.x1), h);
                        x += 2.0 * w;
                    }
                } else {
                    let n = ((len - w) / (2.0 * w)).round().max(0.0);
                    let step = if n > 0.0 { (len - w) / n } else { 0.0 };
                    for k in 0..=(n as usize) {
                        fill.extend(Circle::new((self.x0 + w / 2.0 + k as f64 * step, middle), h / 2.0).path_elements(0.05));
                    }
                }
            }
            // Dashes three times as long as thick up to 2px, twice beyond,
            // spaced to end on a dash.
            LineStyle::Dashed => {
                let (middle, w) = self.dashes();
                let (top, h) = (middle - self.thick / 2.0, self.thick);
                let (dash, gap) = if w < 3.0 { (3.0 * w, 2.0 * w) } else { (2.0 * w, w) };
                let n = ((len - dash) / (dash + gap)).round();
                if n < 1.0 {
                    rect(self.x0, top, self.x1, h);
                } else {
                    let step = (len - dash) / n;
                    for k in 0..=(n as usize) {
                        let x = self.x0 + k as f64 * step;
                        rect(x, top, x + dash, h);
                    }
                }
            }
            // S-shaped curves, starting down from the middle where the
            // box's lines start.
            LineStyle::Wavy => {
                let (middle, swing, period) = self.wave();
                let reach = swing / 0.2887;
                let mut path = BezPath::new();
                let mut x = self.start + ((self.x0 - self.start) / period).floor() * period;
                path.move_to((x, middle));
                while x < self.x1 {
                    path.curve_to((x + period / 2.0, middle + reach), (x + period / 2.0, middle - reach), (x + period, middle));
                    x += period;
                }
                wave = Some(path);
                needs_clip = true;
            }
        }
        if needs_clip {
            let mut clip = BezPath::new();
            for (l, r) in &keep {
                clip.extend(Rect::new(*l, top - 1.0, *r, bottom + 1.0).path_elements(0.1));
            }
            scene.push_clip_layer(Fill::NonZero, transform, &clip);
        }
        if !fill.is_empty() {
            scene.fill(Fill::NonZero, transform, self.color, None, &fill);
        }
        if let Some(path) = wave {
            scene.stroke(&Stroke::new(self.thick), transform, self.color, None, &path);
        }
        if needs_clip {
            scene.pop_layer();
        }
    }
}

/// The outlines of a run's glyphs, placed in the text (y down).
fn outlines(run: &parley::GlyphRun<'_, u32>) -> Vec<BezPath> {
    use skrifa::MetadataProvider;
    let r = run.run();
    let data = r.font();
    let Ok(font) = skrifa::FontRef::from_index(data.data.as_ref(), data.index) else { return Vec::new() };
    let coords: Vec<skrifa::instance::NormalizedCoord> = r.normalized_coords().iter().map(|c| skrifa::instance::NormalizedCoord::from_bits(c.to_bits())).collect();
    let glyphs = font.outline_glyphs();
    let size = skrifa::instance::Size::new(r.font_size());
    let mut out = Vec::new();
    for g in run.positioned_glyphs() {
        let Some(outline) = glyphs.get(skrifa::GlyphId::new(g.id)) else { continue };
        let mut pen = Pen(BezPath::new());
        if outline.draw(skrifa::outline::DrawSettings::unhinted(size, skrifa::instance::LocationRef::new(&coords)), &mut pen).is_ok() {
            let mut path = pen.0;
            path.apply_affine(Affine::new([1.0, 0.0, 0.0, -1.0, g.x as f64, g.y as f64]));
            out.push(path);
        }
    }
    out
}

struct Pen(BezPath);

impl skrifa::outline::OutlinePen for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.move_to((x as f64, y as f64));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.line_to((x as f64, y as f64));
    }
    fn quad_to(&mut self, cx0: f32, cy0: f32, x: f32, y: f32) {
        self.0.quad_to((cx0 as f64, cy0 as f64), (x as f64, y as f64));
    }
    fn curve_to(&mut self, cx0: f32, cy0: f32, cx1: f32, cy1: f32, x: f32, y: f32) {
        self.0.curve_to((cx0 as f64, cy0 as f64), (cx1 as f64, cy1 as f64), (x as f64, y as f64));
    }
    fn close(&mut self) {
        self.0.close_path();
    }
}

/// The leftmost and rightmost x where an outline is between two rows.
fn crossing(path: &BezPath, top: f64, bottom: f64) -> Option<(f64, f64)> {
    let mut span: Option<(f64, f64)> = None;
    let mut add = |x: f64| span = Some(span.map_or((x, x), |(a, b)| (a.min(x), b.max(x))));
    let mut segments = Vec::new();
    let (mut first, mut last) = (Point::ZERO, Point::ZERO);
    vello::kurbo::flatten(path, 0.05, |el| match el {
        PathEl::MoveTo(p) => {
            first = p;
            last = p;
        }
        PathEl::LineTo(p) => {
            segments.push((last, p));
            last = p;
        }
        PathEl::ClosePath => {
            segments.push((last, first));
            last = first;
        }
        _ => {}
    });
    for (a, b) in segments {
        if a.y.max(b.y) < top || a.y.min(b.y) > bottom {
            continue;
        }
        if a.y == b.y {
            add(a.x);
            add(b.x);
            continue;
        }
        let at = |y: f64| ((y - a.y) / (b.y - a.y)).clamp(0.0, 1.0);
        let (t0, t1) = (at(top), at(bottom));
        add(a.x + (b.x - a.x) * t0);
        add(a.x + (b.x - a.x) * t1);
    }
    span
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The lines of a run of text's decorations: kind, top from the
    /// baseline, thickness.
    fn decorations(text: &mut Text, json: &str) -> Vec<(Kind, f64, f64)> {
        let node: TextNode = serde_json::from_str(json).unwrap();
        let spans = node.runs();
        let mut fonts = HashMap::new();
        for d in spans.iter().flat_map(|s| &s.decorations) {
            let m = text.box_metrics(d);
            fonts.insert(d.id, m);
        }
        let layout = text.layout(&node);
        let mut out = Vec::new();
        for line in layout.lines() {
            let lm = line.metrics();
            let starts = HashMap::new();
            let at = Decorated { line_baseline: lm.baseline as f64, end: f64::MAX, snap: None, fonts: &fonts, starts: &starts, opacity: 1.0 };
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    for l in at.lines(&run, &spans[run.style().brush as usize]).unwrap() {
                        out.push((l.kind, l.y - run.baseline() as f64, l.t));
                    }
                }
            }
        }
        out
    }

    #[test]
    fn decorations_where_chromium_puts_them() {
        let mut text = Text::default();
        let all = |size: u32, thickness: &str| format!(r##"{{"text":"","spans":[{{"text":"Hxg","size":{size},"font":"Arial","decorations":[{{"under":true,"over":true,"through":true,"color":"#000","size":{size},"font":"Arial","id":1{thickness}}}]}}]}}"##);
        use Kind::*;
        // Measured in Chromium: thickness size / 10 floored; the underline
        // ceil(half of it) below the baseline, the overline on the ascent,
        // the line-through two thirds of the way down it.
        assert_eq!(decorations(&mut text, &all(20, "")), [(Under, 1.0, 2.0), (Over, -20.0, 2.0), (Through, -7.0, 2.0)]);
        assert_eq!(decorations(&mut text, &all(48, "")), [(Under, 3.0, 4.0), (Over, -47.0, 4.0), (Through, -17.0, 4.0)]);
        assert_eq!(decorations(&mut text, &all(19, "")), [(Under, 1.0, 1.0), (Over, -18.0, 1.0), (Through, -7.0, 1.0)]);
        // A thickness given is rounded; from the font, floored (Arial's
        // is 150/2048 em).
        assert_eq!(decorations(&mut text, &all(20, r#","thickness":{"px":2.5}"#)), [(Under, 2.0, 3.0), (Over, -21.0, 3.0), (Through, -7.0, 3.0)]);
        assert_eq!(decorations(&mut text, &all(100, r#","thickness":"from-font""#))[0], (Under, 4.0, 7.0));
        // A box's lines over smaller text: the box's thickness, through
        // the text's own top.
        let mixed = r##"{"text":"","size":48,"font":"Arial","spans":[{"text":"x","size":20,"font":"Arial","decorations":[{"through":true,"color":"#000","size":48,"font":"Arial","id":2}]}]}"##;
        assert_eq!(decorations(&mut text, mixed), [(Through, 8.0, 4.0)]);
    }

    #[test]
    fn cut_short_with_an_ellipsis() {
        let mut text = Text::default();
        let node = |json: &str| serde_json::from_str::<TextNode>(json).unwrap();
        let words = "A sentence much too long for its box, which goes on and on and on";
        let one = text.measure(&node(r#"{"text":"A","size":20,"font":"Helvetica"}"#), None).1;
        // text-overflow: one line, cut to end within the box.
        let (w, h) = text.measure(&node(&format!(r#"{{"text":"{words}","size":20,"font":"Helvetica","ellipsis":150}}"#)), None);
        assert!(w <= 150.0 && w > 120.0, "{w}");
        assert_eq!(h, one);
        // -webkit-line-clamp: two lines, as wide as the text wraps.
        let clamped = node(&format!(r#"{{"text":"{words}","size":20,"font":"Helvetica","clamp":2}}"#));
        let (w, h) = text.measure(&clamped, Some(150.0));
        assert!(w <= 150.0, "{w}");
        assert_eq!(h, 2.0 * one);
        // Text that fits is left alone.
        let short = node(r#"{"text":"Short","size":20,"font":"Helvetica","clamp":2,"ellipsis":150}"#);
        let plain = node(r#"{"text":"Short","size":20,"font":"Helvetica"}"#);
        assert_eq!(text.measure(&short, None), text.measure(&plain, None));
    }

    #[test]
    fn ascent_raised_by_fifteen_percent() {
        // A minimal font: an offset table with one table, hhea.
        let mut f = vec![0u8; 12 + 16 + 36];
        f[4..6].copy_from_slice(&1u16.to_be_bytes());
        f[12..16].copy_from_slice(b"hhea");
        f[20..24].copy_from_slice(&28u32.to_be_bytes());
        f[28 + 4..28 + 6].copy_from_slice(&1577i16.to_be_bytes());
        f[28 + 6..28 + 8].copy_from_slice(&(-471i16).to_be_bytes());
        assert!(raise_ascent(&mut f));
        assert_eq!(i16::from_be_bytes([f[32], f[33]]), 1577 + 307);
        assert_eq!(i16::from_be_bytes([f[34], f[35]]), -471);
        assert!(!raise_ascent(&mut [0u8; 4]));
    }
}
