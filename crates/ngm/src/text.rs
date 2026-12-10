//! Text shaped with parley from the system's fonts, cached by everything that
//! changes the shape, so a title held on screen is shaped once.

use std::borrow::Cow;
use std::ops::Range;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use parley::{Alignment, AlignmentOptions, BreakReason, FontContext, FontFamily, FontFeatures, FontStyle, FontVariations, FontWeight, IndentOptions, InlineBox, Layout, LayoutContext, LineHeight, PositionedLayoutItem, TextStyle, VerticalAlign, YieldData};

use crate::display::{Atomic, Breaks, Decoration, Leading, LineBreak, LineStyle, OverflowWrap, Thickness, Upright, VAlign, WordBreak, WrapStyle};
use vello::kurbo::{Affine, BezPath, Circle, Diagonal2, Join, PathEl, Point, Rect, Shape, Stroke};
use vello::peniko::{Color, Fill, StyleRef};
use vello::{FontEmbolden, Glyph, Scene};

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
    variations: Option<String>,
    stretch: u32,
    before: u32,
    after: u32,
    atomic: Option<[u32; 3]>,
    valign: (u8, u32),
    leading: Option<(u8, u32)>,
    inline: Option<u32>,
    word_spacing: u32,
    breaks: Breaks,
    hyphens: Vec<crate::display::HyphenPoint>,
}

#[derive(Hash, PartialEq, Eq)]
struct Key {
    runs: Vec<RunKey>,
    max_width: Option<u32>,
    align: u8,
    line_height: Option<u32>,
    leading: Option<(u8, u32)>,
    /// The block's font: size, weight, family.
    strut: (u32, u32, Option<String>, Option<u32>),
    /// Cut short: -webkit-line-clamp, text-overflow's width.
    clamp: Option<u32>,
    ellipsis: Option<u32>,
    /// text-indent: pixels, fraction, each-line, hanging.
    indent: Option<(u32, u32, bool, bool)>,
    wrap: WrapStyle,
    upright: Option<Upright>,
    words: bool,
    /// The room floats leave, band by band.
    around: Vec<[u32; 4]>,
    /// The inline elements: size, weight, font, italic, vertical-align,
    /// line height, parent.
    inlines: Vec<(u32, u32, String, bool, Option<u32>, (u8, u32), (u8, u32), Option<u32>)>,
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
    variations: Option<String>,
    /// font-stretch, as a ratio of the normal width.
    stretch: f32,
    before: f32,
    after: f32,
    atomic: Option<Atomic>,
    valign: VAlign,
    leading: Option<Leading>,
    inline: Option<usize>,
    word_spacing: f32,
    breaks: Breaks,
    /// The soft hyphens hyphenation put in the text (`Span::hyphen_points`).
    hyphens: Vec<crate::display::HyphenPoint>,
}

/// A length line height as Blink holds it, in 1/64 px (`LayoutUnit`,
/// rounded: `FromFloatRound`).
fn sixty_fourths(px: f32) -> f32 {
    (px * 64.0).round() / 64.0
}

/// A number line height as Blink works it out: kept as a percentage (a
/// float), of the font size in 1/64 px, cut to 1/64 px (`LayoutUnit` from
/// a float). Measured: `line-height: 1.061` at 22px is 1493/64, not 1494.
fn times(m: f32, size: f32) -> f32 {
    let percent = (m as f64 * 100.0) as f32;
    let size = (size * 64.0).trunc() / 64.0;
    ((size * percent / 100.0) * 64.0).trunc() / 64.0
}

fn leading_key(l: Leading) -> (u8, u32) {
    match l {
        Leading::Normal => (0, 0),
        Leading::Times(m) => (1, m.to_bits()),
        Leading::Px(px) => (2, px.to_bits()),
    }
}


/// A span's piece of a line (`Text::fragments`).
pub struct Fragment {
    pub span: usize,
    pub line: usize,
    pub x0: f64,
    pub x1: f64,
    /// The top and bottom of its glyphs' content area.
    pub glyphs: Option<(f64, f64)>,
    /// The top and bottom of all the line's glyphs (the line's own,
    /// if it has none).
    pub line_box: (f64, f64),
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
            // No letter spacing after a box standing in the line (Chromium
            // adds none after an inline-block; what is in it has its own).
            spacing: if s.atomic.is_some() { 0.0 } else { s.letter_spacing.unwrap_or(node.letter_spacing) },
            features: s.features,
            variations: s.variations,
            stretch: s.stretch.unwrap_or(1.0),
            before: s.before,
            after: s.after,
            atomic: s.atomic,
            valign: s.valign,
            leading: s.leading,
            inline: s.inline,
            word_spacing: s.word_spacing,
            breaks: s.breaks,
            hyphens: s.hyphen_points,
        })
        .collect()
}

/// The font features of a style, with ngm's marks for vertical text
/// first (parley_engine's `shape::CENTRAL`, `UPRIGHT`): set about the
/// central baseline, and upright.
fn marks(node: &TextNode, upright: bool, given: Option<&str>) -> FontFeatures<'static> {
    let mark = match (node.upright, node.words) {
        (None, false) => None,
        (None, true) => Some("\"ngmW\" 1"),
        (Some(_), _) if upright => Some("\"ngmC\" 1, \"ngmU\" 1"),
        (Some(_), _) => Some("\"ngmC\" 1"),
    };
    match (mark, given) {
        (None, None) => FontFeatures::empty(),
        (None, Some(f)) => FontFeatures::Source(Cow::Owned(f.to_string())),
        (Some(m), None) => FontFeatures::Source(Cow::Borrowed(m)),
        (Some(m), Some(f)) => FontFeatures::Source(Cow::Owned(format!("{m}, {f}"))),
    }
}

