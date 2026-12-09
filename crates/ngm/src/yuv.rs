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
}

impl Planes<'_> {
    /// The samples of the pixel at (x, y): its luma, and its block's chroma.
    pub fn at(&self, x: usize, y: usize) -> (u8, u8, u8) {
        let l = self.luma[y * self.luma_stride + x];
        match self.chroma {
            Chroma::Interleaved { cbcr, stride } => {
                let i = (y / 2) * stride + (x / 2) * 2;
                (l, cbcr[i], cbcr[i + 1])
            }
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

    #[test]
    fn untagged_video_is_bt709_from_720_rows() {
        assert_eq!(Colors::remotion(None, false, 718).matrix, Matrix::Bt601);
        assert_eq!(Colors::remotion(None, false, 720).matrix, Matrix::Bt709);
        assert_eq!(Colors::remotion(Some(Matrix::Bt601), false, 1080).matrix, Matrix::Bt601);
    }
}
