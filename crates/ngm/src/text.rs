//! Text shaped with parley from the system's fonts, cached by everything that
//! changes the shape, so a title held on screen is shaped once.

use std::borrow::Cow;
use std::collections::HashMap;

use parley::{Alignment, AlignmentOptions, FontContext, FontFamily, FontWeight, Layout, LayoutContext, PositionedLayoutItem, StyleProperty};
use vello::kurbo::{Affine, Rect};
use vello::peniko::{Color, Fill};
use vello::{Glyph, Scene};

use crate::display::TextNode;

const DEFAULT_FONT: &str = "system-ui, Helvetica Neue, Helvetica, Arial, sans-serif";
/// Past this many layouts the cache starts over: changing text (a counter)
/// must not grow it without end.
const CACHE_LIMIT: usize = 4096;

#[derive(Hash, PartialEq, Eq)]
struct Key {
    text: String,
    size: u32,
    weight: u32,
    font: Option<String>,
    max_width: Option<u32>,
    align: u8,
    spacing: u32,
}

pub struct Text {
    fonts: FontContext,
    layouts: LayoutContext<()>,
    cache: HashMap<Key, Layout<()>>,
}

impl Default for Text {
    fn default() -> Text {
        Text { fonts: FontContext::new(), layouts: LayoutContext::new(), cache: HashMap::new() }
    }
}

fn align_code(align: Option<&str>) -> u8 {
    match align {
        Some("center") => 1,
        Some("right") => 2,
        _ => 0,
    }
}

impl Text {
    fn layout(&mut self, node: &TextNode) -> &Layout<()> {
        let key = Key {
            text: node.text.clone(),
            size: node.size.to_bits(),
            weight: node.weight.to_bits(),
            font: node.font.clone(),
            max_width: node.max_width.map(f32::to_bits),
            align: align_code(node.align.as_deref()),
            spacing: node.letter_spacing.to_bits(),
        };
        if self.cache.len() >= CACHE_LIMIT && !self.cache.contains_key(&key) {
            self.cache.clear();
        }
        let (fonts, layouts) = (&mut self.fonts, &mut self.layouts);
        let align = key.align;
        self.cache.entry(key).or_insert_with(|| {
            let family = node.font.as_deref().unwrap_or(DEFAULT_FONT);
            let mut builder = layouts.ranged_builder(fonts, &node.text, 1.0, true);
            builder.push_default(StyleProperty::FontSize(node.size));
            builder.push_default(StyleProperty::FontWeight(FontWeight::new(node.weight)));
            builder.push_default(StyleProperty::FontFamily(FontFamily::Source(Cow::Owned(family.to_string()))));
            if node.letter_spacing != 0.0 {
                builder.push_default(StyleProperty::LetterSpacing(node.letter_spacing));
            }
            let mut layout = builder.build(&node.text);
            let alignment = match align {
                1 => Alignment::Center,
                2 => Alignment::End,
                _ => Alignment::Start,
            };
            layout.set_alignment(alignment, AlignmentOptions::default());
            layout.break_all_lines(node.max_width);
            layout
        })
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

    /// The box the text covers, in its parent's units.
    pub fn bounds(&mut self, node: &TextNode) -> Rect {
        let (x, y, w, h) = self.origin(node);
        Rect::new(x, y, x + w, y + h)
    }

    pub fn draw(&mut self, scene: &mut Scene, node: &TextNode, transform: Affine, color: Color) {
        let (x, y, _, _) = self.origin(node);
        let transform = transform * Affine::translate((x, y));
        let layout = self.layout(node);
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    let r = run.run();
                    let coords: Vec<i16> = r.normalized_coords().iter().map(|c| c.to_bits()).collect();
                    scene
                        .draw_glyphs(r.font())
                        .font_size(r.font_size())
                        .transform(transform)
                        .normalized_coords(&coords)
                        .brush(color)
                        .draw(Fill::NonZero, run.positioned_glyphs().map(|g| Glyph { id: g.id, x: g.x, y: g.y }));
                }
            }
        }
    }
}
