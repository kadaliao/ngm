//! What an SVG filter makes without the element's picture: feTurbulence's
//! noise, and what feColorMatrix, feFlood, the merging primitives, feBlend
//! and the lighting primitives make of it, a pixel at a time. The display list names such a picture by what
//! it is made of (`Picture::src`); the renderer makes its pixels where it
//! is drawn (`render`), since Chromium works the noise out at each pixel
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
//! shows where an feColorMatrix makes much of little (`held`).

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

    /// The mixed color of a channel, from what is under (`b`) and on it
    /// (`s`), straight (Compositing and Blending's B(cb, cs)).
    fn mix(self, b: f32, s: f32) -> f32 {
        let hard = |b: f32, s: f32| if s <= 0.5 { b * 2.0 * s } else { let s = 2.0 * s - 1.0; b + s - b * s };
        match self {
            Blend::Multiply => b * s,
            Blend::Screen => b + s - b * s,
            Blend::Overlay => hard(s, b),
            Blend::Darken => b.min(s),
            Blend::Lighten => b.max(s),
            Blend::ColorDodge => {
                if b == 0.0 {
                    0.0
                } else if s >= 1.0 {
                    1.0
                } else {
                    (b / (1.0 - s)).min(1.0)
                }
            }
            Blend::ColorBurn => {
                if b >= 1.0 {
                    1.0
                } else if s <= 0.0 {
                    0.0
                } else {
                    1.0 - ((1.0 - b) / s).min(1.0)
                }
            }
            Blend::HardLight => hard(b, s),
            Blend::SoftLight => {
                if s <= 0.5 {
                    b - (1.0 - 2.0 * s) * b * (1.0 - b)
                } else {
                    let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
                    b + (2.0 * s - 1.0) * (d - b)
                }
            }
            Blend::Difference => (b - s).abs(),
            Blend::Exclusion => b + s - 2.0 * b * s,
        }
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

    /// Its pixels (straight RGBA) for the `width` by `height` pixels from
    /// (`x`, `y`), each taken where `to_local` puts its center in the
    /// element's space.
    pub fn render(&self, to_local: Affine, x: i32, y: i32, width: u32, height: u32) -> Vec<u8> {
        let mut noises = Vec::new();
        let area = Area { to_local, x, y, width, height };
        let program = compile(&self.made, self.linear, &area, &mut noises);
        let tables: Vec<Table> = noises.iter().map(Table::new).collect();
        let mut out = vec![0u8; width as usize * height as usize * 4];
        if width == 0 || height == 0 {
            return out;
        }
        let row = width as usize * 4;
        let bands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(height as usize);
        let rows = (height as usize).div_ceil(bands);
        let c = to_local.as_coeffs();
        // Not turned (nearly always), a column's part of each place is the
        // same down the picture: worked out once.
        let upright = c[1] == 0.0 && c[2] == 0.0;
        let columns: Vec<Vec<Step>> = tables
            .iter()
            .map(|table| {
                let octaves = table.octaves as usize;
                let mut steps = vec![Step::default(); if upright { octaves * width as usize } else { 0 }];
                for (i, column) in steps.chunks_mut(octaves.max(1)).enumerate() {
                    table.steps((to_local * Point::new(x as f64 + i as f64 + 0.5, 0.0)).x, true, column);
                }
                steps
            })
            .collect();
        let encode = (self.linear && !self.raw).then(encoding);
        std::thread::scope(|s| {
            for (band, chunk) in out.chunks_mut(rows * row).enumerate() {
                let (program, tables, columns, encode) = (&program, &tables, &columns, &encode);
                s.spawn(move || {
                    let mut samples = vec![[0f32; 4]; tables.len()];
                    let mut down: Vec<Vec<Step>> = tables.iter().map(|t| vec![Step::default(); t.octaves as usize]).collect();
                    let mut along: Vec<Vec<Step>> = down.clone();
                    for (j, line) in chunk.chunks_mut(row).enumerate() {
                        let down_at = band * rows + j;
                        let start = to_local * Point::new(x as f64 + 0.5, (y + down_at as i32) as f64 + 0.5);
                        if upright {
                            for (table, steps) in tables.iter().zip(&mut down) {
                                table.steps(start.y, false, steps);
                            }
                        }
                        for (i, px) in line.chunks_exact_mut(4).enumerate() {
                            for (k, table) in tables.iter().enumerate() {
                                let octaves = table.octaves as usize;
                                samples[k] = if upright {
                                    table.mix(&columns[k][i * octaves..(i + 1) * octaves], &down[k])
                                } else {
                                    table.steps(start.x + c[0] * i as f64, true, &mut along[k]);
                                    table.steps(start.y + c[1] * i as f64, false, &mut down[k]);
                                    table.mix(&along[k], &down[k])
                                };
                            }
                            // Held in 8 bits, premultiplied, in the space
                            // it was made in (measured: #1e293b flooded in
                            // linear light comes out 28, 42, 59).
                            let color = held(program.eval(&samples, (i, down_at)));
                            for (k, (byte, v)) in px.iter_mut().zip(color).enumerate() {
                                let v = v.clamp(0.0, 1.0);
                                *byte = match encode {
                                    Some(table) if k < 3 => table[(v * (table.len() - 1) as f32 + 0.5) as usize],
                                    _ => (v * 255.0 + 0.5) as u8,
                                };
                            }
                        }
                    }
                });
            }
        });
        out
    }
}

