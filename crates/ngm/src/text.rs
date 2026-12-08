//! Text shaped with parley from the system's fonts, cached by everything that
//! changes the shape, so a title held on screen is shaped once.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parley::{Alignment, AlignmentOptions, FontContext, FontFamily, FontFeatures, FontStyle, FontVariations, FontWeight, InlineBox, VerticalAlign, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty};

use crate::display::{Atomic, VAlign};
use vello::kurbo::{Affine, Join, Rect, Stroke};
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
}

/// A run with the node's defaults filled in.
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
        };
        if self.cache.len() >= CACHE_LIMIT && !self.cache.contains_key(&key) {
            self.cache.clear();
        }
        let (fonts, layouts) = (&mut self.fonts, &mut self.layouts);
        let align = key.align;
        self.cache.entry(key).or_insert_with(|| {
            // Room before and after a run is an inline box on a character of
            // its own.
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
                    // Aligned in the line by the style around it: the
                    // span's own, which is its parent's.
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
                // font-optical-sizing: auto, as browsers do: fonts with an
                // optical size axis (SF Pro, Inter…) get the size drawn.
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
            layout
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

    /// Draws the text in `color`, or each span in its own.
    pub fn draw(&mut self, scene: &mut Scene, node: &TextNode, transform: Affine, color: Color, opacity: f32) -> Result<(), String> {
        let spans = node.runs();
        let colors: Vec<Color> = spans
            .iter()
            .map(|s| s.color.as_deref().map(crate::display::color).transpose().map(|c| c.unwrap_or(color).multiply_alpha(opacity)))
            .collect::<Result<_, _>>()?;
        let (x, y, _, _) = self.origin(node);
        let transform = transform * Affine::translate((x, y));
        let layout = self.layout(node);
        for line in layout.lines() {
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let r = run.run();
                let i = run.style().brush as usize;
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
                let Some(span) = spans.get(i) else { continue };
                // Lines through the text, from the size alone: the fonts' own
                // metrics would differ only slightly.
                let size = r.font_size() as f64;
                let thick = (size / 14.0).max(1.0);
                let (x0, base) = (run.offset() as f64, run.baseline() as f64);
                let mut line_at = |dy: f64| {
                    let rect = Rect::new(x0, base + dy - thick / 2.0, x0 + run.advance() as f64, base + dy + thick / 2.0);
                    scene.fill(Fill::NonZero, transform, paint, None, &rect);
                };
                if span.underline {
                    line_at(size * 0.11);
                }
                if span.strike {
                    line_at(-size * 0.3);
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
