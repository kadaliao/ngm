//! A small MP4 (or QuickTime) writer for one video track built from chunks
//! of the timeline that arrive in any order and may come from different
//! encoders, and a soundtrack.
//!
//! Each timeline chunk becomes one MP4 chunk: its samples are written to
//! `mdat` as soon as the chunk is complete, and the chunk offsets in `moov`
//! put them back in timeline order. Chunks whose parameter sets differ (VT's
//! and x264's) get their own `avc1` sample description, so every chunk is
//! described by its own SPS/PPS rather than relying on in-band ones.

use std::collections::HashMap;
use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The NAL units of 4-byte length-prefixed data.
pub fn nal_units(data: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut at = 0usize;
    std::iter::from_fn(move || {
        if at + 4 > data.len() {
            return None;
        }
        let n = u32::from_be_bytes(data[at..at + 4].try_into().unwrap()) as usize;
        let start = at + 4;
        let end = (start + n).min(data.len());
        at = end;
        Some(&data[start..end])
    })
}

/// How a chunk's samples are described.
#[derive(Clone, PartialEq, Debug)]
pub enum Description {
    /// H.264: an `avc1` entry made from its SPS and PPS.
    Avc(Vec<u8>, Vec<u8>),
    /// A whole sample description entry, as CoreMedia writes it (ProRes).
    Entry(Vec<u8>),
}

/// The file the writer makes.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Container {
    Mp4,
    /// QuickTime (`.mov`).
    Mov,
}

pub struct Sample {
    /// Length-prefixed NAL units, without parameter sets.
    pub data: Vec<u8>,
    /// Presentation time, in frames from the start of the movie.
    pub pts: i64,
    pub sync: bool,
}

struct Chunk {
    offset: u64,
    description: usize,
    /// In decode order.
    sizes: Vec<u32>,
    pts: Vec<i64>,
    sync: Vec<bool>,
}

pub struct Writer {
    file: BufWriter<File>,
    pos: u64,
    mdat_start: u64,
    width: u32,
    height: u32,
    /// Frames a second as a ratio: the track's time scale is the first,
    /// a frame lasts the second.
    rate: (u32, u32),
    chunks: Vec<Option<Chunk>>,
    descriptions: Vec<Description>,
    audio: Option<Audio>,
    container: Container,
}

/// The soundtrack: AAC packets in one chunk.
struct Audio {
    offset: u64,
    sizes: Vec<u32>,
    priming: u32,
    frames: u64,
    config: Vec<u8>,
    bitrate: u32,
}

impl Writer {
    pub fn create(path: &Path, container: Container, width: u32, height: u32, rate: (u32, u32), chunks: usize) -> Result<Writer, String> {
        let file = File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let mut w = Writer {
            file: BufWriter::with_capacity(8 << 20, file),
            pos: 0,
            mdat_start: 0,
            width,
            height,
            rate,
            chunks: (0..chunks).map(|_| None).collect(),
            descriptions: Vec::new(),
            audio: None,
            container,
        };
        let mut ftyp = Vec::new();
        let brands: &[&[u8; 4]] = match container {
            Container::Mp4 => &[b"isom", b"isom", b"iso2", b"avc1", b"mp41"],
            Container::Mov => &[b"qt  ", b"qt  "],
        };
        ftyp.extend_from_slice(brands[0]);
        ftyp.extend_from_slice(&512u32.to_be_bytes());
        for brand in &brands[1..] {
            ftyp.extend_from_slice(*brand);
        }
        w.write(&boxed(b"ftyp", &ftyp))?;
        // mdat with a 64-bit size, filled in by finish.
        w.mdat_start = w.pos;
        let mut header = Vec::new();
        header.extend_from_slice(&1u32.to_be_bytes());
        header.extend_from_slice(b"mdat");
        header.extend_from_slice(&0u64.to_be_bytes());
        w.write(&header)?;
        Ok(w)
    }

