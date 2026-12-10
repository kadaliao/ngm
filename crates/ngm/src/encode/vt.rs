//! A VideoToolbox session that takes IOSurface-backed pixel buffers (NV12
//! for H.264 and HEVC, BGRA where alpha is kept and for ProRes) and hands
//! each encoded frame to a sink.

use std::ffi::c_void;
use std::sync::Mutex;

use super::ffi::*;
use super::mp4::Description;

/// What the session makes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Codec {
    H264,
    Hevc,
    /// HEVC with alpha (premultiplied), as Safari plays it.
    HevcAlpha,
    /// ProRes 422 HQ, for a `.mov` without alpha.
    ProRes422,
    /// ProRes 4444, alpha kept (straight, not premultiplied).
    ProRes4444,
}

impl Codec {
    /// The pixel buffers it takes.
    pub fn pixels(self) -> u32 {
        match self {
            Codec::H264 | Codec::Hevc => PIXEL_NV12_VIDEO,
            Codec::HevcAlpha | Codec::ProRes422 | Codec::ProRes4444 => PIXEL_BGRA,
        }
    }

    /// Whether it keeps the frame's alpha.
    pub fn alpha(self) -> bool {
        matches!(self, Codec::HevcAlpha | Codec::ProRes4444)
    }

    /// Whether its colors are premultiplied by alpha: where chroma is
    /// shared by four pixels (HEVC's 4:2:0), a transparent pixel's color
    /// would bleed into its neighbors' if they weren't.
    pub fn premultiplied(self) -> bool {
        self == Codec::HevcAlpha
    }

    fn alpha_mode(self) -> (CFStringRef, CFStringRef) {
        unsafe {
            if self.premultiplied() {
                (kVTAlphaChannelMode_PremultipliedAlpha, kCVImageBufferAlphaChannelMode_PremultipliedAlpha)
            } else {
                (kVTAlphaChannelMode_StraightAlpha, kCVImageBufferAlphaChannelMode_StraightAlpha)
            }
        }
    }

    /// Whether frames depend on others (and are cut into chunks that
    /// start on a keyframe).
    fn temporal(self) -> bool {
        matches!(self, Codec::H264 | Codec::Hevc | Codec::HevcAlpha)
    }
}

pub struct Settings {
    pub codec: Codec,
    /// The sample description is for an ISO file (MP4), not QuickTime.
    pub iso: bool,
    pub width: u32,
    pub height: u32,
    /// Frames a second, as a ratio.
    pub rate: (u32, u32),
    /// Bits per second.
    pub bitrate: i64,
    /// Frames between keyframes at most.
    pub keyframe_interval: i32,
}

/// One encoded frame: its data (H.264: AVCC, 4-byte lengths), whether
/// it is a sync frame, and how it is described where that may have
/// changed (H.264: the parameter sets on sync frames; ProRes: the sample
/// description, on the first frame).
pub struct EncodedFrame<'a> {
    pub index: i64,
    pub data: &'a [u8],
    pub sync: bool,
    pub description: Option<Description>,
}

type Sink = Box<dyn FnMut(EncodedFrame) -> Result<(), String> + Send>;

struct Output {
    sink: Option<Sink>,
    frames: u64,
    error: Option<String>,
    scratch: Vec<u8>,
    codec: Codec,
    iso: bool,
    /// The format description last described (all but H.264).
    described: usize,
}

pub struct Session {
    raw: VTCompressionSessionRef,
    pool: CVPixelBufferPoolRef,
    output: Box<Mutex<Output>>,
    rate: (u32, u32),
    codec: Codec,
}

// The session and its pool are thread-safe CF objects; the output is behind a mutex.
unsafe impl Send for Session {}
unsafe impl Sync for Session {}

