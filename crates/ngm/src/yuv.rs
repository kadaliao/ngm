//! A video's YCbCr samples made RGB as Remotion's `<OffthreadVideo>` makes
//! them, measured: its frames are what ffmpeg's swscale gives with nearest
//! chroma and accurate rounding (`flags=neighbor+accurate_rnd`). Every
//! pixel of every probe matched, 8-bit 4:2:0 H.264, HEVC and VP9, tagged or
//! not, limited range or full.
//!
//! swscale writes packed RGB from lookup tables. A table of 2048 entries
//! holds the luma ramp, Y − 16 scaled to 0..255 (limited range) and
//! rounded; a channel is the entry at Y plus an offset that its chroma
//! gives, in whole steps of luma. So chroma moves a channel by a whole
//! number of luma steps, then is rounded with it: white (Y 235) is 253,
//! not 255, and a channel can be 2 levels off the exact formula.
//!
//! A 2×2 block of luma takes its one chroma sample (rows y / 2, columns
//! x / 2), as swscale does with nearest scaling.
//!
//! `<Video>` (Remotion's `<Html5Video>`) is Chromium's `<video>`, whose
//! frames are made RGB another way (`Browser`, measured): chroma
//! interpolated, and the colors managed. On macOS Chromium takes BT.709's
//! transfer as Apple's (a gamma of 1.961) and turns it into sRGB's, so a
//! gray of 63 is drawn 72.

/// A YCbCr matrix, as a stream is tagged.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Matrix {
    Bt601,
    Bt709,
    Fcc,
    Smpte240,
    Bt2020,
}

impl Matrix {
    /// swscale's coefficients for it (`sws_getCoefficients`): red from
    /// Cr, blue from Cb, green from Cb and from Cr, by 65536 and by
    /// 255/224, for limited range.
    fn coefficients(self) -> [i64; 4] {
        match self {
            Matrix::Bt601 => [104597, 132201, 25675, 53279],
            Matrix::Bt709 => [117489, 138438, 13975, 34925],
            Matrix::Fcc => [104448, 132798, 24759, 53109],
            Matrix::Smpte240 => [117579, 136230, 16907, 35559],
            Matrix::Bt2020 => [110013, 140363, 12277, 42626],
        }
    }

    /// The matrix ffprobe names (`color_space`), if any.
    pub fn from_ffprobe(name: &str) -> Option<Matrix> {
        Some(match name {
            "bt709" => Matrix::Bt709,
            "bt470bg" | "smpte170m" => Matrix::Bt601,
            "fcc" => Matrix::Fcc,
            "smpte240m" => Matrix::Smpte240,
            "bt2020nc" | "bt2020c" => Matrix::Bt2020,
            _ => return None,
        })
    }

    /// ffmpeg's name for it (the scale filter's `in_color_matrix`).
    pub fn ffmpeg(self) -> &'static str {
        match self {
            Matrix::Bt601 => "bt601",
            Matrix::Bt709 => "bt709",
            Matrix::Fcc => "fcc",
            Matrix::Smpte240 => "smpte240m",
            Matrix::Bt2020 => "bt2020",
        }
    }
}

/// How a stream's samples are read: its matrix and range.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Colors {
    pub matrix: Matrix,
    pub full: bool,
}

impl Colors {
    /// As Remotion reads a stream (measured): the matrix it is tagged with,
    /// or with none, BT.709 from 720 rows up and BT.601 below (1280×578
    /// is BT.601, 640×720 BT.709); limited range unless tagged full.
    pub fn remotion(tagged: Option<Matrix>, full: bool, height: u32) -> Colors {
        let matrix = tagged.unwrap_or(if height >= 720 { Matrix::Bt709 } else { Matrix::Bt601 });
        Colors { matrix, full }
    }
}

/// A video's primaries, as Chromium takes them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Primaries {
    /// BT.709's, sRGB's: nothing to convert.
    Bt709,
    /// SMPTE 170M's (SMPTE C).
    SmpteC,
    /// BT.470BG's (EBU 3213).
    Ebu,
}

impl Primaries {
    /// Red, green and blue, x and y; the white of all three is D65.
    fn xy(self) -> [(f64, f64); 3] {
        match self {
            Primaries::Bt709 => [(0.64, 0.33), (0.30, 0.60), (0.15, 0.06)],
            Primaries::SmpteC => [(0.630, 0.340), (0.310, 0.595), (0.155, 0.070)],
            Primaries::Ebu => [(0.64, 0.33), (0.29, 0.60), (0.15, 0.06)],
        }
    }
}

