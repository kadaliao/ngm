// ngm: this file is ngm's, not Parley's.

//! Fullwidth punctuation trimmed as Blink trims it (`text-spacing-trim`,
//! Blink's `HanKerning`).
//!
//! Each character is of a kind (the CSS Text 4 classes: opening, closing,
//! middle, and Blink's narrow brackets); a font that has `halt` (`vhal`
//! set upright) decides the kinds of its full stops, commas, colons,
//! semicolons and quotes by where their glyphs' ink is. Of two adjacent
//! characters, an opening one after an opening, middle or closing one (or
//! a narrow opening bracket) is trimmed to half its width, and a closing
//! one before a closing or middle one (or a narrow closing bracket):
//! `halt` on that character, and no break between the two without shaping
//! again. The first character of a line isn't trimmed for the one before
//! it; a closing character that doesn't fit at a line's end is, when that
//! makes it fit.

use alloc::vec::Vec;
use core::ops::Range;

use icu_properties::{
    CodePointMapData,
    props::{EastAsianWidth, GeneralCategory},
};

/// ngm's mark for `text-spacing-trim: space-all`: nothing is trimmed (and
/// `chws` isn't turned on). Never reaches harfrust.
pub(crate) const SPACE_ALL: [u8; 4] = *b"ngmS";

/// ngm's mark for a canvas's text, which Blink shapes a word at a time
/// (`PlainTextNode`, `NextWordEndIndex`), so nothing is trimmed for a
/// character in another word. Words there end at spaces and between a
/// character that is CJK (`is_cjk`) and one that isn't; a CJK word also
/// before its second character of a script (not punctuation), which
/// never parts two characters that trim. So two characters are of one
/// word when both are CJK or neither is.
pub(crate) const WORDS: [u8; 4] = *b"ngmW";

