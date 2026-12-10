//! A whole render: drawing threads, each running the composition and a
//! renderer of its own, feeding two encoders at once.
//!
//! The timeline is cut into chunks, each starting on a keyframe. The
//! hardware encoder (VideoToolbox, zero copy from IOSurface) and libx264 (in
//! process, from a readback) each take whole chunks as they free up, and
//! both write into one MP4: every chunk lands as it completes, and the
//! chunk table puts them back in order. ProRes (a `.mov`) is the hardware
//! encoder's alone; PNG frames (`frames`) are drawn and written in any
//! order.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{RecvTimeoutError, SyncSender, TryRecvError, channel, sync_channel};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, Instant};

use vello::wgpu;

use super::audio::Cue;
use super::ffi;
use super::mp4::{Collector, Description, Placement, Writer};
pub use super::mp4::Container;
use super::vt::{Codec, Session, Settings as VtSettings};
use crate::display::Meta;
use crate::gpu::{Gpu, wrap_plane};
use crate::render::Painter;
use crate::render::output::Output;
use crate::dom::sheet::Styles;
use crate::dom::{self, Assets};
use crate::script::{Frame, Instance, Script};

#[derive(Clone, Debug)]
pub struct Settings {
    pub out: PathBuf,
    /// What the hardware encoder makes (x264 makes only H.264).
    pub codec: Codec,
    /// What the video goes in.
    pub container: Container,
    /// Drawing threads.
    pub workers: usize,
    pub vt: bool,
    pub x264: bool,
    /// Frames per chunk; each chunk starts on a keyframe.
    pub chunk: u64,
    pub vt_bitrate: i64,
    pub preset: String,
    pub crf: f32,
    pub x264_threads: Option<u32>,
    /// Counts the frames as they are encoded.
    pub progress: Arc<std::sync::atomic::AtomicU64>,
}

pub struct Report {
    pub frames: u64,
    pub seconds: f64,
    pub setup: f64,
    pub vt_frames: u64,
    pub x264_frames: u64,
    pub bytes: u64,
}

const VT: usize = 0;
const X264: usize = 1;
/// Frames the hardware encoder may hold at once.
const VT_DEPTH: usize = 8;
/// Readback buffers for x264.
const X264_SLOTS: usize = 4;

enum Work {
    Vt { frame: u64, pts: i64, keyframe: bool },
    X264 { frame: u64, pts: i64, keyframe: bool, slot: usize },
}

impl Work {
    fn frame(&self) -> u64 {
        match self {
            Work::Vt { frame, .. } | Work::X264 { frame, .. } => *frame,
        }
    }
}

/// A frame drawn and converted, not yet sent to its encoder: what it is,
/// what was drawn (to draw it again), its submission, and its pixel
/// buffer (VideoToolbox's).
struct Held {
    work: Work,
    nodes: Vec<crate::display::Node>,
    index: wgpu::SubmissionIndex,
    buffer: usize,
}

struct VtJob {
    index: wgpu::SubmissionIndex,
    buffer: usize,
    pts: i64,
    keyframe: bool,
}

struct XJob {
    index: wgpu::SubmissionIndex,
    slot: usize,
    pts: i64,
    keyframe: bool,
}

#[derive(Default)]
struct Lane {
    next: u64,
    end: u64,
    local: i64,
    chunks: Vec<usize>,
}

unsafe extern "C" {
    fn pthread_set_qos_class_self_np(class: u32, relative_priority: i32) -> i32;
}

/// Puts the calling thread ahead of ordinary ones (x264's workers).
fn interactive() {
    const QOS_CLASS_USER_INTERACTIVE: u32 = 0x21;
    unsafe { pthread_set_qos_class_self_np(QOS_CLASS_USER_INTERACTIVE, 0) };
}

/// One drawing thread's state: the composition, a renderer, the output
/// passes, and the IOSurface planes it has wrapped.
struct Drawer {
    /// Where each frame's sounds go, when the soundtrack is wanted.
    cues: Option<Arc<Mutex<Vec<Cue>>>>,
    /// Media files by the `src` that names them.
    sources: HashMap<String, std::path::PathBuf>,
    instance: Instance,
    assets: Assets,
    styles: Styles,
    size: (f32, f32),
    painter: Painter,
    output: Output,
    planes: HashMap<u32, Target>,
}

/// An IOSurface pixel buffer, wrapped as what the output passes draw into.
enum Target {
    Nv12(wgpu::TextureView, wgpu::TextureView),
    Bgra(wgpu::TextureView),
}

impl Drawer {
    fn new(gpu: Gpu, script: &Script, meta: &Meta) -> Result<Drawer, String> {
        let instance = Instance::new(script)?;
        instance.meta(meta.id.as_deref(), meta.props.as_deref())?;
        Drawer::with(gpu, script, meta, instance)
    }

    /// With `instance`, whose `meta()` gave `meta`.
    fn with(gpu: Gpu, script: &Script, meta: &Meta, instance: Instance) -> Result<Drawer, String> {
        let painter = Painter::new(gpu, meta)?;
        let output = Output::new(&painter.gpu.device, &painter.frame_view, meta.width, meta.height, meta.finish);
        let assets = Assets::new(script.public.clone());
        let styles = script.styles(&instance.stylesheets, (meta.width as f32, meta.height as f32))?;
        let mut d = Drawer { cues: None, sources: HashMap::new(), instance, assets, styles, size: (meta.width as f32, meta.height as f32), painter, output, planes: HashMap::new() };
        let mut faces = d.styles.font_faces();
        faces.extend(d.instance.take_fonts()?);
        d.add_fonts(&faces)?;
        Ok(d)
    }

    fn add_fonts(&mut self, faces: &[crate::fonts::Face]) -> Result<(), String> {
        if !faces.is_empty() {
            self.painter.text.add_faces(faces.to_vec(), &self.assets.public)?;
        }
        Ok(())
    }

    /// Frame `frame` drawn, and seen to have come out right.
    fn draw(&mut self, frame: u64, fps: f64) -> Result<(), String> {
        let nodes = self.lower(frame)?;
        self.paint(frame, fps, &nodes, true)
    }

    /// Frame `frame` drawn (`checked`: and seen to have come out right;
    /// else `painter.verified` says).
    fn paint(&mut self, frame: u64, fps: f64, nodes: &[crate::display::Node], checked: bool) -> Result<(), String> {
        self.output.prepare(&self.painter.gpu.queue, frame, fps);
        if checked {
            self.painter.draw(nodes)?;
        } else {
            self.painter.draw_unchecked(nodes)?;
        }
        match self.painter.text.take_error() {
            Some(e) => Err(format!("frame {frame}: {e}")),
            None => Ok(()),
        }
    }

