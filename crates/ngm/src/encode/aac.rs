//! The soundtrack as AAC-LC, with AudioToolbox's encoder.

use std::ffi::c_void;

use crate::media::RATE;

#[repr(C)]
#[derive(Default)]
struct StreamDescription {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct Buffer {
    channels: u32,
    size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct BufferList {
    count: u32,
    buffers: [Buffer; 1],
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct PacketDescription {
    start_offset: i64,
    variable_frames: u32,
    size: u32,
}

#[repr(C)]
#[derive(Default)]
struct PrimeInfo {
    leading_frames: u32,
    trailing_frames: u32,
}

type Converter = *mut c_void;
type InputProc = extern "C" fn(Converter, *mut u32, *mut BufferList, *mut *mut PacketDescription, *mut c_void) -> i32;

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    fn AudioConverterNew(from: *const StreamDescription, to: *const StreamDescription, out: *mut Converter) -> i32;
    fn AudioConverterSetProperty(c: Converter, id: u32, size: u32, data: *const c_void) -> i32;
    fn AudioConverterGetProperty(c: Converter, id: u32, size: *mut u32, data: *mut c_void) -> i32;
    fn AudioConverterFillComplexBuffer(
        c: Converter,
        input: InputProc,
        user: *mut c_void,
        packets: *mut u32,
        out: *mut BufferList,
        descriptions: *mut PacketDescription,
    ) -> i32;
    fn AudioConverterDispose(c: Converter) -> i32;
}

const fn tag(b: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*b)
}

/// AAC packets of 1024 frames each, and what the MP4 needs to play them.
pub struct Encoded {
    pub packets: Vec<Vec<u8>>,
    /// Frames of encoder delay before the sound starts.
    pub priming: u32,
    /// Frames of sound.
    pub frames: u64,
    /// The AudioSpecificConfig: AAC-LC, 48 kHz, stereo.
    pub config: Vec<u8>,
    pub bitrate: u32,
}

struct Feed<'a> {
    samples: &'a [f32],
    at: usize,
}

extern "C" fn feed(_c: Converter, packets: *mut u32, data: *mut BufferList, _d: *mut *mut PacketDescription, user: *mut c_void) -> i32 {
    unsafe {
        let f = &mut *(user as *mut Feed);
        let left = (f.samples.len() - f.at) / 2;
        let n = left.min(*packets as usize).min(4096);
        *packets = n as u32;
        let list = &mut *data;
        list.count = 1;
        list.buffers[0].channels = 2;
        list.buffers[0].size = (n * 8) as u32;
        list.buffers[0].data = f.samples[f.at..].as_ptr() as *mut c_void;
        f.at += n * 2;
    }
    0
}

/// Encodes interleaved stereo samples at 48 kHz.
pub fn encode(samples: &[f32], bitrate: u32) -> Result<Encoded, String> {
    let from = StreamDescription {
        sample_rate: RATE as f64,
        format_id: tag(b"lpcm"),
        format_flags: 1 | 8, // float, packed
        bytes_per_packet: 8,
        frames_per_packet: 1,
        bytes_per_frame: 8,
        channels_per_frame: 2,
        bits_per_channel: 32,
        reserved: 0,
    };
    let to = StreamDescription { sample_rate: RATE as f64, format_id: tag(b"aac "), frames_per_packet: 1024, channels_per_frame: 2, ..Default::default() };
    let mut c: Converter = std::ptr::null_mut();
    let status = unsafe { AudioConverterNew(&from, &to, &mut c) };
    if status != 0 || c.is_null() {
        return Err(format!("AAC encoder: AudioConverterNew failed ({status})"));
    }
    struct Guard(Converter);
    impl Drop for Guard {
        fn drop(&mut self) {
            unsafe { AudioConverterDispose(self.0) };
        }
    }
    let _guard = Guard(c);
    unsafe {
        AudioConverterSetProperty(c, tag(b"brat"), 4, &bitrate as *const u32 as *const c_void);
    }
    let mut prime = PrimeInfo::default();
    let mut size = std::mem::size_of::<PrimeInfo>() as u32;
    unsafe { AudioConverterGetProperty(c, tag(b"prim"), &mut size, &mut prime as *mut PrimeInfo as *mut c_void) };
    let mut max_packet: u32 = 0;
    let mut size = 4u32;
    unsafe { AudioConverterGetProperty(c, tag(b"xops"), &mut size, &mut max_packet as *mut u32 as *mut c_void) };
    let max_packet = max_packet.max(2048) as usize;

    let mut input = Feed { samples, at: 0 };
    let mut out = vec![0u8; max_packet];
    let mut packets = Vec::new();
    loop {
        let mut list = BufferList { count: 1, buffers: [Buffer { channels: 2, size: max_packet as u32, data: out.as_mut_ptr() as *mut c_void }] };
        let mut n: u32 = 1;
        let mut desc = PacketDescription::default();
        let status = unsafe { AudioConverterFillComplexBuffer(c, feed, &mut input as *mut Feed as *mut c_void, &mut n, &mut list, &mut desc) };
        if status != 0 {
            return Err(format!("AAC encoder failed ({status})"));
        }
        if n == 0 {
            break;
        }
        let size = list.buffers[0].size as usize;
        packets.push(out[..size].to_vec());
    }
    // AAC-LC (2), 48 kHz (index 3), two channels.
    let config = vec![(2 << 3) | (3 >> 1), ((3 & 1) << 7) | (2 << 3)];
    Ok(Encoded { packets, priming: prime.leading_frames, frames: (samples.len() / 2) as u64, config, bitrate })
}
