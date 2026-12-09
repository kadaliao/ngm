// Copyright 2026 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text shaping utilities.

pub(crate) mod atom;
mod cache;
mod cluster;
mod data;
pub(crate) mod han;
pub(crate) mod reshape;
pub(crate) mod shaped_text;
pub(crate) mod shaper;

pub use cluster::{Char, CharCluster, Coverage, SourceRange, Whitespace};
pub use data::{Character, CharacterFlags, ShapedCluster};
pub use han::{is_cjk, maybe_close};
pub use reshape::{
    Edit, LineEnd, LineStart, PendingLine, ReshapedLine, ReshapedRun, ReshapedText,
    ReshapedTextMark, Reshaper,
};

pub(crate) use data::ShapedClusterFlags;

/// ngm: the units text is shaped in, per em: a 64th of a font unit. In
/// font units, harfrust rounds each advance a variable font's HVAR gives
/// to a whole unit (558.6 to 559), where Chromium keeps it as it is; at
/// 64ths the rounding is at most a 128th of a unit.
pub(crate) fn subunits_per_em(units_per_em: u16) -> i32 {
    i32::from(units_per_em) * 64
}

/// ngm: vertical text, as Blink sets it. A run whose features carry
/// `ngmU` is set upright: shaped top to bottom (so `vert` applies), each
/// glyph advancing down the line by its vertical advance and placed about
/// its vertical origin. A run whose features carry `ngmC` is about the
/// central baseline (text-orientation mixed or upright): its ascent and
/// descent are each half its font's height, and its sideways glyphs are
/// moved down to their alphabetic baseline. Neither tag reaches harfrust.
pub(crate) const UPRIGHT: [u8; 4] = *b"ngmU";
pub(crate) const CENTRAL: [u8; 4] = *b"ngmC";

/// ngm: whether `features` turn on the mark `tag`.
pub(crate) fn marked(features: &[parlance::FontFeature], tag: [u8; 4]) -> bool {
    features.iter().any(|f| f.tag.to_bytes() == tag && f.value != 0)
}

/// ngm: Blink's vertical metrics (`HarfBuzzGetGlyphVerticalAdvance`,
/// `OpenTypeVerticalData`). A font with `vhea` and `vmtx` has its own
/// (the advance from `vmtx`; the origin from `VORG`, or the top side
/// bearing above the glyph's box), as harfrust reads them; one without
/// advances each glyph by its ascent and descent, each rounded, its
/// origin that ascent below the top. Measured: Helvetica upright at 40px
/// advances 46px (31 + 6 of Blink's extra ascent, + 9).
pub(crate) struct Vertical {
    /// The advance and the origin's height, for a font without vertical
    /// metrics, in the shaping units.
    fallback: Option<(i32, i32)>,
}

impl Vertical {
    pub(crate) fn of(data: &[u8], index: u32, instance: &harfrust::Font, font_size: f32) -> Self {
        let has = |tag: &[u8; 4]| shaped_text::table(data, index, tag).is_some();
        if (has(b"vhea") && has(b"vmtx")) || font_size <= 0.0 {
            return Self { fallback: None };
        }
        let raised = shaped_text::blink_raised(data, index);
        let m = crate::FontMetrics::from_harfrust_font(instance, font_size, raised);
        let (a, d) = (m.ascent.round(), m.descent.round());
        let units = |px: f32| (px * subunits_per_em(instance.units_per_em()) as f32 / font_size).round() as i32;
        Self { fallback: Some((units(a + d), units(a))) }
    }
}

impl harfrust::FontFuncs for Vertical {
    fn glyph_v_advance(&self, font: &harfrust::ShaperFont<'_, '_>, glyph: harfrust::GlyphId) -> i32 {
        match self.fallback {
            Some((advance, _)) => -advance,
            None => font.default_glyph_v_advance(glyph),
        }
    }

    fn glyph_v_origin(&self, font: &harfrust::ShaperFont<'_, '_>, glyph: harfrust::GlyphId) -> (i32, i32) {
        match self.fallback {
            Some((_, y)) => (font.glyph_h_advance(glyph) / 2, y),
            None => font.default_glyph_v_origin(glyph),
        }
    }
}
