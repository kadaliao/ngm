//! Text shaped with parley from the system's fonts, cached by everything that
//! changes the shape, so a title held on screen is shaped once.

use std::borrow::Cow;
use std::collections::HashMap;

use parley::{Alignment, AlignmentOptions, FontContext, FontFamily, FontStyle, FontWeight, Layout, LayoutContext, LineHeight, PositionedLayoutItem, StyleProperty};
use vello::kurbo::{Affine, Rect};
use vello::peniko::{Color, Fill};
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
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    runs: Vec<RunKey>,
    max_width: Option<u32>,
    align: u8,
    line_height: Option<u32>,
}

/// A run with the node's defaults filled in.
struct Run {
    text: String,
    size: f32,
    weight: f32,
    font: String,
    italic: bool,
    spacing: f32,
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
        })
        .collect()
}

pub struct Text {
    fonts: FontContext,
    layouts: LayoutContext<u32>,
    cache: HashMap<Key, Layout<u32>>,
}

impl Default for Text {
    fn default() -> Text {
        Text { fonts: FontContext::new(), layouts: LayoutContext::new(), cache: HashMap::new() }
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
    /// The layout of `node` within `max_width` (None: lines break only
    /// where the text says).
    fn layout_within(&mut self, node: &TextNode, max_width: Option<f32>) -> &Layout<u32> {
        let runs = runs(node);
        let key = Key {
            runs: runs
                .iter()
                .map(|r| RunKey { text: r.text.clone(), size: r.size.to_bits(), weight: r.weight.to_bits(), font: Some(r.font.clone()), italic: r.italic, spacing: r.spacing.to_bits() })
                .collect(),
            max_width: max_width.map(f32::to_bits),
            align: align_code(node.align.as_deref()),
            line_height: node.line_height.map(f32::to_bits),
        };
        if self.cache.len() >= CACHE_LIMIT && !self.cache.contains_key(&key) {
            self.cache.clear();
        }
        let (fonts, layouts) = (&mut self.fonts, &mut self.layouts);
        let align = key.align;
        self.cache.entry(key).or_insert_with(|| {
            let text: String = runs.iter().map(|r| r.text.as_str()).collect();
            let mut builder = layouts.ranged_builder(fonts, &text, 1.0, true);
            // None is CSS's `normal`: the font's own ascent, descent and gap.
            let line_height = node.line_height.map_or(LineHeight::MetricsRelative(1.0), LineHeight::FontSizeRelative);
            builder.push_default(StyleProperty::LineHeight(line_height));
            let mut start = 0;
            for (i, r) in runs.iter().enumerate() {
                let range = start..start + r.text.len();
                start = range.end;
                builder.push(StyleProperty::Brush(i as u32), range.clone());
                builder.push(StyleProperty::FontSize(r.size), range.clone());
                builder.push(StyleProperty::FontWeight(FontWeight::new(r.weight)), range.clone());
                builder.push(StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(r.font.clone()))), range.clone());
                if r.spacing != 0.0 {
                    builder.push(StyleProperty::LetterSpacing(r.spacing), range.clone());
                }
                if r.italic {
                    builder.push(StyleProperty::FontStyle(FontStyle::Italic), range.clone());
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
                scene
                    .draw_glyphs(r.font())
                    .font_size(r.font_size())
                    .transform(transform)
                    .normalized_coords(&coords)
                    .brush(paint)
                    .draw(Fill::NonZero, run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y }));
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
