//! What an SVG filter makes without the element's picture: feTurbulence's
//! noise, and what feColorMatrix, feFlood, the merging primitives, feBlend
//! and the lighting primitives make of it. The display list names such a
//! picture by what it is made of (`Picture::src`); the renderer makes its
//! pixels where it is drawn, on the GPU, a pixel a thread: this compiles
//! the picture to the words its kernel runs (`Picture::kernel`,
//! `render/made.wgsl`), since Chromium works the noise out at each pixel
//! of the page, wherever the element's transform puts it.
//!
//! The noise is the SVG specification's, as Skia makes it on the GPU,
//! measured from Remotion's render (99.9% of channels the same, the rest
//! a level off):
//!
//! - A point's noise is taken at its place in the element's space plus
//!   half a unit, times the frequency: the pixel in the `<svg>`'s corner
//!   at (1, 1) times it. The filter's region moves nothing.
//! - The lattice's gradients are kept in 16 bits and read back as two
//!   bytes of a texture, each a 255th: (high + low / 256) / 255 × 2 − 1,
//!   a 255th of 256 longer than they were made. The lattice is read
//!   that way too: its 255 is 256, so 0.
//! - Stitched, a frequency is fitted to the tile (the region's size) and
//!   the lattice wraps at the tile's count from the space's origin.
//! - At most 9 octaves; a negative frequency is none; the seed is
//!   truncated, and one of 0 or less is 1 less it.
//!
//! Chromium keeps a primitive's result premultiplied in 8 bits, which
//! shows where an feColorMatrix makes much of little (`held` in the
//! kernel).

use serde::{Deserialize, Serialize};
use vello::kurbo::{Affine, Point};
use crate::display::Transfer;

/// An feTurbulence: its noise's parameters.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Turbulence {
    /// fractalNoise; else turbulence.
    pub fractal: bool,
    pub frequency: (f64, f64),
    pub octaves: u32,
    pub seed: f64,
    /// stitchTiles: the size of the tile (the filter's region).
    pub tile: Option<(f64, f64)>,
}

/// What a filter makes of nothing but its own primitives.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Made {
    Noise(Turbulence),
    /// A color everywhere (straight sRGB).
    Flood([f32; 4]),
    /// feColorMatrix: four rows of r, g, b, a and an offset.
    Matrix([f64; 20], Box<Made>),
    /// Each over the ones before it.
    Over(Vec<Made>),
    /// The first where the second is, or where it isn't.
    In(Box<Made>, Box<Made>),
    Out(Box<Made>, Box<Made>),
    /// feComponentTransfer: red, green, blue and alpha through functions.
    Transfer(Box<[Option<Transfer>; 4]>, Box<Made>),
    /// feDiffuseLighting or feSpecularLighting: the light on the surface
    /// whose heights are what's made's alpha.
    Light(Box<Light>, Box<Made>),
    /// feBlend: the first (`in`) on the second (`in2`).
    Blend(Blend, Box<Made>, Box<Made>),
}

/// A lighting primitive's light and surface, as Skia lights them
/// (`SkLightingImageFilter`, `sk_lighting` in its shaders).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Light {
    pub lamp: Lamp,
    /// lighting-color (straight sRGB), in 8 bits.
    pub color: [f32; 3],
    /// diffuseConstant or specularConstant.
    pub constant: f64,
    /// surfaceScale: how high an alpha of 1 is.
    pub surface: f64,
    /// specularExponent (1 to 128), for feSpecularLighting.
    pub shininess: Option<f64>,
}

/// Where light comes from, in the element's space.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Lamp {
    /// feDistantLight: the way to it.
    Distant([f64; 3]),
    /// fePointLight: where it is.
    Point([f64; 3]),
    /// feSpotLight: where it is, the way it points (pointsAt less that),
    /// its specularExponent (1 to 128) and the cosine of its
    /// limitingConeAngle.
    Spot { at: [f64; 3], toward: [f64; 3], falloff: f64, cutoff: f64 },
}

/// feBlend's separable modes.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Blend {
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    ColorDodge,
    ColorBurn,
    HardLight,
    SoftLight,
    Difference,
    Exclusion,
}