/// A video's transfer function, as Chromium takes it on macOS.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transfer {
    /// BT.709's (and SMPTE 170M's), which Chromium on macOS takes as
    /// Apple's: a gamma of 1.961.
    Bt709,
    /// sRGB's: nothing to convert.
    Srgb,
}

/// A video's colors as Chromium shows them: its matrix and range, and what
/// its colors are, to be made sRGB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shown {
    pub matrix: Matrix,
    pub full: bool,
    pub primaries: Primaries,
    pub transfer: Transfer,
}

impl Shown {
    /// The same samples, their colors taken as sRGB's (what Chromium
    /// draws on a canvas): the matrix only.
    pub fn unmanaged(self) -> Shown {
        Shown { primaries: Primaries::Bt709, transfer: Transfer::Srgb, ..self }
    }

    /// From what CoreVideo attaches to a decoded frame (its names), as
    /// Chromium reads it: what is left out of primaries is SMPTE C for
    /// BT.601 and BT.709 otherwise, of the transfer sRGB's (measured with
    /// a stream tagged only with BT.470BG's matrix, which VideoToolbox
    /// passes on as it is; untagged streams get all three from it). None
    /// where Chromium would show it some other way than these (HDR, wide
    /// gamut, other matrices).
    pub fn core_video(matrix: Option<&str>, primaries: Option<&str>, transfer: Option<&str>, full: bool) -> Option<Shown> {
        let matrix = match matrix {
            None | Some("ITU_R_709_2" | "YCbCrMatrix#1") => Matrix::Bt709,
            Some("ITU_R_601_4" | "YCbCrMatrix#5" | "YCbCrMatrix#6") => Matrix::Bt601,
            _ => return None,
        };
        let primaries = match primaries {
            Some("ITU_R_709_2") => Primaries::Bt709,
            Some("SMPTE_C") => Primaries::SmpteC,
            Some("EBU_3213") => Primaries::Ebu,
            None if matrix == Matrix::Bt601 => Primaries::SmpteC,
            None => Primaries::Bt709,
            _ => return None,
        };
        let transfer = match transfer {
            Some("ITU_R_709_2") => Transfer::Bt709,
            Some("IEC_sRGB") | None => Transfer::Srgb,
            _ => return None,
        };
        Some(Shown { matrix, full, primaries, transfer })
    }

    /// From ffprobe's names (`color_space`, `color_primaries`,
    /// `color_transfer`), for what Chromium decodes itself (VP8, VP9,
    /// AV1): an untagged stream is BT.709 (measured with VP9), primaries
    /// left out follow the matrix.
    pub fn ffprobe(matrix: &str, primaries: &str, transfer: &str, full: bool) -> Option<Shown> {
        let matrix = match matrix {
            "bt709" | "unknown" | "" => Matrix::Bt709,
            "bt470bg" | "smpte170m" => Matrix::Bt601,
            _ => return None,
        };
        let primaries = match primaries {
            "bt709" => Primaries::Bt709,
            "smpte170m" | "smpte240m" => Primaries::SmpteC,
            "bt470bg" => Primaries::Ebu,
            "unknown" | "" if matrix == Matrix::Bt601 => Primaries::SmpteC,
            "unknown" | "" => Primaries::Bt709,
            _ => return None,
        };
        let transfer = match transfer {
            "bt709" | "smpte170m" | "unknown" | "" => Transfer::Bt709,
            "iec61966-2-1" => Transfer::Srgb,
            _ => return None,
        };
        Some(Shown { matrix, full, primaries, transfer })
    }
}

/// A frame made RGB as Chromium makes a `<video>`'s, measured (Remotion's
/// Chromium, `--gl=angle`): chroma interpolated bilinearly between the
/// samples' centers (sited in the middle of their 2×2 block, though the
/// stream says left); full range narrowed to limited in 8 bits first, as
/// the decoder hands it over; the matrix in floating point; then clamped,
/// made linear by the video's transfer, into sRGB's primaries, and encoded
/// as sRGB. Where the encoding takes a power, Chromium's result is a
/// little over the exact one (t · (1 + 5.67e-5) + 0.0096 of a level,
/// measured: the GPU's `pow`); without that, 99.8% of channels came out
/// the same, with it 99.98%, the rest a level off.
pub struct Browser {
    /// Full-range samples as limited (luma, chroma).
    narrow: Option<([u8; 256], [u8; 256])>,
    /// Each channel's share from luma, and from chroma in sixteenths of a
    /// sample (0 to 4080).
    luma: [f32; 256],
    red: Vec<f32>,
    green_cb: Vec<f32>,
    green_cr: Vec<f32>,
    blue: Vec<f32>,
    curve: Curve,
}