impl Session {
    pub fn new(settings: &Settings) -> Result<Session, String> {
        let codec = settings.codec;
        let output = Box::new(Mutex::new(Output { sink: None, frames: 0, error: None, scratch: Vec::new(), codec, iso: settings.iso, described: 0 }));
        let spec = Dict::new();
        let attrs = Dict::new();
        let surface_props = Dict::new();
        let mut raw: VTCompressionSessionRef = std::ptr::null_mut();
        let status = unsafe {
            // ProRes is in hardware on some chips only (M1 Pro and up,
            // M2 and up); elsewhere VideoToolbox's own encoder does it.
            if codec.temporal() {
                spec.set_bool(kVTVideoEncoderSpecification_RequireHardwareAcceleratedVideoEncoder, true);
            }
            attrs.set_i64(kCVPixelBufferPixelFormatTypeKey, codec.pixels() as i64);
            attrs.set_i64(kCVPixelBufferWidthKey, settings.width as i64);
            attrs.set_i64(kCVPixelBufferHeightKey, settings.height as i64);
            attrs.set(kCVPixelBufferIOSurfacePropertiesKey, surface_props.as_ptr());
            attrs.set_bool(kCVPixelBufferMetalCompatibilityKey, true);
            VTCompressionSessionCreate(
                std::ptr::null(),
                settings.width as i32,
                settings.height as i32,
                match codec {
                    Codec::H264 => CODEC_H264,
                    Codec::Hevc => CODEC_HEVC,
                    Codec::HevcAlpha => CODEC_HEVC_ALPHA,
                    Codec::ProRes422 => CODEC_PRORES_422_HQ,
                    Codec::ProRes4444 => CODEC_PRORES_4444,
                },
                spec.as_ptr(),
                attrs.as_ptr(),
                std::ptr::null(),
                Some(on_frame),
                &*output as *const Mutex<Output> as *mut c_void,
                &mut raw,
            )
        };
        if status != 0 {
            return Err(format!("VTCompressionSessionCreate failed for {codec:?}: {status}"));
        }
        let set = |key: CFStringRef, value: CFTypeRef, name: &str| -> Result<(), String> {
            let status = unsafe { VTSessionSetProperty(raw, key, value) };
            if status != 0 {
                return Err(format!("setting {name} failed: {status}"));
            }
            Ok(())
        };
        unsafe {
            set(kVTCompressionPropertyKey_RealTime, boolean(false), "RealTime")?;
            if codec.temporal() {
                set(kVTCompressionPropertyKey_AllowFrameReordering, boolean(false), "AllowFrameReordering")?;
            }
            match codec {
                Codec::H264 => set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_H264_High_AutoLevel, "ProfileLevel")?,
                Codec::Hevc | Codec::HevcAlpha => set(kVTCompressionPropertyKey_ProfileLevel, kVTProfileLevel_HEVC_Main_AutoLevel, "ProfileLevel")?,
                _ => {}
            }
            let n = number_i64((settings.rate.0 as f64 / settings.rate.1 as f64).round() as i64);
            // Advisory: some encoders ignore it.
            let _ = VTSessionSetProperty(raw, kVTCompressionPropertyKey_ExpectedFrameRate, n);
            CFRelease(n);
            set(kVTCompressionPropertyKey_ColorPrimaries, kCVImageBufferColorPrimaries_ITU_R_709_2, "ColorPrimaries")?;
            set(kVTCompressionPropertyKey_TransferFunction, kCVImageBufferTransferFunction_ITU_R_709_2, "TransferFunction")?;
            set(kVTCompressionPropertyKey_YCbCrMatrix, kCVImageBufferYCbCrMatrix_ITU_R_709_2, "YCbCrMatrix")?;
            if codec.temporal() {
                let n = number_i64(settings.keyframe_interval as i64);
                set(kVTCompressionPropertyKey_MaxKeyFrameInterval, n, "MaxKeyFrameInterval")?;
                CFRelease(n);
                let n = number_i64(settings.bitrate);
                set(kVTCompressionPropertyKey_AverageBitRate, n, "AverageBitRate")?;
                CFRelease(n);
            }
            if codec.alpha() {
                set(kVTCompressionPropertyKey_AlphaChannelMode, codec.alpha_mode().0, "AlphaChannelMode")?;
            }
            if codec == Codec::HevcAlpha {
                // Edges of soft shadows and glows band at the default.
                let q = number_f64(0.9);
                set(kVTCompressionPropertyKey_TargetQualityForAlpha, q, "TargetQualityForAlpha")?;
                CFRelease(q);
            }
            let status = VTCompressionSessionPrepareToEncodeFrames(raw);
            if status != 0 {
                return Err(format!("PrepareToEncodeFrames failed: {status}"));
            }
        }
        // Our own pool: the session's pool hands out its preferred format
        // whatever the source attributes asked for.
        let mut pool: CVPixelBufferPoolRef = std::ptr::null_mut();
        let status = unsafe { CVPixelBufferPoolCreate(std::ptr::null(), std::ptr::null(), attrs.as_ptr(), &mut pool) };
        if status != 0 || pool.is_null() {
            return Err(format!("CVPixelBufferPoolCreate failed: {status}"));
        }
        Ok(Session { raw, pool, output, rate: settings.rate, codec })
    }

    /// A pixel buffer from the session's own pool, retained by the caller.
    pub fn pixel_buffer(&self) -> Result<CVPixelBufferRef, String> {
        let mut buffer: CVPixelBufferRef = std::ptr::null_mut();
        let status = unsafe { CVPixelBufferPoolCreatePixelBuffer(std::ptr::null(), self.pool, &mut buffer) };
        if status != 0 || buffer.is_null() {
            return Err(format!("CVPixelBufferPoolCreatePixelBuffer failed: {status}"));
        }
        let format = unsafe { CVPixelBufferGetPixelFormatType(buffer) };
        if format != self.codec.pixels() {
            unsafe { CFRelease(buffer as CFTypeRef) };
            return Err(format!("the pool gave pixel format {format:#x}, not {:#x}", self.codec.pixels()));
        }
        // Tag the pixels as what they are (Rec. 709), matching the session.
        unsafe {
            for (key, value) in [
                (kCVImageBufferColorPrimariesKey, kCVImageBufferColorPrimaries_ITU_R_709_2),
                (kCVImageBufferTransferFunctionKey, kCVImageBufferTransferFunction_ITU_R_709_2),
                (kCVImageBufferYCbCrMatrixKey, kCVImageBufferYCbCrMatrix_ITU_R_709_2),
            ] {
                CVBufferSetAttachment(buffer, key, value, kCVAttachmentMode_ShouldPropagate);
            }
            if self.codec.alpha() {
                CVBufferSetAttachment(buffer, kCVImageBufferAlphaChannelModeKey, self.codec.alpha_mode().1, kCVAttachmentMode_ShouldPropagate);
            }
        }
        Ok(buffer)
    }

    /// Hands every encoded frame to `f`, on the encoder's thread.
    pub fn set_sink(&self, f: impl FnMut(EncodedFrame) -> Result<(), String> + Send + 'static) {
        self.output.lock().unwrap().sink = Some(Box::new(f));
    }

    /// Queues a finished frame, optionally as an IDR. The session retains the
    /// buffer; the caller still releases its own reference.
    pub fn encode_frame(&self, buffer: CVPixelBufferRef, index: i64, keyframe: bool) -> Result<(), String> {
        let options = keyframe.then(|| {
            let d = Dict::new();
            unsafe { d.set_bool(kVTEncodeFrameOptionKey_ForceKeyFrame, true) };
            d
        });
        if let Some(e) = &self.output.lock().unwrap().error {
            return Err(e.clone());
        }
        let status = unsafe {
            VTCompressionSessionEncodeFrame(
                self.raw,
                buffer,
                CMTimeMake(index * self.rate.1 as i64, self.rate.0 as i32),
                CMTimeMake(self.rate.1 as i64, self.rate.0 as i32),
                options.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if status != 0 {
            return Err(format!("VTCompressionSessionEncodeFrame failed: {status}"));
        }
        Ok(())
    }

    /// Waits for every frame, ends the session; the number of frames encoded.
    pub fn finish(self) -> Result<u64, String> {
        unsafe {
            let status = VTCompressionSessionCompleteFrames(self.raw, kCMTimeInvalid);
            if status != 0 {
                return Err(format!("CompleteFrames failed: {status}"));
            }
            VTCompressionSessionInvalidate(self.raw);
            CFRelease(self.raw);
            CFRelease(self.pool as CFTypeRef);
        }
        let mut out = self.output.lock().unwrap();
        if let Some(e) = &out.error {
            return Err(e.clone());
        }
        out.sink = None;
        Ok(out.frames)
    }
}

extern "C" fn on_frame(refcon: *mut c_void, _frame: *mut c_void, status: OSStatus, _flags: u32, sample: CMSampleBufferRef) {
    let output = unsafe { &*(refcon as *const Mutex<Output>) };
    let mut out = output.lock().unwrap();
    if status != 0 || sample.is_null() {
        if out.error.is_none() {
            out.error = Some(format!("the encoder reported {status}"));
        }
        return;
    }
    if let Err(e) = unsafe { hand_over(&mut out, sample) } {
        out.error.get_or_insert(e);
    }
    out.frames += 1;
}

unsafe fn hand_over(out: &mut Output, sample: CMSampleBufferRef) -> Result<(), String> {
    let mut data = std::mem::take(&mut out.scratch);
    let result = (|| {
        let index = out.frames as i64;
        let (sync, description) = if out.codec == Codec::H264 {
            let (sync, params, nal_len) = unsafe { read_sample(sample, &mut data)? };
            if nal_len != 4 {
                return Err(format!("the encoder used {nal_len}-byte NAL lengths"));
            }
            (sync, (params.len() >= 2).then(|| Description::Avc(params[0].clone(), params[1].clone())))
        } else {
            unsafe { copy_data(sample, &mut data)? };
            let desc = unsafe { CMSampleBufferGetFormatDescription(sample) };
            let description = if desc as usize != out.described {
                out.described = desc as usize;
                Some(Description::Entry(unsafe { sample_description(desc, out.iso)? }))
            } else {
                None
            };
            (unsafe { is_sync(sample) }, description)
        };
        let sink = out.sink.as_mut().ok_or("the session has no sink")?;
        sink(EncodedFrame { index, data: &data, sync, description })
    })();
    out.scratch = data;
    result
}

/// Reads an encoded sample: sync flag, parameter sets, and its AVCC data into `scratch`.
unsafe fn read_sample(sample: CMSampleBufferRef, scratch: &mut Vec<u8>) -> Result<(bool, Vec<Vec<u8>>, usize), String> {
    unsafe {
        let sync = is_sync(sample);
        let desc = CMSampleBufferGetFormatDescription(sample);
        let get = CMVideoFormatDescriptionGetH264ParameterSetAtIndex;
        let mut count = 0usize;
        let mut nal_len = 4i32;
        let status = get(desc, 0, std::ptr::null_mut(), std::ptr::null_mut(), &mut count, &mut nal_len);
        if status != 0 {
            return Err(format!("reading parameter sets failed: {status}"));
        }
        let mut params = Vec::new();
        if sync {
            for i in 0..count {
                let mut ptr: *const u8 = std::ptr::null();
                let mut size = 0usize;
                let status = get(desc, i, &mut ptr, &mut size, std::ptr::null_mut(), std::ptr::null_mut());
                if status != 0 {
                    return Err(format!("parameter set {i}: {status}"));
                }
                params.push(std::slice::from_raw_parts(ptr, size).to_vec());
            }
        }
        copy_data(sample, scratch)?;
        Ok((sync, params, nal_len as usize))
    }
}

/// Whether the sample is a sync frame (not marked as not one).
unsafe fn is_sync(sample: CMSampleBufferRef) -> bool {
    unsafe {
        let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, 0);
        if !attachments.is_null() && CFArrayGetCount(attachments) > 0 {
            let dict = CFArrayGetValueAtIndex(attachments, 0);
            let not_sync = CFDictionaryGetValue(dict, kCMSampleAttachmentKey_NotSync);
            return not_sync.is_null() || not_sync != kCFBooleanTrue;
        }
        true
    }
}