/// Whether a character of vertical text stands upright: all do with
/// `text-orientation: upright`; with `mixed`, those whose
/// Vertical_Orientation isn't R (Blink's `IsUprightInMixedVertical`).
/// A box in the line doesn't.
fn stands(ch: char, upright: Upright) -> bool {
    use icu_properties::{CodePointMapData, props::VerticalOrientation};
    ch != BOX && (upright == Upright::All || CodePointMapData::<VerticalOrientation>::new().get(ch) != VerticalOrientation::Rotated)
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
    let mut builder = layouts.style_run_builder(fonts, 1.0, true);
    // Text is left to right (`direction: ltr`, all ngm draws): a line
    // starting in Hebrew or Arabic isn't made a right-to-left one.
    builder.set_base_direction(parley::BaseDirection::Ltr);
    // Where Chromium breaks between ASCII punctuation (not after the
    // `/` in a URL), and after any run of spaces.
    builder.set_line_break_override(Some(CHROMIUM_BREAKS));
    // The root: each line's strut, as CSS has it, the block's own font
    // and line height (None is CSS's `normal`: the font's own ascent,
    // descent and gap).
    let family = |f: &str| FontFamily::Source(Cow::Owned(f.to_string()));
    let leading = |l: Leading, size: f32| match l {
        Leading::Normal => LineHeight::MetricsRelative(1.0),
        Leading::Times(m) => LineHeight::Absolute(times(m, size)),
        Leading::Px(px) => LineHeight::Absolute(sixty_fourths(px)),
    };
    let line_height = match node.leading {
        Some(l) => leading(l, node.size),
        None => node.line_height.map_or(LineHeight::MetricsRelative(1.0), |m| LineHeight::Absolute(times(m, node.size))),
    };
    let root = TextStyle {
        font_family: family(node.font.as_deref().unwrap_or(DEFAULT_FONT)),
        font_size: node.size,
        font_weight: FontWeight::new(node.weight),
        font_width: parley::FontWidth::from_ratio(node.stretch.unwrap_or(1.0)),
        font_features: marks(node, false, None),
        line_height,
        brush: u32::MAX,
        ..TextStyle::default()
    };
    builder.push_style(root, None);
    // The inline elements' boxes, each in the one it is in: their own
    // vertical-align is against that one's.
    let mut inline_styles: Vec<Option<u16>> = vec![None; node.inlines.len()];
    fn inline_style(k: usize, node: &TextNode, styles: &mut Vec<Option<u16>>, builder: &mut parley::StyleRunBuilder<'_, u32>, leading: &dyn Fn(Leading, f32) -> LineHeight) -> u16 {
        if let Some(i) = styles[k] {
            return i;
        }
        let e = &node.inlines[k];
        let parent = e.parent.map(|p| inline_style(p, node, styles, builder, leading));
        let style = TextStyle {
            font_family: FontFamily::Source(Cow::Owned(e.font.clone())),
            font_size: e.size,
            font_weight: FontWeight::new(e.weight),
            font_width: parley::FontWidth::from_ratio(e.stretch.unwrap_or(1.0)),
            font_style: if e.italic { FontStyle::Italic } else { FontStyle::Normal },
            line_height: leading(e.leading, e.size),
            vertical_align: vertical(e.valign),
            font_features: marks(node, false, None),
            brush: u32::MAX,
            ..TextStyle::default()
        };
        let i = builder.push_style(style, parent);
        styles[k] = Some(i);
        i
    }
    for b in boxes {
        builder.push_inline_box(b);
    }
    for (i, r) in runs.iter().enumerate() {
        // A run is its element's text: placed as the element is (its
        // vertical-align, in the element it is in); a box standing in the
        // line is placed against it (`InlineBox::vertical_align`).
        let (parent, valign) = match r.inline.filter(|k| *k < node.inlines.len()) {
            Some(k) => (node.inlines[k].parent.map(|p| inline_style(p, node, &mut inline_styles, &mut builder, &leading)), node.inlines[k].valign),
            None => (None, if r.atomic.is_some() { VAlign::Baseline } else { r.valign }),
        };
        let style = TextStyle {
            font_family: family(&r.font),
            font_size: r.size,
            font_weight: FontWeight::new(r.weight),
            font_width: parley::FontWidth::from_ratio(r.stretch),
            font_style: if r.italic { FontStyle::Italic } else { FontStyle::Normal },
            // font-optical-sizing: auto, as browsers do: fonts with an
            // optical size axis (SF Pro, Inter…) get the size drawn; then
            // font-variation-settings, which win (applied in order).
            font_variations: FontVariations::Source(Cow::Owned(match &r.variations {
                Some(v) => format!("\"opsz\" {}, {v}", r.size),
                None => format!("\"opsz\" {}", r.size),
            })),
            font_features: marks(node, false, r.features.as_deref()),
            letter_spacing: r.spacing,
            word_spacing: r.word_spacing,
            line_height: r.leading.map_or(line_height, |l| leading(l, r.size)),
            vertical_align: vertical(valign),
            word_break: match r.breaks.word {
                WordBreak::Normal => parley::WordBreak::Normal,
                WordBreak::BreakAll => parley::WordBreak::BreakAll,
                WordBreak::KeepAll => parley::WordBreak::KeepAll,
            },
            overflow_wrap: match r.breaks.overflow {
                OverflowWrap::Normal => parley::OverflowWrap::Normal,
                OverflowWrap::BreakWord => parley::OverflowWrap::BreakWord,
                OverflowWrap::Anywhere => parley::OverflowWrap::Anywhere,
            },
            // Chromium's `auto` lets small kana and the like start a
            // line, as `normal` does.
            line_break: match r.breaks.line {
                LineBreak::Auto | LineBreak::Normal => parley::LineBreak::Normal,
                LineBreak::Loose => parley::LineBreak::Loose,
                LineBreak::Strict => parley::LineBreak::Strict,
                LineBreak::Anywhere => parley::LineBreak::Anywhere,
            },
            brush: i as u32,
            ..TextStyle::default()
        };
        // The room before and after an inline element (its padding, border
        // and margin) is a box in the line: no letter spacing after it
        // (Chromium spaces characters, not an element's edges).
        let mut range = ranges[i].clone();
        let mut after = None;
        if r.spacing != 0.0 && (r.before > 0.0 || r.after > 0.0) {
            let bare = builder.push_style(TextStyle { letter_spacing: 0.0, ..style.clone() }, parent);
            if r.before > 0.0 {
                builder.push_style_run(bare, range.start..range.start + BOX.len_utf8());
                range.start += BOX.len_utf8();
            }
            if r.after > 0.0 {
                range.end -= BOX.len_utf8();
                after = Some((bare, range.end..range.end + BOX.len_utf8()));
            }
        }
        if let Some(upright) = node.upright {
            // Vertical text: the characters that stand upright are a style
            // run of their own, set upright.
            let mut styles: [Option<u16>; 2] = [None, None];
            let mut push = |range: Range<usize>, up: bool, builder: &mut parley::StyleRunBuilder<'_, u32>| {
                let index = *styles[up as usize]
                    .get_or_insert_with(|| builder.push_style(TextStyle { font_features: marks(node, up, r.features.as_deref()), ..style.clone() }, parent));
                builder.push_style_run(index, range);
            };
            let (mut start, mut current) = (range.start, None);
            for (at, ch) in text[range.clone()].char_indices() {
                let up = stands(ch, upright);
                if current.is_some_and(|c| c != up) {
                    push(start..range.start + at, !up, &mut builder);
                    start = range.start + at;
                }
                current = Some(up);
            }
            push(start..range.end, current.unwrap_or(false), &mut builder);
        } else {
            let index = builder.push_style(style, parent);
            builder.push_style_run(index, range);
        }
        if let Some((bare, range)) = after {
            builder.push_style_run(bare, range);
        }
    }
    let mut layout = builder.build(&text);
    // The soft hyphens hyphenation put, and the lines each may end, in
    // the text parley has: the runs' texts with boxes between them.
    if runs.iter().any(|r| !r.hyphens.is_empty()) {
        let mut para = Vec::with_capacity(runs.len());
        let mut at = 0;
        for (r, range) in runs.iter().zip(&ranges) {
            para.push((at, range.start + if r.before > 0.0 { BOX.len_utf8() } else { 0 }));
            at += r.text.len();
        }
        let place = |o: u32| {
            let i = para.partition_point(|p| p.0 <= o as usize).saturating_sub(1);
            para[i].1 + o as usize - para[i].0
        };
        let points = runs
            .iter()
            .zip(&para)
            .flat_map(|(r, p)| {
                r.hyphens.iter().map(|h| parley::HyphenPoint { at: p.1 + h.at as usize, word: place(h.word), starts: h.starts.iter().map(|&s| place(s)).collect(), last: h.last })
            })
            .collect();
        layout.set_hyphen_points(points);
    }
    let alignment = match align {
        1 => Alignment::Center,
        2 => Alignment::End,
        3 => Alignment::Justify,
        _ => Alignment::Start,
    };
    layout.set_alignment(alignment, AlignmentOptions::default());
    // A percentage of the width the text wraps in; of none, when sized
    // by its content.
    let indent = node.indent.map_or(0.0, |i| i.px + i.fraction * max_width.unwrap_or(0.0));
    let options = node.indent.map_or(IndentOptions::default(), |i| IndentOptions { each_line: i.each_line, hanging: i.hanging });
    layout.set_text_indent(indent, options);
    match max_width {
        Some(width) if !node.around.is_empty() => break_around(&mut layout, width, &node.around),
        _ => break_lines(&mut layout, max_width, node.wrap, node.indent.is_some_and(|i| i.hanging).then_some(indent).unwrap_or(0.0), node.size, align == 3),
    }
    (layout, ranges)
}

/// Chromium's breaks between ASCII characters (parley's table of them),
/// except between letters and digits, where the line breaker decides:
/// there the table only says what `word-break: normal` does anyway, and
/// would keep `break-all` from breaking words.
static CHROMIUM_BREAKS: &parley::LineBreakOverrideFn = &(chromium_breaks as fn(parley::LineBreakContext) -> Option<bool>);

fn chromium_breaks(cx: parley::LineBreakContext) -> Option<bool> {
    if cx.before.is_ascii_alphanumeric() && cx.after.is_ascii_alphanumeric() {
        return None;
    }
    (parley::CHROMIUM_LINE_BREAK_OVERRIDE)(cx)
}

/// The text parley lays out for `runs`: a box, and the room before and
/// after one, on a U+FFFC.
fn text_of(runs: &[Run]) -> String {
    let mut text = String::new();
    for r in runs {
        if r.before > 0.0 {
            text.push(BOX);
        }
        match r.atomic {
            Some(_) => text.push(BOX),
            None => text.push_str(&r.text),
        }
        if r.after > 0.0 {
            text.push(BOX);
        }
    }
    text
}

/// Lines `balance` evens out: Chromium's limit.
const MAX_BALANCED_LINES: usize = 6;
/// The lines at a paragraph's end `pretty` breaks again.
const PRETTY_LINES: usize = 4;

/// Breaks the layout's lines within `width` as text-wrap-style has it,
/// as Chromium does (measured from its render). `auto` fills each line
/// in turn. `balance` breaks the first paragraph (up to a forced break)
/// of at most 6 lines into as many lines, as even as can be: the least
/// sum of the squares of the room left on each. `pretty` takes a
/// paragraph whose last line is one word on less than a third of the
/// width, and breaks its last 4 lines leaving the least sum of squares
/// of the room on all but the last, a last line of one word costing more
/// than any of that. Neither touches a paragraph a line of which
/// overflows or breaks inside a word. `soft_indent` is that of lines
/// after the first (`hanging`). As Blink's `ScoreLineBreaker`, a break at
/// a hyphen costs the width times the font `size` twice over (half,
/// `justify`d), and the paragraph's last break 10000 more (and the ones
/// before it at hyphens in its last word): what keeps a word off a line of
/// its own. `pretty` also takes a paragraph whose second and third lines
/// from the end both end at hyphens.
fn break_lines(layout: &mut Layout<u32>, width: Option<f32>, wrap: WrapStyle, soft_indent: f32, size: f32, justify: bool) {
    let Some(width) = width.filter(|w| *w > 0.0 && wrap != WrapStyle::Auto) else {
        layout.break_all_lines(width);
        return;
    };
    layout.break_all_lines(Some(width));
    struct Greedy {
        content: f32,
        indent: f32,
        reason: BreakReason,
        hyphenated: bool,
    }
    let lines: Vec<Greedy> = layout
        .lines()
        .map(|l| {
            let m = l.metrics();
            Greedy { content: m.advance - m.hanging_advance, indent: m.indent, reason: l.break_reason(), hyphenated: l.hyphen() > 0.0 }
        })
        .collect();
    // The windows to break again: their first line, how many lines, and
    // how many they may become (None: any number).
    let mut windows: Vec<(usize, usize, Option<usize>)> = Vec::new();
    let mut start = 0;
    for (i, l) in lines.iter().enumerate() {
        let end = matches!(l.reason, BreakReason::Explicit | BreakReason::None) || i + 1 == lines.len();
        if !end {
            continue;
        }
        let paragraph = &lines[start..=i];
        let n = paragraph.len();
        let clean = paragraph.iter().all(|l| l.content <= width - l.indent + 0.01 && l.reason != BreakReason::Emergency);
        match wrap {
            WrapStyle::Balance if start == 0 && (2..=MAX_BALANCED_LINES).contains(&n) && clean => windows.push((0, n, Some(n))),
            WrapStyle::Pretty if n >= 2 && clean => {
                let last = &paragraph[n - 1];
                if last.content < (width - last.indent) / 3.0 || (n >= 3 && paragraph[n - 2].hyphenated && paragraph[n - 3].hyphenated) {
                    let k = n.min(PRETTY_LINES);
                    windows.push((start + n - k, k, None));
                }
            }
            _ => {}
        }
        if wrap == WrapStyle::Balance {
            break;
        }
        start = i + 1;
    }
    if windows.is_empty() {
        return;
    }
    // Each line's widest: None fills it as far as the width goes.
    let mut plan: Vec<Option<f32>> = vec![None; lines.len()];
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(width);
    let mut at = 0;
    let mut changed = false;
    for (first, _, fixed) in windows {
        // Up to the window as before.
        breaker.state_mut().set_line_max_advance(width);
        while at < first {
            breaker.break_next();
            at += 1;
        }
        let saved = breaker.state().clone();
        // Where its lines could end: the advance up to each place a line
        // may break, and the content (without the space hanging there).
        let first_indent = lines[first].indent;
        // Each: where the next line would start, where this one's content
        // ends (its hyphen too), and whether it ends at a hyphen.
        let mut places: Vec<(f32, f32, bool)> = Vec::new();
        let mut room = f32::INFINITY;
        loop {
            breaker.revert_to(saved.clone());
            breaker.state_mut().set_layout_max_advance(f32::INFINITY);
            breaker.state_mut().set_line_max_advance(room);
            let Some(YieldData::LineBreak(line)) = breaker.break_next() else { break };
            let content = line.metrics.advance - line.metrics.hanging_advance;
            if line.reason == BreakReason::Emergency || content > room - first_indent + 0.01 || places.last().is_some_and(|p| p.0 <= line.metrics.advance + 0.01) {
                break;
            }
            places.push((line.metrics.advance - line.hyphen, content, line.hyphen > 0.0));
            room = content + first_indent - 0.25;
            if content <= 0.0 {
                break;
            }
        }
        places.reverse();
        breaker.revert_to(saved.clone());
        breaker.state_mut().set_layout_max_advance(width);
        let hyphen = (width * size) as f64 * if justify { 0.5 } else { 2.0 };
        let chosen = choose(&places, fixed, width, first_indent, soft_indent, wrap, hyphen);
        // Its lines as chosen.
        let Some(chosen) = chosen else { continue };
        for (i, content) in chosen.iter().enumerate() {
            let indent = if i == 0 { first_indent } else { soft_indent };
            plan.resize(plan.len().max(first + i + 1), None);
            plan[first + i] = Some(content + indent + 0.25);
        }
        changed = true;
        at = first;
    }
    drop(breaker);
    if !changed {
        return;
    }
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(width);
    let mut i = 0;
    loop {
        let room = plan.get(i).copied().flatten();
        breaker.state_mut().set_line_max_advance(room.unwrap_or(width));
        if breaker.break_next().is_none() {
            break;
        }
        if room.is_some() {
            // Aligned in the whole width, as the other lines are.
            breaker.set_prior_line_width(width);
        }
        i += 1;
    }
    breaker.finish();
}