enum Curve {
    /// Shown as it is, each channel rounded.
    Same,
    /// Each channel through a curve.
    Levels(Levels),
    /// Made linear (a table, interpolated), into sRGB's primaries, encoded.
    Gamut { linear: Vec<f32>, matrix: [[f32; 3]; 3], encode: Levels },
}

/// A rising curve from 0..1 to bytes: where each byte starts, and a coarse
/// table to start looking from.
struct Levels {
    coarse: Vec<u8>,
    starts: [f32; 257],
}

impl Levels {
    const COARSE: usize = 4096;

    /// `f` gives a value in bytes, rounded to the nearest.
    fn new(f: impl Fn(f64) -> f64) -> Levels {
        let level = |x: f64| (f(x) + 0.5).floor().clamp(0.0, 255.0) as u8;
        let mut starts = [2.0f32; 257];
        starts[0] = f32::NEG_INFINITY;
        for (k, start) in starts.iter_mut().enumerate().take(256).skip(1) {
            if level(0.0) as usize >= k {
                *start = f32::NEG_INFINITY;
            } else if (level(1.0) as usize) >= k {
                let (mut lo, mut hi) = (0.0, 1.0);
                for _ in 0..60 {
                    let mid = (lo + hi) / 2.0;
                    if (level(mid) as usize) < k { lo = mid } else { hi = mid }
                }
                *start = hi as f32;
            }
        }
        let coarse = (0..=Levels::COARSE).map(|i| level(i as f64 / Levels::COARSE as f64)).collect();
        Levels { coarse, starts }
    }

    fn level(&self, x: f32) -> u8 {
        let x = x.clamp(0.0, 1.0);
        let mut k = self.coarse[(x * Levels::COARSE as f32) as usize] as usize;
        while k < 255 && x >= self.starts[k + 1] {
            k += 1;
        }
        k as u8
    }
}