    fn write(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.file.write_all(bytes).map_err(|e| e.to_string())?;
        self.pos += bytes.len() as u64;
        Ok(())
    }

    /// Writes timeline chunk `index`, its samples in decode order.
    pub fn add_chunk(&mut self, index: usize, described: &Description, samples: &[Sample]) -> Result<(), String> {
        if self.chunks.get(index).is_none_or(|c| c.is_some()) {
            return Err(format!("chunk {index} is out of range or written twice"));
        }
        let description = match self.descriptions.iter().position(|d| d == described) {
            Some(d) => d,
            None => {
                self.descriptions.push(described.clone());
                self.descriptions.len() - 1
            }
        };
        let offset = self.pos;
        let mut chunk = Chunk { offset, description, sizes: Vec::new(), pts: Vec::new(), sync: Vec::new() };
        for s in samples {
            self.write(&s.data)?;
            chunk.sizes.push(s.data.len() as u32);
            chunk.pts.push(s.pts);
            chunk.sync.push(s.sync);
        }
        self.chunks[index] = Some(chunk);
        Ok(())
    }

    /// Writes the soundtrack's packets; the index lists them as a track.
    pub fn add_audio(&mut self, aac: &super::aac::Encoded) -> Result<(), String> {
        let offset = self.pos;
        let mut sizes = Vec::with_capacity(aac.packets.len());
        for p in &aac.packets {
            self.write(p)?;
            sizes.push(p.len() as u32);
        }
        self.audio = Some(Audio { offset, sizes, priming: aac.priming, frames: aac.frames, config: aac.config.clone(), bitrate: aac.bitrate });
        Ok(())
    }

    /// Writes the index; returns the file's size and the number of sample descriptions.
    pub fn finish(mut self) -> Result<(u64, usize), String> {
        let chunks: Vec<Chunk> = self
            .chunks
            .drain(..)
            .enumerate()
            .map(|(i, c)| c.ok_or(format!("chunk {i} was never written")))
            .collect::<Result<_, _>>()?;
        let mdat_size = self.pos - self.mdat_start;
        let moov = self.moov(&chunks)?;
        self.write(&moov)?;
        self.file.seek(SeekFrom::Start(self.mdat_start + 8)).map_err(|e| e.to_string())?;
        self.file.write_all(&mdat_size.to_be_bytes()).map_err(|e| e.to_string())?;
        self.file.flush().map_err(|e| e.to_string())?;
        Ok((self.pos, self.descriptions.len()))
    }