/// How tall the lines are, from the top of the first to the bottom of
/// the last: their heights added, unless floats moved some down.
fn height(layout: &Layout<u32>) -> f32 {
    let sum = layout.height();
    match layout.lines().last() {
        Some(last) if last.metrics().block_min_coord + last.metrics().line_height > sum + 0.01 => last.metrics().block_min_coord + last.metrics().line_height,
        _ => sum,
    }
}

/// Breaks the lines in the room floats leave (`around`, as
/// `TextNode::around`), as CSS 2 has it: each line as wide as the room
/// beside all of its height, from where the room starts; a line whose
/// first piece doesn't fit in room the floats narrow goes down to where
/// they end, until it fits or they are past. Lines are filled in turn
/// (`text-wrap: balance` and `pretty` aren't for text beside floats).
fn break_around(layout: &mut Layout<u32>, width: f32, around: &[[f32; 4]]) {
    const EPS: f32 = 0.01;
    // The room beside the band from `top`, `h` tall; and whether floats
    // narrow it.
    let room = |top: f32, h: f32| {
        let (mut x0, mut x1) = (0.0f32, width);
        for b in around {
            if b[0] < top + h.max(EPS) && b[1] > top {
                x0 = x0.max(b[2]);
                x1 = x1.min(b[2] + b[3]);
            }
        }
        (x0, (x1 - x0).max(0.0), x0 > EPS || x1 < width - EPS)
    };
    // Where the floats beside the band from `top`, `h` tall, end first.
    let past = |top: f32, h: f32| {
        around
            .iter()
            .filter(|b| b[0] < top + h.max(EPS) && b[1] > top + EPS && (b[2] > EPS || b[2] + b[3] < width - EPS))
            .map(|b| b[1])
            .reduce(f32::min)
    };
    let mut breaker = layout.break_lines();
    breaker.state_mut().set_layout_max_advance(width);
    let mut height = 0.0f32;
    'lines: while !breaker.is_done() {
        let saved = breaker.state().clone();
        let mut top = saved.line_y() as f32;
        let mut tries = 0;
        loop {
            let (x, w, _) = room(top, height);
            breaker.revert_to(saved.clone());
            breaker.state_mut().set_line_y(top as f64);
            breaker.state_mut().set_line_x(x);
            breaker.state_mut().set_line_max_advance(w);
            let Some(YieldData::LineBreak(line)) = breaker.break_next() else { break 'lines };
            let h = (line.line_y_end - line.line_y_start) as f32;
            tries += 1;
            let (x2, w2, narrowed) = room(top, h);
            if ((x2 - x).abs() > EPS || (w2 - w).abs() > EPS) && tries < 8 {
                // Taller than the room it was given: again in the room
                // beside all of it.
                height = h;
                continue;
            }
            let content = line.metrics.advance - line.metrics.hanging_advance + line.metrics.indent.max(0.0);
            if content > w + EPS && narrowed && tries < 64 {
                if let Some(next) = past(top, h) {
                    top = next;
                    height = h;
                    continue;
                }
            }
            height = h;
            break;
        }
    }
    breaker.finish();
}

/// The lines a window of text is broken into for `balance` or `pretty`
/// (see `break_lines`): their content widths. `places`: the advance and
/// content width from the window's start to each place a line may end,
/// the last the window's end. None if there is nothing to choose.
fn choose(places: &[(f32, f32, bool)], fixed: Option<usize>, width: f32, first_indent: f32, soft_indent: f32, wrap: WrapStyle, hyphen: f64) -> Option<Vec<f32>> {
    let n = places.len();
    if n < 2 {
        return None;
    }
    // What ending a line at each place costs (the last is the end):
    // Blink's penalties, for a hyphen and for leaving a word alone.
    let mut penalty: Vec<f64> = places.iter().map(|p| if p.2 { hyphen } else { 0.0 }).collect();
    penalty[n - 1] = 0.0;
    if n >= 3 {
        for i in (0..n - 1).rev() {
            penalty[i] += 10000.0;
            if !places[i].2 {
                break;
            }
        }
    }
    // From place p (0 the start, i the end of places[i - 1]) to place q.
    let content = |p: usize, q: usize| places[q - 1].1 - if p == 0 { 0.0 } else { places[p - 1].0 };
    let room = |line: usize| width - if line == 0 { first_indent } else { soft_indent };
    let lines = fixed.unwrap_or(n);
    // best[k][q]: the least cost of k lines ending at place q.
    let mut best = vec![vec![f64::INFINITY; n + 1]; lines + 1];
    let mut back = vec![vec![0usize; n + 1]; lines + 1];
    best[0][0] = 0.0;
    for k in 1..=lines {
        for q in 1..=n {
            for p in 0..q {
                if !best[k - 1][p].is_finite() {
                    continue;
                }
                let w = content(p, q);
                let r = room(k - 1);
                if w > r + 0.01 {
                    continue;
                }
                let slack = (r - w) as f64;
                let cost = match wrap {
                    // The last line's room isn't counted; where it starts
                    // is, four times again.
                    WrapStyle::Pretty if q == n => p.checked_sub(1).map_or(0.0, |s| 4.0 * penalty[s]),
                    _ => slack * slack + penalty[q - 1],
                };
                let c = best[k - 1][p] + cost;
                if c < best[k][q] {
                    best[k][q] = c;
                    back[k][q] = p;
                }
            }
        }
    }
    let k = match fixed {
        Some(k) => k,
        None => (1..=lines).min_by(|a, b| best[*a][n].total_cmp(&best[*b][n]))?,
    };
    if !best[k][n].is_finite() {
        return None;
    }
    let mut out = Vec::with_capacity(k);
    let mut q = n;
    for k in (1..=k).rev() {
        let p = back[k][q];
        out.push(content(p, q));
        q = p;
    }
    out.reverse();
    Some(out)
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
    let mut out: Vec<Run> = runs.iter().map(|r| Run { text: String::new(), before: 0.0, after: 0.0, atomic: None, hyphens: Vec::new(), ..r.clone() }).collect();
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
    /// The faces handed to `add_faces`, by what their rules say.
    added: HashSet<String>,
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
    /// How many of the frame's pixels a pixel of the scene drawn into is
    /// across: 1, or more in a layer drawn smaller to be blurred. Glyphs
    /// there are made as for the frame (how far CoreGraphics grows them).
    pub coarse: f64,
}

/// One line of text as a canvas's `measureText()` sees it, in pixels:
/// along the line from where it starts, up and down from its baseline.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct LineMetrics {
    /// The advance of all of it, spaces at the end too.
    pub width: f64,
    /// The glyphs' outlines: their leftmost and rightmost x, and how far
    /// they reach above the baseline and below it.
    pub ink: [f64; 4],
    /// The primary font's ascent and descent, rounded.
    pub ascent: f64,
    pub descent: f64,
    /// Its typographic ascent and descent made to add up to the size
    /// (`textBaseline` top, middle and bottom).
    pub em_ascent: f64,
    pub em_descent: f64,
    /// The baseline's distance below the top of the text laid out.
    pub baseline: f64,
}

/// Chromium on macOS gives Times, Helvetica and Courier 15% more ascent
/// than the fonts say, "to closely match the vertical metrics of their
/// Microsoft counterparts" (Blink's font_metrics.cc): their lines are taller
/// and the text sits lower. It is whole pixels at each size, 15% of the
/// ascent and descent there, each rounded, rounded: copies of the three
/// marked for it in `hhea` (`mark_ascent`; the vendored parley_engine adds
/// it, `blink_raised`) join the system's families ahead of the originals (the generic serif,
/// sans-serif and monospace are these families too).
fn chromium_mac_fonts() -> &'static [(std::path::PathBuf, Arc<Vec<u8>>)] {
    static FONTS: std::sync::OnceLock<Vec<(std::path::PathBuf, Arc<Vec<u8>>)>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        ["Times", "Helvetica", "Courier"]
            .iter()
            .map(|name| std::path::PathBuf::from(format!("/System/Library/Fonts/{name}.ttc")))
            .filter_map(|path| std::fs::read(&path).ok().map(|data| (path, data)))
            .filter_map(|(path, mut data)| mark_ascent(&mut data).then(|| (path, Arc::new(data))))
            .collect()
    })
}

/// ngm's copy of the font file at `path` marked for Blink's extra ascent,
/// if it is Times, Helvetica or Courier.
pub(crate) fn marked_copy(path: &std::path::Path) -> Option<Arc<dyn AsRef<[u8]> + Send + Sync>> {
    chromium_mac_fonts().iter().find(|(p, _)| p == path).map(|(_, data)| data.clone() as Arc<dyn AsRef<[u8]> + Send + Sync>)
}

/// Marks every face in a font file (a collection or a single font) for
/// Blink's extra ascent: `ngm!` in the first reserved fields of `hhea`;
/// false if it isn't one.
fn mark_ascent(data: &mut [u8]) -> bool {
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
        if !done.insert(at) || data.len() < at + 36 {
            continue;
        }
        data[at + 24..at + 28].copy_from_slice(b"ngm!");
    }
    !done.is_empty()
}