/// Blink's `IsCjkIdeographOrSymbol` (its tables, and emoji presented as
/// such).
pub fn is_cjk(ch: char) -> bool {
    const SINGLE: &[u32] = &[
        0x2C7, 0x2CA, 0x2CB, 0x2D9, 0x2020, 0x2021, 0x2030, 0x203B, 0x203C, 0x2042, 0x2047, 0x2048, 0x2049, 0x2051,
        0x20DD, 0x20DE, 0x2100, 0x2103, 0x2105, 0x2109, 0x210A, 0x2113, 0x2116, 0x2121, 0x212B, 0x213B, 0x2150,
        0x2151, 0x2152, 0x217F, 0x2189, 0x2307, 0x2312, 0x23CE, 0x2423, 0x25A0, 0x25A1, 0x25A2, 0x25AA, 0x25AB,
        0x25B1, 0x25B2, 0x25B3, 0x25B6, 0x25B7, 0x25BC, 0x25BD, 0x25C0, 0x25C1, 0x25C6, 0x25C7, 0x25C9, 0x25CB,
        0x25CC, 0x25EF, 0x2605, 0x2606, 0x260E, 0x2616, 0x2617, 0x26A0, 0x2713, 0x271A, 0x273F, 0x2740, 0x2756,
        0x2763, 0x2B1A, 0xFE10, 0xFE11, 0xFE12, 0xFE19, 0xFF1D, 0x1F100, 0x1F200, 0x1F237, 0x1F32C, 0x1F336, 0x1F37D, 0x1F43F, 0x1F54F,
        0x1F93B, 0x1F946,
    ];
    // Emoji Blink lists besides those presented as such.
    const EMOJI: &[(u32, u32)] = &[
        (0x1F110, 0x1F129), (0x1F130, 0x1F149), (0x1F150, 0x1F169), (0x1F170, 0x1F189), (0x1F202, 0x1F219),
        (0x1F21B, 0x1F22E), (0x1F230, 0x1F231), (0x1F23B, 0x1F24F), (0x1F252, 0x1F2FF), (0x1F321, 0x1F32A),
        (0x1F394, 0x1F39F), (0x1F3CD, 0x1F3CE), (0x1F3D4, 0x1F3DF), (0x1F3F1, 0x1F3F2), (0x1F3F5, 0x1F3F7),
        (0x1F4FD, 0x1F4FE), (0x1F53E, 0x1F54A), (0x1F568, 0x1F573), (0x1F576, 0x1F579), (0x1F57B, 0x1F58F),
        (0x1F591, 0x1F594), (0x1F597, 0x1F5A3), (0x1F5A5, 0x1F5E7), (0x1F5E9, 0x1F5FA), (0x1F650, 0x1F67F),
        (0x1F6C6, 0x1F6CB), (0x1F6CD, 0x1F6CF), (0x1F6D3, 0x1F6D4), (0x1F6D9, 0x1F6DB), (0x1F6E0, 0x1F6EA),
        (0x1F6ED, 0x1F6F3), (0x1F6FD, 0x1F6FF), (0x1F900, 0x1F90B), (0x1FAC9, 0x1FACC),
    ];
    const RANGES: &[(u32, u32)] = &[
        (0x2E80, 0x2FDF), (0x31C0, 0x31EF), (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xF900, 0xFAFF),
        (0x20000, 0x2FFFF), (0x2156, 0x215A), (0x2160, 0x216B), (0x2170, 0x217B), (0x23BE, 0x23CC),
        (0x2460, 0x2492), (0x249C, 0x24FF), (0x25CE, 0x25D3), (0x25E2, 0x25E6), (0x2600, 0x2603),
        (0x2660, 0x266F), (0x2672, 0x267D), (0x2776, 0x277F), (0x2FF0, 0x302D), (0x3031, 0x312F),
        (0x3190, 0x31BF), (0x3200, 0x33FF), (0x4DC0, 0x4DFF), (0xF860, 0xF862), (0xFE30, 0xFE6F),
        (0xFF00, 0xFF0C), (0xFF0E, 0xFF1A), (0xFF1F, 0xFFEF), (0x16FE0, 0x18AFF), (0x1B000, 0x1B2FF),
    ];
    let c = u32::from(ch);
    c >= 0x2C7
        && (SINGLE.contains(&c)
            || RANGES.iter().chain(EMOJI).any(|&(a, b)| (a..=b).contains(&c))
            || icu_properties::CodePointSetData::new::<icu_properties::props::EmojiPresentation>().contains(ch))
}

/// A character's kind (Blink's `HanKerningCharType`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Other,
    Open,
    Close,
    Middle,
    /// General category Ps that isn't fullwidth.
    OpenNarrow,
    /// General category Pe that isn't fullwidth.
    CloseNarrow,
    // The kinds a font decides.
    Dot,
    Colon,
    Semicolon,
    OpenQuote,
    CloseQuote,
}

/// The kind of `ch`, before the font is known (Blink's character table:
/// per UTF-16 unit, so nothing outside the BMP has one).
pub(crate) fn kind(ch: char) -> Kind {
    match ch {
        '\u{2018}' | '\u{201C}' => Kind::OpenQuote,
        '\u{2019}' | '\u{201D}' => Kind::CloseQuote,
        '\u{3000}' | '\u{00B7}' | '\u{2027}' | '\u{30FB}' => Kind::Middle,
        '\u{3001}' | '\u{3002}' | '\u{FF0C}' | '\u{FF0E}' => Kind::Dot,
        '\u{FF1A}' => Kind::Colon,
        '\u{FF1B}' => Kind::Semicolon,
        _ if u32::from(ch) > 0xFFFF => Kind::Other,
        _ => {
            let wide = matches!(u32::from(ch), 0x3000..=0x303F)
                || CodePointMapData::<EastAsianWidth>::new().get(ch) == EastAsianWidth::Fullwidth;
            match CodePointMapData::<GeneralCategory>::new().get(ch) {
                GeneralCategory::OpenPunctuation if wide => Kind::Open,
                GeneralCategory::OpenPunctuation => Kind::OpenNarrow,
                GeneralCategory::ClosePunctuation if wide => Kind::Close,
                GeneralCategory::ClosePunctuation => Kind::CloseNarrow,
                _ => Kind::Other,
            }
        }
    }
}