    fn moov(&self, chunks: &[Chunk]) -> Result<Vec<u8>, String> {
        // Samples in decode order, chunk after chunk; sample k decodes at time k.
        let mut sizes = Vec::new();
        let mut pts = Vec::new();
        let mut sync = Vec::new();
        for c in chunks {
            sizes.extend_from_slice(&c.sizes);
            pts.extend_from_slice(&c.pts);
            sync.extend_from_slice(&c.sync);
        }
        let n = sizes.len() as i64;
        let mut seen = vec![false; n as usize];
        for &p in &pts {
            if p < 0 || p >= n || std::mem::replace(&mut seen[p as usize], true) {
                return Err(format!("presentation time {p} is out of range or repeated"));
            }
        }
        // Shift composition times so none is before its decode time; the edit
        // list hides the shift.
        let shift = pts.iter().enumerate().map(|(k, &p)| k as i64 - p).max().unwrap_or(0).max(0);
        let movie_scale = 1000u64;
        let (scale, tick) = (self.rate.0 as u64, self.rate.1 as u64);
        let duration_ms = (n as u64 * tick * movie_scale).div_ceil(scale);

        let mut stbl = Vec::new();
        let mut stsd = u32be(self.descriptions.len() as u32);
        for d in &self.descriptions {
            match d {
                Description::Avc(sps, pps) => stsd.extend(self.avc1(sps, pps)?),
                Description::Entry(entry) => stsd.extend_from_slice(entry),
            }
        }
        stbl.extend(full(b"stsd", 0, 0, &stsd));
        let mut stts = u32be(1);
        stts.extend(u32be(n as u32));
        stts.extend(u32be(tick as u32));
        stbl.extend(full(b"stts", 0, 0, &stts));
        let offsets: Vec<u32> = pts.iter().enumerate().map(|(k, &p)| ((p + shift - k as i64) as u64 * tick) as u32).collect();
        if offsets.iter().any(|&o| o != 0) {
            let mut runs: Vec<(u32, u32)> = Vec::new();
            for &o in &offsets {
                match runs.last_mut() {
                    Some((count, last)) if *last == o => *count += 1,
                    _ => runs.push((1, o)),
                }
            }
            let mut ctts = u32be(runs.len() as u32);
            for (count, o) in runs {
                ctts.extend(u32be(count));
                ctts.extend(u32be(o));
            }
            stbl.extend(full(b"ctts", 0, 0, &ctts));
        }
        let sync_numbers: Vec<u32> = sync.iter().enumerate().filter(|(_, s)| **s).map(|(k, _)| k as u32 + 1).collect();
        let mut stss = u32be(sync_numbers.len() as u32);
        for k in sync_numbers {
            stss.extend(u32be(k));
        }
        stbl.extend(full(b"stss", 0, 0, &stss));
        let mut runs: Vec<(u32, u32, u32)> = Vec::new();
        for (i, c) in chunks.iter().enumerate() {
            let key = (c.sizes.len() as u32, c.description as u32 + 1);
            if runs.last().is_none_or(|r| (r.1, r.2) != key) {
                runs.push((i as u32 + 1, key.0, key.1));
            }
        }
        let mut stsc = u32be(runs.len() as u32);
        for (first, per_chunk, description) in runs {
            stsc.extend(u32be(first));
            stsc.extend(u32be(per_chunk));
            stsc.extend(u32be(description));
        }
        stbl.extend(full(b"stsc", 0, 0, &stsc));
        let mut stsz = u32be(0);
        stsz.extend(u32be(n as u32));
        for s in &sizes {
            stsz.extend(u32be(*s));
        }
        stbl.extend(full(b"stsz", 0, 0, &stsz));
        let mut co64 = u32be(chunks.len() as u32);
        for c in chunks {
            co64.extend_from_slice(&c.offset.to_be_bytes());
        }
        stbl.extend(full(b"co64", 0, 0, &co64));

        let mut dinf_ref = u32be(1);
        dinf_ref.extend(full(b"url ", 0, 1, &[]));
        let mut minf = full(b"vmhd", 0, 1, &[0; 8]);
        minf.extend(boxed(b"dinf", &full(b"dref", 0, 0, &dinf_ref)));
        minf.extend(boxed(b"stbl", &stbl));

        let mut mdhd = vec![0; 8];
        mdhd.extend(u32be(scale as u32));
        mdhd.extend(u32be((n as u64 * tick) as u32));
        mdhd.extend([0x55, 0xc4, 0, 0]);
        let hdlr = handler(self.container, b"vide", "VideoHandler");
        let mut mdia = full(b"mdhd", 0, 0, &mdhd);
        mdia.extend(full(b"hdlr", 0, 0, &hdlr));
        mdia.extend(boxed(b"minf", &minf));

        let mut elst = u32be(1);
        elst.extend(u32be(duration_ms as u32));
        elst.extend(u32be((shift as u64 * tick) as u32));
        elst.extend(u32be(0x0001_0000));
        let mut tkhd = vec![0; 8];
        tkhd.extend(u32be(1));
        tkhd.extend(u32be(0));
        tkhd.extend(u32be(duration_ms as u32));
        tkhd.extend([0; 16]);
        tkhd.extend(matrix());
        tkhd.extend(u32be(self.width << 16));
        tkhd.extend(u32be(self.height << 16));
        let mut trak = full(b"tkhd", 0, 3, &tkhd);
        trak.extend(boxed(b"edts", &full(b"elst", 0, 0, &elst)));
        trak.extend(boxed(b"mdia", &mdia));

        let audio = self.audio.as_ref().map(|a| sound_track(a, movie_scale, self.container));
        let total_ms = audio.as_ref().map_or(duration_ms, |(_, ms)| duration_ms.max(*ms));
        let mut mvhd = vec![0; 8];
        mvhd.extend(u32be(movie_scale as u32));
        mvhd.extend(u32be(total_ms as u32));
        mvhd.extend(u32be(0x0001_0000));
        mvhd.extend([0x01, 0x00]);
        mvhd.extend([0; 10]);
        mvhd.extend(matrix());
        mvhd.extend([0; 24]);
        mvhd.extend(u32be(if audio.is_some() { 3 } else { 2 }));
        let mut moov = full(b"mvhd", 0, 0, &mvhd);
        moov.extend(boxed(b"trak", &trak));
        if let Some((trak, _)) = audio {
            moov.extend(trak);
        }
        Ok(boxed(b"moov", &moov))
    }