/// The fonts every `Text` starts with: the system's (finding them takes
/// 25 ms) and the marked copies of Times, Helvetica and Courier. Made
/// once; each `Text` has a copy, which shares the system's index.
fn base_fonts() -> parley::fontique::Collection {
    static BASE: std::sync::OnceLock<std::sync::Mutex<parley::fontique::Collection>> = std::sync::OnceLock::new();
    let base = BASE.get_or_init(|| {
        let mut collection = parley::fontique::Collection::new(Default::default());
        if cfg!(target_os = "macos") {
            for (_, data) in chromium_mac_fonts() {
                let data: Arc<dyn AsRef<[u8]> + Send + Sync> = data.clone();
                collection.register_fonts(parley::fontique::Blob::new(data), None);
            }
        }
        std::sync::Mutex::new(collection)
    });
    base.lock().unwrap().clone()
}

/// Finds the fonts ahead (on another thread, while the code loads).
pub fn warm() {
    let _ = base_fonts();
}

impl Default for Text {
    fn default() -> Text {
        if cfg!(target_os = "macos") {
            // Fallback fonts and synthesis as Chromium has CoreText give them.
            parley::set_platform(&crate::coretext::FONTS);
            vello::set_outline_source(&crate::coretext::FONTS);
        }
        let fonts = FontContext { collection: base_fonts(), source_cache: Default::default() };
        Text {
            fonts,
            layouts: LayoutContext::new(),
            cache: HashMap::new(),
            registered: HashSet::new(),
            added: HashSet::new(),
            pending: Vec::new(),
            public: std::path::PathBuf::new(),
            checked: HashSet::new(),
            failed: None,
            coarse: 1.0,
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
    /// A face given again (a `<style>` element's, each frame) is passed
    /// over.
    pub fn add_faces(&mut self, faces: Vec<crate::fonts::Face>, public: &std::path::Path) -> Result<(), String> {
        self.public = public.to_path_buf();
        let faces: Vec<_> = faces
            .into_iter()
            .filter(|f| {
                f.data.is_some()
                    || self.added.insert(format!("{}|{}|{}|{}|{}|{}|{:?}", f.family, f.src, f.weight, f.style, f.stretch, f.unicode_range, f.base))
            })
            .collect();
        if faces.is_empty() {
            return Ok(());
        }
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
            let blob = Blob::new(data);
            crate::coretext::declare(blob.id(), f.declared);
            self.fonts.collection.register_fonts(
                blob,
                Some(FontInfoOverride {
                    family_name: Some(&f.family),
                    weight: f.weight.map(FontWeight::new),
                    width: f.width.map(parley::FontWidth::from_ratio),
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
                    variations: r.variations.clone(),
                    stretch: r.stretch.to_bits(),
                    before: r.before.to_bits(),
                    after: r.after.to_bits(),
                    atomic: r.atomic.map(|a| [a.width.to_bits(), a.height.to_bits(), a.baseline.map_or(u32::MAX, f32::to_bits)]),
                    valign: valign_key(r.valign),
                    leading: r.leading.map(leading_key),
                    inline: r.inline.map(|k| k as u32),
                    word_spacing: r.word_spacing.to_bits(),
                    breaks: r.breaks,
                    hyphens: r.hyphens.clone(),
                })
                .collect(),
            max_width: max_width.map(f32::to_bits),
            align: align_code(node.align.as_deref()),
            line_height: node.line_height.map(f32::to_bits),
            leading: node.leading.map(leading_key),
            strut: (node.size.to_bits(), node.weight.to_bits(), node.font.clone(), node.stretch.map(f32::to_bits)),
            clamp: node.clamp,
            ellipsis: node.ellipsis.map(f32::to_bits),
            indent: node.indent.map(|i| (i.px.to_bits(), i.fraction.to_bits(), i.each_line, i.hanging)),
            wrap: node.wrap,
            upright: node.upright,
            words: node.words,
            around: node.around.iter().map(|b| b.map(f32::to_bits)).collect(),
            inlines: node.inlines.iter().map(|e| (e.size.to_bits(), e.weight.to_bits(), e.font.clone(), e.italic, e.stretch.map(f32::to_bits), valign_key(e.valign), leading_key(e.leading), e.parent.map(|p| p as u32))).collect(),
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
            let dots = [Run { text: ELLIPSIS.into(), size: node.size, weight: node.weight, font: node.font.clone().unwrap_or_else(|| DEFAULT_FONT.to_string()), italic: node.italic, spacing: 0.0, features: None, variations: None, stretch: 1.0, before: 0.0, after: 0.0, atomic: None, valign: VAlign::Baseline, leading: None, inline: None, word_spacing: 0.0, breaks: Breaks::default(), hyphens: Vec::new() }];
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
        let (w, h) = (node.max_width.unwrap_or(layout.width()) as f64, height(layout) as f64);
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
            return (layout.calculate_content_widths().min, height(layout));
        }
        (layout.width(), height(layout))
    }

    /// Where each span's text (with the room before and after it) is: one
    /// rectangle per line it is on, in its parent's units, from the top of
    /// the font's ascent to the bottom of its descent.
    /// Where each span is on each line, in the text's parent's units:
    /// across, its pieces on the line; up and down, the content area of
    /// its glyphs (their fonts' ascent and descent about their baseline),
    /// if it has any there.
    pub fn fragments(&mut self, node: &TextNode) -> Vec<Fragment> {
        let (x, y, _, _) = self.origin(node);
        let layout = self.layout(node);
        let mut out: Vec<Fragment> = Vec::new();
        // A font's ascent and descent, each rounded (Blink's
        // SimpleFontData): what an inline box's content area is.
        let extent = |rm: &parley::layout::FontMetrics| ((rm.ascent as f64).round(), (rm.descent.abs() as f64).round());
        for (line_index, line) in layout.lines().enumerate() {
            let m = line.metrics();
            let start = out.len();
            let (mut top, mut bottom) = (f64::MAX, f64::MIN);
            // Where the line's content ends: space hanging past it at a
            // break isn't in any box.
            let mut end = f64::MIN;
            for item in line.items() {
                match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        let (ascent, descent) = extent(run.run().font_metrics());
                        top = top.min(run.baseline() as f64 - ascent);
                        bottom = bottom.max(run.baseline() as f64 + descent);
                        end = end.max((run.offset() + run.advance()) as f64);
                    }
                    PositionedLayoutItem::InlineBox(b) => end = end.max((b.x + b.width) as f64),
                }
            }
            let end = x + end - m.hanging_advance as f64;
            if top > bottom {
                (top, bottom) = (m.block_min_coord as f64, m.block_max_coord as f64);
            }
            for item in line.items() {
                let (span, x0, x1, glyphs) = match item {
                    PositionedLayoutItem::GlyphRun(run) => {
                        let (ascent, descent) = extent(run.run().font_metrics());
                        let base = run.baseline() as f64;
                        let x0 = run.offset() as f64;
                        (run.style().brush as usize, x0, x0 + run.advance() as f64, Some((base - ascent, base + descent)))
                    }
                    PositionedLayoutItem::InlineBox(b) => ((b.id / 4) as usize, b.x as f64, (b.x + b.width) as f64, None),
                };
                let (x0, x1) = ((x + x0).min(end), (x + x1).min(end));
                // A span's pieces on a line make one fragment.
                match out[start..].iter_mut().find(|f| f.span == span) {
                    Some(f) => {
                        f.x0 = f.x0.min(x0);
                        f.x1 = f.x1.max(x1);
                        if let Some((t, b)) = glyphs {
                            f.glyphs = Some(f.glyphs.map_or((y + t, y + b), |(t0, b0)| (t0.min(y + t), b0.max(y + b))));
                        }
                    }
                    None => out.push(Fragment { span, line: line_index, x0, x1, glyphs: glyphs.map(|(t, b)| (y + t, y + b)), line_box: (y + top, y + bottom) }),
                }
            }
        }
        out
    }