/// Whether `ch` could be trimmed or make another trimmed (Blink's
/// `MaybeHanKerningOpenOrCloseFast`): text without any is left alone.
fn may(ch: char) -> bool {
    matches!(u32::from(ch), 0x2018..=0x301F | 0xFF08..=0xFF60)
}

/// Whether `ch` is a closing character that a line can end with trimmed
/// (Blink's `MaybeHanKerningClose`): brackets and quotes, not full stops.
pub fn maybe_close(ch: char) -> bool {
    may(ch) && matches!(kind(ch), Kind::Close | Kind::CloseQuote)
}

/// An opening character after `last` is trimmed.
fn kern(kind: Kind, last: Kind) -> bool {
    kind == Kind::Open
        && matches!(last, Kind::Open | Kind::Middle | Kind::Close | Kind::OpenNarrow)
}

/// A closing character `last` before `kind` is trimmed.
fn kern_last(kind: Kind, last: Kind) -> bool {
    last == Kind::Close && matches!(kind, Kind::Close | Kind::Middle | Kind::CloseNarrow)
}

/// What a font decides (Blink's `HanKerning::FontData`).
#[derive(Clone, Copy, Debug)]
pub(crate) struct FontData {
    /// It has `halt` (`vhal` upright): nothing is trimmed without it.
    alternate: bool,
    /// It has `chws` (`vchw`), which trims within a run itself.
    contextual: bool,
    dot: Kind,
    colon: Kind,
    semicolon: Kind,
    /// Its quotes are fullwidth: opening and closing, not narrow.
    quotes: bool,
}

impl FontData {
    const NONE: Self = Self {
        alternate: false,
        contextual: false,
        dot: Kind::Other,
        colon: Kind::Other,
        semicolon: Kind::Other,
        quotes: false,
    };

    /// The font's features and the places of its punctuation's ink, shaped
    /// as text would be (top to bottom upright, with `vert`).
    pub(crate) fn of(
        data: &[u8],
        index: u32,
        font: &harfrust::ShaperFont<'_, '_>,
        instance: &harfrust::Font,
        language: Option<&harfrust::Language>,
        upright: bool,
    ) -> Self {
        let (alt, chws) = if upright { (*b"vhal", *b"vchw") } else { (*b"halt", *b"chws") };
        if !gpos_has(data, index, &alt) {
            return Self::NONE;
        }
        let direction = if upright {
            harfrust::Direction::TopToBottom
        } else {
            harfrust::Direction::LeftToRight
        };
        const CHARS: [char; 10] = [
            '\u{3001}', '\u{3002}', '\u{FF0C}', '\u{FF0E}', // dots
            '\u{FF1A}', '\u{FF1B}', // colon, semicolon
            '\u{201C}', '\u{2018}', '\u{201D}', '\u{2019}', // quotes
        ];
        let script = Some(harfrust::Script::HAN);
        let plan = harfrust::ShapePlan::new(instance, direction, script, language, &[]);
        let mut buffer = harfrust::Buffer::new();
        for (i, ch) in (0..).zip(CHARS) {
            buffer.push(ch.into(), i);
        }
        buffer.set_direction(direction);
        buffer.set_script(script);
        buffer.set_language(language.cloned());
        if harfrust::shape(font, &mut buffer, harfrust::ShapeOptions::new().plan(Some(&plan))).is_err() {
            return Self::NONE;
        }
        let infos = buffer.glyph_infos();
        let positions = buffer.glyph_positions();
        if infos.len() != CHARS.len() || infos.iter().zip(0..).any(|(g, i)| g.cluster != i) {
            return Self::NONE;
        }
        // Each glyph: its id, advance and ink (along the line: its start
        // and end from the pen, in y-down units when upright).
        let ink: Vec<(u32, i32, i32, i32)> = infos
            .iter()
            .zip(positions)
            .map(|(g, p)| {
                let e = font.glyph_extents(harfrust::GlyphId::new(g.glyph_id)).unwrap_or_default();
                if upright {
                    let top = -p.y_offset - e.y_bearing;
                    (g.glyph_id, -p.y_advance, top, top - e.height)
                } else {
                    let left = p.x_offset + e.x_bearing;
                    (g.glyph_id, p.x_advance, left, left + e.width)
                }
            })
            .collect();
        // Blink's `CharTypeFromBounds`, for a group whose advances agree.
        let group = |glyphs: &[(u32, i32, i32, i32)]| -> Kind {
            let mut first: Option<(i32, Kind)> = None;
            for &(id, advance, start, end) in glyphs {
                if id == 0 {
                    continue;
                }
                let half = first.map_or(advance, |(a, _)| a) as f32 / 2.0;
                let (start, end) = (start as f32, end as f32);
                let kind = if end <= half {
                    Kind::Close
                } else if start >= half {
                    Kind::Open
                } else if end - start <= half && start >= half / 2.0 {
                    Kind::Middle
                } else {
                    Kind::Other
                };
                match first {
                    None => first = Some((advance, kind)),
                    Some((a, k)) if a != advance || k != kind => return Kind::Other,
                    Some(_) => {}
                }
            }
            first.map_or(Kind::Other, |(_, k)| k)
        };
        Self {
            alternate: true,
            contextual: gpos_has(data, index, &chws),
            dot: group(&ink[..4]),
            colon: group(&ink[4..5]),
            semicolon: group(&ink[5..6]),
            quotes: group(&ink[6..8]) == Kind::Open && group(&ink[8..10]) == Kind::Close,
        }
    }

