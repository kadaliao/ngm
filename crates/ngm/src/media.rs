//! Video and audio files, decoded: frames by time for `<Video>`, and
//! 48 kHz stereo samples for the soundtrack. AVFoundation decodes what macOS
//! can (MP4, MOV, M4A, MP3, WAV, AAC: H.264, HEVC, ProRes, in hardware);
//! ffmpeg decodes the rest (WebM with VP8, VP9 and AV1, alpha included;
//! MKV; Ogg, Opus, FLAC).

use std::collections::HashMap;
use std::ffi::c_void;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};

use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, Encode, Encoding, RefEncode};
use objc2_foundation::{NSError, NSString};
use serde::Deserialize;

use crate::yuv;

/// The soundtrack's sample rate; samples are stereo, interleaved.
pub const RATE: u32 = 48_000;

#[derive(Clone, Debug)]
pub struct Info {
    /// Seconds.
    pub duration: f64,
    /// As shown: rotation applied.
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub video: bool,
    pub audio: bool,
    ffmpeg: Option<FfInfo>,
    /// Quarter turns clockwise to show it upright.
    turns: u8,
    samples: Samples,
}

/// How a video's samples are stored, as far as making them RGB goes.
#[derive(Clone, Copy, Debug, Default)]
struct Samples {
    /// The YCbCr matrix the stream is tagged with.
    matrix: Option<yuv::Matrix>,
    /// Full range (0 to 255), as tagged; limited if not.
    full: bool,
    /// 8-bit 4:2:0: what `yuv` makes RGB (with no alpha; VP8 and VP9
    /// with alpha are made RGBA by ffmpeg's scale filter as Remotion's,
    /// but not by `yuv::Browser`).
    plain: bool,
    alpha: bool,
    /// How Chromium shows its colors, if `yuv` can: from ffprobe's tags,
    /// or for AVFoundation, from the track's, where what VideoToolbox
    /// attaches to each frame decides (`av::Reader`).
    shown: Option<yuv::Shown>,
}

/// Whose decoding a video's frames are to look like.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decode {
    /// Remotion's `<OffthreadVideo>`: frames made RGB by ffmpeg's swscale
    /// (`yuv`), in Remotion's process.
    Offthread,
    /// Chromium's `<video>` (Remotion's `<Html5Video>`).
    Browser,
    /// Chromium's `<video>` drawn on a canvas (`onVideoFrame`): made RGB
    /// as for the page, but its colors not managed (measured: the matrix
    /// only, as if it were sRGB).
    Canvas,
}

/// How a reader makes its frames RGB.
#[derive(Clone, Copy, Debug)]
enum Making {
    /// As the decoder does (AVFoundation's BGRA, ffmpeg's RGBA): videos
    /// `yuv` doesn't do (more bits, other chroma, alpha, HDR).
    Decoder,
    /// swscale's tables, as Remotion's process.
    Swscale(yuv::Colors),
    /// As Chromium does; with its colors managed, or not (on a canvas).
    Browser(yuv::Shown, bool),
}

impl Info {
    /// How frames are made RGB for `decode`.
    fn making(&self, decode: Decode) -> Making {
        // The stream's own height, before it is turned upright.
        let rows = if self.turns % 2 == 1 { self.width } else { self.height };
        match (decode, self.samples.plain, self.samples.shown) {
            (_, false, _) => Making::Decoder,
            (Decode::Offthread, true, _) => Making::Swscale(yuv::Colors::remotion(self.samples.matrix, self.samples.full, rows)),
            // Chromium shows a VP9 with alpha another way, unmeasured
            // (mid-tones darker than `yuv::Browser`'s): ffmpeg's for now.
            (Decode::Browser | Decode::Canvas, true, Some(shown)) if !self.samples.alpha => Making::Browser(shown, decode == Decode::Browser),
            (Decode::Browser | Decode::Canvas, true, _) => Making::Decoder,
        }
    }
}

#[derive(Clone, Debug)]
struct FfInfo {
    /// The decoder to ask for: libvpx keeps VP8 and VP9 alpha.
    decoder: Option<&'static str>,
}

/// Where a `src` points: `staticFile()` names, files, URLs (downloaded).
pub fn resolve(src: &str, public: &Path) -> Result<PathBuf, String> {
    // A media fragment (`#t=10,20`, which Remotion adds itself, and a
    // project can to opt out of that) says what part plays; frames are
    // asked for by time, so the file is the URL before it.
    if src.starts_with("http://") || src.starts_with("https://") {
        return crate::fetch::get(src.split('#').next().unwrap_or(src));
    }
    // A file's name as given, then without a fragment or query (`?v=2`).
    let names = [src, src.split(['#', '?']).next().unwrap_or(src)];
    for name in names {
        let found = match name.strip_prefix("ngm-static:") {
            None if Path::new(name).is_absolute() && Path::new(name).is_file() => PathBuf::from(name),
            n => public.join(n.unwrap_or(name).trim_start_matches('/')),
        };
        if found.is_file() {
            return Ok(found);
        }
    }
    let name = names[1].strip_prefix("ngm-static:").unwrap_or(names[1]).trim_start_matches('/');
    Err(format!("{name}: no such file in {}", public.display()))
}

/// Containers AVFoundation reads; the rest go to ffmpeg.
const NATIVE: &[&str] = &["mp4", "m4v", "mov", "m4a", "mp3", "wav", "aac", "aif", "aiff", "caf", "3gp"];

fn native(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| NATIVE.contains(&e.to_ascii_lowercase().as_str()))
}

/// What a file holds; cached.
pub fn info(path: &Path) -> Result<Info, String> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Info>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(i) = cache.lock().unwrap().get(path) {
        return Ok(i.clone());
    }
    let info = if native(path) {
        match av::info(path) {
            Ok(i) => i,
            Err(e) => ff::info(path).map_err(|f| format!("{}: {e}; ffmpeg: {f}", path.display()))?,
        }
    } else {
        ff::info(path).map_err(|e| format!("{}: {e}", path.display()))?
    };
    cache.lock().unwrap().insert(path.to_path_buf(), info.clone());
    Ok(info)
}

/// A decoded frame: RGBA, straight alpha.
#[derive(Clone)]
pub struct Frame {
    pub rgba: Arc<Vec<u8>>,
    pub width: u32,
    pub height: u32,
}

/// Frames of one file, read forward; asked for an earlier time or one far
/// ahead, it starts again there.
pub struct VideoReader {
    path: PathBuf,
    info: Info,
    decode: Decode,
    inner: Option<Inner>,
    /// The frame shown last, by its time.
    shown: Option<(f64, Frame)>,
}

enum Inner {
    Av(av::Reader),
    Ff(ff::Reader),
}

/// How far ahead a reader decodes its way to rather than seeking.
const SEEK_AHEAD: f64 = 2.0;