    fn avc1(&self, sps: &[u8], pps: &[u8]) -> Result<Vec<u8>, String> {
        if sps.len() < 4 {
            return Err("SPS too short".into());
        }
        let mut avcc = vec![1, sps[1], sps[2], sps[3], 0xff, 0xe1];
        avcc.extend((sps.len() as u16).to_be_bytes());
        avcc.extend_from_slice(sps);
        avcc.push(1);
        avcc.extend((pps.len() as u16).to_be_bytes());
        avcc.extend_from_slice(pps);
        if matches!(sps[1], 100 | 110 | 122 | 144) {
            // High profiles: 4:2:0, 8-bit, no SPS extensions.
            avcc.extend([0xfc | 1, 0xf8, 0xf8, 0]);
        }
        let mut entry = vec![0; 6];
        entry.extend(1u16.to_be_bytes());
        entry.extend([0; 16]);
        entry.extend((self.width as u16).to_be_bytes());
        entry.extend((self.height as u16).to_be_bytes());
        entry.extend(u32be(0x0048_0000));
        entry.extend(u32be(0x0048_0000));
        entry.extend(u32be(0));
        entry.extend(1u16.to_be_bytes());
        entry.extend([0; 32]);
        entry.extend(0x18u16.to_be_bytes());
        entry.extend((-1i16).to_be_bytes());
        entry.extend(boxed(b"avcC", &avcc));
        // Rec. 709 primaries, transfer and matrix, limited range.
        let mut colr = b"nclx".to_vec();
        colr.extend([0, 1, 0, 1, 0, 1, 0]);
        entry.extend(boxed(b"colr", &colr));
        let mut pasp = u32be(1);
        pasp.extend(u32be(1));
        entry.extend(boxed(b"pasp", &pasp));
        Ok(boxed(b"avc1", &entry))
    }
}

