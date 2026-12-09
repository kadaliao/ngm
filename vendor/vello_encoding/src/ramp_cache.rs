// Copyright 2022 the Vello Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::collections::HashMap;
use std::hash::Hash;
use std::hash::Hasher;

use peniko::color::cache_key::{BitEq, BitHash, CacheKey};
use peniko::color::Srgb;
use peniko::{ColorStop, ColorStops, InterpolationAlphaSpace};

const N_SAMPLES: usize = 512;
const RETAINED_COUNT: usize = 64;

/// Data and dimensions for a set of resolved gradient ramps.
#[derive(Copy, Clone, Debug, Default)]
pub struct Ramps<'a> {
    pub data: &'a [u32],
    pub width: u32,
    pub height: u32,
}

/// Cache key for gradient color ramps based on color-affecting properties.
#[derive(Debug, Clone)]
struct GradientCacheKey {
    /// The color stops (offsets + colors).
    pub stops: ColorStops,
    /// Interpolation alpha space.
    pub interpolation_alpha_space: InterpolationAlphaSpace,
}

impl BitHash for GradientCacheKey {
    fn bit_hash<H: Hasher>(&self, state: &mut H) {
        self.stops.bit_hash(state);
        core::mem::discriminant(&self.interpolation_alpha_space).hash(state);
    }
}

impl BitEq for GradientCacheKey {
    fn bit_eq(&self, other: &Self) -> bool {
        self.stops.bit_eq(&other.stops)
            && self.interpolation_alpha_space == other.interpolation_alpha_space
    }
}

/// ngm: what a row of the ramps is kept by: a gradient's stops, or the
/// words a layer's parameters are (`Patch::Layer`).
#[derive(Debug, Clone, Hash, PartialEq, Eq)]
enum RampKey {
    Gradient(CacheKey<GradientCacheKey>),
    Words(Vec<u32>),
}

#[derive(Default)]
pub(crate) struct RampCache {
    epoch: u64,
    map: HashMap<RampKey, (u32, u64)>,
    data: Vec<u32>,
}

impl RampCache {
    pub(crate) fn maintain(&mut self) {
        self.epoch += 1;
        if self.map.len() > RETAINED_COUNT {
            self.map
                .retain(|_key, value| value.0 < RETAINED_COUNT as u32);
            self.data.truncate(RETAINED_COUNT * N_SAMPLES);
        }
    }

    pub(crate) fn add(
        &mut self,
        interpolation_alpha_space: InterpolationAlphaSpace,
        stops: &[ColorStop],
    ) -> u32 {
        let key = RampKey::Gradient(CacheKey(GradientCacheKey {
            stops: stops.into(),
            interpolation_alpha_space,
        }));
        self.insert(key, || make_ramp(stops, interpolation_alpha_space).collect())
    }

    /// ngm: a row holding `words` (at most a row's width), for a layer.
    pub(crate) fn add_words(&mut self, words: &[u32]) -> u32 {
        let words = &words[..words.len().min(N_SAMPLES)];
        self.insert(RampKey::Words(words.to_vec()), || {
            let mut row = words.to_vec();
            row.resize(N_SAMPLES, 0);
            row
        })
    }

    fn insert(&mut self, key: RampKey, make: impl FnOnce() -> Vec<u32>) -> u32 {
        if let Some(entry) = self.map.get_mut(&key) {
            entry.1 = self.epoch;
            entry.0
        } else if self.map.len() < RETAINED_COUNT {
            let id = (self.data.len() / N_SAMPLES) as u32;
            self.data.extend(make());
            self.map.insert(key, (id, self.epoch));
            id
        } else {
            let mut reuse = None;
            for (old, (id, epoch)) in &self.map {
                if *epoch + 2 < self.epoch {
                    reuse = Some((old.to_owned(), *id));
                    break;
                }
            }
            if let Some((old, id)) = reuse {
                self.map.remove(&old);
                let start = id as usize * N_SAMPLES;
                self.data[start..start + N_SAMPLES].copy_from_slice(&make());
                self.map.insert(key, (id, self.epoch));
                id
            } else {
                let id = (self.data.len() / N_SAMPLES) as u32;
                self.data.extend(make());
                self.map.insert(key, (id, self.epoch));
                id
            }
        }
    }

    pub(crate) fn ramps(&self) -> Ramps<'_> {
        Ramps {
            data: &self.data,
            width: N_SAMPLES as u32,
            height: (self.data.len() / N_SAMPLES) as u32,
        }
    }
}

/// ngm: the most stops a ramp holds.
const MAX_STOPS: usize = (N_SAMPLES - 1) / 3;

/// ngm: a ramp is its stops, which the fine shader mixes for each pixel
/// (as Chromium's Skia does), not 512 colors it reads the nearest of: a
/// word with how many there are (bit 16 set to mix them unpremultiplied),
/// then for each stop its offset (an f32's bits), its color in 8 bits
/// (as Chromium keeps a gradient's colors; the fourth byte unused) and its
/// alpha (an f32's bits: an opacity multiplied in isn't rounded). Stops
/// past `MAX_STOPS` are left out.
fn make_ramp(
    stops: &[ColorStop],
    interpolation_alpha_space: InterpolationAlphaSpace,
) -> impl Iterator<Item = u32> + '_ {
    let n = stops.len().min(MAX_STOPS);
    let straight = matches!(interpolation_alpha_space, InterpolationAlphaSpace::Unpremultiplied);
    let mut words = vec![0_u32; N_SAMPLES];
    words[0] = n as u32 | if straight { 1 << 16 } else { 0 };
    for (i, s) in stops.iter().take(n).enumerate() {
        let c = s.color.to_alpha_color::<Srgb>();
        words[1 + 3 * i] = s.offset.to_bits();
        words[2 + 3 * i] = c.to_rgba8().to_u32();
        words[3 + 3 * i] = c.components[3].clamp(0.0, 1.0).to_bits();
    }
    words.into_iter()
}