/// sRGB's encoding of a linear value.
fn encoded(v: f32) -> f32 {
    if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 }
}

/// `encoded` in 8 bits for each of 16384 linear values (a fifth of a level
/// apart where it is steepest): a power for each channel of each pixel
/// took as long as the noise.
fn encoding() -> &'static [u8] {
    static TABLE: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| (0..16384).map(|i| (encoded(i as f32 / 16383.0) * 255.0 + 0.5) as u8).collect())
}

/// A linear value from its sRGB encoding.
fn linear(v: f32) -> f32 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// The pixels a picture is made for: `width` by `height` from (`x`, `y`)
/// in the frame, and the element's space from there.
struct Area {
    to_local: Affine,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
}

/// `Made` with each different noise named once, so a pixel works it out
/// once however many primitives read it.
enum Program {
    Noise(usize),
    Flood([f32; 4]),
    Matrix([f32; 20], Box<Program>),
    Over(Vec<Program>),
    In(Box<Program>, Box<Program>),
    Out(Box<Program>, Box<Program>),
    Transfer(Box<[[u8; 256]; 4]>, Box<Program>),
    Light(Box<Lit>),
    Blend(Blend, Box<Program>, Box<Program>),
}

/// A light worked out for an area: in the frame's pixels, where Skia
/// lights a layer's (its layer space, the element's scaled).
struct Lit {
    /// The heights: the input's alpha over the area, in 8 bits as held.
    alpha: Vec<u8>,
    width: usize,
    height: usize,
    x: f32,
    y: f32,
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
    fn new(light: &Light, input: &Made, in_linear: bool, area: &Area) -> Lit {
        let alpha: Vec<u8> = Picture { made: input.clone(), linear: false, raw: false }
            .render(area.to_local, area.x, area.y, area.width, area.height)
            .chunks_exact(4)
            .map(|p| p[3])
            .collect();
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
            let v = if in_linear { linear(v) } else { v };
            (v * 255.0).round() / 255.0 * light.constant.max(0.0) as f32
        });
        Lit {
            alpha,
            width: area.width as usize,
            height: area.height as usize,
            x: area.x as f32,
            y: area.y as f32,
            depth: light.surface as f32 * z,
            distant,
            at,
            spot,
            color,
            shininess: light.shininess.map(|s| s as f32),
        }
    }

    /// The light at pixel (`i`, `j`) of the area, straight.
    fn at(&self, (i, j): (usize, usize)) -> [f32; 4] {
        if self.width == 0 || self.height == 0 {
            return [0.0; 4];
        }
        // The heights around it, the area's edges carried on outside it.
        let a = |di: isize, dj: isize| {
            let x = (i as isize + di).clamp(0, self.width as isize - 1) as usize;
            let y = (j as isize + dj).clamp(0, self.height as isize - 1) as usize;
            self.alpha[y * self.width + x] as f32 / 255.0
        };
        // Sobel's kernel, a quarter of it.
        let nx = 0.25 * (a(1, -1) + 2.0 * a(1, 0) + a(1, 1)) - 0.25 * (a(-1, -1) + 2.0 * a(-1, 0) + a(-1, 1));
        let ny = 0.25 * (a(-1, 1) + 2.0 * a(0, 1) + a(1, 1)) - 0.25 * (a(-1, -1) + 2.0 * a(0, -1) + a(1, -1));
        let unit = |v: [f32; 3]| {
            let length = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
            if length > 0.0 { v.map(|c| c / length) } else { v }
        };
        let dot = |p: [f32; 3], q: [f32; 3]| p[0] * q[0] + p[1] * q[1] + p[2] * q[2];
        let normal = unit([-self.depth * nx, -self.depth * ny, 1.0]);
        let to_light = match self.distant {
            Some(way) => way,
            None => unit([self.at[0] - (self.x + i as f32 + 0.5), self.at[1] - (self.y + j as f32 + 0.5), self.at[2] - self.depth * a(0, 0)]),
        };
        let mut color = self.color;
        if let Some((way, falloff, cutoff)) = self.spot {
            let cos = -dot(to_light, way);
            let scale = if cos < cutoff {
                0.0
            } else if cos < cutoff + 0.016 {
                cos.powf(falloff) * (cos - cutoff) / 0.016
            } else {
                cos.powf(falloff)
            };
            color = color.map(|c| c * scale);
        }
        match self.shininess {
            None => {
                let k = dot(normal, to_light);
                let [r, g, b] = color.map(|c| (k * c).clamp(0.0, 1.0));
                [r, g, b, 1.0]
            }
            Some(shininess) => {
                let half = unit([to_light[0], to_light[1], to_light[2] + 1.0]);
                let k = dot(normal, half);
                let k = if k > 0.0 { k.powf(shininess) } else { 0.0 };
                let [r, g, b] = color.map(|c| (k * c).clamp(0.0, 1.0));
                let alpha = r.max(g).max(b);
                if alpha > 0.0 { [r / alpha, g / alpha, b / alpha, alpha] } else { [0.0; 4] }
            }
        }
    }
}