    /// Frame `frame` run and laid out: what to draw.
    fn lower(&mut self, frame: u64) -> Result<Vec<crate::display::Node>, String> {
        let result = self.instance.frame(frame)?;
        let faces = self.instance.take_fonts()?;
        self.add_fonts(&faces)?;
        if let (Some(cues), Frame::Dom(dom)) = (&self.cues, &result) {
            let found = dom::media_cues(dom);
            if !found.is_empty() {
                let mut list = Vec::with_capacity(found.len());
                for (src, time, volume, rate) in found {
                    let path = match self.sources.get(&src) {
                        Some(p) => p.clone(),
                        None => {
                            let p = crate::media::resolve(&src, &self.assets.public).map_err(|e| format!("frame {frame}: {e}"))?;
                            self.sources.insert(src, p.clone());
                            p
                        }
                    };
                    list.push(Cue { frame, path, time, volume, rate });
                }
                cues.lock().unwrap().extend(list);
            }
        }
        let mut nodes = match result {
            Frame::Nodes(nodes) => nodes,
            Frame::Dom(dom) => dom::lower(&dom, &mut self.painter.text, &self.assets, &self.styles, self.size.0, self.size.1).map_err(|e| format!("frame {frame}: {e}"))?,
        };
        self.painter.prepare(&mut nodes).map_err(|e| format!("frame {frame}: {e}"))?;
        Ok(nodes)
    }

    fn planes(&mut self, buffer: ffi::CVPixelBufferRef, w: u32, h: u32) -> Result<u32, String> {
        let surface = unsafe { ffi::CVPixelBufferGetIOSurface(buffer) };
        if surface.is_null() {
            return Err("the pixel buffer has no IOSurface".into());
        }
        let id = unsafe { ffi::IOSurfaceGetID(surface) };
        if !self.planes.contains_key(&id) {
            let gpu = &self.painter.gpu;
            let target = if unsafe { ffi::CVPixelBufferGetPixelFormatType(buffer) } == ffi::PIXEL_BGRA {
                Target::Bgra(unsafe { wrap_plane(gpu, surface, 0, wgpu::TextureFormat::Bgra8Unorm, w, h)? }.create_view(&Default::default()))
            } else {
                let y = unsafe { wrap_plane(gpu, surface, 0, wgpu::TextureFormat::R8Unorm, w, h)? };
                let uv = unsafe { wrap_plane(gpu, surface, 1, wgpu::TextureFormat::Rg8Unorm, w / 2, h / 2)? };
                Target::Nv12(y.create_view(&Default::default()), uv.create_view(&Default::default()))
            };
            self.planes.insert(id, target);
        }
        Ok(id)
    }
}

fn ring(device: &wgpu::Device, slots: usize, bytes: u64) -> Arc<Vec<wgpu::Buffer>> {
    Arc::new(
        (0..slots)
            .map(|_| {
                device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("readback"),
                    size: bytes,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })
            .collect(),
    )
}