    fn resolve(&self, kind: Kind) -> Kind {
        match kind {
            Kind::Dot => self.dot,
            Kind::Colon => self.colon,
            Kind::Semicolon => self.semicolon,
            Kind::OpenQuote if self.quotes => Kind::Open,
            Kind::OpenQuote => Kind::OpenNarrow,
            Kind::CloseQuote if self.quotes => Kind::Close,
            Kind::CloseQuote => Kind::CloseNarrow,
            kind => kind,
        }
    }
}

/// Whether the font's GPOS lists the feature `tag`.
fn gpos_has(data: &[u8], index: u32, tag: &[u8; 4]) -> bool {
    let u16_at = |i: usize| data.get(i..i + 2).map(|b| usize::from(u16::from_be_bytes([b[0], b[1]])));
    let Some(gpos) = super::shaped_text::table(data, index, b"GPOS") else {
        return false;
    };
    let Some(list) = u16_at(gpos + 6).map(|offset| gpos + offset) else {
        return false;
    };
    let count = u16_at(list).unwrap_or(0);
    (0..count).any(|i| data.get(list + 2 + 6 * i..list + 6 + 6 * i) == Some(&tag[..]))
}

/// `tag` on the character `i` (a cluster of its own). harfrust's
/// `Feature::new` makes an end it is given exclusive inclusive, which its
/// masks then take as exclusive: `i..i + 1` would cover nothing.
pub(crate) fn on(tag: harfrust::Tag, i: u32) -> harfrust::Feature {
    let i = i as usize;
    harfrust::Feature::new(tag, 1, i..=i + 1)
}

/// Features that rule trimming out: with one of them on, nothing is
/// trimmed (Blink's `ExclusiveFeatures`).
fn exclusive(features: &[parlance::FontFeature]) -> bool {
    const TAGS: [&[u8; 4]; 9] = [b"halt", b"hwid", b"palt", b"pwid", b"qwid", b"twid", b"valt", b"vhal", b"vpal"];
    features.iter().any(|f| f.value != 0 && TAGS.contains(&&f.tag.to_bytes()))
}

/// Whether `chws` (`vchw` in vertical text set upright) is turned on for
/// the whole text, as Blink does unless trimming is off or the features
/// name it, or turn on `halt` or `palt` (`vhal`, `vpal`).
pub(crate) fn contextual_on(features: &[parlance::FontFeature], vertical: bool) -> Option<[u8; 4]> {
    let (chws, halt, palt) = if vertical { (*b"vchw", *b"vhal", *b"vpal") } else { (*b"chws", *b"halt", *b"palt") };
    let off = super::marked(features, SPACE_ALL)
        || features.iter().any(|f| {
            let tag = f.tag.to_bytes();
            tag == chws || (f.value != 0 && (tag == halt || tag == palt))
        });
    (!off).then_some(chws)
}