impl Blend {
    pub fn named(mode: &str) -> Option<Blend> {
        Some(match mode {
            "multiply" => Blend::Multiply,
            "screen" => Blend::Screen,
            "overlay" => Blend::Overlay,
            "darken" => Blend::Darken,
            "lighten" => Blend::Lighten,
            "color-dodge" => Blend::ColorDodge,
            "color-burn" => Blend::ColorBurn,
            "hard-light" => Blend::HardLight,
            "soft-light" => Blend::SoftLight,
            "difference" => Blend::Difference,
            "exclusion" => Blend::Exclusion,
            _ => return None,
        })
    }
}

/// A picture a filter makes: what, and whether its primitives work in
/// linear light.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub made: Made,
    pub linear: bool,
    /// Its values as made, not encoded as sRGB: a displacement map, which
    /// Skia reads as numbers, not colors.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub raw: bool,
}

const PREFIX: &str = "ngm-noise:";

impl Picture {
    /// The name a display list's picture has for it.
    pub fn src(&self) -> String {
        format!("{PREFIX}{}", serde_json::to_string(self).expect("numbers and lists"))
    }

    /// The picture `src` names, if it names one.
    pub fn named(src: &str) -> Option<Result<Picture, String>> {
        src.strip_prefix(PREFIX).map(|json| serde_json::from_str(json).map_err(|e| format!("a filter's picture: {e}")))
    }
}