/// Maps `buffer` for reading, polling the device until it is.
pub(crate) fn map(device: &wgpu::Device, buffer: &wgpu::Buffer) -> Result<(), String> {
    let (done_tx, done_rx) = channel();
    buffer.slice(..).map_async(wgpu::MapMode::Read, move |r| {
        let _ = done_tx.send(r);
    });
    loop {
        device.poll(wgpu::PollType::Poll).map_err(|e| e.to_string())?;
        match done_rx.recv_timeout(Duration::from_micros(50)) {
            Ok(r) => return r.map_err(|e| format!("map: {e}")),
            Err(RecvTimeoutError::Timeout) => continue,
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Takes VideoToolbox jobs in timeline order: waits for each frame's GPU
/// work, then hands its pixel buffer to the session.
fn spawn_vt(gpu: Gpu, session: Arc<Session>) -> (SyncSender<VtJob>, std::thread::JoinHandle<Result<(), String>>) {
    let (tx, rx) = sync_channel::<VtJob>(1024);
    let handle = std::thread::spawn(move || {
        interactive();
        let mut failure = None;
        let mut pending: BTreeMap<i64, VtJob> = BTreeMap::new();
        let mut next = 0i64;
        for arrived in rx {
            pending.insert(arrived.pts, arrived);
            while let Some(job) = pending.remove(&next) {
                next += 1;
                let buffer = job.buffer as ffi::CVPixelBufferRef;
                if failure.is_none() {
                    let r = gpu.wait(job.index).and_then(|_| session.encode_frame(buffer, job.pts, job.keyframe));
                    if let Err(e) = r {
                        failure = Some(e);
                    }
                }
                unsafe { ffi::CFRelease(buffer as ffi::CFTypeRef) };
            }
        }
        for (_, job) in pending {
            unsafe { ffi::CFRelease(job.buffer as ffi::CFTypeRef) };
            failure.get_or_insert("frames went missing before the hardware encoder".into());
        }
        failure.map_or(Ok(()), Err)
    });
    (tx, handle)
}

pub fn render(script: &Script, meta: &Meta, settings: &Settings) -> Result<Report, String> {
    let started = Instant::now();
    if !settings.vt && !settings.x264 {
        return Err("no encoder selected".into());
    }
    if cfg!(not(feature = "x264")) && settings.x264 {
        return Err("this build has no x264 (built without the `x264` feature)".into());
    }
    if meta.width % 2 != 0 || meta.height % 2 != 0 {
        return Err(format!(
            "{} video's width and height must be even, and {}x{} isn't: make the composition {}x{}",
            match settings.codec {
                Codec::H264 => "an H.264",
                Codec::Hevc | Codec::HevcAlpha => "an HEVC",
                Codec::ProRes422 | Codec::ProRes4444 => "a ProRes",
            },
            meta.width,
            meta.height,
            meta.width + meta.width % 2,
            meta.height + meta.height % 2
        ));
    }
    let frames = meta.frames;
    if frames == 0 {
        return Err("the composition has no frames".into());
    }
    let (w, h, fps) = (meta.width, meta.height, meta.fps);
    let chunk = settings.chunk.max(1);
    let n_chunks = frames.div_ceil(chunk) as usize;
    let gpu = Gpu::new()?;
    if settings.codec != Codec::H264 && (settings.x264 || !settings.vt) {
        return Err(format!("{:?} is the hardware encoder's alone", settings.codec));
    }
    let mp4 = Arc::new(Mutex::new(Writer::create(&settings.out, settings.container, w, h, meta.rate(), n_chunks)?));
    let placements = [Arc::new(Mutex::new(Vec::<Placement>::new())), Arc::new(Mutex::new(Vec::<Placement>::new()))];
    let failure: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
    let cues: Arc<Mutex<Vec<Cue>>> = Arc::default();
    let fail = {
        let failure = failure.clone();
        move |e: String| {
            failure.lock().unwrap().get_or_insert(e);
        }
    };
    // Free encoder slots, named by lane, in the order they free up.
    let (ready_tx, ready_rx) = channel::<usize>();

    // Drawing threads, each building its own state; the dispatcher waits
    // for all of them before timing the frames.
    let (work_tx, work_rx) = channel::<Work>();
    let work_rx = Arc::new(Mutex::new(work_rx));
    let (setup_tx, setup_rx) = channel::<Result<(), String>>();

    // VideoToolbox: each frame it returns frees a slot.
    let session = if settings.vt {
        let s = Session::new(&VtSettings { codec: settings.codec, iso: settings.container == Container::Mp4, width: w, height: h, rate: meta.rate(), bitrate: settings.vt_bitrate, keyframe_interval: chunk as i32 })?;
        Some(Arc::new(s))
    } else {
        None
    };
    let mut vt_collector = Collector::new(placements[VT].clone(), mp4.clone(), None);
    vt_collector.encoded = settings.progress.clone();
    let vt_collector = Arc::new(Mutex::new(vt_collector));
    let (vt_tx, vt_thread) = match &session {
        Some(s) => {
            let collector = vt_collector.clone();
            let tx = ready_tx.clone();
            s.set_sink(move |f| {
                collector.lock().unwrap().push(f.index, f.data, f.sync, f.description)?;
                let _ = tx.send(VT);
                Ok(())
            });
            for _ in 0..VT_DEPTH {
                ready_tx.send(VT).unwrap();
            }
            let (tx, th) = spawn_vt(gpu.clone(), s.clone());
            (Some(tx), Some(th))
        }
        None => (None, None),
    };

    // x264: frames read back, encoded in process; a slot frees once x264
    // has taken the frame.
    let bytes = Output::i420_bytes(w, h);
    let slots = ring(&gpu.device, X264_SLOTS, bytes);
    let (free_tx, free_rx) = channel::<usize>();
    #[cfg(feature = "x264")]
    let (x_tx, x_thread) = if settings.x264 {
        let mut encoder = super::x264::Encoder::new(w, h, Output::i420_stride(w), meta.rate(), &settings.preset, settings.crf, settings.x264_threads)?;
        let (sps, pps) = encoder.parameter_sets()?;
        let mut collector = Collector::new(placements[X264].clone(), mp4.clone(), Some(Description::Avc(sps, pps)));
        collector.encoded = settings.progress.clone();
        for slot in 0..X264_SLOTS {
            free_tx.send(slot).unwrap();
            ready_tx.send(X264).unwrap();
        }
        let (tx, rx) = channel::<XJob>();
        let (device, slots, ready, free_tx) = (gpu.device.clone(), slots.clone(), ready_tx.clone(), free_tx.clone());
        let th = std::thread::spawn(move || -> Result<usize, String> {
            interactive();
            let mut pending = BTreeMap::new();
            let mut next = 0i64;
            for job in rx {
                pending.insert(job.pts, job);
                while let Some(job) = pending.remove(&next) {
                    next += 1;
                    device.poll(wgpu::PollType::Wait { submission_index: Some(job.index), timeout: None }).map_err(|e| e.to_string())?;
                    let buffer = &slots[job.slot];
                    map(&device, buffer)?;
                    {
                        let data = buffer.slice(..).get_mapped_range().map_err(|e| format!("mapped range: {e}"))?;
                        if let Some(p) = encoder.encode(Some(&data), job.pts, job.keyframe)? {
                            collector.push(p.pts, p.data, p.keyframe, None)?;
                        }
                    }
                    buffer.unmap();
                    if free_tx.send(job.slot).is_err() || ready.send(X264).is_err() {
                        return Err("the dispatcher went away".into());
                    }
                }
            }
            while encoder.delayed() > 0 {
                if let Some(p) = encoder.encode(None, 0, false)? {
                    collector.push(p.pts, p.data, p.keyframe, None)?;
                }
            }
            if collector.incomplete() > 0 {
                return Err(format!("x264 left {} chunks incomplete", collector.incomplete()));
            }
            Ok(collector.chunks_written)
        });
        (Some(tx), Some(th))
    } else {
        (None, None)
    };
    #[cfg(not(feature = "x264"))]
    let (x_tx, x_thread): (Option<std::sync::mpsc::Sender<XJob>>, Option<std::thread::JoinHandle<Result<usize, String>>>) = (None, None);
    drop(ready_tx);

    let handles: Vec<_> = (0..settings.workers.max(1))
        .map(|_| {
            let (work_rx, fail, setup_tx, cues) = (work_rx.clone(), fail.clone(), setup_tx.clone(), cues.clone());
            let (vt_tx, x_tx, session, slots) = (vt_tx.clone(), x_tx.clone(), session.clone(), slots.clone());
            let codec = settings.codec;
            let (gpu, script, meta) = (gpu.clone(), script.clone(), meta.clone());
            std::thread::spawn(move || {
                interactive();
                let mut d = match Drawer::new(gpu, &script, &meta) {
                    Ok(mut d) => {
                        d.cues = Some(cues.clone());
                        let _ = setup_tx.send(Ok(()));
                        d
                    }
                    Err(e) => {
                        let _ = setup_tx.send(Err(e));
                        return;
                    }
                };
                drop(setup_tx);
                let result = (|| -> Result<(), String> {
                    // Frame `work`, drawn, put where its encoder reads it (a
                    // pixel buffer, the one given or a new one; an x264 slot).
                    let convert = |d: &mut Drawer, work: &Work, buffer: Option<usize>| -> Result<(wgpu::SubmissionIndex, usize), String> {
                        let mut enc = d.painter.gpu.device.create_command_encoder(&Default::default());
                        match work {
                            Work::Vt { .. } => {
                                let session = session.as_ref().ok_or("no hardware encoder")?;
                                let buffer = match buffer {
                                    Some(b) => b as ffi::CVPixelBufferRef,
                                    None => session.pixel_buffer()?,
                                };
                                let id = match d.planes(buffer, meta.width, meta.height) {
                                    Ok(id) => id,
                                    Err(e) => {
                                        unsafe { ffi::CFRelease(buffer as ffi::CFTypeRef) };
                                        return Err(e);
                                    }
                                };
                                match &d.planes[&id] {
                                    Target::Nv12(y, uv) => d.output.nv12(&mut enc, y, uv),
                                    Target::Bgra(bgra) => d.output.bgra(&mut enc, bgra, codec.premultiplied()),
                                }
                                Ok((d.painter.gpu.queue.submit([enc.finish()]), buffer as usize))
                            }
                            Work::X264 { slot, .. } => {
                                d.output.i420(&mut enc);
                                enc.copy_buffer_to_buffer(&d.output.i420_buffer, 0, &slots[*slot], 0, bytes);
                                Ok((d.painter.gpu.queue.submit([enc.finish()]), 0))
                            }
                        }
                    };
                    // Sends a frame to its encoder once Vello is seen to have
                    // had room for it; one that hadn't is drawn again first.
                    let send = |d: &mut Drawer, held: Held| -> Result<(), String> {
                        let Held { work, nodes, mut index, buffer } = held;
                        if !d.painter.verified()? {
                            d.paint(work.frame(), meta.fps, &nodes, true)?;
                            index = convert(d, &work, Some(buffer))?.0;
                        }
                        match work {
                            Work::Vt { pts, keyframe, .. } => {
                                if vt_tx.as_ref().ok_or("no hardware encoder")?.send(VtJob { index, buffer, pts, keyframe }).is_err() {
                                    return Err("the hardware encoder thread stopped".into());
                                }
                            }
                            Work::X264 { pts, keyframe, slot, .. } => {
                                if x_tx.as_ref().ok_or("no x264")?.send(XJob { index, slot, pts, keyframe }).is_err() {
                                    return Err("the x264 thread stopped".into());
                                }
                            }
                        }
                        Ok(())
                    };
                    // The frame drawn last is held while the next is run and
                    // laid out (the GPU draws it meanwhile), then checked and
                    // sent. Waiting for the GPU after each frame instead cost
                    // Dense a fifth of its speed.
                    let mut held: Option<Held> = None;
                    loop {
                        let next = if held.is_none() {
                            work_rx.lock().unwrap().recv().ok()
                        } else {
                            // A thread that holds the queue is waiting for
                            // work, so there is none for this one either.
                            // Waiting for the lock with a frame held waited
                            // for ever: the encoders take frames in order,
                            // and work comes only as they take them.
                            let polled = match work_rx.try_lock() {
                                Ok(rx) => rx.try_recv(),
                                Err(TryLockError::WouldBlock) => Err(TryRecvError::Empty),
                                Err(TryLockError::Poisoned(e)) => panic!("{e}"),
                            };
                            match polled {
                                Ok(w) => Some(w),
                                Err(TryRecvError::Disconnected) => None,
                                Err(TryRecvError::Empty) => {
                                    // No frame is held while waiting for work:
                                    // the encoders take them in order.
                                    send(&mut d, held.take().expect("held"))?;
                                    work_rx.lock().unwrap().recv().ok()
                                }
                            }
                        };
                        let lowered = match next {
                            Some(work) => {
                                let nodes = d.lower(work.frame())?;
                                Some((work, nodes))
                            }
                            None => None,
                        };
                        if let Some(h) = held.take() {
                            send(&mut d, h)?;
                        }
                        let Some((work, nodes)) = lowered else { return Ok(()) };
                        d.paint(work.frame(), meta.fps, &nodes, false)?;
                        let (index, buffer) = convert(&mut d, &work, None)?;
                        held = Some(Held { work, nodes, index, buffer });
                    }
                })();
                if let Err(e) = result {
                    fail(e);
                }
            })
        })
        .collect();
    drop(setup_tx);
    drop(vt_tx);
    drop(x_tx);
    for r in setup_rx.iter().take(handles.len()) {
        r?;
    }
    let setup = started.elapsed().as_secs_f64();
    let started = Instant::now();

    // Dispatch: whichever encoder frees a slot gets the next frame of its chunk.
    let mut lanes = [Lane::default(), Lane::default()];
    let mut queue: VecDeque<usize> = (0..n_chunks).collect();
    let mut left = frames;
    let mut result = Ok(());
    while left > 0 {
        if let Some(e) = failure.lock().unwrap().clone() {
            result = Err(e);
            break;
        }
        let lane_id = match ready_rx.recv_timeout(Duration::from_secs(10)) {
            Ok(id) => id,
            Err(_) => {
                result = Err(failure.lock().unwrap().clone().unwrap_or("no encoder took a frame in 10 s".into()));
                break;
            }
        };
        let lane = &mut lanes[lane_id];
        if lane.next >= lane.end {
            let Some(c) = queue.pop_front() else { continue };
            lane.next = c as u64 * chunk;
            lane.end = (lane.next + chunk).min(frames);
            lane.chunks.push(c);
            placements[lane_id].lock().unwrap().push(Placement { chunk: c, start: lane.next, len: lane.end - lane.next, local: lane.local });
        }
        let frame = lane.next;
        let keyframe = frame % chunk == 0;
        let pts = lane.local;
        lane.next += 1;
        lane.local += 1;
        left -= 1;
        let work = if lane_id == VT {
            Work::Vt { frame, pts, keyframe }
        } else {
            let Ok(slot) = free_rx.recv() else {
                result = Err("the x264 thread stopped".into());
                break;
            };
            Work::X264 { frame, pts, keyframe, slot }
        };
        if work_tx.send(work).is_err() {
            result = Err("the drawing threads stopped".into());
            break;
        }
    }
    drop(work_tx);
    for h in handles {
        h.join().map_err(|_| "a drawing thread panicked")?;
    }
    let vt_result = vt_thread.map(|t| t.join().map_err(|_| "the hardware encoder thread panicked"));
    let x_result = x_thread.map(|t| t.join().map_err(|_| "the x264 thread panicked"));
    let vt_frames = match session {
        Some(s) => Some(Arc::try_unwrap(s).map_err(|_| "the hardware encoder is still shared")?.finish()),
        None => None,
    };
    if let Some(e) = failure.lock().unwrap().clone() {
        return Err(e);
    }
    result?;
    if let Some(r) = vt_result {
        r??;
    }
    let x264_chunks = match x_result {
        Some(r) => r??,
        None => 0,
    };
    if let Some(n) = vt_frames {
        let n = n?;
        if n != lanes[VT].local as u64 {
            return Err(format!("the hardware encoder returned {n} frames of {}", lanes[VT].local));
        }
    }
    let vt_chunks = vt_collector.lock().unwrap().chunks_written;
    drop(vt_collector);
    if vt_chunks != lanes[VT].chunks.len() || x264_chunks != lanes[X264].chunks.len() {
        return Err(format!(
            "chunks written: hardware {vt_chunks} of {}, x264 {x264_chunks} of {}",
            lanes[VT].chunks.len(),
            lanes[X264].chunks.len()
        ));
    }
    let mut writer = Arc::try_unwrap(mp4).map_err(|_| "the MP4 is still shared")?.into_inner().unwrap();
    let mut cues = std::mem::take(&mut *cues.lock().unwrap());
    if let Some(samples) = super::audio::mix(&mut cues, frames, fps)? {
        let aac = super::aac::encode(&samples, 192_000)?;
        writer.add_audio(&aac)?;
    }
    let (size, _) = writer.finish()?;
    Ok(Report {
        frames,
        seconds: started.elapsed().as_secs_f64(),
        setup,
        vt_frames: lanes[VT].local as u64,
        x264_frames: lanes[X264].local as u64,
        bytes: size,
    })
}

/// Every frame as a PNG in `dir`, named by its number (`0000.png` on, as
/// many digits as the last needs), with the finish applied; drawn by
/// `workers` threads in any order, and written by others.
pub fn frames(script: &Script, meta: &Meta, dir: &Path, workers: usize, progress: Arc<std::sync::atomic::AtomicU64>) -> Result<Report, String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    if meta.frames == 0 {
        return Err("the composition has no frames".into());
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let digits = (meta.frames - 1).to_string().len().max(4);
    let bytes = Arc::new(AtomicU64::new(0));
    let (written, dir2, size) = (bytes.clone(), dir.to_path_buf(), (meta.width, meta.height));
    let wanted: Vec<u64> = (0..meta.frames).collect();
    let (setup, seconds) = each_frame(script, meta, workers, &wanted, move |k, rgba| {
        written.fetch_add(png(&dir2.join(format!("{k:0digits$}.png")), size.0, size.1, &rgba)?, Ordering::Relaxed);
        progress.fetch_add(1, Ordering::Relaxed);
        Ok(())
    })?;
    Ok(Report { frames: meta.frames, seconds, setup, vt_frames: 0, x264_frames: 0, bytes: bytes.load(Ordering::Relaxed) })
}

/// The frames a GIF shows: GIF counts time in hundredths of a second and
/// browsers draw nothing faster than 50 frames a second, so above that
/// every second frame (or third…) is taken. Each frame's number, and how
/// long it is shown, in hundredths.
pub fn gif_frames(frames: u64, fps: f64) -> Vec<(u64, u16)> {
    let step = (fps / 50.0).ceil().max(1.0) as u64;
    let at = |k: u64| ((k * step) as f64 * 100.0 / fps).round() as u64;
    (0..frames.div_ceil(step)).map(|k| (k * step, (at(k + 1) - at(k)).max(2) as u16)).collect()
}

/// The video as an animated GIF at `path`, looping: each frame made 256
/// colors of its own (NeuQuant), its transparency all or nothing (pixels
/// less than half covered are transparent) where the frame is drawn on
/// nothing. No sound.
pub fn gif(script: &Script, meta: &Meta, path: &Path, workers: usize, progress: Arc<std::sync::atomic::AtomicU64>) -> Result<Report, String> {
    use std::sync::atomic::Ordering;
    if meta.width > u16::MAX as u32 || meta.height > u16::MAX as u32 {
        return Err(format!("a GIF is at most {0}x{0}", u16::MAX));
    }
    let shown = gif_frames(meta.frames, meta.fps);
    if shown.is_empty() {
        return Err("the composition has no frames".into());
    }
    let (w, h) = (meta.width as u16, meta.height as u16);
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut encoder = gif::Encoder::new(std::io::BufWriter::new(file), w, h, &[]).map_err(|e| format!("{}: {e}", path.display()))?;
    encoder.set_repeat(gif::Repeat::Infinite).map_err(|e| format!("{}: {e}", path.display()))?;
    // Frames are made in any order and written in theirs.
    let (tx, rx) = channel::<(usize, gif::Frame<'static>)>();
    let (out, total) = (path.to_path_buf(), shown.len());
    let writer = std::thread::spawn(move || -> Result<u64, String> {
        let mut waiting = BTreeMap::new();
        let mut next = 0;
        for (k, frame) in rx {
            waiting.insert(k, frame);
            while let Some(frame) = waiting.remove(&next) {
                encoder.write_frame(&frame).map_err(|e| format!("{}: {e}", out.display()))?;
                progress.fetch_add(1, Ordering::Relaxed);
                next += 1;
            }
        }
        if next != total {
            return Err(format!("{}: {next} of {total} frames written", out.display()));
        }
        let mut file = encoder.into_inner().map_err(|e| format!("{}: {e}", out.display()))?;
        use std::io::{Seek, Write};
        file.flush().map_err(|e| format!("{}: {e}", out.display()))?;
        file.stream_position().map_err(|e| format!("{}: {e}", out.display()))
    });
    let wanted: Vec<u64> = shown.iter().map(|(f, _)| *f).collect();
    let delays: Vec<u16> = shown.iter().map(|(_, d)| *d).collect();
    let transparent = meta.transparent;
    let tx = Mutex::new(tx);
    let drawn = each_frame(script, meta, workers, &wanted, move |k, mut rgba| {
        if transparent {
            for a in rgba.iter_mut().skip(3).step_by(4) {
                if *a < 128 {
                    *a = 0;
                }
            }
        }
        let mut frame = gif::Frame::from_rgba_speed(w, h, &mut rgba, 10);
        frame.delay = delays[k];
        // Each frame is whole: what a transparent one doesn't cover is
        // cleared, not left from the frame before.
        frame.dispose = if transparent { gif::DisposalMethod::Background } else { gif::DisposalMethod::Keep };
        tx.lock().unwrap().send((k, frame)).map_err(|_| "the GIF writer stopped".to_string())
    });
    let bytes = writer.join().map_err(|_| "the GIF writer panicked")?;
    let (setup, seconds) = drawn?;
    Ok(Report { frames: total as u64, seconds, setup, vt_frames: 0, x264_frames: 0, bytes: bytes? })
}

/// Draws the frames `wanted` lists on `workers` threads, in any order, and
/// hands each (its place in the list, its RGBA rows, finished) to `take`,
/// on a thread for each core. The time setting up, and the time from when
/// every drawing thread was ready.
fn each_frame(script: &Script, meta: &Meta, workers: usize, wanted: &[u64], take: impl Fn(usize, Vec<u8>) -> Result<(), String> + Send + Sync + 'static) -> Result<(f64, f64), String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    let started = Instant::now();
    let gpu = Gpu::new()?;
    let workers = workers.max(1);
    let wanted = Arc::new(wanted.to_vec());
    let next = Arc::new(AtomicUsize::new(0));
    let failure: Arc<Mutex<Option<String>>> = Arc::default();
    // What is done with a frame (PNG: 35 ms at 1080p) takes longer than
    // drawing it: a thread for each core, a frame or two waiting for each.
    let takers = std::thread::available_parallelism().map_or(4, |n| n.get());
    let (tx, rx) = sync_channel::<(usize, Vec<u8>)>(takers * 2);
    let rx = Arc::new(Mutex::new(rx));
    let take = Arc::new(take);
    let taking: Vec<_> = (0..takers)
        .map(|_| {
            let (rx, failure, take) = (rx.clone(), failure.clone(), take.clone());
            std::thread::spawn(move || {
                loop {
                    let next = rx.lock().unwrap().recv();
                    let Ok((k, rgba)) = next else { return };
                    if let Err(e) = take(k, rgba) {
                        failure.lock().unwrap().get_or_insert(e);
                    }
                }
            })
        })
        .collect();
    // Drawing starts when every thread is ready, so the time is the frames'.
    let go = Arc::new(std::sync::Barrier::new(workers + 1));
    let (setup_tx, setup_rx) = channel::<Result<(), String>>();
    let drawing: Vec<_> = (0..workers)
        .map(|_| {
            let (gpu, script, meta, wanted, next, failure, go, setup_tx, tx) = (gpu.clone(), script.clone(), meta.clone(), wanted.clone(), next.clone(), failure.clone(), go.clone(), setup_tx.clone(), tx.clone());
            std::thread::spawn(move || {
                interactive();
                let made = Drawer::new(gpu.clone(), &script, &meta);
                let _ = setup_tx.send(made.as_ref().map(|_| ()).map_err(|e| e.clone()));
                go.wait();
                let Ok(mut d) = made else { return };
                let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("frames"),
                    size: d.output.rgba_buffer.size(),
                    usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                    mapped_at_creation: false,
                });
                let result = (|| -> Result<(), String> {
                    loop {
                        let k = next.fetch_add(1, Ordering::Relaxed);
                        if k >= wanted.len() || failure.lock().unwrap().is_some() {
                            return Ok(());
                        }
                        d.draw(wanted[k], meta.fps)?;
                        let mut enc = gpu.device.create_command_encoder(&Default::default());
                        d.output.rgba(&mut enc);
                        enc.copy_buffer_to_buffer(&d.output.rgba_buffer, 0, &readback, 0, readback.size());
                        gpu.wait(gpu.queue.submit([enc.finish()]))?;
                        map(&gpu.device, &readback)?;
                        let rgba = readback.slice(..).get_mapped_range().map_err(|e| format!("mapped range: {e}"))?.to_vec();
                        readback.unmap();
                        if tx.send((k, rgba)).is_err() {
                            return Err("the threads taking the frames stopped".into());
                        }
                    }
                })();
                if let Err(e) = result {
                    failure.lock().unwrap().get_or_insert(e);
                }
            })
        })
        .collect();
    drop((setup_tx, tx));
    let ready: Vec<_> = setup_rx.iter().take(workers).collect();
    go.wait();
    let setup = started.elapsed().as_secs_f64();
    let started = Instant::now();
    for h in drawing {
        h.join().map_err(|_| "a drawing thread panicked")?;
    }
    for h in taking {
        h.join().map_err(|_| "a thread taking the frames panicked")?;
    }
    for r in ready {
        r?;
    }
    if let Some(e) = failure.lock().unwrap().take() {
        return Err(e);
    }
    Ok((setup, started.elapsed().as_secs_f64()))
}

/// RGBA rows as a PNG at `path`; the file's size.
pub fn png(path: &Path, width: u32, height: u32, rgba: &[u8]) -> Result<u64, String> {
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut out = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(&mut out, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    // A 1080p frame in a sixth of the time of the default level (6), a
    // quarter larger.
    encoder.set_deflate_compression(png::DeflateCompression::Level(2));
    let at = |e: png::EncodingError| format!("{}: {e}", path.display());
    let mut w = encoder.write_header().map_err(at)?;
    w.write_image_data(rgba).map_err(at)?;
    w.finish().map_err(at)?;
    use std::io::{Seek, Write};
    out.flush().map_err(|e| format!("{}: {e}", path.display()))?;
    out.stream_position().map_err(|e| format!("{}: {e}", path.display()))
}

/// Frame `index` with the finish applied, as RGBA bytes: the picture
/// itself, not a video frame's (no chroma shared between pixels).
pub fn still(script: &Script, meta: &Meta, index: u64, instance: Option<Instance>) -> Result<Vec<u8>, String> {
    let gpu = Gpu::new()?;
    let mut d = match instance {
        Some(i) => Drawer::with(gpu.clone(), script, meta, i)?,
        None => Drawer::new(gpu.clone(), script, meta)?,
    };
    d.draw(index, meta.fps)?;
    let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("still"),
        size: d.output.rgba_buffer.size(),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut enc = gpu.device.create_command_encoder(&Default::default());
    d.output.rgba(&mut enc);
    enc.copy_buffer_to_buffer(&d.output.rgba_buffer, 0, &readback, 0, readback.size());
    gpu.wait(gpu.queue.submit([enc.finish()]))?;
    map(&gpu.device, &readback)?;
    let data = readback.slice(..).get_mapped_range().map_err(|e| format!("mapped range: {e}"))?;
    Ok(data.to_vec())
}

/// Frames one at a time, in any order, for looking at: as a still has
/// them (finish applied), read back as RGBA.
pub struct Preview {
    drawer: Drawer,
    readback: wgpu::Buffer,
    pub meta: Meta,
}

impl Preview {
    /// On `gpu`, with `instance` if there is one (any composition picked
    /// on it before: this one is picked again).
    pub fn new(gpu: &Gpu, script: &Script, meta: &Meta, instance: Option<Instance>) -> Result<Preview, String> {
        let gpu = gpu.clone();
        let drawer = match instance {
            Some(i) => {
                i.meta(meta.id.as_deref(), meta.props.as_deref())?;
                Drawer::with(gpu.clone(), script, meta, i)?
            }
            None => Drawer::new(gpu.clone(), script, meta)?,
        };
        let readback = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("preview"),
            size: drawer.output.rgba_buffer.size(),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        Ok(Preview { drawer, readback, meta: meta.clone() })
    }

    /// Frame `index` as RGBA rows.
    pub fn frame(&mut self, index: u64) -> Result<Vec<u8>, String> {
        self.drawer.draw(index, self.meta.fps)?;
        let gpu = self.drawer.painter.gpu.clone();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.drawer.output.rgba(&mut enc);
        enc.copy_buffer_to_buffer(&self.drawer.output.rgba_buffer, 0, &self.readback, 0, self.readback.size());
        gpu.wait(gpu.queue.submit([enc.finish()]))?;
        map(&gpu.device, &self.readback)?;
        let out = self.readback.slice(..).get_mapped_range().map_err(|e| format!("mapped range: {e}"))?.to_vec();
        self.readback.unmap();
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::still;
    use crate::script::{Instance, Script};

    #[test]
    fn canvas_pixels_are_put_and_read_back() {
        let dir = std::env::temp_dir().join(format!("ngm-test-pixels-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.tsx");
        // Put (a picture made a pixel at a time, half of it see-through),
        // read back (a color drawn, a pixel off the canvas), put again.
        std::fs::write(
            &path,
            r#"import { useEffect, useRef } from "react";
            import { Composition, registerRoot } from "remotion";
            const Video = () => {
              const ref = useRef(null);
              useEffect(() => {
                const ctx = ref.current.getContext("2d");
                ctx.fillStyle = "rgb(200, 100, 50)";
                ctx.fillRect(0, 0, 64, 64);
                const img = ctx.createImageData(16, 16);
                for (let i = 0; i < img.data.length; i += 4) img.data.set([0, 0, 255, i < img.data.length / 2 ? 255 : 0], i);
                ctx.translate(30, 30);
                ctx.putImageData(img, 0, 0);
                const [r, g, b, a] = ctx.getImageData(40, 40, 1, 1).data;
                const off = ctx.getImageData(-1, -1, 1, 1).data;
                const back = new ImageData(new Uint8ClampedArray([r, g, b, a, ...off]), 2);
                ctx.putImageData(back, 40, 0);
              }, []);
              return <canvas ref={ref} width={64} height={64} style={{ position: "absolute", left: 0, top: 0 }} />;
            };
            registerRoot(() => <Composition id="V" component={Video} width={64} height={64} fps={30} durationInFrames={1} />);"#,
        )
        .unwrap();
        let script = Script::load(&path).unwrap();
        let meta = Instance::new(&script).unwrap().meta(None, None).unwrap();
        let rgba = still(&script, &meta, 0, None).unwrap();
        let at = |x: usize, y: usize| -> [u8; 4] { rgba[(y * 64 + x) * 4..][..4].try_into().unwrap() };
        // The transform doesn't move it; its see-through half clears.
        assert_eq!((at(4, 4), at(4, 12), at(20, 4)), ([0, 0, 255, 255], [0, 0, 0, 255], [200, 100, 50, 255]));
        // What was read: the color drawn, and nothing off the canvas.
        assert_eq!((at(40, 0), at(41, 0)), ([200, 100, 50, 255], [0, 0, 0, 255]));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn transparent_videos_keep_their_alpha() {
        let dir = std::env::temp_dir().join(format!("ngm-test-alpha-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.tsx");
        std::fs::write(
            &path,
            r#"import { Composition, registerRoot } from "remotion";
            const Video = () => <div style={{ position: "absolute", left: 0, top: 0, width: 32, height: 64, background: "rgba(255, 160, 0, 0.5)" }} />;
            registerRoot(() => <Composition id="V" component={Video} width={64} height={64} fps={30} durationInFrames={3} />);"#,
        )
        .unwrap();
        let script = Script::load(&path).unwrap();
        let meta = Instance::new(&script).unwrap().meta(None, None).unwrap();
        let at = |rgba: &[u8], x: usize, y: usize| -> [u8; 4] { rgba[(y * 64 + x) * 4..][..4].try_into().unwrap() };
        // Within `by` levels a channel (unpremultiplied, 160 comes back 159).
        let near = |p: [u8; 4], want: [i32; 4], by: i32| p.iter().zip(want).all(|(&a, b)| (a as i32 - b).abs() <= by);
        // On the background (black): opaque.
        let opaque = still(&script, &meta, 0, None).unwrap();
        assert_eq!((at(&opaque, 10, 10), at(&opaque, 50, 10)), ([128, 80, 0, 255], [0, 0, 0, 255]));
        // On nothing: the box's own color, half there; nothing beside it.
        let meta = crate::display::Meta { transparent: true, ..meta };
        let clear = still(&script, &meta, 0, None).unwrap();
        assert!(near(at(&clear, 10, 10), [255, 160, 0, 128], 1) && at(&clear, 50, 10)[3] == 0, "{:?}", at(&clear, 10, 10));
        // PNG frames: one a frame, the same.
        let frames = dir.join("frames");
        super::frames(&script, &meta, &frames, 2, Default::default()).unwrap();
        let mut names: Vec<_> = std::fs::read_dir(&frames).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        names.sort();
        assert_eq!(names, ["0000.png", "0001.png", "0002.png"]);
        let mut reader = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(frames.join("0001.png")).unwrap())).read_info().unwrap();
        let mut png = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut png).unwrap();
        assert_eq!((at(&png, 10, 10), at(&png, 50, 10)), (at(&clear, 10, 10), at(&clear, 50, 10)));
        // ProRes 4444 in a .mov, read back as AVFoundation reads it.
        let mov = dir.join("v.mov");
        let settings = super::Settings {
            out: mov.clone(),
            codec: super::Codec::ProRes4444,
            container: super::Container::Mov,
            workers: 1,
            vt: true,
            x264: false,
            chunk: 60,
            vt_bitrate: 0,
            preset: String::new(),
            crf: 0.0,
            x264_threads: None,
            progress: Default::default(),
        };
        super::render(&script, &meta, &settings).unwrap();
        let mut video = crate::media::VideoReader::open(&mov, crate::media::Decode::Browser).unwrap();
        let frame = video.frame_at(1.0 / 30.0).unwrap();
        let (inside, beside) = (at(&frame.rgba, 10, 10), at(&frame.rgba, 50, 10));
        assert!(near(inside, [255, 160, 0, 128], 2) && beside[3] == 0, "{inside:?} {beside:?}");
        // HEVC with alpha, premultiplied in the file, straight when read.
        let mp4 = dir.join("v.mp4");
        let settings = super::Settings { out: mp4.clone(), codec: super::Codec::HevcAlpha, container: super::Container::Mp4, ..settings };
        super::render(&script, &meta, &settings).unwrap();
        let mut video = crate::media::VideoReader::open(&mp4, crate::media::Decode::Browser).unwrap();
        let frame = video.frame_at(1.0 / 30.0).unwrap();
        let (inside, beside) = (at(&frame.rgba, 10, 10), at(&frame.rgba, 50, 10));
        assert!(near(inside, [255, 160, 0, 128], 3) && beside[3] == 0, "{inside:?} {beside:?}");
        // A GIF: its frames a whole number of hundredths, every other one
        // above 50 a second.
        assert_eq!(super::gif_frames(4, 30.0), [(0, 3), (1, 4), (2, 3), (3, 3)]);
        assert_eq!(super::gif_frames(5, 60.0), [(0, 3), (2, 4), (4, 3)]);
    }

    /// Chromium's dither (measured from Remotion's render): (2m - 63) / 128
    /// of a level, m from the pixel's column and its row in its band.
    fn dither(x: u32, row: u32) -> f64 {
        let m = 16 * (x & 1) + 4 * ((x >> 1) & 1) + ((x >> 2) & 1) + 32 * (row & 1) + 8 * ((row >> 1) & 1) + 2 * ((row >> 2) & 1);
        (2.0 * m as f64 - 63.0) / 128.0
    }

    #[test]
    fn gradients_are_dithered_as_chromiums() {
        let dir = std::env::temp_dir().join(format!("ngm-test-dither-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.tsx");
        std::fs::write(
            &path,
            r#"import { useEffect, useRef } from "react";
            import { Composition, registerRoot } from "remotion";
            const Video = () => {
              const ref = useRef(null);
              useEffect(() => {
                const ctx = ref.current.getContext("2d");
                const g = ctx.createLinearGradient(0, 0, 64, 0);
                g.addColorStop(0, "rgb(100, 100, 100)");
                g.addColorStop(1, "rgb(101, 101, 101)");
                ctx.fillStyle = g;
                ctx.fillRect(0, 0, 64, 64);
              }, []);
              return <div style={{ position: "absolute", inset: 0, background: "linear-gradient(rgb(100, 100, 100), rgb(101, 101, 101))" }}>
                <canvas ref={ref} width={64} height={64} style={{ position: "absolute", left: 13, top: 21 }} />
              </div>;
            };
            registerRoot(() => <Composition id="V" component={Video} width={96} height={600} fps={30} durationInFrames={1} />);"#,
        )
        .unwrap();
        let script = Script::load(&path).unwrap();
        let meta = crate::display::Meta { exact: true, ..Instance::new(&script).unwrap().meta(None, None).unwrap() };
        let rgba = still(&script, &meta, 0, None).unwrap();
        let at = |x: u32, y: u32| rgba[((y * 96 + x) * 4) as usize];
        let level = |v: f64| (v + 0.5).floor() as u8;
        let mut wrong = Vec::new();
        for y in 0..600 {
            // The page: in Chromium's raster tiles, 256 rows tall at this
            // height, overlapping by a pixel above and below.
            let row = if y == 0 { 0 } else { y - (y - 1) / 254 * 254 };
            for x in 0..96 {
                let canvas = (13..77).contains(&x) && (21..85).contains(&y);
                let want = if canvas {
                    // A canvas: from its bitmap's corner, in one band.
                    level(100.0 + (x - 13) as f64 / 64.0 + 0.5 / 64.0 + dither(x - 13, y - 21))
                } else {
                    level(100.0 + (y as f64 + 0.5) / 600.0 + dither(x, row))
                };
                if at(x, y) != want {
                    wrong.push((x, y, at(x, y), want));
                }
            }
        }
        assert!(wrong.is_empty(), "{} pixels differ, as (x, y, drawn, Chromium's): {:?}", wrong.len(), &wrong[..wrong.len().min(10)]);
    }

    #[test]
    fn layers_are_rounded_and_dithered_as_chromiums() {
        let dir = std::env::temp_dir().join(format!("ngm-test-layers-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("index.tsx");
        std::fs::write(
            &path,
            r#"import { Composition, registerRoot } from "remotion";
            const box = { position: "absolute", top: 37, width: 44, height: 520 };
            const Video = () => <div style={{ position: "absolute", inset: 0, background: "black" }}>
              <div style={{ ...box, left: 2, opacity: 0.5, background: "linear-gradient(to right, rgb(200, 200, 200), rgb(202, 202, 202))" }}>
                <div style={{ width: 10, height: 300, background: "rgb(10, 20, 30)" }} />
              </div>
              <div style={{ ...box, left: 50, filter: "contrast(1.5)", background: "linear-gradient(to right, rgb(100, 100, 100), rgb(101, 101, 101))" }} />
            </div>;
            registerRoot(() => <Composition id="V" component={Video} width={96} height={600} fps={30} durationInFrames={1} />);"#,
        )
        .unwrap();
        let script = Script::load(&path).unwrap();
        let meta = crate::display::Meta { exact: true, ..Instance::new(&script).unwrap().meta(None, None).unwrap() };
        let rgba = still(&script, &meta, 0, None).unwrap();
        let at = |x: u32, y: u32| rgba[((y * 96 + x) * 4) as usize];
        let level = |v: f64| (v + 0.5).floor();
        let mut wrong = Vec::new();
        for y in 37..557 {
            // The raster tile's first row (256 rows, a pixel of overlap).
            let top = if y == 0 { 0 } else { (y - 1) / 254 * 254 };
            for x in 0..96 {
                let want = if (2..46).contains(&x) {
                    if x < 12 && y < 337 {
                        continue;
                    }
                    let v = 200.0 + 2.0 * (x as f64 - 2.0 + 0.5) / 44.0;
                    if top < 337 {
                        // The tile plays both draws: a layer, dithered from
                        // its corner (or the tile's), held in 8 bits, faded.
                        level(0.5 * level(v + dither(x - 2, y - top.max(37))))
                    } else {
                        // Only the background: faded as it is drawn.
                        level(0.5 * v + dither(x, y - top))
                    }
                } else if (50..94).contains(&x) {
                    // A filter's layer: from a pixel out, held in 8 bits,
                    // filtered and held again.
                    let v = 100.0 + (x as f64 - 50.0 + 0.5) / 44.0;
                    let held = level(v + dither(x - 49, y - (top.max(37) - 1)));
                    level(((held / 255.0 - 0.5) * 1.5 + 0.5) * 255.0)
                } else {
                    continue;
                };
                if at(x, y) as f64 != want {
                    wrong.push((x, y, at(x, y), want));
                }
            }
        }
        assert!(wrong.is_empty(), "{} pixels differ, as (x, y, drawn, Chromium's): {:?}", wrong.len(), &wrong[..wrong.len().min(10)]);
    }
}