fn compile(made: &Made, in_linear: bool, area: &Area, noises: &mut Vec<Turbulence>) -> Program {
    let mut go = |m: &Made| compile(m, in_linear, area, noises);
    match made {
        Made::Noise(t) => Program::Noise(noises.iter().position(|n| n == t).unwrap_or_else(|| {
            noises.push(t.clone());
            noises.len() - 1
        })),
        // A flood's color is sRGB; the filter may work in linear light.
        Made::Flood(c) => Program::Flood(if in_linear { [linear(c[0]), linear(c[1]), linear(c[2]), c[3]] } else { *c }),
        Made::Matrix(m, x) => Program::Matrix(m.map(|v| v as f32), Box::new(go(x))),
        Made::Over(items) => Program::Over(items.iter().map(go).collect()),
        Made::In(a, b) => Program::In(Box::new(go(a)), Box::new(go(b))),
        Made::Out(a, b) => Program::Out(Box::new(go(a)), Box::new(go(b))),
        Made::Transfer(t, x) => {
            let same: [u8; 256] = std::array::from_fn(|i| i as u8);
            Program::Transfer(Box::new(t.each_ref().map(|t| t.as_ref().map_or(same, Transfer::bytes))), Box::new(go(x)))
        }
        Made::Light(light, x) => Program::Light(Box::new(Lit::new(light, x, in_linear, area))),
        Made::Blend(mode, a, b) => Program::Blend(*mode, Box::new(go(a)), Box::new(go(b))),
    }
}

impl Program {
    /// A pixel's straight color, from its noises; `at`, the pixel in the
    /// area.
    fn eval(&self, samples: &[[f32; 4]], at: (usize, usize)) -> [f32; 4] {
        match self {
            Program::Noise(i) => samples[*i],
            Program::Flood(c) => *c,
            Program::Matrix(m, x) => {
                let c = held(x.eval(samples, at));
                let row = |r: usize| (m[r * 5] * c[0] + m[r * 5 + 1] * c[1] + m[r * 5 + 2] * c[2] + m[r * 5 + 3] * c[3] + m[r * 5 + 4]).clamp(0.0, 1.0);
                [row(0), row(1), row(2), row(3)]
            }
            Program::Over(items) => {
                // Premultiplied while they are put on each other.
                let mut acc = [0f32; 4];
                for item in items {
                    let c = item.eval(samples, at);
                    let under = 1.0 - c[3];
                    for k in 0..3 {
                        acc[k] = c[k] * c[3] + acc[k] * under;
                    }
                    acc[3] = c[3] + acc[3] * under;
                }
                let alpha = acc[3];
                if alpha > 0.0 {
                    for v in &mut acc[..3] {
                        *v /= alpha;
                    }
                }
                acc
            }
            Program::Transfer(t, x) => {
                // Each channel at its nearest byte, as held. Skia samples
                // the table at 255 × it + 0.5 by the nearest texel, and a
                // GPU at a texel's edge takes the one before: halves round
                // down (measured: noise of 0.5 over an even alpha reads
                // 127, where a matrix's 127.5 is stored as 128).
                let c = held(x.eval(samples, at));
                std::array::from_fn(|k| t[k][(c[k] * 255.0 - 0.5).ceil().clamp(0.0, 255.0) as usize] as f32 / 255.0)
            }
            Program::In(a, b) => {
                let (mut c, d) = (a.eval(samples, at), b.eval(samples, at));
                c[3] *= d[3];
                c
            }
            Program::Out(a, b) => {
                let (mut c, d) = (a.eval(samples, at), b.eval(samples, at));
                c[3] *= 1.0 - d[3];
                c
            }
            Program::Light(lit) => lit.at(at),
            Program::Blend(mode, a, b) => {
                // Each as held; mixed where both are, each alone where
                // only it is.
                let (s, d) = (held(a.eval(samples, at)), held(b.eval(samples, at)));
                let alpha = s[3] + d[3] - s[3] * d[3];
                if alpha <= 0.0 {
                    return [0.0; 4];
                }
                let mut c = [0.0, 0.0, 0.0, alpha];
                for k in 0..3 {
                    let both = s[3] * d[3] * mode.mix(d[k], s[k]);
                    c[k] = ((s[k] * s[3] * (1.0 - d[3]) + d[k] * d[3] * (1.0 - s[3]) + both) / alpha).clamp(0.0, 1.0);
                }
                c
            }
        }
    }
}