/// Where in `text[range]` (by its characters, from 0) `halt` goes, and
/// which of them can't start a line without shaping again (Blink's
/// `HanKerning::AppendFontFeatures`). The characters around the range
/// count too: the one before unless the range starts a line, the one
/// after always. With `end`, the last character is trimmed whatever it
/// is next to: a line ends with it, trimmed to fit.
pub(crate) fn trims(
    text: &str,
    range: Range<usize>,
    font: &FontData,
    features: &[parlance::FontFeature],
    line_start: bool,
    end: bool,
    halts: &mut Vec<u32>,
    unsafe_before: &mut Vec<u32>,
) {
    halts.clear();
    unsafe_before.clear();
    let run = &text[range.clone()];
    if !font.alternate
        || super::marked(features, SPACE_ALL)
        || exclusive(features)
        || !run.chars().any(may)
    {
        return;
    }
    let of = |ch: char| font.resolve(kind(ch));
    let chars: Vec<Kind> = run.chars().map(of).collect();
    let Some(&first) = chars.first() else {
        return;
    };
    // In a canvas, only characters of one word.
    let words = super::marked(features, WORDS);
    let apart = |a: char, b: char| words && is_cjk(a) != is_cjk(b);
    let cjk: Vec<bool> = if words { run.chars().map(is_cjk).collect() } else { Vec::new() };
    let joined = |i: usize| !words || cjk[i - 1] == cjk[i];
    let (head, tail) = (run.chars().next(), run.chars().next_back());
    let before = (!line_start)
        .then(|| text[..range.start].chars().next_back())
        .flatten()
        .filter(|&b| head.is_some_and(|h| !apart(b, h)));
    let after = text[range.end..].chars().next().filter(|&a| tail.is_some_and(|t| !apart(t, a)));
    if let Some(before) = before
        && kern(first, of(before))
    {
        halts.push(0);
        unsafe_before.push(0);
    }
    let n = chars.len() as u32;
    if font.contextual {
        // `chws` trims within the run; only its edges are left.
        if end {
            halts.push(n - 1);
        } else if let Some(after) = after
            && kern_last(of(after), chars[chars.len() - 1])
        {
            halts.push(n - 1);
        }
    } else {
        let mut last = first;
        for (i, &kind) in (1..).zip(&chars[1..]) {
            if !joined(i as usize) {
            } else if kern_last(kind, last) {
                halts.push(i - 1);
                unsafe_before.push(i);
            } else if kern(kind, last) {
                halts.push(i);
                unsafe_before.push(i);
            }
            last = kind;
        }
        if end {
            halts.push(n - 1);
        } else if let Some(after) = after
            && kern_last(of(after), last)
        {
            halts.push(n - 1);
        }
    }
    halts.dedup();
}

/// The fonts' data, by font and instance, as they are met.
#[derive(Default)]
pub(crate) struct Cache {
    entries: Vec<(u64, u32, Vec<i16>, bool, FontData)>,
}

impl Cache {
    pub(crate) fn get(
        &mut self,
        id: u64,
        index: u32,
        coords: &[harfrust::font::NormalizedCoord],
        upright: bool,
        make: impl FnOnce() -> FontData,
    ) -> FontData {
        let found = self.entries.iter().find(|(i, x, c, u, _)| {
            *i == id && *x == index && *u == upright && c.iter().copied().eq(coords.iter().map(|c| c.to_bits()))
        });
        if let Some(&(.., data)) = found {
            return data;
        }
        let data = make();
        if self.entries.len() >= 32 {
            self.entries.clear();
        }
        self.entries.push((id, index, coords.iter().map(|c| c.to_bits()).collect(), upright, data));
        data
    }
}