impl VideoReader {
    pub fn open(path: &Path, decode: Decode) -> Result<VideoReader, String> {
        let info = info(path)?;
        if !info.video {
            return Err(format!("{}: no video track", path.display()));
        }
        Ok(VideoReader { path: path.to_path_buf(), info, decode, inner: None, shown: None })
    }

    pub fn info(&self) -> &Info {
        &self.info
    }

    /// Whether `t` can be had by reading on, without seeking.
    pub fn reaches(&self, t: f64) -> bool {
        let p = match &self.inner {
            None => return false,
            Some(Inner::Av(r)) => r.position(),
            Some(Inner::Ff(r)) => r.position(),
        };
        t + 1e-4 >= p && t <= p + SEEK_AHEAD
    }

    /// The frame on screen at `t` seconds: the last that starts by then.
    pub fn frame_at(&mut self, t: f64) -> Result<Frame, String> {
        let t = t.clamp(0.0, (self.info.duration - 1e-6).max(0.0));
        let at = |inner: &Inner| match inner {
            Inner::Av(r) => r.position(),
            Inner::Ff(r) => r.position(),
        };
        let restart = match &self.inner {
            None => true,
            Some(inner) => {
                let p = at(inner);
                t + 1e-4 < p || t > p + SEEK_AHEAD
            }
        };
        let mut frame = None;
        // ffmpeg, started at a time inside the last frame, gives nothing
        // (it drops what starts before the time it is given): then it is
        // started a frame earlier.
        let fps = if self.info.fps > 0.0 { self.info.fps } else { 30.0 };
        for start in if restart { vec![t, (t - 1.0 / fps).max(0.0)] } else { vec![t] } {
            if restart {
                self.inner = None;
                let making = self.info.making(self.decode);
                self.inner = Some(if self.info.ffmpeg.is_none() {
                    Inner::Av(av::Reader::video(&self.path, start, self.info.turns, making)?)
                } else {
                    Inner::Ff(ff::Reader::video(&self.path, &self.info, start, making)?)
                });
            }
            let inner = self.inner.as_mut().unwrap();
            frame = match inner {
                Inner::Av(r) => r.frame_at(t),
                Inner::Ff(r) => r.frame_at(t),
            }
            .map_err(|e| format!("{}: {e}", self.path.display()))?;
            if frame.is_some() || start == 0.0 {
                break;
            }
        }
        match frame {
            Some((time, f)) => {
                self.shown = Some((time, f.clone()));
                Ok(f)
            }
            None => self.shown.as_ref().map(|(_, f)| f.clone()).ok_or_else(|| format!("{}: no frame at {t:.3} s", self.path.display())),
        }
    }
}

/// The whole of a file's sound at 48 kHz stereo (cached): empty if it
/// has none.
pub fn pcm(path: &Path) -> Result<Arc<Vec<f32>>, String> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, Arc<Vec<f32>>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some(p) = cache.lock().unwrap().get(path) {
        return Ok(p.clone());
    }
    let i = info(path)?;
    let samples = if !i.audio {
        Vec::new()
    } else if i.ffmpeg.is_none() {
        av::pcm(path)?
    } else {
        ff::pcm(path)?
    };
    let samples = Arc::new(samples);
    cache.lock().unwrap().insert(path.to_path_buf(), samples.clone());
    Ok(samples)
}

/// A `w` by `h` picture as RGBA, from what `pixel` gives for each place,
/// turned `turns` quarter turns clockwise.
fn turned(w: usize, h: usize, turns: u8, pixel: impl Fn(usize, usize) -> [u8; 4]) -> (Vec<u8>, u32, u32) {
    let (ow, oh) = if turns % 2 == 1 { (h, w) } else { (w, h) };
    let mut out = vec![0u8; ow * oh * 4];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = match turns % 4 {
                0 => (x, y),
                1 => (h - 1 - y, x),
                2 => (w - 1 - x, h - 1 - y),
                _ => (y, w - 1 - x),
            };
            out[(dy * ow + dx) * 4..][..4].copy_from_slice(&pixel(x, y));
        }
    }
    (out, ow as u32, oh as u32)
}

/// Premultiplied RGBA made straight, rounded.
fn unpremultiply(rgba: &mut [u8]) {
    for p in rgba.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a != 0 && a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u32 * 255 + a / 2) / a).min(255) as u8;
            }
        }
    }
}

/// BGRA rows to RGBA, turned `turns` quarter turns clockwise.
fn to_rgba(src: &[u8], stride: usize, w: usize, h: usize, turns: u8) -> (Vec<u8>, u32, u32) {
    turned(w, h, turns, |x, y| {
        let s = &src[y * stride + x * 4..][..4];
        [s[2], s[1], s[0], s[3]]
    })
}

/// RGBA turned `turns` quarter turns clockwise.
fn turn_rgba(rgba: Vec<u8>, w: usize, h: usize, turns: u8) -> (Vec<u8>, u32, u32) {
    if turns % 4 == 0 {
        return (rgba, w as u32, h as u32);
    }
    turned(w, h, turns, |x, y| {
        let p = &rgba[(y * w + x) * 4..][..4];
        [p[0], p[1], p[2], p[3]]
    })
}

/// A 4:2:0 frame's samples as RGBA, as `tables` make them.
fn yuv_to_rgba(planes: &yuv::Planes, tables: &yuv::Tables, w: usize, h: usize, turns: u8) -> (Vec<u8>, u32, u32) {
    turned(w, h, turns, |x, y| {
        let (l, cb, cr) = planes.at(x, y);
        let [r, g, b] = tables.rgb(l, cb, cr);
        [r, g, b, 255]
    })
}

// ---------------------------------------------------------------- MP3 gapless

/// What an MP3's LAME (or Xing/Info) header says about its sound: the
/// encoder's delay and padding, in samples at `rate`, and how many samples
/// there are. AVFoundation skips only the decoder's delay; browsers and
/// ffmpeg skip these too.
#[derive(Debug, PartialEq)]
struct Gapless {
    rate: u32,
    delay: u32,
    padding: u32,
    samples: Option<u64>,
}