/// The soundtrack's `trak`, and its length in the movie's time scale.
fn sound_track(a: &Audio, movie_scale: u64, container: Container) -> (Vec<u8>, u64) {
    let rate = crate::media::RATE;
    let n = a.sizes.len() as u32;
    let media_frames = n as u64 * 1024;
    let ms = (a.frames * movie_scale).div_ceil(rate as u64);

    // esds: ES descriptor, decoder config (AAC, audio stream), the AudioSpecificConfig.
    let descriptor = |tag: u8, body: &[u8]| -> Vec<u8> {
        let mut d = vec![tag, body.len() as u8];
        d.extend_from_slice(body);
        d
    };
    let mut config = vec![0x40, (0x05 << 2) | 1, 0, 0x18, 0];
    config.extend(u32be(a.bitrate));
    config.extend(u32be(a.bitrate));
    config.extend(descriptor(0x05, &a.config));
    let mut es = vec![0, 0, 0];
    es.extend(descriptor(0x04, &config));
    es.extend(descriptor(0x06, &[0x02]));
    let esds = full(b"esds", 0, 0, &descriptor(0x03, &es));

    let mut entry = vec![0; 6];
    entry.extend(1u16.to_be_bytes());
    match container {
        Container::Mp4 => {
            entry.extend([0; 8]);
            entry.extend(2u16.to_be_bytes());
            entry.extend(16u16.to_be_bytes());
            entry.extend([0; 4]);
            entry.extend(u32be(rate << 16));
            entry.extend(esds);
        }
        // QuickTime reads AAC only from a version 1 sound description,
        // compressed (-2), its packets of 1024 frames, the esds in a
        // `wave` box: AVFoundation can't open the track otherwise.
        Container::Mov => {
            entry.extend(1u16.to_be_bytes());
            entry.extend([0; 6]);
            entry.extend(2u16.to_be_bytes());
            entry.extend(16u16.to_be_bytes());
            entry.extend((-2i16).to_be_bytes());
            entry.extend([0; 2]);
            entry.extend(u32be(rate << 16));
            entry.extend(u32be(1024));
            entry.extend(u32be(0));
            entry.extend(u32be(0));
            entry.extend(u32be(2));
            let mut wave = boxed(b"frma", b"mp4a");
            wave.extend(boxed(b"mp4a", &[0; 4]));
            wave.extend(esds);
            wave.extend(u32be(8));
            wave.extend([0; 4]);
            entry.extend(boxed(b"wave", &wave));
        }
    }
    let mut stsd = u32be(1);
    stsd.extend(boxed(b"mp4a", &entry));

    let mut stbl = full(b"stsd", 0, 0, &stsd);
    let mut stts = u32be(1);
    stts.extend(u32be(n));
    stts.extend(u32be(1024));
    stbl.extend(full(b"stts", 0, 0, &stts));
    let mut stsc = u32be(1);
    stsc.extend(u32be(1));
    stsc.extend(u32be(n));
    stsc.extend(u32be(1));
    stbl.extend(full(b"stsc", 0, 0, &stsc));
    let mut stsz = u32be(0);
    stsz.extend(u32be(n));
    for s in &a.sizes {
        stsz.extend(u32be(*s));
    }
    stbl.extend(full(b"stsz", 0, 0, &stsz));
    let mut co64 = u32be(1);
    co64.extend_from_slice(&a.offset.to_be_bytes());
    stbl.extend(full(b"co64", 0, 0, &co64));

    let mut dref = u32be(1);
    dref.extend(full(b"url ", 0, 1, &[]));
    let mut minf = full(b"smhd", 0, 0, &[0; 4]);
    minf.extend(boxed(b"dinf", &full(b"dref", 0, 0, &dref)));
    minf.extend(boxed(b"stbl", &stbl));

    let mut mdhd = vec![0; 8];
    mdhd.extend(u32be(rate));
    mdhd.extend(u32be(media_frames as u32));
    mdhd.extend([0x55, 0xc4, 0, 0]);
    let hdlr = handler(container, b"soun", "SoundHandler");
    let mut mdia = full(b"mdhd", 0, 0, &mdhd);
    mdia.extend(full(b"hdlr", 0, 0, &hdlr));
    mdia.extend(boxed(b"minf", &minf));

    // The edit list skips the encoder's priming.
    let mut elst = u32be(1);
    elst.extend(u32be(ms as u32));
    elst.extend(u32be(a.priming));
    elst.extend(u32be(0x0001_0000));
    let mut tkhd = vec![0; 8];
    tkhd.extend(u32be(2));
    tkhd.extend(u32be(0));
    tkhd.extend(u32be(ms as u32));
    tkhd.extend([0; 8]);
    tkhd.extend([0, 0, 0, 1]); // layer 0, alternate group 1
    tkhd.extend([0x01, 0x00, 0, 0]); // volume 1.0
    tkhd.extend(matrix());
    tkhd.extend(u32be(0));
    tkhd.extend(u32be(0));
    let mut trak = full(b"tkhd", 0, 3, &tkhd);
    trak.extend(boxed(b"edts", &full(b"elst", 0, 0, &elst)));
    trak.extend(boxed(b"mdia", &mdia));
    (boxed(b"trak", &trak), ms)
}