fn srgb_encode(l: f64) -> f64 {
    let l = l.clamp(0.0, 1.0);
    if l <= 0.0031308 { 12.92 * l } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

fn srgb_decode(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}

/// From the primaries' RGB to XYZ (D65).
fn to_xyz(p: Primaries) -> [[f64; 3]; 3] {
    let cols = p.xy().map(|(x, y)| [x / y, 1.0, (1.0 - x - y) / y]);
    let m = [[cols[0][0], cols[1][0], cols[2][0]], [cols[0][1], cols[1][1], cols[2][1]], [cols[0][2], cols[1][2], cols[2][2]]];
    let white = [0.3127 / 0.3290, 1.0, (1.0 - 0.3127 - 0.3290) / 0.3290];
    let inv = invert(m);
    let s: [f64; 3] = std::array::from_fn(|r| (0..3).map(|k| inv[r][k] * white[k]).sum());
    std::array::from_fn(|r| std::array::from_fn(|c| m[r][c] * s[c]))
}

fn invert(m: [[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let [[a, b, c], [d, e, f], [g, h, i]] = m;
    let (ca, cb, cc) = (e * i - f * h, f * g - d * i, d * h - e * g);
    let det = a * ca + b * cb + c * cc;
    [
        [ca / det, (c * h - b * i) / det, (b * f - c * e) / det],
        [cb / det, (a * i - c * g) / det, (c * d - a * f) / det],
        [cc / det, (b * g - a * h) / det, (a * e - b * d) / det],
    ]
}

impl Browser {
    pub fn new(shown: Shown) -> Browser {
        let (kr, kb) = match shown.matrix {
            Matrix::Bt709 => (0.2126, 0.0722),
            _ => (0.299, 0.114),
        };
        let kg = 1.0 - kr - kb;
        let narrow = shown.full.then(|| {
            let round = |v: f64| v.round().clamp(0.0, 255.0) as u8;
            (
                std::array::from_fn(|y| round(16.0 + y as f64 * 219.0 / 255.0)),
                std::array::from_fn(|c| round(128.0 + (c as f64 - 128.0) * 224.0 / 255.0)),
            )
        });
        let luma = std::array::from_fn(|y| ((y as f64 - 16.0) / 219.0) as f32);
        let chroma = |k: f64| (0..=4080).map(|c| (k * (c as f64 / 16.0 - 128.0) / 224.0) as f32).collect::<Vec<f32>>();
        // sRGB's encoding in bytes, as the GPU works it out: a little over
        // where it takes a power, not on the straight part near black.
        let encode = |l: f64| {
            let t = 255.0 * srgb_encode(l);
            if l <= 0.0031308 { t } else { t * (1.0 + 5.67e-5) + 0.0096 }
        };
        let decode = move |v: f64| match shown.transfer {
            Transfer::Bt709 => v.clamp(0.0, 1.0).powf(1.961),
            Transfer::Srgb => srgb_decode(v.clamp(0.0, 1.0)),
        };
        let curve = if shown.primaries == Primaries::Bt709 {
            match shown.transfer {
                Transfer::Srgb => Curve::Same,
                _ => Curve::Levels(Levels::new(|v| encode(decode(v)))),
            }
        } else {
            let m = {
                let to = invert(to_xyz(Primaries::Bt709));
                let from = to_xyz(shown.primaries);
                std::array::from_fn(|r| std::array::from_fn(|c| (0..3).map(|k| to[r][k] * from[k][c]).sum::<f64>() as f32))
            };
            let linear = (0..=Levels::COARSE + 1).map(|i| decode(i as f64 / Levels::COARSE as f64) as f32).collect();
            Curve::Gamut { linear, matrix: m, encode: Levels::new(encode) }
        };
        Browser {
            narrow,
            luma,
            red: chroma(2.0 * (1.0 - kr)),
            green_cb: chroma(-2.0 * kb * (1.0 - kb) / kg),
            green_cr: chroma(-2.0 * kr * (1.0 - kr) / kg),
            blue: chroma(2.0 * (1.0 - kb)),
            curve,
        }
    }

    /// A `width` × `height` frame as RGBA.
    pub fn frame(&self, planes: &Planes, width: usize, height: usize) -> Vec<u8> {
        let mut out = vec![255u8; width * height * 4];
        let bands = std::thread::available_parallelism().map_or(1, |n| n.get()).min(8).min(height.max(1));
        let rows = height.div_ceil(bands.max(1)).max(1);
        std::thread::scope(|s| {
            for (i, band) in out.chunks_mut(rows * width * 4).enumerate() {
                s.spawn(move || {
                    for (j, row) in band.chunks_mut(width * 4).enumerate() {
                        self.row(planes, width, height, i * rows + j, row);
                    }
                });
            }
        });
        out
    }

    fn row(&self, planes: &Planes, width: usize, height: usize, y: usize, out: &mut [u8]) {
        let (cw, ch) = (width.div_ceil(2), height.div_ceil(2));
        let (near, far) = (y / 2, if y % 2 == 0 { (y / 2).saturating_sub(1) } else { (y / 2 + 1).min(ch - 1) });
        let narrow_c = |c: u8| self.narrow.as_ref().map_or(c, |n| n.1[c as usize]) as u32;
        // Chroma interpolated down the column, in quarters.
        let column = |cx: usize| {
            let (a, b) = (planes.chroma_at(cx, near), planes.chroma_at(cx, far));
            (3 * narrow_c(a.0) + narrow_c(b.0), 3 * narrow_c(a.1) + narrow_c(b.1))
        };
        let quarters: Vec<(u32, u32)> = (0..cw).map(column).collect();
        for x in 0..width {
            let cx = x / 2;
            let other = if x % 2 == 0 { cx.saturating_sub(1) } else { (cx + 1).min(cw - 1) };
            let (cb, cr) = (3 * quarters[cx].0 + quarters[other].0, 3 * quarters[cx].1 + quarters[other].1);
            let l = planes.luma[y * planes.luma_stride + x];
            let l = self.luma[self.narrow.as_ref().map_or(l, |n| n.0[l as usize]) as usize];
            let (cb, cr) = (cb as usize, cr as usize);
            let rgb = [l + self.red[cr], l + self.green_cb[cb] + self.green_cr[cr], l + self.blue[cb]];
            let px = &mut out[x * 4..x * 4 + 3];
            match &self.curve {
                Curve::Same => {
                    for (o, v) in px.iter_mut().zip(rgb) {
                        *o = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
                    }
                }
                Curve::Levels(levels) => {
                    for (o, v) in px.iter_mut().zip(rgb) {
                        *o = levels.level(v);
                    }
                }
                Curve::Gamut { linear, matrix, encode } => {
                    let lin = rgb.map(|v| {
                        let t = v.clamp(0.0, 1.0) * Levels::COARSE as f32;
                        let i = t as usize;
                        linear[i] + (linear[i + 1] - linear[i]) * (t - i as f32)
                    });
                    for (o, m) in px.iter_mut().zip(matrix) {
                        *o = encode.level(m[0] * lin[0] + m[1] * lin[1] + m[2] * lin[2]);
                    }
                }
            }
        }
    }
}

/// swscale's lookup tables for packed RGB.
pub struct Tables {
    /// The luma ramp, clipped to 0..255.
    ramp: Vec<u8>,
    /// Where in the ramp Y = 0 is for each Cr (red), Cb and Cr (green,
    /// added), and Cb (blue).
    red: [i32; 256],
    green_cb: [i32; 256],
    green_cr: [i32; 256],
    blue: [i32; 256],
}

impl Tables {
    pub fn new(colors: Colors) -> Tables {
        let [mut crv, mut cbu, cgu, cgv] = colors.matrix.coefficients();
        let (mut cgu, mut cgv) = (-cgu, -cgv);
        // Luma's step and where 0 is, in 16.16.
        let (cy, oy): (i64, i64) = if colors.full {
            // Full-range chroma spans 0..255, not 16..240.
            for c in [&mut crv, &mut cbu, &mut cgu, &mut cgv] {
                *c = *c * 224 / 255;
            }
            (1 << 16, 0)
        } else {
            ((1 << 16) * 255 / 219, 16 << 16)
        };
        // Chroma in luma steps (16.16); C's division, toward zero.
        let steps = |c: i64| (c * 65536 + 0x8000) / cy;
        let (crv, cbu, cgu, cgv) = (steps(crv), steps(cbu), steps(cgu), steps(cgv));
        const LUMA_HEADROOM: i64 = 512;
        let start = if colors.full { 384 } else { 326 } + LUMA_HEADROOM;
        let mut ramp = Vec::with_capacity(2048);
        let mut yb = -(384 << 16) - LUMA_HEADROOM * cy - oy;
        for _ in 0..2048 {
            ramp.push(((yb + 0x8000) >> 16).clamp(0, 255) as u8);
            yb += cy;
        }
        // Each sample's offset into the ramp; shifts of negative numbers
        // round down, as C's do.
        let offsets = |inc: i64, base: i64| -> [i32; 256] { std::array::from_fn(|i| (base - (inc >> 9) + ((i as i64 * inc) >> 16)) as i32) };
        Tables { ramp, red: offsets(crv, start), green_cb: offsets(cgu, start), green_cr: offsets(cgv, 0), blue: offsets(cbu, start) }
    }

    /// One pixel.
    pub fn rgb(&self, y: u8, cb: u8, cr: u8) -> [u8; 3] {
        let y = y as i32;
        let at = |i: i32| self.ramp[i as usize];
        [at(self.red[cr as usize] + y), at(self.green_cb[cb as usize] + self.green_cr[cr as usize] + y), at(self.blue[cb as usize] + y)]
    }
}

/// A 4:2:0 frame's samples: luma, and its chroma interleaved Cb, Cr (as
/// NV12) or in planes of their own.
pub struct Planes<'a> {
    pub luma: &'a [u8],
    pub luma_stride: usize,
    pub chroma: Chroma<'a>,
}

pub enum Chroma<'a> {
    Interleaved { cbcr: &'a [u8], stride: usize },
    Planar { cb: &'a [u8], cr: &'a [u8], stride: usize },
}

impl Planes<'_> {
    /// The samples of the pixel at (x, y): its luma, and its block's chroma.
    pub fn at(&self, x: usize, y: usize) -> (u8, u8, u8) {
        let (cb, cr) = self.chroma_at(x / 2, y / 2);
        (self.luma[y * self.luma_stride + x], cb, cr)
    }

    /// The chroma sample at (x, y) of the chroma's own grid.
    fn chroma_at(&self, x: usize, y: usize) -> (u8, u8) {
        match self.chroma {
            Chroma::Interleaved { cbcr, stride } => {
                let i = y * stride + x * 2;
                (cbcr[i], cbcr[i + 1])
            }
            Chroma::Planar { cb, cr, stride } => (cb[y * stride + x], cr[y * stride + x]),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // From ffmpeg 9.0: `scale=in_color_matrix=…:in_range=…:flags=neighbor+accurate_rnd`
    // on frames of these samples, as (Y, Cb, Cr) -> RGB.
    #[test]
    fn as_swscale_makes_them() {
        let limited601 = Tables::new(Colors { matrix: Matrix::Bt601, full: false });
        // Gray: Y 34 is 19 where 255/219 of 18 is 21; white is 253.
        assert_eq!(limited601.rgb(34, 128, 128), [19, 19, 19]);
        assert_eq!(limited601.rgb(235, 128, 128), [253, 253, 253]);
        assert_eq!(limited601.rgb(16, 128, 128), [0, 0, 0]);
        assert_eq!(limited601.rgb(126, 128, 128), [126, 126, 126]);
        assert_eq!(limited601.rgb(126, 160, 128), [126, 115, 192]);
        assert_eq!(limited601.rgb(126, 128, 192), [229, 74, 126]);
        assert_eq!(limited601.rgb(74, 218, 163), [122, 3, 247]);
    }

    /// Every (Y, Cb, Cr) through ffmpeg's swscale, for each matrix and
    /// range; needs ffmpeg (`cargo test -p ngm --release yuv -- --ignored`).
    #[test]
    #[ignore]
    fn as_swscale_makes_every_sample() {
        // 2048 × 2048 blocks of 2 × 2: each Cb, Cr pair has 64 blocks,
        // whose 256 luma samples are 0 to 255.
        const SIDE: usize = 4096;
        let mut yuv = vec![0u8; SIDE * SIDE * 3 / 2];
        let (luma, chroma) = yuv.split_at_mut(SIDE * SIDE);
        let (cb_plane, cr_plane) = chroma.split_at_mut(SIDE * SIDE / 4);
        let sample = |k: usize, q: usize| -> (u8, u8, u8) {
            let pair = k / 64;
            (((k % 64) * 4 + q) as u8, (pair >> 8) as u8, (pair & 255) as u8)
        };
        for by in 0..SIDE / 2 {
            for bx in 0..SIDE / 2 {
                let k = by * (SIDE / 2) + bx;
                for q in 0..4 {
                    luma[(by * 2 + q / 2) * SIDE + bx * 2 + q % 2] = sample(k, q).0;
                }
                let (_, cb, cr) = sample(k, 0);
                cb_plane[by * (SIDE / 2) + bx] = cb;
                cr_plane[by * (SIDE / 2) + bx] = cr;
            }
        }
        let dir = std::env::temp_dir().join(format!("ngm-yuv-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let input = dir.join("all.yuv");
        std::fs::write(&input, &yuv).unwrap();
        for matrix in [Matrix::Bt601, Matrix::Bt709, Matrix::Fcc, Matrix::Smpte240, Matrix::Bt2020] {
            for full in [false, true] {
                let out = std::process::Command::new("ffmpeg")
                    .args(["-v", "error", "-f", "rawvideo", "-pix_fmt", "yuv420p", "-s", "4096x4096", "-i"])
                    .arg(&input)
                    .args(["-vf", &format!("scale=in_color_matrix={}:in_range={}:flags=neighbor+accurate_rnd,format=rgb24", matrix.ffmpeg(), if full { "pc" } else { "tv" })])
                    .args(["-f", "rawvideo", "-"])
                    .output()
                    .expect("ffmpeg");
                assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
                let tables = Tables::new(Colors { matrix, full });
                let mut wrong = 0;
                let mut first = None;
                for y in 0..SIDE {
                    for x in 0..SIDE {
                        let k = (y / 2) * (SIDE / 2) + x / 2;
                        let (l, cb, cr) = sample(k, (y % 2) * 2 + x % 2);
                        let want = &out.stdout[(y * SIDE + x) * 3..][..3];
                        let got = tables.rgb(l, cb, cr);
                        if got != want {
                            wrong += 1;
                            first.get_or_insert((l, cb, cr, got, [want[0], want[1], want[2]]));
                        }
                    }
                }
                assert_eq!(wrong, 0, "{matrix:?} full {full}: {wrong} differ, first {first:?}");
            }
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A 2×2 frame of one sample, as Chromium shows it.
    fn shown(shown: Shown, (y, cb, cr): (u8, u8, u8)) -> [u8; 3] {
        let (luma, cbcr) = ([y; 4], [cb, cr]);
        let planes = Planes { luma: &luma, luma_stride: 2, chroma: Chroma::Interleaved { cbcr: &cbcr, stride: 2 } };
        let rgba = Browser::new(shown).frame(&planes, 2, 2);
        [rgba[0], rgba[1], rgba[2]]
    }

    // Remotion's <Html5Video> (Chromium 158, `--gl=angle`), blocks of
    // these samples in H.264 and VP9 streams tagged as said.
    #[test]
    fn as_chromium_shows_them() {
        let bt709 = Shown::ffprobe("bt709", "bt709", "bt709", false).unwrap();
        for (sample, want) in [
            ((19, 128, 128), [1, 1, 1]),
            ((56, 128, 128), [53, 53, 53]),
            ((136, 128, 128), [151, 151, 151]),
            ((235, 128, 128), [255, 255, 255]),
            ((182, 28, 34), [26, 255, 0]),
            ((165, 31, 163), [239, 184, 0]),
            ((136, 66, 102), [104, 176, 4]),
            ((46, 115, 169), [120, 14, 3]),
        ] {
            assert_eq!(shown(bt709, sample), want, "BT.709 {sample:?}");
        }
        // Full range (VP9, decoded by Chromium itself): narrowed first.
        let full = Shown::ffprobe("bt709", "bt709", "bt709", true).unwrap();
        for (sample, want) in [((19, 128, 128), [18, 18, 18]), ((79, 128, 128), [89, 89, 89]), ((235, 128, 128), [238, 238, 238]), ((136, 66, 102), [106, 170, 23]), ((46, 115, 169), [122, 32, 24])] {
            assert_eq!(shown(full, sample), want, "full range {sample:?}");
        }
        // Tagged with BT.470BG's matrix alone: VideoToolbox attaches no
        // primaries or transfer, which Chromium takes as SMPTE C and sRGB's.
        let bt470bg = Shown::core_video(Some("YCbCrMatrix#5"), None, None, false).unwrap();
        for (sample, want) in [((19, 128, 128), [3, 3, 3]), ((136, 128, 128), [140, 140, 140]), ((182, 28, 34), [76, 251, 0]), ((132, 33, 231), [249, 95, 0]), ((35, 232, 83), [23, 38, 233])] {
            assert_eq!(shown(bt470bg, sample), want, "BT.470BG {sample:?}");
        }
        // Untagged and small: VideoToolbox's guess, BT.601 in SMPTE C.
        let sd = Shown::core_video(Some("ITU_R_601_4"), Some("SMPTE_C"), Some("ITU_R_709_2"), false).unwrap();
        for (sample, want) in [((182, 28, 34), [79, 251, 0]), ((145, 70, 25), [63, 251, 32]), ((73, 177, 176), [150, 31, 175]), ((157, 124, 31), [64, 243, 166])] {
            assert_eq!(shown(sd, sample), want, "SMPTE 170M {sample:?}");
        }
        // sRGB's transfer: shown as it is.
        let srgb = Shown::core_video(Some("ITU_R_709_2"), Some("ITU_R_709_2"), Some("IEC_sRGB"), false).unwrap();
        assert_eq!(shown(srgb, (128, 128, 128)), [130, 130, 130]);
    }

    #[test]
    fn what_chromium_would_show_otherwise_is_left_to_the_decoder() {
        assert_eq!(Shown::core_video(Some("ITU_R_2020"), Some("ITU_R_2020"), Some("ITU_R_2100_HLG"), false), None);
        assert_eq!(Shown::core_video(Some("ITU_R_709_2"), Some("P3_D65"), Some("ITU_R_709_2"), false), None);
        assert_eq!(Shown::ffprobe("bt2020nc", "bt2020", "arib-std-b67", false), None);
        assert_eq!(Shown::ffprobe("unknown", "unknown", "unknown", false).map(|s| s.matrix), Some(Matrix::Bt709));
    }

    #[test]
    fn untagged_video_is_bt709_from_720_rows() {
        assert_eq!(Colors::remotion(None, false, 718).matrix, Matrix::Bt601);
        assert_eq!(Colors::remotion(None, false, 720).matrix, Matrix::Bt709);
        assert_eq!(Colors::remotion(Some(Matrix::Bt601), false, 1080).matrix, Matrix::Bt601);
    }
}