fn gapless(path: &Path) -> Option<Gapless> {
    let mut data = vec![0u8; 64 * 1024];
    let n = std::fs::File::open(path).ok()?.read(&mut data).ok()?;
    let data = &data[..n];
    // Past an ID3v2 tag.
    let mut at = 0;
    if data.starts_with(b"ID3") && data.len() > 10 {
        let size = data[6..10].iter().fold(0usize, |a, b| (a << 7) | (*b as usize & 0x7f));
        at = 10 + size;
    }
    while at + 4 <= data.len() && !(data[at] == 0xff && data[at + 1] & 0xe0 == 0xe0) {
        at += 1;
    }
    let h = data.get(at..at + 4)?;
    let version = (h[1] >> 3) & 3; // 3: MPEG-1, 2: MPEG-2, 0: MPEG-2.5
    let rates = match version {
        3 => [44100, 48000, 32000],
        2 => [22050, 24000, 16000],
        0 => [11025, 12000, 8000],
        _ => return None,
    };
    let rate = *rates.get(((h[2] >> 2) & 3) as usize)?;
    let per_frame: u64 = if version == 3 { 1152 } else { 576 };
    let frame = &data[at..(at + 2048).min(data.len())];
    let tag = frame.windows(4).position(|w| w == b"Xing" || w == b"Info")?;
    let flags = u32::from_be_bytes(frame.get(tag + 4..tag + 8)?.try_into().ok()?);
    let mut p = tag + 8;
    let mut frames = None;
    if flags & 1 != 0 {
        frames = Some(u32::from_be_bytes(frame.get(p..p + 4)?.try_into().ok()?) as u64);
        p += 4;
    }
    if flags & 2 != 0 {
        p += 4;
    }
    if flags & 4 != 0 {
        p += 100;
    }
    if flags & 8 != 0 {
        p += 4;
    }
    // The LAME extension: delay and padding, 12 bits each, at byte 21.
    let ext = frame.get(p..p + 24)?;
    let delay = ((ext[21] as u32) << 4) | (ext[22] as u32 >> 4);
    let padding = (((ext[22] & 0x0f) as u32) << 8) | ext[23] as u32;
    let samples = frames.map(|f| (f * per_frame).saturating_sub(delay as u64 + padding as u64));
    Some(Gapless { rate, delay, padding, samples })
}

fn is_mp3(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("mp3"))
}

// ---------------------------------------------------------------- AVFoundation

mod av {
    use super::*;

    #[repr(C)]
    #[derive(Clone, Copy, Debug, Default)]
    pub struct CMTime {
        pub value: i64,
        pub timescale: i32,
        pub flags: u32,
        pub epoch: i64,
    }
    unsafe impl Encode for CMTime {
        const ENCODING: Encoding = Encoding::Struct("?", &[i64::ENCODING, i32::ENCODING, u32::ENCODING, i64::ENCODING]);
    }
    impl CMTime {
        fn seconds(self) -> f64 {
            if self.flags & 1 == 0 || self.timescale == 0 { f64::NAN } else { self.value as f64 / self.timescale as f64 }
        }
        fn at(seconds: f64) -> CMTime {
            CMTime { value: (seconds * 600_000.0).round() as i64, timescale: 600_000, flags: 1, epoch: 0 }
        }
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CMTimeRange {
        start: CMTime,
        duration: CMTime,
    }
    unsafe impl Encode for CMTimeRange {
        const ENCODING: Encoding = Encoding::Struct("?", &[CMTime::ENCODING, CMTime::ENCODING]);
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CGSize {
        width: f64,
        height: f64,
    }
    unsafe impl Encode for CGSize {
        const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
    }

    #[repr(C)]
    #[derive(Clone, Copy, Debug)]
    struct CGAffineTransform {
        a: f64,
        b: f64,
        c: f64,
        d: f64,
        tx: f64,
        ty: f64,
    }
    unsafe impl Encode for CGAffineTransform {
        const ENCODING: Encoding = Encoding::Struct("CGAffineTransform", &[f64::ENCODING; 6]);
    }

    #[repr(C)]
    pub struct OpaqueSampleBuffer {
        _p: [u8; 0],
    }
    unsafe impl RefEncode for OpaqueSampleBuffer {
        const ENCODING_REF: Encoding = Encoding::Pointer(&Encoding::Struct("opaqueCMSampleBuffer", &[]));
    }
    type SampleBuffer = *mut OpaqueSampleBuffer;

    #[link(name = "AVFoundation", kind = "framework")]
    unsafe extern "C" {
        static AVMediaTypeVideo: &'static NSString;
        static AVMediaTypeAudio: &'static NSString;
        static AVFormatIDKey: &'static NSString;
        static AVSampleRateKey: &'static NSString;
        static AVNumberOfChannelsKey: &'static NSString;
        static AVLinearPCMBitDepthKey: &'static NSString;
        static AVLinearPCMIsFloatKey: &'static NSString;
        static AVLinearPCMIsNonInterleaved: &'static NSString;
        static AVLinearPCMIsBigEndianKey: &'static NSString;
    }
    #[link(name = "CoreVideo", kind = "framework")]
    unsafe extern "C" {
        static kCVPixelBufferPixelFormatTypeKey: &'static NSString;
        fn CVPixelBufferLockBaseAddress(b: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferUnlockBaseAddress(b: *mut c_void, flags: u64) -> i32;
        fn CVPixelBufferGetBaseAddress(b: *mut c_void) -> *mut u8;
        fn CVPixelBufferGetBytesPerRow(b: *mut c_void) -> usize;
        fn CVPixelBufferGetWidth(b: *mut c_void) -> usize;
        fn CVPixelBufferGetHeight(b: *mut c_void) -> usize;
        fn CVPixelBufferGetPixelFormatType(b: *mut c_void) -> u32;
        fn CVBufferCopyAttachment(b: *mut c_void, key: &NSString, mode: *mut u32) -> *mut AnyObject;
        fn CVPixelBufferGetBaseAddressOfPlane(b: *mut c_void, plane: usize) -> *const u8;
        fn CVPixelBufferGetBytesPerRowOfPlane(b: *mut c_void, plane: usize) -> usize;
        fn CVPixelBufferGetHeightOfPlane(b: *mut c_void, plane: usize) -> usize;
    }
    #[link(name = "CoreMedia", kind = "framework")]
    unsafe extern "C" {
        fn CMSampleBufferGetImageBuffer(s: SampleBuffer) -> *mut c_void;
        fn CMSampleBufferGetPresentationTimeStamp(s: SampleBuffer) -> CMTime;
        fn CMSampleBufferGetDataBuffer(s: *mut c_void) -> *mut c_void;
        fn CMBlockBufferGetDataLength(b: *mut c_void) -> usize;
        fn CMBlockBufferCopyDataBytes(b: *mut c_void, offset: usize, len: usize, dest: *mut c_void) -> i32;
        fn CMAudioFormatDescriptionGetStreamBasicDescription(d: *const c_void) -> *const [u32; 10];
        fn CMFormatDescriptionGetExtension(d: *const c_void, key: &NSString) -> *const AnyObject;
        fn CMFormatDescriptionGetMediaSubType(d: *const c_void) -> u32;
    }
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    fn release(s: SampleBuffer) {
        if !s.is_null() {
            unsafe { CFRelease(s as *const c_void) };
        }
    }

    fn number_u32(v: u32) -> Retained<AnyObject> {
        unsafe { msg_send![class!(NSNumber), numberWithUnsignedInt: v] }
    }
    fn number_bool(v: bool) -> Retained<AnyObject> {
        unsafe { msg_send![class!(NSNumber), numberWithBool: v] }
    }

    fn dictionary(pairs: &[(&NSString, Retained<AnyObject>)]) -> Retained<AnyObject> {
        unsafe {
            let d: Retained<AnyObject> = msg_send![class!(NSMutableDictionary), dictionary];
            for (k, v) in pairs {
                let _: () = msg_send![&*d, setObject: &**v, forKey: *k];
            }
            d
        }
    }

    fn asset(path: &Path) -> Retained<AnyObject> {
        unsafe {
            let p = NSString::from_str(&path.to_string_lossy());
            let url: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*p];
            msg_send![class!(AVURLAsset), URLAssetWithURL: &*url, options: None::<&AnyObject>]
        }
    }