    /// Where a box out of the flow before span `k` (after the last, for
    /// `k` past it) would have been in the lines, as Blink places one
    /// (`PlaceOutOfFlowObjects`): across, where span `k` starts on its
    /// line, or where the line's content ends; down, the top of the line,
    /// and its bottom; and whether anything comes before it on the line.
    /// In the text's parent's units; None for text with no lines.
    pub fn caret(&mut self, node: &TextNode, k: usize) -> Option<(f64, f64, f64, bool)> {
        let runs = runs(node);
        // Where each run starts in the text parley is given (`text_of`).
        let mut starts = Vec::with_capacity(runs.len() + 1);
        let mut at = 0;
        for r in &runs {
            starts.push(at);
            at += if r.before > 0.0 { BOX.len_utf8() } else { 0 } + if r.atomic.is_some() { BOX.len_utf8() } else { r.text.len() } + if r.after > 0.0 { BOX.len_utf8() } else { 0 };
        }
        starts.push(at);
        let index = starts[k.min(runs.len())];
        let box_at = |id: u64| {
            let (i, which) = ((id / 4) as usize, id % 4);
            match which {
                0 => starts[i],
                1 => starts[i] + if runs[i].before > 0.0 { BOX.len_utf8() } else { 0 },
                _ => starts[i + 1] - BOX.len_utf8(),
            }
        };
        let (x, y, _, _) = self.origin(node);
        let layout = self.layout(node);
        let lines: Vec<_> = layout.lines().collect();
        let line = lines.iter().find(|l| l.text_range().end > index).or(lines.last())?;
        let m = line.metrics();
        let (mut found, mut end) = (None, f64::MIN);
        for item in line.items() {
            match item {
                PositionedLayoutItem::GlyphRun(run) => {
                    let mut cx = run.offset() as f64;
                    for c in run.run().visual_clusters() {
                        if found.is_none() && c.text_range().start >= index {
                            found = Some(cx);
                        }
                        cx += c.advance() as f64;
                    }
                    end = end.max((run.offset() + run.advance()) as f64);
                }
                PositionedLayoutItem::InlineBox(b) => {
                    if found.is_none() && box_at(b.id) >= index {
                        found = Some(b.x as f64);
                    }
                    end = end.max((b.x + b.width) as f64);
                }
            }
        }
        let across = found.unwrap_or(if end == f64::MIN { (m.offset + m.inline_min_coord) as f64 } else { end - m.hanging_advance as f64 });
        Some((x + across, y + m.block_min_coord as f64, y + m.block_max_coord as f64, index > line.text_range().start))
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

    /// Each line's top and bottom, from the text's top.
    pub fn line_bands(&mut self, node: &TextNode) -> Vec<(f32, f32)> {
        self.layout(node)
            .lines()
            .map(|l| {
                let m = l.metrics();
                (m.block_min_coord, m.block_min_coord + m.line_height)
            })
            .collect()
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

    /// One line of text as a canvas measures and places it (Chromium on
    /// macOS, measured): the text laid out as it is, its primary font
    /// that of a space in its families.
    pub fn line_metrics(&mut self, node: &TextNode) -> Result<LineMetrics, String> {
        use skrifa::raw::TableProvider;
        let primary = TextNode { text: " ".into(), spans: Vec::new(), ..node.clone() };
        let (ascent, descent, em) = {
            let layout = self.layout(&primary);
            let run = layout
                .lines()
                .flat_map(|l| l.items().collect::<Vec<_>>())
                .find_map(|i| match i {
                    PositionedLayoutItem::GlyphRun(r) => Some(r),
                    _ => None,
                })
                .ok_or_else(|| format!("no font for the canvas's font {:?}", node.font.as_deref().unwrap_or(DEFAULT_FONT)))?;
            let r = run.run();
            let m = r.font_metrics();
            let (ascent, descent) = ((m.ascent as f64).round(), (m.descent.abs() as f64).round());
            let data = r.font();
            let size = r.font_size() as f64;
            // The OS/2 table's typographic ascent and descent, else the
            // ones above, made to add up to the size (Blink's
            // NormalizedTypoAscentAndDescent), the ascent in 1/64 px.
            let typo = skrifa::FontRef::from_index(data.data.as_ref(), data.index)
                .ok()
                .and_then(|f| {
                    let upem = f.head().ok()?.units_per_em() as f64;
                    let os2 = f.os2().ok()?;
                    let (a, d) = (os2.s_typo_ascender() as f64, -(os2.s_typo_descender() as f64));
                    (a + d > 0.0).then_some((a * size / upem, d * size / upem))
                })
                .unwrap_or((ascent, descent));
            let em_ascent = if typo.0 + typo.1 > 0.0 { (typo.0 * size / (typo.0 + typo.1) * 64.0).round() / 64.0 } else { 0.0 };
            (ascent, descent, (em_ascent, size - em_ascent))
        };
        let layout = self.layout(node);
        let Some(line) = layout.lines().next() else {
            return Ok(LineMetrics { width: 0.0, ink: [0.0; 4], ascent, descent, em_ascent: em.0, em_descent: em.1, baseline: ascent });
        };
        let lm = line.metrics();
        let baseline = lm.baseline as f64;
        // The glyphs' outlines, bounded tightly in font units (as
        // CoreText bounds them for Skia; the glyf table's boxes take in
        // off-curve points, and outlines scaled to the size are on 1/64 px).
        let mut ink = [f64::MAX, f64::MIN, f64::MIN, f64::MIN];
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else { continue };
            let r = run.run();
            let data = r.font();
            let Ok(font) = skrifa::FontRef::from_index(data.data.as_ref(), data.index) else { continue };
            let Ok(head) = font.head() else { continue };
            let k = r.font_size() as f64 / head.units_per_em() as f64;
            let outlines = Outlines::new(r, None);
            for g in run.positioned_glyphs() {
                let Some(path) = outlines.get(g.id) else { continue };
                if path.elements().is_empty() {
                    continue;
                }
                let b = path.bounding_box();
                let (x, up) = (g.x as f64, baseline - g.y as f64);
                ink[0] = ink[0].min(x + b.x0 * k);
                ink[1] = ink[1].max(x + b.x1 * k);
                ink[2] = ink[2].max(up + b.y1 * k);
                ink[3] = ink[3].max(-(up + b.y0 * k));
            }
        }
        if ink[0] > ink[1] {
            ink = [0.0; 4];
        }
        Ok(LineMetrics { width: lm.advance as f64, ink, ascent, descent, em_ascent: em.0, em_descent: em.1, baseline })
    }

    /// What `ch` and `ex` are in a font at a size, in px, as Chromium has
    /// them on macOS (measured): the advance of the font's 0, unrounded,
    /// half the size where it has none; how far its x's outline rises,
    /// else its x-height, else 0.56 of its ascent. The font is the first
    /// of the families that there is (the one a space is in).
    pub fn font_units(&mut self, family: &str, size: f32, weight: f32, italic: bool, stretch: f32) -> (f32, f32) {
        use skrifa::MetadataProvider;
        use skrifa::raw::TableProvider;
        let fallback = (size / 2.0, size / 2.0);
        let spec = serde_json::json!({ "text": " ", "font": family, "size": size, "weight": weight, "italic": italic, "stretch": stretch });
        let Ok(node) = serde_json::from_value::<TextNode>(spec) else { return fallback };
        let layout = self.layout(&node);
        let run = layout.lines().next().and_then(|line| {
            line.items().find_map(|i| match i {
                PositionedLayoutItem::GlyphRun(r) => Some(r),
                _ => None,
            })
        });
        let Some(run) = run else { return fallback };
        let r = run.run();
        let data = r.font();
        let Ok(font) = skrifa::FontRef::from_index(data.data.as_ref(), data.index) else { return fallback };
        let Ok(head) = font.head() else { return fallback };
        let k = r.font_size() / head.units_per_em() as f32;
        // The glyphs as the font has them: not shaped (the system font's
        // tracking isn't in its 0's advance), not emboldened.
        let outlines = Outlines { synthesis: Default::default(), ..Outlines::new(r, None) };
        let location = skrifa::instance::LocationRef::new(&outlines.coords);
        let map = font.charmap();
        let ch = map.map('0').and_then(|g| font.glyph_metrics(skrifa::instance::Size::unscaled(), location).advance_width(g)).map_or(size / 2.0, |a| a * k);
        let m = r.font_metrics();
        let ex = map
            .map('x')
            .and_then(|g| outlines.get(g.to_u32()))
            .filter(|p| !p.elements().is_empty())
            .map(|p| p.bounding_box().y1 as f32 * k)
            .filter(|x| *x > 0.0)
            .or(m.x_height.filter(|x| *x > 0.0))
            .unwrap_or(m.ascent * 0.56);
        (ch, ex)
    }

    /// The ascent, descent and x-height of the font of the text's first
    /// glyphs, unrounded.
    pub fn font_metrics(&mut self, node: &TextNode) -> Option<(f64, f64, Option<f64>)> {
        let layout = self.layout(node);
        let line = layout.lines().next()?;
        line.items().find_map(|item| match item {
            PositionedLayoutItem::GlyphRun(run) => {
                let m = run.run().font_metrics();
                Some((m.ascent as f64, m.descent.abs() as f64, m.x_height.map(f64::from)))
            }
            _ => None,
        })
    }

    /// The box the text covers, in its parent's units.
    /// How far the text advances along its line, white space at its end
    /// too: where text after it would start.
    pub fn advance(&mut self, node: &TextNode) -> f64 {
        self.layout(node).full_width() as f64
    }

    pub fn bounds(&mut self, node: &TextNode) -> Rect {
        let (x, y, w, h) = self.origin(node);
        Rect::new(x, y, x + w, y + h)
    }

    /// Where the text may draw: its box, and what its glyphs (by their
    /// font's bounding box), decorations and strokes reach out of it,
    /// with a pixel for the baseline's rounding.
    pub fn ink(&mut self, node: &TextNode) -> Rect {
        use skrifa::MetadataProvider;
        let spans = node.runs();
        let mut fonts: HashMap<u32, (f64, f64)> = HashMap::new();
        for d in spans.iter().flat_map(|s| &s.decorations) {
            if !fonts.contains_key(&d.id) {
                let m = self.box_metrics(d);
                fonts.insert(d.id, m);
            }
        }
        let (x, y, w, h) = self.origin(node);
        let mut out = Rect::new(0.0, 0.0, w, h);
        let layout = self.layout(node);
        for line in layout.lines() {
            let lm = line.metrics();
            let mut starts: HashMap<u32, f64> = HashMap::new();
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    for d in spans.get(run.style().brush as usize).map_or(&[][..], |s| &s.decorations[..]) {
                        let e = starts.entry(d.id).or_insert(f64::MAX);
                        *e = e.min(run.offset() as f64);
                    }
                }
            }
            let end = (lm.inline_min_coord + lm.offset + lm.advance - lm.hanging_advance) as f64;
            for item in line.items() {
                let PositionedLayoutItem::GlyphRun(run) = item else { continue };
                let r = run.run();
                let data = r.font();
                let coords: Vec<skrifa::instance::NormalizedCoord> = r.normalized_coords().iter().map(|c| skrifa::instance::NormalizedCoord::from_bits(c.to_bits())).collect();
                let size = r.font_size() as f64;
                // A font without a bounding box: an em each way.
                let bbox = skrifa::FontRef::from_index(data.data.as_ref(), data.index)
                    .ok()
                    .and_then(|f| f.metrics(skrifa::instance::Size::new(r.font_size()), skrifa::instance::LocationRef::new(&coords)).bounds)
                    .map_or((-size, -size, 2.0 * size, 2.0 * size), |b| (b.x_min as f64, b.y_min as f64, b.x_max as f64, b.y_max as f64));
                // Slanted, the top leans right and the bottom left; a
                // synthetic bold's miters reach out up to 4 times its
                // growth.
                let synthesis = r.synthesis();
                let bbox = match synthesis.skew() {
                    Some(_) => (bbox.0 + SLANT * bbox.1.min(0.0), bbox.1, bbox.2 + SLANT * bbox.3.max(0.0), bbox.3),
                    None => bbox,
                };
                let grown = if synthesis.embolden() { 4.0 * synthetic(size) } else { 0.0 };
                let bbox = (bbox.0 - grown, bbox.1 - grown, bbox.2 + grown, bbox.3 + grown);
                let span = spans.get(run.style().brush as usize);
                let stroke = span.and_then(|s| s.stroke.as_ref()).map_or(0.0, |st| st.reach().max(st.width as f64) + 1.0);
                for g in run.positioned_glyphs() {
                    let (gx, gy) = (g.x as f64, g.y as f64);
                    // Set upright, a glyph is turned a quarter about its
                    // origin.
                    let b = if r.upright() {
                        Rect::new(gx - bbox.3, gy - bbox.2, gx - bbox.1, gy - bbox.0)
                    } else {
                        Rect::new(gx + bbox.0, gy - bbox.3, gx + bbox.2, gy - bbox.1)
                    };
                    out = out.union(b.inflate(stroke, stroke));
                }
                if let Some(span) = span.filter(|s| !s.decorations.is_empty()) {
                    let at = Decorated { line_baseline: lm.baseline as f64, end, snap: None, fonts: &fonts, starts: &starts, opacity: 1.0 };
                    for l in at.lines(&run, span).unwrap_or_default() {
                        let (top, bottom) = l.band();
                        out = out.union(Rect::new(l.x0.min(l.x1), top, l.x0.max(l.x1), bottom));
                    }
                }
            }
        }
        out.inflate(1.0, 1.0) + vello::kurbo::Vec2::new(x, y)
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
            stretch: None,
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
            leading: None,
            italic: d.italic,
            opacity: 1.0,
            blurred: false,
            spans: Vec::new(),
            clamp: None,
            ellipsis: None,
            indent: None,
            wrap: WrapStyle::Auto,
            inlines: Vec::new(),
            upright: None,
            words: false,
            around: Vec::new(),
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
        let coarse = self.coarse;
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
        // Vertical text about the central baseline: how far below it each
        // span's own font (its first available) has its alphabetic
        // baseline, its ascent less half its height (each rounded).
        let mut primary: HashMap<usize, f64> = HashMap::new();
        if node.upright.is_some() {
            for (i, s) in spans.iter().enumerate() {
                let probe = TextNode {
                    text: "x".into(),
                    spans: Vec::new(),
                    size: s.size.unwrap_or(node.size),
                    weight: s.weight.unwrap_or(node.weight),
                    font: s.font.clone().or_else(|| node.font.clone()),
                    italic: s.italic.unwrap_or(node.italic),
                    stretch: s.stretch.or(node.stretch),
                    max_width: None,
                    clamp: None,
                    ellipsis: None,
                    indent: None,
                    inlines: Vec::new(),
                    upright: None,
                    words: false,
                    ..node.clone()
                };
                if let Some((a, d, _)) = self.font_metrics(&probe) {
                    primary.insert(i, a.round() - (a.round() + d.round()) / 2.0);
                }
            }
        }
        let (x, y, _, _) = self.origin(node);
        let transform = transform * Affine::translate((x, y));
        // Lines are whole pixels where the text isn't turned or scaled.
        let snap = match transform.as_coeffs() {
            [a, b, c, d, tx, ty] if a == 1.0 && b == 0.0 && c == 0.0 && d == 1.0 => Some((tx, ty)),
            _ => None,
        };
        let text = text_of(&runs(node));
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
            let end = (lm.inline_min_coord + lm.offset + lm.advance - lm.hanging_advance) as f64;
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
                    l.draw(scene, transform, &run, &text, &mut ink);
                }
                let paint = colors.get(i).copied().unwrap_or(color);
                let coords: Vec<i16> = r.normalized_coords().iter().map(|c| c.to_bits()).collect();
                // Where a glyph goes in the page's pixels: Skia puts a
                // glyph it masks on quarter pixels (halves up), and where
                // the text isn't turned or skewed its baseline on whole
                // pixels (halves down the page). Measured in Chromium: SVG
                // text at y = 40.49 is drawn at 40, at 40.5 at 41; a stem
                // at x + 0.125 is drawn at x + 0.25. Larger glyphs, filled
                // as paths, only have their baseline put on whole pixels,
                // where the text is only moved.
                // A run set upright in vertical text: each glyph turned
                // back a quarter about its origin (in the glyph's own
                // space, y up), so it stands as the page does; it is
                // rasterized and placed as such.
                let turn = r.upright().then(|| Affine::new([0.0, 1.0, -1.0, 0.0, 0.0, 0.0]));
                // Synthesized as Chromium's Skia does it: a glyph slanted
                // (`setSkewX(-1/4)`, about its origin in its own space,
                // set upright or not), emboldened by stroking and filling
                // its outline (`synthetic`).
                // Color glyphs (Apple Color Emoji's pictures) are slanted
                // but not emboldened (Skia emboldens outlines).
                let synthesis = r.synthesis();
                let synthesis = if colored(r.font()) { synthesis.with_embolden(false) } else { synthesis };
                let slant = synthesis.skew().map(|_| Affine::new([1.0, 0.0, SLANT, 1.0, 0.0, 0.0]));
                let glyph_transform = match (turn, slant) {
                    (Some(t), Some(s)) => Some(t * s),
                    (t, s) => t.or(s),
                };
                let k = match turn {
                    Some(_) => (transform * Affine::new([0.0, -1.0, 1.0, 0.0, 0.0, 0.0])).as_coeffs(),
                    None => transform.as_coeffs(),
                };
                let moved = turn.is_none() && k[0] == 1.0 && k[1] == 0.0 && k[2] == 0.0 && k[3] == 1.0;
                let level = k[1] == 0.0 && k[2] == 0.0;
                // Turned a quarter (vertical text): the line runs down the
                // page, so the quarter pixels are down it, the baseline on
                // whole pixels across. (A turn of 180° on top leaves cos
                // and sin a hair off 0.)
                let upended = k[0].abs() < 1e-9 && k[3].abs() < 1e-9;
                // Blink draws a span's text from its own font's alphabetic
                // baseline (below the central one by that font's ascent
                // less half its height); glyphs of another font, set
                // upright, are centered by theirs, sideways ones stay on
                // it. Measured: CJK in PingFang SC (43px ascent, 57px tall)
                // in Arial text at 41px (37, 46) is centered half a pixel
                // over the line's center.
                let shifted = primary.get(&i).map_or(0.0, |p| p - r.shift() as f64);
                let raster = Raster::of(r.font_size() as f64, &k, slant.is_some(), synthesis.embolden(), coarse);
                let quarter = |v: f64| (v * 4.0 + 0.5).floor() / 4.0;
                let whole = |v: f64| (v + 0.5).floor();
                let inverse = transform.inverse();
                let glyphs: Vec<Glyph> = run
                    .positioned_glyphs()
                    .map(|g| {
                        let at = Point::new(g.x as f64, g.y as f64 + shifted);
                        let p = if raster.masked && transform.determinant() != 0.0 {
                            let d = transform * at;
                            let d = if level {
                                Point::new(quarter(d.x), whole(d.y))
                            } else if upended {
                                Point::new(whole(d.x), quarter(d.y))
                            } else {
                                Point::new(quarter(d.x), quarter(d.y))
                            };
                            inverse * d
                        } else if moved {
                            Point::new(at.x, whole(at.y + k[5]) - k[5])
                        } else {
                            at
                        };
                        Glyph { id: g.id, x: p.x as f32, y: p.y as f32 }
                    })
                    .collect();
                let draw = |scene: &mut Scene, style: StyleRef<'_>, brush: Color| {
                    let fill = matches!(style, StyleRef::Fill(_));
                    scene
                        .draw_glyphs(r.font())
                        .font_size(r.font_size())
                        .transform(transform)
                        .glyph_transform(glyph_transform)
                        .normalized_coords(&coords)
                        .font_embolden(if fill { raster.embolden } else { FontEmbolden::default() })
                        .coverage(raster.coverage(brush, fill, node.blurred))
                        .brush(brush)
                        .draw(style, glyphs.iter().copied());
                };
                // -webkit-text-stroke: over the fill, or under it.
                let stroke = match spans.get(i).and_then(|s| s.stroke.as_ref()) {
                    Some(st) => Some((st, crate::display::color(&st.color)?.multiply_alpha(opacity))),
                    None => None,
                };
                // A synthetic bold widens the stroke (Skia's).
                let outline = stroke.map(|(st, _)| st.style(raster.widen));
                if let (Some((st, c)), Some(k)) = (stroke, &outline)
                    && st.first
                {
                    draw(scene, k.into(), c);
                }
                // Outlined text (a transparent fill, `strokeText`) is its
                // stroke alone.
                if paint.components[3] > 0.0 || stroke.is_none() {
                    draw(scene, Fill::NonZero.into(), paint);
                }
                if let (Some((st, c)), Some(k)) = (stroke, &outline)
                    && !st.first
                {
                    draw(scene, k.into(), c);
                }
                for l in lines.iter().filter(|l| l.kind == Kind::Through) {
                    l.draw(scene, transform, &run, &text, &mut ink);
                }
            }
        }
        Ok(())
    }
}

