// Copyright 2022 the Vello Authors
// SPDX-License-Identifier: Apache-2.0 OR MIT

use std::collections::HashMap;
use std::hash::Hash;
use std::hash::Hasher;

use peniko::color::cache_key::{BitEq, BitHash, CacheKey};
use peniko::color::Srgb;
use peniko::{ColorStop, ColorStops, InterpolationAlphaSpace};

/// ngm: a row of the ramps: `STOP_WORDS` words of stops (or a layer's
/// words), then `SAMPLES` colors sampled from the stops.
const STOP_WORDS: usize = 512;
const SAMPLES: usize = 2048;
const N_SAMPLES: usize = STOP_WORDS + SAMPLES;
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
        let words = &words[..words.len().min(STOP_WORDS)];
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
const MAX_STOPS: usize = (STOP_WORDS - 1) / 3;

/// ngm: a ramp is its stops, which the fine shader mixes for each pixel
/// (as Chromium's Skia does), not 512 colors it reads the nearest of: a
/// word with how many there are (bit 16 set to mix them unpremultiplied),
/// then for each stop its offset (an f32's bits), its color in 8 bits
/// (as Chromium keeps a gradient's colors; the fourth byte unused) and its
/// alpha (an f32's bits: an opacity multiplied in isn't rounded). Stops
/// past `MAX_STOPS` are left out.
///
/// After the stops, the same colors at `SAMPLES` evenly spaced points from
/// 0 to 1, premultiplied 8-bit RGBA, for the fine shader's faster way
/// (`fine_area`): it mixes the two around a pixel's `t` instead of finding
/// its stops, which took a third of the GPU's time in a frame with a few
/// full-frame gradients. Within a level of the stops' own mix; a hard
/// stop is a ramp a sample wide (about a pixel on a 1080p frame).
fn make_ramp(
    stops: &[ColorStop],
    interpolation_alpha_space: InterpolationAlphaSpace,
) -> impl Iterator<Item = u32> + '_ {
    let n = stops.len().min(MAX_STOPS);
    let straight = matches!(interpolation_alpha_space, InterpolationAlphaSpace::Unpremultiplied);
    let mut words = vec![0_u32; N_SAMPLES];
    words[0] = n as u32 | if straight { 1 << 16 } else { 0 };
    // Each stop as the shader reads it: 8-bit RGB, an f32 alpha.
    let mut read = Vec::with_capacity(n);
    for (i, s) in stops.iter().take(n).enumerate() {
        let c = s.color.to_alpha_color::<Srgb>();
        let rgba8 = c.to_rgba8();
        let alpha = c.components[3].clamp(0.0, 1.0);
        words[1 + 3 * i] = s.offset.to_bits();
        words[2 + 3 * i] = rgba8.to_u32();
        words[3 + 3 * i] = alpha.to_bits();
        read.push((s.offset, [rgba8.r, rgba8.g, rgba8.b].map(|v| f32::from(v) / 255.0), alpha));
    }
    let premul = |(rgb, a): ([f32; 3], f32)| [rgb[0] * a, rgb[1] * a, rgb[2] * a, a];
    let mix = |a: [f32; 4], b: [f32; 4], f: f32| [0, 1, 2, 3].map(|k| a[k] + (b[k] - a[k]) * f);
    for k in 0..SAMPLES {
        let t = k as f32 / (SAMPLES - 1) as f32;
        let color = if n == 0 {
            [0.0; 4]
        } else if t < read[0].0 {
            premul((read[0].1, read[0].2))
        } else if !(t < read[n - 1].0) {
            premul((read[n - 1].1, read[n - 1].2))
        } else {
            // The first stop past t; at a stop, the color after it.
            let hi = (1..n).find(|&j| t < read[j].0).unwrap_or(n - 1);
            let (o0, c0, a0) = read[hi - 1];
            let (o1, c1, a1) = read[hi];
            let f = (t - o0) / (o1 - o0);
            if straight {
                let m = mix([c0[0], c0[1], c0[2], a0], [c1[0], c1[1], c1[2], a1], f);
                premul(([m[0], m[1], m[2]], m[3]))
            } else {
                mix(premul((c0, a0)), premul((c1, a1)), f)
            }
        };
        let bytes = color.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8);
        words[STOP_WORDS + k] = u32::from_ne_bytes(bytes);
    }
    words.into_iter()
}