/// The sample's bytes, into `scratch`.
unsafe fn copy_data(sample: CMSampleBufferRef, scratch: &mut Vec<u8>) -> Result<(), String> {
    unsafe {
        let block = CMSampleBufferGetDataBuffer(sample);
        let len = CMBlockBufferGetDataLength(block);
        scratch.resize(len, 0);
        let status = CMBlockBufferCopyDataBytes(block, 0, len, scratch.as_mut_ptr() as *mut c_void);
        if status != 0 {
            return Err(format!("copying the frame failed: {status}"));
        }
        Ok(())
    }
}

/// A QuickTime (or with `iso`, an MP4) sample description of the format,
/// as CoreMedia writes it (its extensions too: the codec's configuration,
/// color, field order, pixel aspect), with its data reference index the
/// file's first.
unsafe fn sample_description(desc: CMFormatDescriptionRef, iso: bool) -> Result<Vec<u8>, String> {
    unsafe {
        let mut block: CMBlockBufferRef = std::ptr::null_mut();
        let flavor = if iso { kCMImageDescriptionFlavor_ISOFamily } else { std::ptr::null() };
        let status = CMVideoFormatDescriptionCopyAsBigEndianImageDescriptionBlockBuffer(std::ptr::null(), desc, kCFStringEncodingUTF8, flavor, &mut block);
        if status != 0 || block.is_null() {
            return Err(format!("describing the video failed: {status}"));
        }
        let len = CMBlockBufferGetDataLength(block);
        let mut bytes = vec![0u8; len];
        let status = CMBlockBufferCopyDataBytes(block, 0, len, bytes.as_mut_ptr() as *mut c_void);
        CFRelease(block as CFTypeRef);
        if status != 0 || len < 16 {
            return Err(format!("describing the video failed: {status}"));
        }
        bytes[14..16].copy_from_slice(&1u16.to_be_bytes());
        Ok(bytes)
    }
}