/// A color as a primitive is handed it: Chromium keeps what the one
/// before made premultiplied in 8 bits, so a color of little alpha is
/// coarse, and one of none is no color.
fn held(c: [f32; 4]) -> [f32; 4] {
    let alpha = (c[3] * 255.0 + 0.5).floor();
    if alpha <= 0.0 {
        return [0.0; 4];
    }
    let color = |v: f32| ((v * c[3] * 255.0 + 0.5).floor() / alpha).min(1.0);
    [color(c[0]), color(c[1]), color(c[2]), alpha / 255.0]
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

    /// What a place's noise takes from one of its coordinates, an octave
    /// each: which lattice lines it is between and how far along. `x`:
    /// across the page (those lines are looked up in the lattice), else down.
    fn steps(&self, at: f64, x: bool, out: &mut [Step]) {
        let (frequency, mut wrap) = if x { (self.frequency.0, self.wrap.map(|w| w.0)) } else { (self.frequency.1, self.wrap.map(|w| w.1)) };
        let mut n = (at as f32 + 0.5) * frequency;
        for step in out.iter_mut() {
            let mut low = n.floor();
            let part = n - low;
            let mut high = low + 1.0;
            if let Some(w) = wrap {
                if low >= w {
                    low -= w;
                }
                if high >= w {
                    high -= w;
                }
                wrap = Some(w * 2.0);
            }
            let (mut low, mut high) = (low as i64, high as i64);
            if x {
                (low, high) = (self.lattice[(low & 255) as usize] as i64, self.lattice[(high & 255) as usize] as i64);
            }
            *step = Step { low, high, part, smooth: part * part * (3.0 - 2.0 * part) };
            n *= 2.0;
        }
    }

    /// The noise where `xs` and `ys` meet: r, g, b, a, straight.
    fn mix(&self, xs: &[Step], ys: &[Step]) -> [f32; 4] {
        let mut ratio = 1.0f32;
        let mut sum = [0f32; 4];
        for (x, y) in xs.iter().zip(ys) {
            let corners = [((x.low + y.low) & 255) as usize, ((x.high + y.low) & 255) as usize, ((x.low + y.high) & 255) as usize, ((x.high + y.high) & 255) as usize];
            let (rx, ry) = (x.part, y.part);
            for (channel, total) in sum.iter_mut().enumerate() {
                let g = &self.gradients[channel];
                let dot = |corner: usize, dx: f32, dy: f32| g[corner][0] * dx + g[corner][1] * dy;
                let (u, v) = (dot(corners[0], rx, ry), dot(corners[1], rx - 1.0, ry));
                let top = u + (v - u) * x.smooth;
                let (u, v) = (dot(corners[2], rx, ry - 1.0), dot(corners[3], rx - 1.0, ry - 1.0));
                let bottom = u + (v - u) * x.smooth;
                let n = top + (bottom - top) * y.smooth;
                *total += if self.fractal { n } else { n.abs() } * ratio;
            }
            ratio *= 0.5;
        }
        if self.fractal {
            sum = sum.map(|v| v * 0.5 + 0.5);
        }
        sum.map(|v| v.clamp(0.0, 1.0))
    }
}

/// One coordinate's part of a place in the lattice, at an octave.
#[derive(Clone, Copy, Default)]
struct Step {
    low: i64,
    high: i64,
    part: f32,
    smooth: f32,
}

#[cfg(test)]
mod tests {
    use super::*;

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