/// How Chromium's Skia on macOS rasterizes a run's glyphs, measured. Up
/// to 256px on either axis (font size times the transform's scale there)
/// each glyph is a mask: CoreGraphics draws it smoothed, which grows its
/// outline by a box (d = 0.0062 of the size in pixels, at most 0.312px,
/// each way across and 2d upward), and Skia bends the mask's coverage by
/// a table chosen from the text's color (`luminance`, `bend` in vello's
/// fine.wgsl). Larger glyphs are filled as paths, exactly.
struct Raster {
    masked: bool,
    embolden: FontEmbolden,
    /// What a synthesized bold adds to a stroke's width
    /// (`-webkit-text-stroke`).
    widen: f64,
    /// Emboldened: drawn from the grown outline, not by CoreGraphics.
    from_path: bool,
}

/// Whether a font's glyphs are pictures or layers of color (`sbix`,
/// `CBDT`, `COLR`).
fn colored(font: &parley::FontData) -> bool {
    use skrifa::raw::TableProvider;
    let Ok(f) = skrifa::FontRef::from_index(font.data.as_ref(), font.index) else { return false };
    f.sbix().is_ok() || f.cbdt().is_ok() || f.colr().is_ok()
}

/// Skia's synthetic italic: x moves by a quarter of y (glyph space, y up).
const SLANT: f64 = 0.25;

/// How much Skia's synthetic bold grows a glyph's outline each way (half
/// the stroke it strokes and fills it with): the size times 1/24 up to
/// 9px, 1/32 from 36px, linearly between (`kStdFakeBoldInterp`).
fn synthetic(size: f64) -> f64 {
    let t = ((size - 9.0) / 27.0).clamp(0.0, 1.0);
    size * (1.0 / 24.0 + t * (1.0 / 32.0 - 1.0 / 24.0)) / 2.0
}