    fn track(asset: &AnyObject, kind: &NSString) -> Option<Retained<AnyObject>> {
        unsafe {
            #[allow(deprecated)]
            let tracks: Retained<AnyObject> = msg_send![asset, tracksWithMediaType: kind];
            msg_send![&*tracks, firstObject]
        }
    }

    fn turns(t: CGAffineTransform) -> u8 {
        match (t.a.round() as i32, t.b.round() as i32, t.c.round() as i32, t.d.round() as i32) {
            (0, 1, -1, 0) => 1,
            (-1, 0, 0, -1) => 2,
            (0, -1, 1, 0) => 3,
            _ => 0,
        }
    }

    /// How the track's samples are stored, from its format description: the
    /// matrix it is tagged with (`ITU_R_709_2`, or H.273's number), its
    /// range, and whether it is 8-bit 4:2:0 with no alpha (H.264 or HEVC,
    /// 24 bits a pixel, 8 a component where it says).
    unsafe fn samples(track: &AnyObject) -> Samples {
        unsafe {
            let descriptions: Retained<AnyObject> = msg_send![track, formatDescriptions];
            let Some(first): Option<Retained<AnyObject>> = msg_send![&*descriptions, firstObject] else { return Samples::default() };
            let d = Retained::as_ptr(&first) as *const c_void;
            let get = |key: &str| CMFormatDescriptionGetExtension(d, &NSString::from_str(key)).as_ref();
            let text = |key: &str| {
                get(key).map(|v| {
                    let t: Retained<NSString> = msg_send![v, description];
                    t.to_string()
                })
            };
            let number = |key: &str| {
                get(key).map(|v| {
                    let n: i64 = msg_send![v, longLongValue];
                    n
                })
            };
            let matrix = text("CVImageBufferYCbCrMatrix").and_then(|m| match m.as_str() {
                "ITU_R_709_2" | "YCbCrMatrix#1" => Some(yuv::Matrix::Bt709),
                "ITU_R_601_4" | "YCbCrMatrix#5" | "YCbCrMatrix#6" => Some(yuv::Matrix::Bt601),
                "YCbCrMatrix#4" => Some(yuv::Matrix::Fcc),
                "SMPTE_240M_1995" | "YCbCrMatrix#7" => Some(yuv::Matrix::Smpte240),
                "ITU_R_2020" | "YCbCrMatrix#9" | "YCbCrMatrix#10" => Some(yuv::Matrix::Bt2020),
                _ => None,
            });
            let codec = CMFormatDescriptionGetMediaSubType(d).to_be_bytes();
            let plain = matches!(&codec, b"avc1" | b"avc3" | b"hvc1" | b"hev1")
                && number("Depth").is_none_or(|n| n == 24)
                && number("BitsPerComponent").is_none_or(|n| n == 8)
                && number("ContainsAlphaChannel").is_none_or(|n| n == 0);
            let full = number("FullRangeVideo") == Some(1);
            let (m, p, t) = (text("CVImageBufferYCbCrMatrix"), text("CVImageBufferColorPrimaries"), text("CVImageBufferTransferFunction"));
            let shown = yuv::Shown::core_video(m.as_deref(), p.as_deref(), t.as_deref(), full);
            Samples { matrix, full, plain, alpha: false, shown }
        }
    }

    pub fn info(path: &Path) -> Result<Info, String> {
        autoreleasepool(|_| unsafe {
            let asset = asset(path);
            let duration: CMTime = msg_send![&*asset, duration];
            let video = track(&asset, AVMediaTypeVideo);
            let audio = track(&asset, AVMediaTypeAudio);
            if video.is_none() && audio.is_none() {
                return Err("AVFoundation can't read it".to_string());
            }
            let (mut width, mut height, mut fps, mut q, mut kept) = (0, 0, 0.0, 0, Samples::default());
            if let Some(v) = &video {
                kept = samples(v);
                let size: CGSize = msg_send![&**v, naturalSize];
                let t: CGAffineTransform = msg_send![&**v, preferredTransform];
                let rate: f32 = msg_send![&**v, nominalFrameRate];
                q = turns(t);
                (width, height) = (size.width.round() as u32, size.height.round() as u32);
                if q % 2 == 1 {
                    (width, height) = (height, width);
                }
                fps = rate as f64;
            }
            let mut seconds = duration.seconds();
            if is_mp3(path) {
                if let Some(Gapless { rate, samples: Some(n), .. }) = gapless(path) {
                    seconds = n as f64 / rate as f64;
                }
            }
            Ok(Info { duration: seconds, width, height, fps, video: video.is_some(), audio: audio.is_some(), ffmpeg: None, turns: q, samples: kept })
        })
    }

    /// An AVAssetReader on one track, from a time on.
    struct Track {
        _reader: Retained<AnyObject>,
        output: Retained<AnyObject>,
    }

    fn open(path: &Path, kind: &NSString, settings: Retained<AnyObject>, from: f64) -> Result<Track, String> {
        autoreleasepool(|_| unsafe {
            let asset = asset(path);
            let track = track(&asset, kind).ok_or_else(|| format!("{}: no such track", path.display()))?;
            let reader: Result<Retained<AnyObject>, Retained<NSError>> = msg_send![class!(AVAssetReader), assetReaderWithAsset: &*asset, error: _];
            let reader = reader.map_err(|e| format!("{}: {}", path.display(), e.localizedDescription()))?;
            let output: Retained<AnyObject> = msg_send![class!(AVAssetReaderTrackOutput), assetReaderTrackOutputWithTrack: &*track, outputSettings: &*settings];
            let _: () = msg_send![&*output, setAlwaysCopiesSampleData: false];
            if from > 0.0 {
                let range = CMTimeRange { start: CMTime::at(from), duration: CMTime { value: 0, timescale: 0, flags: 1 | 4, epoch: 0 } };
                let _: () = msg_send![&*reader, setTimeRange: range];
            }
            let ok: bool = msg_send![&*reader, canAddOutput: &*output];
            if !ok {
                return Err(format!("{}: can't read the track", path.display()));
            }
            let _: () = msg_send![&*reader, addOutput: &*output];
            let ok: bool = msg_send![&*reader, startReading];
            if !ok {
                let e: Option<Retained<NSError>> = msg_send![&*reader, error];
                return Err(format!("{}: {}", path.display(), e.map(|e| e.localizedDescription().to_string()).unwrap_or_default()));
            }
            Ok(Track { _reader: reader, output })
        })
    }

