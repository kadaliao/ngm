// Copyright 2026 the Parley Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

//! Text shaping utilities.

pub(crate) mod atom;
mod cache;
mod cluster;
mod data;
pub(crate) mod reshape;
pub(crate) mod shaped_text;
pub(crate) mod shaper;

pub use cluster::{Char, CharCluster, Coverage, SourceRange, Whitespace};
pub use data::{Character, CharacterFlags, ShapedCluster};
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
