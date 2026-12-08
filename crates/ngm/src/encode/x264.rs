//! libx264 in process, through the C shim in x264_shim.c.

use std::ffi::{CString, c_char, c_int, c_void};

unsafe extern "C" {
    fn shim_open(width: c_int, height: c_int, stride: c_int, fps_num: c_int, fps_den: c_int, preset: *const c_char, crf: f32, threads: c_int) -> *mut c_void;
    fn shim_headers(s: *mut c_void, data: *mut *const u8) -> c_int;
    fn shim_encode(
        s: *mut c_void,
        frame: *const u8,
        pts: i64,
        idr: c_int,
        data: *mut *const u8,
        out_pts: *mut i64,
        out_dts: *mut i64,
        keyframe: *mut c_int,
    ) -> c_int;
    fn shim_delayed(s: *mut c_void) -> c_int;
    fn shim_close(s: *mut c_void);
}

/// An encoded frame: length-prefixed NALs, and its timestamps in frames.
pub struct Packet<'a> {
    pub data: &'a [u8],
    pub pts: i64,
    pub keyframe: bool,
}

pub struct Encoder {
    raw: *mut c_void,
    frame_bytes: usize,
}

// x264 is used from one thread at a time.
unsafe impl Send for Encoder {}

impl Encoder {
    /// For I420 frames whose luma rows are `stride` bytes (at least the
    /// width, even), the chroma rows half that.
    /// `rate` is frames a second as a ratio; timestamps count frames.
    pub fn new(width: u32, height: u32, stride: u32, rate: (u32, u32), preset: &str, crf: f32, threads: Option<u32>) -> Result<Encoder, String> {
        let preset_c = CString::new(preset).map_err(|e| e.to_string())?;
        let raw = unsafe { shim_open(width as c_int, height as c_int, stride as c_int, rate.0 as c_int, rate.1 as c_int, preset_c.as_ptr(), crf, threads.unwrap_or(0) as c_int) };
        if raw.is_null() {
            return Err(format!("x264 refused preset {preset}"));
        }
        Ok(Encoder { raw, frame_bytes: stride as usize * height as usize * 3 / 2 })
    }

    /// The SPS and PPS, without length prefixes.
    pub fn parameter_sets(&self) -> Result<(Vec<u8>, Vec<u8>), String> {
        let mut data = std::ptr::null();
        let size = unsafe { shim_headers(self.raw, &mut data) };
        if size <= 0 {
            return Err("x264 gave no headers".into());
        }
        let bytes = unsafe { std::slice::from_raw_parts(data, size as usize) };
        let (mut sps, mut pps) = (None, None);
        for nal in super::mp4::nal_units(bytes) {
            match nal.first().map(|b| b & 0x1f) {
                Some(7) => sps = Some(nal.to_vec()),
                Some(8) => pps = Some(nal.to_vec()),
                _ => {}
            }
        }
        Ok((sps.ok_or("no SPS")?, pps.ok_or("no PPS")?))
    }

    /// Frames x264 still holds.
    pub fn delayed(&self) -> usize {
        unsafe { shim_delayed(self.raw) as usize }
    }

    /// Encodes a packed I420 frame; `None` drains a delayed one.
    pub fn encode(&mut self, frame: Option<&[u8]>, pts: i64, idr: bool) -> Result<Option<Packet<'_>>, String> {
        if let Some(f) = frame
            && f.len() < self.frame_bytes
        {
            return Err(format!("frame of {} bytes, wanted {}", f.len(), self.frame_bytes));
        }
        let (mut data, mut out_pts, mut out_dts, mut key) = (std::ptr::null(), 0i64, 0i64, 0 as c_int);
        let size = unsafe {
            shim_encode(
                self.raw,
                frame.map_or(std::ptr::null(), |f| f.as_ptr()),
                pts,
                idr as c_int,
                &mut data,
                &mut out_pts,
                &mut out_dts,
                &mut key,
            )
        };
        if size < 0 {
            return Err(format!("x264_encoder_encode failed: {size}"));
        }
        if size == 0 {
            return Ok(None);
        }
        Ok(Some(Packet { data: unsafe { std::slice::from_raw_parts(data, size as usize) }, pts: out_pts, keyframe: key != 0 }))
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe { shim_close(self.raw) };
    }
}