    impl Track {
        fn next(&self) -> SampleBuffer {
            autoreleasepool(|_| unsafe { msg_send![&*self.output, copyNextSampleBuffer] })
        }
    }

    /// Video frames read forward.
    pub struct Reader {
        track: Track,
        turns: u8,
        /// How frames are made RGB: for `Swscale` and `Browser` they are
        /// read as their 4:2:0 samples (`420v`, `420f`); BGRA from
        /// AVFoundation otherwise.
        making: Making,
        tables: Option<yuv::Tables>,
        /// Chromium's conversion for the colors the last frame had.
        browser: Option<(yuv::Shown, yuv::Browser)>,
        /// The frame at or before the last time asked, and the one after it.
        held: Option<(f64, SampleBuffer)>,
        ahead: Option<(f64, SampleBuffer)>,
        done: bool,
        converted: Option<(f64, Frame)>,
        from: f64,
    }

    unsafe impl Send for Reader {}

    impl Drop for Reader {
        fn drop(&mut self) {
            if let Some((_, s)) = self.held.take() {
                release(s);
            }
            if let Some((_, s)) = self.ahead.take() {
                release(s);
            }
        }
    }

    impl Reader {
        pub fn video(path: &Path, from: f64, turns: u8, making: Making) -> Result<Reader, String> {
            // Chromium has VideoToolbox's frames in video range, a
            // full-range stream's too (measured: narrowed by it, chroma
            // filtered down the frame).
            let format = match making {
                Making::Swscale(yuv::Colors { full: true, .. }) => *b"420f",
                Making::Swscale(_) | Making::Browser(..) => *b"420v",
                Making::Decoder => *b"BGRA",
            };
            let settings = dictionary(&[(unsafe { kCVPixelBufferPixelFormatTypeKey }, number_u32(u32::from_be_bytes(format)))]);
            let track = open(path, unsafe { AVMediaTypeVideo }, settings, from)?;
            let tables = match making {
                Making::Swscale(c) => Some(yuv::Tables::new(c)),
                _ => None,
            };
            Ok(Reader { track, turns, making, tables, browser: None, held: None, ahead: None, done: false, converted: None, from })
        }

        /// The colors a decoded frame is shown in by Chromium, from what
        /// VideoToolbox attached to it (an untagged stream's are its
        /// guess: BT.601 and SMPTE C for small frames, BT.709 from about
        /// 960×540; the same decoder's guess as Chromium's).
        unsafe fn shown(img: *mut c_void, full: bool) -> Result<yuv::Shown, String> {
            let get = |key: &str| unsafe {
                let v = CVBufferCopyAttachment(img, &NSString::from_str(key), std::ptr::null_mut());
                Retained::from_raw(v).map(|v| {
                    let t: Retained<NSString> = msg_send![&*v, description];
                    t.to_string()
                })
            };
            let (m, p, t) = (get("CVImageBufferYCbCrMatrix"), get("CVImageBufferColorPrimaries"), get("CVImageBufferTransferFunction"));
            yuv::Shown::core_video(m.as_deref(), p.as_deref(), t.as_deref(), full).ok_or_else(|| format!("a frame in colors ngm doesn't show as Chromium does (matrix {m:?}, primaries {p:?}, transfer {t:?})"))
        }

        /// Whether a frame's alpha is premultiplied (VideoToolbox says so
        /// where it is, as for HEVC with alpha written that way).
        unsafe fn premultiplied(img: *mut c_void) -> bool {
            unsafe {
                let v = CVBufferCopyAttachment(img, &NSString::from_str("AlphaChannelMode"), std::ptr::null_mut());
                Retained::from_raw(v).is_some_and(|v| {
                    let t: Retained<NSString> = msg_send![&*v, description];
                    t.to_string() == "PremultipliedAlpha"
                })
            }
        }

        /// Where the reader is: the time of the frame it holds.
        pub fn position(&self) -> f64 {
            self.held.as_ref().map_or(self.from, |(t, _)| *t)
        }

        fn read(&mut self) -> Option<(f64, SampleBuffer)> {
            if self.done {
                return None;
            }
            loop {
                let s = self.track.next();
                if s.is_null() {
                    self.done = true;
                    return None;
                }
                if unsafe { CMSampleBufferGetImageBuffer(s) }.is_null() {
                    release(s);
                    continue;
                }
                let t = unsafe { CMSampleBufferGetPresentationTimeStamp(s) }.seconds();
                return Some((t, s));
            }
        }

        pub fn frame_at(&mut self, t: f64) -> Result<Option<(f64, Frame)>, String> {
            loop {
                let next = match self.ahead.take() {
                    Some(n) => Some(n),
                    None => self.read(),
                };
                match next {
                    Some((nt, s)) if nt <= t + 1e-4 || self.held.is_none() => {
                        if let Some((_, old)) = self.held.replace((nt, s)) {
                            release(old);
                        }
                    }
                    Some(n) => {
                        self.ahead = Some(n);
                        break;
                    }
                    None => break,
                }
            }
            let Some((ht, s)) = self.held else { return Ok(None) };
            if let Some((ct, f)) = &self.converted {
                if *ct == ht {
                    return Ok(Some((ht, f.clone())));
                }
            }
            let frame = unsafe {
                let img = CMSampleBufferGetImageBuffer(s);
                CVPixelBufferLockBaseAddress(img, 1);
                let (w, h) = (CVPixelBufferGetWidth(img), CVPixelBufferGetHeight(img));
                let format = CVPixelBufferGetPixelFormatType(img).to_be_bytes();
                let plane = |i: usize| {
                    let stride = CVPixelBufferGetBytesPerRowOfPlane(img, i);
                    (std::slice::from_raw_parts(CVPixelBufferGetBaseAddressOfPlane(img, i), stride * CVPixelBufferGetHeightOfPlane(img, i)), stride)
                };
                let made = match (self.making, &format) {
                    (Making::Swscale(_), b"420v" | b"420f") => {
                        let ((luma, luma_stride), (cbcr, stride)) = (plane(0), plane(1));
                        let planes = yuv::Planes { luma, luma_stride, chroma: yuv::Chroma::Interleaved { cbcr, stride } };
                        Ok(yuv_to_rgba(&planes, self.tables.as_ref().expect("swscale's tables"), w, h, self.turns))
                    }
                    (Making::Browser(_, managed), b"420v" | b"420f") => Reader::shown(img, &format == b"420f").map(|shown| {
                        let shown = if managed { shown } else { shown.unmanaged() };
                        if self.browser.as_ref().is_none_or(|(s, _)| *s != shown) {
                            self.browser = Some((shown, yuv::Browser::new(shown)));
                        }
                        let ((luma, luma_stride), (cbcr, stride)) = (plane(0), plane(1));
                        let planes = yuv::Planes { luma, luma_stride, chroma: yuv::Chroma::Interleaved { cbcr, stride } };
                        let rgba = self.browser.as_ref().expect("made above").1.frame(&planes, w, h);
                        turn_rgba(rgba, w, h, self.turns)
                    }),
                    (Making::Decoder, b"BGRA") => {
                        let stride = CVPixelBufferGetBytesPerRow(img);
                        let src = std::slice::from_raw_parts(CVPixelBufferGetBaseAddress(img), stride * h);
                        let (mut rgba, ow, oh) = to_rgba(src, stride, w, h, self.turns);
                        // HEVC with alpha is premultiplied as Apple's tools
                        // (and ngm) write it; a frame is straight.
                        if Reader::premultiplied(img) {
                            unpremultiply(&mut rgba);
                        }
                        Ok((rgba, ow, oh))
                    }
                    _ => Err(format!("AVFoundation gave frames as {}", String::from_utf8_lossy(&format))),
                };
                CVPixelBufferUnlockBaseAddress(img, 1);
                let (rgba, ow, oh) = made?;
                Frame { rgba: Arc::new(rgba), width: ow, height: oh }
            };
            self.converted = Some((ht, frame.clone()));
            Ok(Some((ht, frame)))
        }
    }