impl Raster {
    /// `coarse`: how many of the frame's pixels one of `k`'s is (`Text::coarse`).
    fn of(size: f64, k: &[f64; 6], slant: bool, bold: bool, coarse: f64) -> Raster {
        let (sx, sy) = ((k[0] * k[0] + k[1] * k[1]).sqrt(), (k[2] * k[2] + k[3] * k[3]).sqrt());
        let masked = size * sx * coarse <= 256.0 && size * sy * coarse <= 256.0;
        // Emboldened, a glyph is its outline stroked and filled, in its
        // own space at the size; Skia makes its mask from that path
        // (no CoreGraphics), through the table.
        if bold {
            let e = synthetic(size);
            let embolden = FontEmbolden::new(Diagonal2::new(e, e)).with_join(Join::Miter).with_miter_limit(4.0);
            return Raster { masked, embolden, widen: 2.0 * e, from_path: true };
        }
        if !masked || sx == 0.0 || sy == 0.0 {
            return Raster { masked, embolden: FontEmbolden::default(), widen: 0.0, from_path: false };
        }
        // The size CoreGraphics dilates by: measured, under rotate(θ) it
        // is the size times √|cos 2θ| (none at 45°), which is
        // √|ad + bc| of the transform.
        let device = size * (k[0] * k[3] + k[1] * k[2]).abs().sqrt() * coarse;
        let d = (0.0062 * device).min(0.312) / coarse;
        // A box in the page's pixels (each side of a turned stem moves
        // by d·(|cos θ| + |sin θ|)), all of its height above: the glyph
        // grows by 2d at the top and not at all at the bottom (measured:
        // its middle is d higher). The glyph's space is y up.
        // Slanted, the glyph's space goes to the page through the slant
        // too.
        let s = if slant { SLANT } else { 0.0 };
        let mut embolden = FontEmbolden::new(Diagonal2::new(d, d));
        embolden.frame = Some([k[0], k[1], -k[2] + s * k[0], -k[3] + s * k[1]]);
        embolden.shift = [0.0, -d];
        Raster { masked, embolden, widen: 0.0, from_path: false }
    }

    /// The coverage code `fine` bends glyphs by (vello's
    /// `Style::FLAGS_COVERAGE_MASK`): a fill is CoreGraphics' (bit 2) put
    /// through the table for `brush` (bit 3, its level in bits 0 and 1);
    /// under a blur (a text shadow's) Skia uses no table; a stroke is drawn
    /// from the outline, not by CoreGraphics.
    fn coverage(&self, brush: Color, fill: bool, blurred: bool) -> u8 {
        if !self.masked {
            return 0;
        }
        let level = luminance(brush);
        let fill = fill && !self.from_path;
        match (fill, blurred) {
            (true, true) => 4,
            (true, false) => 4 | 8 | level,
            (false, true) => 0,
            (false, false) => 8 | level,
        }
    }
}