/// A linear value from its sRGB encoding.
fn decoded(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The pixels a picture is made for, `width` by `height`, and the
/// element's space from the frame's.
struct Area {
    to_local: Affine,
    width: u32,
    height: u32,
}

/// A light worked out for an area: in the frame's pixels, where Skia
/// lights a layer's (its layer space, the element's scaled).
struct Lit {
    /// The surface's depth in pixels.
    depth: f32,
    /// The way to a distant light (unit length); where a point or spot
    /// light is.
    distant: Option<[f32; 3]>,
    at: [f32; 3],
    /// A spot light's way (unit length), falloff and cutoff.
    spot: Option<([f32; 3], f32, f32)>,
    /// The light's color times the constant.
    color: [f32; 3],
    shininess: Option<f32>,
}

impl Lit {
    /// The light as it is for `area`, in the frame's pixels.
    fn new(light: &Light, in_linear: bool, area: &Area) -> Lit {
        // The element's space to the frame's: points and ways through it,
        // heights by the average of its scales (Skia's ZValue).
        let to_frame = area.to_local.inverse();
        let [a, b, c, d, _, _] = to_frame.as_coeffs();
        let z = ((a.hypot(b) + c.hypot(d)) / 2.0) as f32;
        let way = |v: [f64; 3]| -> [f32; 3] {
            let w = [(a * v[0] + c * v[1]) as f32, (b * v[0] + d * v[1]) as f32, v[2] as f32 * z];
            let length = (w[0] * w[0] + w[1] * w[1] + w[2] * w[2]).sqrt();
            if length > 0.0 { w.map(|v| v / length) } else { [0.0; 3] }
        };
        let point = |p: [f64; 3]| -> [f32; 3] {
            let q = to_frame * Point::new(p[0], p[1]);
            [q.x as f32, q.y as f32, p[2] as f32 * z]
        };
        let (distant, at, spot) = match &light.lamp {
            Lamp::Distant(v) => (Some(way(*v)), [0.0; 3], None),
            Lamp::Point(p) => (None, point(*p), None),
            Lamp::Spot { at, toward, falloff, cutoff } => (None, point(*at), Some((way(*toward), *falloff as f32, *cutoff as f32))),
        };
        // The color is taken into the filter's space in 8 bits.
        let color = light.color.map(|v| {
            let v = if in_linear { decoded(v) } else { v };
            (v * 255.0).round() / 255.0 * light.constant.max(0.0) as f32
        });
        Lit {
            depth: light.surface as f32 * z,
            distant,
            at,
            spot,
            color,
            shininess: light.shininess.map(|s| s as f32),
        }
    }
}

/// What `render/made.wgsl` is given to make a picture: words (floats by
/// their bits) holding each pass's noises and program, the noises'
/// tables, transfer tables and lights; and the passes, in the order they
/// run: one for each light's heights, then the picture's.
pub struct Kernel {
    pub words: Vec<u32>,
    pub passes: Vec<Pass>,
    /// How many heights (a word each) the lights need.
    pub heights: usize,
}

pub struct Pass {
    /// Where its header is in the words: how many noises it reads, where
    /// their tables are, then its program.
    pub start: u32,
    /// Where its heights go, or None: it makes the picture.
    pub heights: Option<u32>,
    /// Its colors are linear, encoded as sRGB at the end.
    pub encode: bool,
}

/// The kernel's operations (`made.wgsl`).
mod op {
    pub const END: u32 = 0;
    pub const NOISE: u32 = 1;
    pub const FLOOD: u32 = 2;
    pub const MATRIX: u32 = 3;
    pub const OVER_BEGIN: u32 = 4;
    pub const OVER_ITEM: u32 = 5;
    pub const OVER_END: u32 = 6;
    pub const IN: u32 = 7;
    pub const OUT: u32 = 8;
    pub const TRANSFER: u32 = 9;
    pub const LIGHT: u32 = 10;
    pub const BLEND: u32 = 11;
}

/// The kernel's stack of colors, and the noises a pass can read.
const STACK: usize = 16;
const NOISES: usize = 8;

impl Picture {
    /// The kernel that makes its pixels for `width` by `height` pixels of
    /// the frame, which `to_local` takes into the element's space.
    pub fn kernel(&self, to_local: Affine, width: u32, height: u32) -> Result<Kernel, String> {
        let area = Area { to_local, width, height };
        let mut kernel = Kernel { words: Vec::new(), passes: Vec::new(), heights: 0 };
        let start = kernel.pass(&self.made, self.linear, &area)?;
        kernel.passes.push(Pass { start, heights: None, encode: self.linear && !self.raw });
        Ok(kernel)
    }
}

impl Kernel {
    /// Writes a pass that makes `made`, after the passes it needs first.
    fn pass(&mut self, made: &Made, linear: bool, area: &Area) -> Result<u32, String> {
        let mut noises = Vec::new();
        let mut program = Vec::new();
        self.op(made, linear, area, &mut noises, &mut program, 0)?;
        program.push(op::END);
        let tables: Vec<u32> = noises.iter().map(|t| self.table(t)).collect();
        let start = self.words.len() as u32;
        self.words.push(noises.len() as u32);
        self.words.extend(tables);
        self.words.extend(program);
        Ok(start)
    }

    /// Writes into `program` what leaves `made` on the stack, `depth`
    /// colors already there.
    fn op(&mut self, made: &Made, linear: bool, area: &Area, noises: &mut Vec<Turbulence>, program: &mut Vec<u32>, depth: usize) -> Result<(), String> {
        if depth >= STACK {
            return Err(format!("ngm can't draw an SVG filter whose primitives are nested more than {STACK} deep yet"));
        }
        match made {
            Made::Noise(t) => {
                let k = match noises.iter().position(|n| n == t) {
                    Some(k) => k,
                    None if noises.len() == NOISES => return Err(format!("ngm can't draw an SVG filter with more than {NOISES} different feTurbulence noises yet")),
                    None => {
                        noises.push(t.clone());
                        noises.len() - 1
                    }
                };
                program.extend([op::NOISE, k as u32]);
            }
            Made::Flood(c) => {
                // A flood's color is sRGB; the filter may work in linear light.
                let c = if linear { [decoded(c[0]), decoded(c[1]), decoded(c[2]), c[3]] } else { *c };
                program.push(op::FLOOD);
                program.extend(c.map(f32::to_bits));
            }
            Made::Matrix(m, x) => {
                self.op(x, linear, area, noises, program, depth)?;
                program.push(op::MATRIX);
                program.extend(m.map(|v| (v as f32).to_bits()));
            }
            Made::Over(items) => {
                program.push(op::OVER_BEGIN);
                for item in items {
                    self.op(item, linear, area, noises, program, depth + 1)?;
                    program.push(op::OVER_ITEM);
                }
                program.push(op::OVER_END);
            }
            Made::In(a, b) | Made::Out(a, b) => {
                self.op(a, linear, area, noises, program, depth)?;
                self.op(b, linear, area, noises, program, depth + 1)?;
                program.push(if matches!(made, Made::In(..)) { op::IN } else { op::OUT });
            }
            Made::Transfer(t, x) => {
                self.op(x, linear, area, noises, program, depth)?;
                let at = self.words.len() as u32;
                let same: [u8; 256] = std::array::from_fn(|i| i as u8);
                for channel in t.iter() {
                    self.words.extend(channel.as_ref().map_or(same, Transfer::bytes).map(u32::from));
                }
                program.extend([op::TRANSFER, at]);
            }
            Made::Light(light, x) => {
                // Its heights are made first, by a pass of their own: the
                // input's alpha over the area, in 8 bits as held (in its
                // own colors, whatever the filter's).
                let start = self.pass(x, false, area)?;
                let at = self.heights as u32;
                self.heights += area.width as usize * area.height as usize;
                self.passes.push(Pass { start, heights: Some(at), encode: false });
                let lit = Lit::new(light, linear, area);
                let record = self.words.len() as u32;
                let bits = |v: [f32; 3]| v.map(f32::to_bits);
                self.words.extend([at, lit.depth.to_bits(), lit.distant.is_some() as u32]);
                self.words.extend(bits(lit.distant.unwrap_or_default()));
                self.words.extend(bits(lit.at));
                let (way, falloff, cutoff) = lit.spot.unwrap_or_default();
                self.words.push(lit.spot.is_some() as u32);
                self.words.extend(bits(way));
                self.words.extend([falloff.to_bits(), cutoff.to_bits()]);
                self.words.extend(bits(lit.color));
                self.words.extend([lit.shininess.is_some() as u32, lit.shininess.unwrap_or(0.0).to_bits()]);
                program.extend([op::LIGHT, record]);
            }
            Made::Blend(mode, a, b) => {
                self.op(a, linear, area, noises, program, depth)?;
                self.op(b, linear, area, noises, program, depth + 1)?;
                program.extend([op::BLEND, *mode as u32]);
            }
        }
        Ok(())
    }

    /// Writes a noise's table: frequency x and y; whether it wraps, and
    /// where; octaves; fractal; then the lattice and each channel's
    /// gradients.
    fn table(&mut self, t: &Turbulence) -> u32 {
        let table = Table::new(t);
        let at = self.words.len() as u32;
        let (wraps, (wx, wy)) = match table.wrap {
            Some(w) => (1, w),
            None => (0, (0.0, 0.0)),
        };
        self.words.extend([table.frequency.0.to_bits(), table.frequency.1.to_bits(), wraps, wx.to_bits(), wy.to_bits(), table.octaves, table.fractal as u32, 0]);
        self.words.extend(table.lattice.map(u32::from));
        for channel in &table.gradients {
            for pair in channel {
                self.words.extend(pair.map(f32::to_bits));
            }
        }
        at
    }
}

/// A turbulence's lattice: which gradient each point has, and the
/// gradients of each channel.
struct Table {
    lattice: [u8; 256],
    gradients: [[[f32; 2]; 256]; 4],
    frequency: (f32, f32),
    /// Where the lattice wraps, when stitched.
    wrap: Option<(f32, f32)>,
    octaves: u32,
    fractal: bool,
}

impl Table {
    fn new(t: &Turbulence) -> Table {
        // The specification's generator (Park and Miller's), from the seed
        // truncated and brought into its range.
        const M: i64 = 2147483647;
        let mut seed = t.seed.trunc().clamp(-(M as f64), M as f64) as i64;
        if seed <= 0 {
            seed = -(seed % (M - 1)) + 1;
        }
        seed = seed.min(M - 1);
        let mut random = move || {
            let mut r = 16807 * (seed % 127773) - 2836 * (seed / 127773);
            if r <= 0 {
                r += M;
            }
            seed = r;
            r
        };
        let mut lattice = [0u8; 256];
        let mut raw = [[[0f32; 2]; 256]; 4];
        for channel in &mut raw {
            for (i, pair) in channel.iter_mut().enumerate() {
                lattice[i] = i as u8;
                *pair = [(random() % 512) as f32, (random() % 512) as f32];
            }
        }
        for i in (1..256).rev() {
            lattice.swap(i, (random() % 256) as usize);
        }
        let mut gradients = [[[0f32; 2]; 256]; 4];
        for (channel, made) in gradients.iter_mut().enumerate() {
            for (i, pair) in made.iter_mut().enumerate() {
                let [x, y] = raw[channel][lattice[i] as usize].map(|v| (v - 256.0) / 256.0);
                let length = x.hypot(y);
                let unit = if length > 0.0 { [x / length, y / length] } else { [0.0, 0.0] };
                // Kept in 16 bits; read as the GPU reads them, two bytes
                // each a 255th.
                *pair = unit.map(|v| {
                    let kept = ((v + 1.0) * 32767.5 + 0.5).floor() as u32;
                    ((kept >> 8) as f32 / 255.0 + (kept & 255) as f32 / 255.0 / 256.0) * 2.0 - 1.0
                });
            }
        }
        // Stitched, each frequency becomes the nearer of the two that fit
        // the tile a whole number of times.
        let (mut fx, mut fy) = (t.frequency.0 as f32, t.frequency.1 as f32);
        let mut wrap = None;
        if let Some((w, h)) = t.tile {
            let (w, h) = ((w as i32) as f32, (h as i32) as f32);
            if w > 0.0 && h > 0.0 {
                let fit = |f: f32, size: f32| {
                    if f == 0.0 {
                        return f;
                    }
                    let (low, high) = ((size * f).floor() / size, (size * f).ceil() / size);
                    if f / low < high / f { low } else { high }
                };
                (fx, fy) = (fit(fx, w), fit(fy, h));
                wrap = Some(((w * fx).round(), (h * fy).round()));
            }
        }
        // The GPU reads the lattice from a texture of bytes, each a 255th,
        // times 256: its 255 comes out 256, which is 0 around the table.
        // One lattice line in 256 has another's gradients for it.
        for v in &mut lattice {
            if *v == 255 {
                *v = 0;
            }
        }
        Table { lattice, gradients, frequency: (fx, fy), wrap, octaves: t.octaves.min(9), fractal: t.fractal }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Picture {
        /// Its pixels as the GPU makes them, straight RGBA.
        fn render(&self, to_local: Affine, x: i32, y: i32, width: u32, height: u32) -> Vec<u8> {
            crate::render::made::pixels(self, to_local, x, y, width, height)
        }
    }

    /// sRGB's encoding of a linear value.
    fn encoded(v: f32) -> f32 {
        if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
    }

    fn noise(fractal: bool, frequency: (f64, f64), octaves: u32, seed: f64, tile: Option<(f64, f64)>) -> Picture {
        Picture { made: Made::Noise(Turbulence { fractal, frequency, octaves, seed, tile }), linear: false, raw: false }
    }

    #[test]
    fn noise_as_chromium_makes_it() {
        // Pixels read from Remotion's render of each (the filter alone on
        // a transparent page): premultiplied there, so colors are within a
        // level of these after the division.
        let near = |picture: &Picture, at: (i32, i32), want: [u8; 4]| {
            let got = picture.render(Affine::IDENTITY, at.0, at.1, 1, 1);
            assert!(got.iter().zip(want).all(|(a, b)| (*a as i32 - b as i32).abs() <= 2), "{picture:?} at {at:?}: {got:?}, not {want:?}");
        };
        let plain = noise(true, (0.05, 0.05), 1, 0.0, None);
        near(&plain, (0, 0), [136, 128, 123, 135]);
        near(&plain, (1, 0), [136, 125, 123, 137]);
        near(&plain, (0, 1), [140, 131, 118, 140]);
        // A name and back.
        assert_eq!(Picture::named(&plain.src()).unwrap().unwrap(), plain);
        assert!(Picture::named("picture.png").is_none());
        // No octaves, or no frequency: gray, half there.
        near(&noise(true, (0.05, 0.05), 0, 0.0, None), (5, 5), [128, 128, 128, 128]);
        near(&noise(true, (0.0, 0.0), 2, 0.0, None), (5, 5), [128, 128, 128, 128]);
    }

    #[test]
    fn light_on_a_surface() {
        let flat = |lamp: Lamp, shininess: Option<f64>| {
            let light = Light { lamp, color: [1.0, 1.0, 1.0], constant: 1.0, surface: 3.0, shininess };
            Picture { made: Made::Light(Box::new(light), Box::new(Made::Flood([0.0, 0.0, 0.0, 0.5]))), linear: false, raw: false }.render(Affine::IDENTITY, 0, 0, 3, 3)[16..20].to_vec()
        };
        // A flat surface lit from 30° up: half the light.
        let up = 30f64.to_radians();
        assert_eq!(flat(Lamp::Distant([up.cos(), 0.0, up.sin()]), None), [128, 128, 128, 255]);
        // Right above it, all of it: the surface's height (1.5) is below
        // the light.
        assert_eq!(flat(Lamp::Point([1.5, 1.5, 10.0]), None), [255, 255, 255, 255]);
        // Specular: as much there as the color, in white.
        assert_eq!(flat(Lamp::Distant([0.0, 0.0, 1.0]), Some(8.0)), [255, 255, 255, 255]);
        // A spot pointing away lights nothing.
        let away = Lamp::Spot { at: [1.5, 1.5, 10.0], toward: [0.0, 0.0, 1.0], falloff: 1.0, cutoff: 0.5 };
        assert_eq!(flat(away, None), [0, 0, 0, 255]);
        // A slope: lit more from the side it faces.
        let slope = |azimuth: f64| {
            let light = Light { lamp: Lamp::Distant([azimuth.cos() * 0.5, azimuth.sin() * 0.5, 0.75f64.sqrt()]), color: [1.0; 3], constant: 1.0, surface: 10.0, shininess: None };
            let noise = Made::Noise(Turbulence { fractal: true, frequency: (0.05, 0.05), octaves: 1, seed: 0.0, tile: None });
            Picture { made: Made::Light(Box::new(light), Box::new(noise)), linear: false, raw: false }.render(Affine::IDENTITY, 0, 0, 40, 40)
        };
        assert_ne!(slope(0.0), slope(std::f64::consts::PI));
    }

    #[test]
    fn blends_over_noise() {
        let pair = |mode: Blend, a: [f32; 4], b: [f32; 4]| Picture { made: Made::Blend(mode, Box::new(Made::Flood(a)), Box::new(Made::Flood(b))), linear: false, raw: false }.render(Affine::IDENTITY, 0, 0, 1, 1);
        assert_eq!(pair(Blend::Multiply, [0.5, 1.0, 0.0, 1.0], [0.5, 0.5, 1.0, 1.0]), [64, 128, 0, 255]);
        // Each held in 8 bits first: a half is 128.
        assert_eq!(pair(Blend::Screen, [0.5, 0.0, 0.0, 1.0], [0.5, 0.0, 1.0, 1.0]), [192, 0, 255, 255]);
        assert_eq!(pair(Blend::Difference, [1.0, 0.2, 0.0, 1.0], [0.2, 1.0, 0.0, 1.0]), [204, 204, 0, 255]);
        // Where only one is, it is as it is.
        assert_eq!(pair(Blend::Multiply, [1.0, 0.0, 0.0, 1.0], [0.0; 4]), [255, 0, 0, 255]);
        assert_eq!(pair(Blend::Multiply, [0.0; 4], [0.0, 0.0, 1.0, 1.0]), [0, 0, 255, 255]);
    }

    #[test]
    fn a_matrix_and_a_merge_over_noise() {
        // Alpha from red, in white; and that over black where it isn't.
        let t = Turbulence { fractal: true, frequency: (0.05, 0.05), octaves: 1, seed: 0.0, tile: None };
        let mut light = [0.0; 20];
        (light[4], light[9], light[14], light[15]) = (1.0, 1.0, 1.0, 1.0);
        let picture = Picture { made: Made::Matrix(light, Box::new(Made::Noise(t.clone()))), linear: false, raw: false };
        // Red as the matrix is handed it: premultiplied in 8 bits.
        let noise = Picture { made: Made::Noise(t.clone()), linear: false, raw: false }.render(Affine::IDENTITY, 3, 4, 1, 1);
        let red = ((noise[0] as f32 * noise[3] as f32 / 255.0).round() / noise[3] as f32 * 255.0).round() as u8;
        assert!(red.abs_diff(noise[0]) <= 1);
        assert_eq!(picture.render(Affine::IDENTITY, 3, 4, 1, 1), [255, 255, 255, red]);
        let over = Picture { made: Made::Over(vec![Made::Flood([0.0, 0.0, 0.0, 1.0]), picture.made.clone()]), linear: false, raw: false };
        assert_eq!(over.render(Affine::IDENTITY, 3, 4, 1, 1), [red, red, red, 255]);
        // In linear light the colors are encoded at the end.
        let linear = Picture { made: Made::Noise(t), linear: true, raw: false }.render(Affine::IDENTITY, 3, 4, 1, 1)[0];
        assert!(linear.abs_diff((encoded(noise[0] as f32 / 255.0) * 255.0).round() as u8) <= 1);
    }
}