    /// The audio track's own channel count.
    fn channels(path: &Path) -> Option<u32> {
        autoreleasepool(|_| unsafe {
            let asset = asset(path);
            let track = track(&asset, AVMediaTypeAudio)?;
            let descriptions: Retained<AnyObject> = msg_send![&*track, formatDescriptions];
            let first: Option<Retained<AnyObject>> = msg_send![&*descriptions, firstObject];
            let d = CMAudioFormatDescriptionGetStreamBasicDescription(Retained::as_ptr(&first?) as *const c_void);
            // mSampleRate (two words), then format, flags, bytes per packet,
            // frames per packet, bytes per frame, channels.
            (!d.is_null()).then(|| (*d)[7])
        })
    }

    pub fn pcm(path: &Path) -> Result<Vec<f32>, String> {
        let settings = dictionary(&[
            (unsafe { AVFormatIDKey }, number_u32(u32::from_be_bytes(*b"lpcm"))),
            (unsafe { AVSampleRateKey }, number_u32(RATE)),
            (unsafe { AVNumberOfChannelsKey }, number_u32(2)),
            (unsafe { AVLinearPCMBitDepthKey }, number_u32(32)),
            (unsafe { AVLinearPCMIsFloatKey }, number_bool(true)),
            (unsafe { AVLinearPCMIsNonInterleaved }, number_bool(false)),
            (unsafe { AVLinearPCMIsBigEndianKey }, number_bool(false)),
        ]);
        let mono = channels(path) == Some(1);
        let track = open(path, unsafe { AVMediaTypeAudio }, settings, 0.0)?;
        let mut out: Vec<f32> = Vec::new();
        loop {
            let s = track.next();
            if s.is_null() {
                break;
            }
            unsafe {
                let start = CMSampleBufferGetPresentationTimeStamp(s).seconds();
                let block = CMSampleBufferGetDataBuffer(s as *mut c_void);
                if !block.is_null() {
                    let len = CMBlockBufferGetDataLength(block);
                    let mut buf = vec![0f32; len / 4];
                    CMBlockBufferCopyDataBytes(block, 0, buf.len() * 4, buf.as_mut_ptr() as *mut c_void);
                    // Each buffer goes where its time says: the encoder's
                    // priming comes before 0 and is dropped; a gap is silence.
                    let at = if start.is_finite() { (start * RATE as f64).round() as i64 * 2 } else { out.len() as i64 };
                    let skip = (-at).max(0) as usize;
                    let at = at.max(0) as usize;
                    if skip < buf.len() {
                        let end = at + buf.len() - skip;
                        if end > out.len() {
                            out.resize(end, 0.0);
                        }
                        out[at..end].copy_from_slice(&buf[skip..]);
                    }
                }
            }
            release(s);
        }
        // An MP3's encoder delay and padding are no part of the sound.
        if is_mp3(path) {
            if let Some(g) = gapless(path) {
                let scale = RATE as f64 / g.rate as f64;
                let skip = ((g.delay as f64 * scale).round() as usize * 2).min(out.len());
                out.drain(..skip);
                if let Some(n) = g.samples {
                    out.truncate((n as f64 * scale).round() as usize * 2);
                }
            }
        }
        // One channel is the center: -3 dB to each side, as ffmpeg (and so
        // Remotion's render) mixes it.
        if mono {
            for v in &mut out {
                *v *= std::f32::consts::FRAC_1_SQRT_2;
            }
        }
        Ok(out)
    }
}

// ---------------------------------------------------------------- ffmpeg

mod ff {
    use super::*;

    /// The ffmpeg (or ffprobe) to run: $NGM_FFMPEG ($NGM_FFPROBE, or the
    /// ffprobe beside $NGM_FFMPEG), then PATH, then Homebrew's.
    pub fn program(name: &str) -> Result<PathBuf, String> {
        let var = |v: &str| std::env::var_os(v).filter(|p| !p.is_empty()).map(PathBuf::from);
        let mut dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
        dirs.extend([PathBuf::from("/opt/homebrew/bin"), PathBuf::from("/usr/local/bin")]);
        find(name, var("NGM_FFMPEG"), var("NGM_FFPROBE"), &dirs)
    }

    fn find(name: &str, ffmpeg: Option<PathBuf>, ffprobe: Option<PathBuf>, dirs: &[PathBuf]) -> Result<PathBuf, String> {
        let given = if name == "ffmpeg" { ffmpeg.clone() } else { ffprobe.or_else(|| ffmpeg.as_ref().and_then(|f| Some(f.parent()?.join(name)))) };
        if let Some(p) = given {
            return if p.is_file() { Ok(p) } else { Err(format!("{} (from {}) isn't a file", p.display(), if name == "ffmpeg" { "NGM_FFMPEG" } else { "NGM_FFPROBE or NGM_FFMPEG" })) };
        }
        dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()).ok_or_else(|| {
            format!(
                "this kind of file is decoded by ffmpeg, which isn't installed. Install it (`brew install ffmpeg`) and render again, \
                 or set NGM_FFMPEG to an ffmpeg binary. (MP4, MOV, M4A, MP3, WAV and AAC need nothing: macOS decodes them.)"
            )
        })
    }

    #[cfg(test)]
    #[test]
    fn missing_ffmpeg_says_how_to_get_it() {
        let e = find("ffprobe", None, None, &[]).unwrap_err();
        assert!(e.contains("brew install ffmpeg"), "{e}");
        let e = find("ffprobe", Some(PathBuf::from("/nowhere/ffmpeg")), None, &[]).unwrap_err();
        assert!(e.contains("/nowhere/ffprobe"), "{e}");
    }