/// Which of Skia's four tables masks of text in `color` go through on
/// macOS, where text is smoothed in gray: each channel halved (CoreGraphics
/// smooths black text with a gamma of 2.0, white with 1.0, and Skia makes
/// up for it so), all made one of 8 levels, their luminance taken
/// (`SkComputeLuminance`) and made a level again. Measured from Chromium
/// for all 512 colors of 8 levels a channel.
fn luminance(color: Color) -> u8 {
    let level = |v: u32| {
        let l = v >> 5;
        (l << 5) | (l << 2) | (l >> 1)
    };
    let rgba = color.to_rgba8();
    let [r, g, b] = [rgba.r, rgba.g, rgba.b].map(|c| level(u32::from(c) / 2));
    (level((r * 54 + g * 183 + b * 19) >> 8) >> 5) as u8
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

    fn draw(&self, scene: &mut Scene, transform: Affine, run: &parley::GlyphRun<'_, u32>, text: &str, ink: &mut Option<Vec<BezPath>>) {
        let (top, bottom) = self.band();
        // Where the line breaks around glyphs (text-decoration-skip-ink).
        let mut keep = vec![(self.x0, self.x1)];
        if self.skip_ink {
            let glyphs = ink.get_or_insert_with(|| outlines(run, text));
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

/// The outlines of a run's glyphs that lines skip, placed in the text (y
/// down).
fn outlines(run: &parley::GlyphRun<'_, u32>, text: &str) -> Vec<BezPath> {
    let r = run.run();
    let outlines = Outlines::new(r, Some(r.font_size()));
    let mut out = Vec::new();
    for (g, at) in run.positioned_glyphs_at() {
        if !text.get(at..).and_then(|t| t.chars().next()).is_none_or(skips_ink) {
            continue;
        }
        if let Some(mut path) = outlines.get(g.id) {
            path.apply_affine(Affine::new([1.0, 0.0, 0.0, -1.0, g.x as f64, g.y as f64]));
            out.push(path);
        }
    }
    out
}

/// A run's glyphs' outlines as Skia has them (its paths, which Blink
/// bounds and cuts underlines by): from the font, or from CoreText where
/// skrifa can't read them (`hvgl`), slanted and emboldened where
/// synthesized. In the glyph's space (y up), at a size or in font units.
struct Outlines<'a> {
    data: &'a parley::FontData,
    font: Option<skrifa::FontRef<'a>>,
    coords: Vec<skrifa::instance::NormalizedCoord>,
    size: Option<f32>,
    /// Pixels a unit of the outline is.
    scale: f64,
    font_size: f64,
    synthesis: parley::fontique::Synthesis,
}

impl<'a> Outlines<'a> {
    fn new(r: &'a parley::Run<'a, u32>, size: Option<f32>) -> Outlines<'a> {
        use skrifa::raw::TableProvider;
        let data = r.font();
        let font = skrifa::FontRef::from_index(data.data.as_ref(), data.index).ok();
        let upem = font.as_ref().and_then(|f| f.head().ok()).map_or(1000.0, |h| f64::from(h.units_per_em()));
        let font_size = r.font_size() as f64;
        Outlines {
            data,
            font,
            coords: r.normalized_coords().iter().map(|c| skrifa::instance::NormalizedCoord::from_bits(c.to_bits())).collect(),
            size,
            scale: if size.is_some() { 1.0 } else { font_size / upem },
            font_size,
            synthesis: r.synthesis(),
        }
    }

    fn get(&self, id: u32) -> Option<BezPath> {
        use skrifa::MetadataProvider;
        let font = self.font.as_ref()?;
        let size = self.size.map_or(skrifa::instance::Size::unscaled(), skrifa::instance::Size::new);
        let mut path = match font.outline_glyphs().get(skrifa::GlyphId::new(id)) {
            Some(outline) => {
                let mut pen = Pen(BezPath::new());
                outline.draw(skrifa::outline::DrawSettings::unhinted(size, skrifa::instance::LocationRef::new(&self.coords)), &mut pen).ok()?;
                pen.0
            }
            None => {
                let mut path = BezPath::new();
                let at = (self.font_size / self.scale) as f32;
                let coords: Vec<_> = self.coords.iter().map(|c| skrifa::raw::types::F2Dot14::from_bits(c.to_bits())).collect();
                if !vello::OutlineSource::outline(&crate::coretext::FONTS, self.data, id, &coords, at, &mut path) {
                    return None;
                }
                path
            }
        };
        if self.synthesis.skew().is_some() {
            path.apply_affine(Affine::new([1.0, 0.0, SLANT, 1.0, 0.0, 0.0]));
        }
        if self.synthesis.embolden() && !path.elements().is_empty() {
            let e = synthetic(self.font_size) / self.scale;
            path = vello::kurbo::expand_path(&path, Diagonal2::new(e, e), Join::Miter, 4.0, 0.01 / self.scale);
        }
        Some(path)
    }
}

/// Whether a line skips ink around a character's glyphs (Blink's
/// `CanTextDecorationSkipInk`): not around slashes and low lines, nor
/// CJK (Han, kana, Hangul, CJK symbols and punctuation).
fn skips_ink(ch: char) -> bool {
    let c = u32::from(ch);
    let hangul = [(0x1100, 0x11FF), (0x3130, 0x318F), (0xAC00, 0xD7AF), (0xA960, 0xA97F), (0xD7B0, 0xD7FF), (0x10080, 0x100FF)];
    !matches!(ch, '/' | '\\' | '_') && !parley::is_cjk(ch) && !hangul.iter().any(|&(a, b)| (a..=b).contains(&c))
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

    /// The text of each line of `json` laid out within `width`.
    fn lines_of(text: &mut Text, json: &str, width: f32) -> Vec<String> {
        let mut node: TextNode = serde_json::from_str(json).unwrap();
        node.max_width = Some(width);
        let all = text_of(&runs(&node));
        text.layout(&node).lines().map(|l| all[l.text_range()].trim_end().to_string()).collect()
    }

    #[test]
    fn glyphs_are_masked_as_chromium_masks_them() {
        let hex = |s: &str| {
            let v = u32::from_str_radix(s, 16).unwrap();
            Color::from_rgba8((v >> 16) as u8, (v >> 8) as u8, v as u8, 255)
        };
        // The table each color is bent by, as Chromium's were measured
        // (all 512 colors of 8 levels a channel agree).
        for (c, level) in [
            ("000000", 0),
            ("383838", 0),
            ("404040", 1),
            ("787878", 1),
            ("808080", 2),
            ("b8b8b8", 2),
            ("c0c0c0", 3),
            ("ffffff", 3),
            ("ff0000", 0),
            ("0000ff", 0),
            ("006000", 0),
            ("008000", 1),
            ("00c000", 2),
            ("00ffff", 2),
            ("ffff00", 3),
            ("ff8000", 2),
            ("7f3fbf", 0),
        ] {
            assert_eq!(luminance(hex(c)), level, "#{c}");
        }
        let moved = [1.0, 0.0, 0.0, 1.0, 10.0, 20.0];
        let r = Raster::of(24.0, &moved, false, false, 1.0);
        assert!(r.masked);
        assert!((r.embolden.amount.xx - 0.0062 * 24.0).abs() < 1e-9);
        assert_eq!(r.embolden.shift, [0.0, -0.0062 * 24.0]);
        assert_eq!(Raster::of(100.0, &moved, false, false, 1.0).embolden.amount.xx, 0.312);
        // Black is CoreGraphics' curve through black's table; white
        // through white's; a blurred shadow's has no table; a stroke is
        // drawn from the outline.
        assert_eq!(r.coverage(hex("000000"), true, false), 12);
        assert_eq!(r.coverage(hex("ffffff"), true, false), 15);
        assert_eq!(r.coverage(hex("ffffff"), true, true), 4);
        assert_eq!(r.coverage(hex("808080"), false, false), 10);
        // Over 256px: a path, as it is.
        let big = Raster::of(257.0, &moved, false, false, 1.0);
        assert!(!big.masked && big.coverage(hex("000000"), true, false) == 0);
        assert!(!Raster::of(130.0, &[2.0, 0.0, 0.0, 2.0, 0.0, 0.0], false, false, 1.0).masked);
        assert!(Raster::of(256.0, &moved, false, false, 1.0).masked);
        // Turned 45°, CoreGraphics doesn't dilate at all.
        let (s, c) = (45f64.to_radians().sin(), 45f64.to_radians().cos());
        assert!(Raster::of(100.0, &[c, s, -s, c, 0.0, 0.0], false, false, 1.0).embolden.amount.xx < 1e-6);
        // In a layer drawn at a quarter size, as much of the frame's
        // pixels as at full size: 0.312, a quarter of that in its own.
        let quarter = Raster::of(100.0, &[0.25, 0.0, 0.0, 0.25, 0.0, 0.0], false, false, 4.0);
        assert_eq!(quarter.embolden.amount.xx, 0.312 / 4.0);
        assert!(!Raster::of(300.0, &[0.25, 0.0, 0.0, 0.25, 0.0, 0.0], false, false, 4.0).masked);
    }

    #[test]
    fn ink_reaches_out_of_the_box() {
        let mut text = Text::default();
        // Lines lower than the glyphs: the ink is taller than the box.
        let node: TextNode = serde_json::from_str(r#"{"text":"Ågjy","size":80,"font":"Arial","lineHeight":0.4,"x":10,"y":20}"#).unwrap();
        let (b, ink) = (text.bounds(&node), text.ink(&node));
        assert!(ink.y0 < b.y0 - 10.0 && ink.y1 > b.y1 + 10.0, "{b:?} {ink:?}");
        assert!(ink.contains_rect(b));
        // A wavy underline far below.
        let deco = r##"{"text":"","size":20,"font":"Arial","spans":[{"text":"wave","decorations":[{"under":true,"style":"wavy","color":"#f00","thickness":{"px":3},"offset":30,"size":20,"id":1}]}]}"##;
        let node: TextNode = serde_json::from_str(deco).unwrap();
        assert!(text.ink(&node).y1 > text.bounds(&node).y1 + 20.0);
    }

    #[test]
    fn lines_break_where_chromium_breaks_them() {
        let mut text = Text::default();
        let node = |s: &str, extra: &str| format!(r#"{{"text":"","size":20,"font":"Arial","spans":[{{"text":"{s}"{extra}}}]{}}}"#, "");
        let wrap = |s: &str, w: &str| format!(r#"{{"text":"","size":20,"font":"Arial","wrap":"{w}","spans":[{{"text":"{s}"}}]}}"#);
        // Not after the slashes of a URL (Chromium's table for ASCII).
        let url = "See https://example.com/a/very/long";
        assert_eq!(lines_of(&mut text, &node(url, ""), 200.0), ["See", "https://example.com/a/very/long"]);
        // break-all breaks inside words all the same.
        let long = r#","breaks":{"word":"break-all"}"#;
        assert_eq!(lines_of(&mut text, &node("Pneumonoultramicroscopic", long), 150.0).len(), 2);
        // balance and pretty, as Chromium broke these.
        let fox = "the quick brown fox jumps over the lazy dog";
        assert_eq!(lines_of(&mut text, &wrap(fox, "auto"), 200.0), ["the quick brown fox", "jumps over the lazy", "dog"]);
        assert_eq!(lines_of(&mut text, &wrap(fox, "balance"), 200.0), ["the quick brown", "fox jumps over", "the lazy dog"]);
        assert_eq!(lines_of(&mut text, &wrap("the quick brown fox jumps over the lazy dogs", "pretty"), 200.0), ["the quick brown", "fox jumps over the", "lazy dogs"]);
        // A last line of a third of the width or more stays.
        assert_eq!(lines_of(&mut text, &wrap("the quick brown fox jumps over the lazy dogs and the extraordinarily", "pretty"), 200.0).last().unwrap(), "extraordinarily");
        // Balanced with the first line indented.
        let indented = format!(r#"{{"text":"","size":20,"font":"Arial","wrap":"balance","indent":{{"px":40}},"spans":[{{"text":"{fox}"}}]}}"#);
        assert_eq!(lines_of(&mut text, &indented, 200.0), ["the quick", "brown fox jumps", "over the lazy dog"]);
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
    fn ascent_raised_as_blink_raises_it() {
        // A minimal font: an offset table with one table, hhea. Marked,
        // its ascent and descent are left as they are.
        let mut f = vec![0u8; 12 + 16 + 36];
        f[4..6].copy_from_slice(&1u16.to_be_bytes());
        f[12..16].copy_from_slice(b"hhea");
        f[20..24].copy_from_slice(&28u32.to_be_bytes());
        f[28 + 4..28 + 6].copy_from_slice(&1577i16.to_be_bytes());
        f[28 + 6..28 + 8].copy_from_slice(&(-471i16).to_be_bytes());
        assert!(mark_ascent(&mut f));
        assert_eq!(&f[28 + 24..28 + 28], b"ngm!");
        assert_eq!(i16::from_be_bytes([f[32], f[33]]), 1577);
        assert!(!mark_ascent(&mut [0u8; 4]));
        // Line heights as Chromium's, measured: whole pixels at each size.
        let mut text = Text::default();
        for (font, sizes) in [
            ("Helvetica", [(10, 12), (15, 17), (16, 18), (17, 20), (18, 21), (19, 22), (29, 33), (42, 48), (45, 52)]),
            ("Times", [(10, 13), (15, 17), (16, 18), (17, 20), (18, 22), (19, 22), (29, 33), (42, 49), (45, 52)]),
            ("Courier", [(10, 12), (15, 17), (16, 18), (17, 20), (18, 21), (19, 22), (29, 33), (42, 48), (45, 52)]),
        ] {
            for (size, line) in sizes {
                let node: TextNode = serde_json::from_str(&format!(r#"{{"text":"Hg","size":{size},"font":"{font}"}}"#)).unwrap();
                assert_eq!(text.measure(&node, None).1, line as f32, "{font} {size}px");
            }
        }
    }

    #[test]
    fn lines_are_where_blinks_are() {
        // Line heights in 1/64 px, measured in Chromium: a number's is
        // floored, a length's rounded.
        assert_eq!(times(1.061, 22.0), 1493.0 / 64.0);
        assert_eq!(times(1.25, 22.0), 27.5);
        assert_eq!(sixty_fourths(23.31), 1492.0 / 64.0);
        // Each line starts where the one above ends (27.5, 55, 82.5), its
        // baseline the font's rounded ascent and the leading above it,
        // floored, below that: Arial at 22px, 20 + floor(1.25).
        let mut text = Text::default();
        let node: TextNode = serde_json::from_str(r#"{"text":"one two three four","size":22,"font":"Arial","lineHeight":1.25,"leading":{"times":1.25},"maxWidth":40}"#).unwrap();
        assert_eq!(text.measure(&node, Some(40.0)).1, 110.0);
        assert_eq!(text.baselines(&node), Some((21.0, 21.0 + 3.0 * 27.5)));
    }

    /// Each run's font (its PostScript name) and what is synthesized.
    fn fonts_of(text: &mut Text, json: &str) -> Vec<(String, bool, bool)> {
        use skrifa::MetadataProvider;
        let node: TextNode = serde_json::from_str(json).unwrap();
        let layout = text.layout(&node);
        let mut out = Vec::new();
        for line in layout.lines() {
            for item in line.items() {
                if let PositionedLayoutItem::GlyphRun(run) = item {
                    let r = run.run();
                    let font = skrifa::FontRef::from_index(r.font().data.as_ref(), r.font().index).unwrap();
                    let name: String = font.localized_strings(skrifa::string::StringId::POSTSCRIPT_NAME).english_or_first().unwrap().chars().collect();
                    out.push((name, r.synthesis().embolden(), r.synthesis().skew().is_some()));
                }
            }
        }
        out
    }

    #[test]
    fn fonts_fall_back_and_synthesize_as_chromium_does() {
        let mut text = Text::default();
        let run = |text: &mut Text, json: &str| fonts_of(text, json).into_iter().next().unwrap();
        // CoreText's fallback from the list's first font: Songti from a
        // serif, PingFang from a sans-serif, by weight.
        assert_eq!(run(&mut text, r#"{"text":"春眠","size":20,"font":"Times New Roman"}"#).0, "STSongti-SC-Regular");
        assert_eq!(run(&mut text, r#"{"text":"春眠","size":20,"font":"Arial","weight":700}"#), ("PingFangSC-Semibold".into(), false, false));
        // An unknown family is the standard font, Times New Roman.
        assert_eq!(run(&mut text, r#"{"text":"Hi","size":20,"font":"NoSuchFontXYZ"}"#).0, "TimesNewRomanPSMT");
        // No italic face: slanted; no bold one: emboldened.
        assert_eq!(run(&mut text, r#"{"text":"春眠","size":20,"font":"Arial","italic":true}"#), ("PingFangSC-Regular".into(), false, true));
        assert_eq!(run(&mut text, r#"{"text":"Hi","size":20,"font":"Chalkduster","weight":700}"#), ("Chalkduster".into(), true, false));
        // A face of the weight is used as it is.
        assert_eq!(run(&mut text, r#"{"text":"Hi","size":20,"font":"Arial","weight":700}"#), ("Arial-BoldMT".into(), false, false));
    }

    #[test]
    fn synthetic_bold_grows_as_skia_strokes_it() {
        // Half the stroke: size/24 up to 9px, size/32 from 36px.
        assert_eq!((synthetic(6.0), synthetic(9.0), synthetic(36.0), synthetic(40.0)), (0.125, 0.1875, 0.5625, 0.625));
        let r = Raster::of(40.0, &[1.0, 0.0, 0.0, 1.0, 0.0, 0.0], false, true, 1.0);
        assert_eq!((r.embolden.amount.xx, r.embolden.frame, r.widen), (0.625, None, 1.25));
        // Drawn from the path: through the table, without CoreGraphics.
        assert_eq!(r.coverage(Color::BLACK, true, false) & 4, 0);
        assert_eq!(r.coverage(Color::BLACK, true, false) & 8, 8);
    }

    #[test]
    fn lines_skip_no_ink_around_cjk() {
        assert!(skips_ink('g') && skips_ink('é'));
        for ch in ['春', 'ア', 'あ', '한', '。', '_', '/', '\\'] {
            assert!(!skips_ink(ch), "{ch}");
        }
    }
}