/// A media `hdlr`'s body: QuickTime's names the component type (a media
/// handler), and its name is a Pascal string.
fn handler(container: Container, kind: &[u8; 4], name: &str) -> Vec<u8> {
    let mut hdlr = match container {
        Container::Mp4 => vec![0; 4],
        Container::Mov => b"mhlr".to_vec(),
    };
    hdlr.extend_from_slice(kind);
    hdlr.extend([0; 12]);
    match container {
        Container::Mp4 => {
            hdlr.extend_from_slice(name.as_bytes());
            hdlr.push(0);
        }
        Container::Mov => {
            hdlr.push(name.len() as u8);
            hdlr.extend_from_slice(name.as_bytes());
        }
    }
    hdlr
}

fn u32be(v: u32) -> Vec<u8> {
    v.to_be_bytes().to_vec()
}

fn boxed(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut b = u32be(8 + body.len() as u32);
    b.extend_from_slice(kind);
    b.extend_from_slice(body);
    b
}

fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = vec![version, (flags >> 16) as u8, (flags >> 8) as u8, flags as u8];
    b.extend_from_slice(body);
    boxed(kind, &b)
}

fn matrix() -> Vec<u8> {
    [0x0001_0000u32, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000].iter().flat_map(|v| v.to_be_bytes()).collect()
}

/// Where one lane's chunk sits: its timeline index and first frame, its
/// length, and the lane-local time of its first frame.
#[derive(Clone, Copy)]
pub struct Placement {
    pub chunk: usize,
    pub start: u64,
    pub len: u64,
    pub local: i64,
}

/// Gathers one encoder's frames into whole chunks and writes each to the MP4
/// as soon as it is complete.
pub struct Collector {
    placements: Arc<Mutex<Vec<Placement>>>,
    pending: HashMap<usize, Vec<Sample>>,
    description: Option<Description>,
    mp4: Arc<Mutex<Writer>>,
    pub chunks_written: usize,
    /// Frames encoded so far, by every encoder: the render's progress.
    pub encoded: Arc<std::sync::atomic::AtomicU64>,
}

impl Collector {
    pub fn new(placements: Arc<Mutex<Vec<Placement>>>, mp4: Arc<Mutex<Writer>>, description: Option<Description>) -> Collector {
        Collector { placements, pending: HashMap::new(), description, mp4, chunks_written: 0, encoded: Arc::default() }
    }

    /// Takes one frame in decode order; `local` is its lane-local presentation time.
    pub fn push(&mut self, local: i64, data: &[u8], sync: bool, description: Option<Description>) -> Result<(), String> {
        if let Some(d) = description {
            self.description = Some(d);
        }
        let place = *self
            .placements
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.local <= local && local < p.local + p.len as i64)
            .ok_or(format!("no chunk holds lane frame {local}"))?;
        let samples = self.pending.entry(place.chunk).or_default();
        samples.push(Sample { data: data.to_vec(), pts: place.start as i64 + (local - place.local), sync });
        self.encoded.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        if samples.len() as u64 == place.len {
            let samples = self.pending.remove(&place.chunk).unwrap();
            if !samples[0].sync {
                return Err(format!("chunk {} doesn't start with a sync frame", place.chunk));
            }
            let described = self.description.as_ref().ok_or("no sample description yet")?;
            self.mp4.lock().unwrap().add_chunk(place.chunk, described, &samples)?;
            self.chunks_written += 1;
        }
        Ok(())
    }

    pub fn incomplete(&self) -> usize {
        self.pending.len()
    }
}