    #[derive(Deserialize)]
    struct Probe {
        #[serde(default)]
        streams: Vec<Stream>,
        format: Option<Format>,
    }
    #[derive(Deserialize)]
    struct Stream {
        codec_type: String,
        #[serde(default)]
        codec_name: String,
        #[serde(default)]
        pix_fmt: String,
        #[serde(default)]
        color_space: String,
        #[serde(default)]
        color_range: String,
        #[serde(default)]
        color_primaries: String,
        #[serde(default)]
        color_transfer: String,
        #[serde(default)]
        width: u32,
        #[serde(default)]
        height: u32,
        #[serde(default)]
        avg_frame_rate: String,
        #[serde(default)]
        r_frame_rate: String,
        #[serde(default)]
        duration: Option<String>,
        #[serde(default)]
        tags: HashMap<String, String>,
        #[serde(default)]
        side_data_list: Vec<serde_json::Value>,
    }
    #[derive(Deserialize)]
    struct Format {
        duration: Option<String>,
    }

    fn rate(s: &str) -> f64 {
        match s.split_once('/') {
            Some((a, b)) => {
                let (a, b): (f64, f64) = (a.parse().unwrap_or(0.0), b.parse().unwrap_or(0.0));
                if b > 0.0 { a / b } else { 0.0 }
            }
            None => s.parse().unwrap_or(0.0),
        }
    }

    pub fn info(path: &Path) -> Result<Info, String> {
        let out = Command::new(program("ffprobe")?)
            .args(["-v", "error", "-print_format", "json", "-show_streams", "-show_format"])
            .arg(path)
            .output()
            .map_err(|e| format!("ffprobe: {e}"))?;
        if !out.status.success() {
            return Err(format!("{}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim()));
        }
        let p: Probe = serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe: {e}"))?;
        let video = p.streams.iter().find(|s| s.codec_type == "video" && s.tags.get("mimetype").is_none_or(|m| !m.starts_with("image/")));
        let audio = p.streams.iter().any(|s| s.codec_type == "audio");
        let duration = p
            .format
            .as_ref()
            .and_then(|f| f.duration.as_deref())
            .or_else(|| video.and_then(|v| v.duration.as_deref()))
            .and_then(|d| d.parse().ok())
            .unwrap_or(0.0);
        let (mut width, mut height, mut fps, mut turns, mut decoder, mut samples) = (0, 0, 0.0, 0, None, Samples::default());
        if let Some(v) = video {
            (width, height) = (v.width, v.height);
            let full = v.color_range == "pc" || v.pix_fmt == "yuvj420p";
            samples = Samples {
                matrix: yuv::Matrix::from_ffprobe(&v.color_space),
                full,
                plain: matches!(v.pix_fmt.as_str(), "yuv420p" | "yuvj420p"),
                // VP8 and VP9 keep alpha beside the picture; ffprobe tells
                // it only in the stream's tags.
                alpha: v.tags.iter().any(|(k, val)| k.eq_ignore_ascii_case("alpha_mode") && val == "1"),
                shown: yuv::Shown::ffprobe(&v.color_space, &v.color_primaries, &v.color_transfer, full),
            };
            fps = rate(&v.avg_frame_rate);
            if fps <= 0.0 {
                fps = rate(&v.r_frame_rate);
            }
            decoder = match v.codec_name.as_str() {
                "vp8" => Some("libvpx"),
                "vp9" => Some("libvpx-vp9"),
                _ => None,
            };
            let rotation = v.side_data_list.iter().find_map(|d| d.get("rotation").and_then(|r| r.as_f64())).unwrap_or(0.0);
            turns = (((-rotation / 90.0).round() as i32).rem_euclid(4)) as u8;
            if turns % 2 == 1 {
                (width, height) = (height, width);
            }
        }
        Ok(Info { duration, width, height, fps, video: video.is_some(), audio, ffmpeg: Some(FfInfo { decoder }), turns, samples })
    }

    /// Frames from an ffmpeg process, at the video's own rate from a time on.
    pub struct Reader {
        child: Child,
        from: f64,
        fps: f64,
        size: (u32, u32),
        /// For Chromium's colors, frames come as their 4:2:0 samples, not
        /// turned upright, and are made RGB here.
        browser: Option<yuv::Browser>,
        turns: u8,
        /// Frames read so far; the next is frame `read`.
        read: u64,
        held: Option<(f64, Frame)>,
        done: bool,
    }

    impl Drop for Reader {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    impl Reader {
        /// Made RGB by swscale as Remotion has it (nearest chroma, accurate
        /// rounding: `yuv`), as Chromium does (`yuv::Browser`, from the
        /// samples as decoded), or as ffmpeg does by default.
        pub fn video(path: &Path, info: &Info, from: f64, making: Making) -> Result<Reader, String> {
            let fps = if info.fps > 0.0 { info.fps } else { 30.0 };
            // ffmpeg drops what starts before the time it is given, so the
            // frame on screen then too, and the next was shown in its
            // place: it is given where that frame starts (on the stream's
            // grid), a hair before.
            let from = ((from * fps + 1e-6).floor() / fps - 5e-4).max(0.0);
            let mut cmd = Command::new(program("ffmpeg")?);
            cmd.args(["-v", "error", "-nostdin"]);
            if let Some(d) = info.ffmpeg.as_ref().and_then(|f| f.decoder) {
                cmd.args(["-c:v", d]);
            }
            if let Making::Browser(..) = making {
                cmd.arg("-noautorotate");
            }
            cmd.args(["-ss", &format!("{from:.6}")]).arg("-i").arg(path);
            cmd.args(["-an", "-sn", "-r", &format!("{fps}")]);
            let mut size = (info.width, info.height);
            let mut browser = None;
            match making {
                Making::Swscale(c) => {
                    let range = if c.full { "pc" } else { "tv" };
                    cmd.args(["-vf", &format!("scale=in_color_matrix={}:in_range={range}:flags=neighbor+accurate_rnd", c.matrix.ffmpeg())]);
                    cmd.args(["-pix_fmt", "rgba"]);
                }
                // The decoder's own samples (yuv420p or yuvj420p), as
                // stored: the stream's size before it is turned.
                Making::Browser(shown, managed) => {
                    if info.turns % 2 == 1 {
                        size = (size.1, size.0);
                    }
                    browser = Some(yuv::Browser::new(if managed { shown } else { shown.unmanaged() }));
                }
                Making::Decoder => {
                    cmd.args(["-pix_fmt", "rgba"]);
                }
            }
            cmd.args(["-f", "rawvideo", "-"]);
            let child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("ffmpeg: {e}"))?;
            Ok(Reader { child, from, fps, size, browser, turns: info.turns, read: 0, held: None, done: false })
        }

        pub fn position(&self) -> f64 {
            self.held.as_ref().map_or(self.from, |(t, _)| *t)
        }

        fn time(&self, k: u64) -> f64 {
            self.from + k as f64 / self.fps
        }

        pub fn frame_at(&mut self, t: f64) -> Result<Option<(f64, Frame)>, String> {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let (cw, ch) = (w.div_ceil(2), h.div_ceil(2));
            let bytes = if self.browser.is_some() { w * h + 2 * cw * ch } else { w * h * 4 };
            while !self.done && (self.held.is_none() || self.time(self.read) <= t + 1e-4) {
                let mut buf = vec![0u8; bytes];
                let stdout = self.child.stdout.as_mut().ok_or("ffmpeg: no output")?;
                match stdout.read_exact(&mut buf) {
                    Ok(()) => {
                        let time = self.time(self.read);
                        self.read += 1;
                        let (rgba, fw, fh) = match &self.browser {
                            Some(browser) => {
                                let (luma, chroma) = buf.split_at(w * h);
                                let (cb, cr) = chroma.split_at(cw * ch);
                                let planes = yuv::Planes { luma, luma_stride: w, chroma: yuv::Chroma::Planar { cb, cr, stride: cw } };
                                turn_rgba(browser.frame(&planes, w, h), w, h, self.turns)
                            }
                            None => (buf, w as u32, h as u32),
                        };
                        self.held = Some((time, Frame { rgba: Arc::new(rgba), width: fw, height: fh }));
                    }
                    Err(_) => self.done = true,
                }
            }
            Ok(self.held.clone())
        }
    }

    pub fn pcm(path: &Path) -> Result<Vec<f32>, String> {
        let out = Command::new(program("ffmpeg")?)
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(path)
            .args(["-vn", "-sn", "-ac", "2", "-ar", &RATE.to_string(), "-f", "f32le", "-"])
            .output()
            .map_err(|e| format!("ffmpeg: {e}"))?;
        if !out.status.success() {
            return Err(format!("{}: {}", path.display(), String::from_utf8_lossy(&out.stderr).trim()));
        }
        Ok(out.stdout.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn turns_and_swizzles() {
        // 2x1 BGRA: blue, then red.
        let src = [255, 0, 0, 255, 0, 0, 255, 255];
        let (out, w, h) = to_rgba(&src, 8, 2, 1, 0);
        assert_eq!((w, h), (2, 1));
        assert_eq!(&out[..4], &[0, 0, 255, 255]);
        let (out, w, h) = to_rgba(&src, 8, 2, 1, 1);
        assert_eq!((w, h), (1, 2));
        // A quarter turn clockwise puts the left pixel on top.
        assert_eq!(&out[..4], &[0, 0, 255, 255]);
        assert_eq!(&out[4..8], &[255, 0, 0, 255]);
    }

    /// A mono 16-bit WAV of `n` samples at `rate`.
    fn wav(path: &Path, rate: u32, samples: &[i16]) {
        let mut b = Vec::new();
        let data = samples.len() as u32 * 2;
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + data).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        b.extend_from_slice(&16u32.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(&rate.to_le_bytes());
        b.extend_from_slice(&(rate * 2).to_le_bytes());
        b.extend_from_slice(&2u16.to_le_bytes());
        b.extend_from_slice(&16u16.to_le_bytes());
        b.extend_from_slice(b"data");
        b.extend_from_slice(&data.to_le_bytes());
        for s in samples {
            b.extend_from_slice(&s.to_le_bytes());
        }
        std::fs::write(path, b).unwrap();
    }

    #[test]
    fn the_frame_on_screen_is_the_one_shown() {
        // A 25 fps clip whose frames carry their number as 8 bars, black
        // or white, read at times inside frames, on their starts and past
        // the end; with a fresh reader each time (a still) and reading on
        // (a render). Through ffmpeg (WebM) the next frame was shown inside
        // a frame, and nothing at all in the last one.
        let Ok(ffmpeg) = ff::program("ffmpeg") else { return eprintln!("no ffmpeg: skipped") };
        let dir = std::env::temp_dir().join(format!("ngm-media-frames-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let bars = "color=c=black:s=320x180:r=25:d=2,format=yuv444p,geq=lum='16+219*mod(floor(N/pow(2,floor(X/40))),2)':cb=128:cr=128";
        let number = |f: &Frame| (0..8).map(|i| ((f.rgba[((90 * f.width + 20 + 40 * i) * 4) as usize] > 128) as u32) << i).sum::<u32>();
        for (file, codec) in [("bars.webm", "libvpx-vp9"), ("bars.mp4", "libx264")] {
            let path = dir.join(file);
            let made = Command::new(&ffmpeg).args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i", bars, "-c:v", codec, "-pix_fmt", "yuv420p"]).arg(&path).status().unwrap();
            assert!(made.success());
            for decode in [Decode::Offthread, Decode::Browser] {
                let mut reading = VideoReader::open(&path, decode).unwrap();
                for t in [0.0, 0.03, 0.05, 0.08, 1.0 / 3.0, 1.0, 1.37, 1.97, 1.99, 2.0, 3.0] {
                    let want = ((t * 25.0 + 1e-6) as u32).min(49);
                    let mut fresh = VideoReader::open(&path, decode).unwrap();
                    assert_eq!(number(&fresh.frame_at(t).unwrap()), want, "{file} {decode:?} at {t}, a still");
                    assert_eq!(number(&reading.frame_at(t).unwrap()), want, "{file} {decode:?} at {t}, read on");
                }
            }
        }
    }

    #[test]
    fn mono_wav_is_centered() {
        let dir = std::env::temp_dir().join(format!("ngm-media-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        wav(&path, RATE, &vec![16384i16; RATE as usize / 2]);
        let i = info(&path).unwrap();
        assert!((i.duration - 0.5).abs() < 1e-3 && i.audio && !i.video, "{i:?}");
        let p = pcm(&path).unwrap();
        assert_eq!(p.len(), RATE as usize);
        // Half scale, then -3 dB on each side.
        assert!((p[1000] - 0.5 * std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-3, "{}", p[1000]);
        assert_eq!(p[1000], p[1001]);
    }

    #[test]
    fn media_fragments_and_queries_name_the_file_before_them() {
        let public = std::env::temp_dir().join(format!("ngm-test-media-resolve-{}", std::process::id()));
        std::fs::create_dir_all(&public).unwrap();
        std::fs::write(public.join("time.mp4"), b"").unwrap();
        std::fs::write(public.join("a#b.mp4"), b"").unwrap();
        assert_eq!(resolve("ngm-static:time.mp4#t=0,", &public).unwrap(), public.join("time.mp4"));
        assert_eq!(resolve("/time.mp4?v=2", &public).unwrap(), public.join("time.mp4"));
        // A name with a # in it is the file it names.
        assert_eq!(resolve("ngm-static:a#b.mp4", &public).unwrap(), public.join("a#b.mp4"));
        let e = resolve("ngm-static:missing.mp4#t=1,2", &public).unwrap_err();
        assert!(e.starts_with("missing.mp4: no such file in "), "{e}");
    }
}
