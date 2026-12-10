//! `ngm preview`: a page in the browser for looking at compositions while
//! writing them. It draws the frames asked for, one at a time, on the GPU;
//! when a file of the project changes it loads the code again and the page
//! follows. A small HTTP server on 127.0.0.1, one request at a time.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::display::Meta;
use crate::encode::pipeline::{self, Preview, Settings};
use crate::gpu::Gpu;
use crate::script::{Instance, Script};

const PAGE: &str = include_str!("preview.html");

pub struct Options {
    pub entry: PathBuf,
    pub composition: Option<String>,
    pub props: Option<String>,
    pub port: u16,
    pub open: bool,
    /// `Meta::exact`, for what it draws and renders.
    pub exact: bool,
}

/// A render started from the page.
#[derive(Default)]
struct Job {
    id: String,
    out: PathBuf,
    started: Option<Instant>,
    /// Frames encoded so far, of `frames`.
    progress: Arc<std::sync::atomic::AtomicU64>,
    frames: u64,
    seconds: f64,
    done: bool,
    result: Option<Result<String, String>>,
}

struct State {
    entry: PathBuf,
    script: Result<Script, String>,
    /// Bumped whenever the code is loaded again.
    version: u64,
    /// The project's files as last seen, with when they last changed.
    seen: Vec<(PathBuf, Option<SystemTime>)>,
    checked: Instant,
    /// Compositions as asked for, by (id, props), for this version.
    metas: HashMap<(Option<String>, Option<String>), Result<Meta, String>>,
    /// The composition being looked at, drawing.
    preview: Option<((String, Option<String>), Result<Preview, String>)>,
    /// The GPU, kept from one version of the code to the next.
    gpu: Option<Gpu>,
    /// An instance of this version that has only given metadata: the
    /// next preview draws with it (each instance runs all the code).
    spare: Option<Instance>,
    job: Arc<Mutex<Job>>,
    first: Option<String>,
    props: Option<String>,
    exact: bool,
}

pub fn serve(o: Options) -> Result<(), String> {
    let entry = o.entry.canonicalize().map_err(|e| format!("{}: {e}", o.entry.display()))?;
    let mut state = State {
        script: Script::load(&entry),
        entry,
        version: 1,
        seen: Vec::new(),
        checked: Instant::now(),
        metas: HashMap::new(),
        preview: None,
        gpu: None,
        spare: None,
        job: Arc::default(),
        first: o.composition,
        props: o.props,
        exact: o.exact,
    };
    state.seen = state.files();
    let listener = (o.port..o.port.saturating_add(20))
        .find_map(|p| TcpListener::bind(("127.0.0.1", p)).ok())
        .ok_or(format!("no free port from {}", o.port))?;
    let url = format!("http://{}/", listener.local_addr().map_err(|e| e.to_string())?);
    println!("ngm preview: {url}  ({})", state.entry.display());
    println!("Ctrl-C to stop.");
    if o.open {
        let _ = std::process::Command::new("open").arg(&url).status();
    }
    // Requests are read on threads of their own (a browser opens
    // connections ahead and sends nothing on them for a while), then
    // answered here, one at a time: the drawing isn't shared.
    let (tx, rx) = std::sync::mpsc::channel::<(Request, TcpStream)>();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let tx = tx.clone();
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(30)));
                if let Ok(request) = read_request(&mut stream) {
                    let _ = tx.send((request, stream));
                }
            });
        }
    });
    for (request, mut stream) in rx {
        if let Err(e) = state.answer(request, &mut stream) {
            let _ = respond(&mut stream, "500 Internal Server Error", "text/plain; charset=utf-8", e.as_bytes());
        }
    }
    Ok(())
}

/// A request's method, path and query.
type Request = (String, String, Vec<(String, String)>);

impl State {
    /// The project's own files, its public folder and its settings, with
    /// when each last changed.
    fn files(&self) -> Vec<(PathBuf, Option<SystemTime>)> {
        let mut files: Vec<PathBuf> = vec![self.entry.clone()];
        if let Ok(s) = &self.script {
            files.extend(s.own_files());
            for name in ["package.json", "tailwind.config.js", "tailwind.config.ts", "tailwind.config.cjs", "tailwind.config.mjs", "postcss.config.js", "postcss.config.mjs"] {
                files.push(s.project.join(name));
            }
            walk(&s.public, &mut files, 2000);
        }
        files.sort();
        files.dedup();
        files.into_iter().map(|f| (f.clone(), std::fs::metadata(&f).and_then(|m| m.modified()).ok())).collect()
    }

    /// Loads the code again if a file it read has changed since.
    fn check(&mut self) {
        if self.checked.elapsed() < Duration::from_millis(100) {
            return;
        }
        self.checked = Instant::now();
        let now = self.files();
        let old: HashMap<&PathBuf, &Option<SystemTime>> = self.seen.iter().map(|(p, t)| (p, t)).collect();
        let changed = now.iter().any(|(p, t)| old.get(p).is_some_and(|o| *o != t)) || old.len() > now.len() && old.keys().any(|p| !now.iter().any(|(q, _)| q == *p));
        if changed {
            // A renderer for the next preview, made while the code loads.
            if let Some(gpu) = &self.gpu {
                crate::gpu::ready(gpu);
            }
            self.script = Script::load(&self.entry);
            self.version += 1;
            self.metas.clear();
            self.preview = None;
            self.spare = None;
            self.seen = self.files();
            println!("reloaded ({})", time_of_day());
        } else {
            self.seen = now;
        }
    }

    fn meta(&mut self, id: Option<String>, props: Option<String>) -> Result<Meta, String> {
        let key = (id, props);
        if let Some(m) = self.metas.get(&key) {
            return m.clone();
        }
        let script = self.script.clone()?;
        let exact = self.exact;
        let instance = match self.spare.take() {
            Some(i) => Ok(i),
            None => Instance::new(&script),
        };
        let m = instance.and_then(|i| {
            let m = i.meta(key.0.as_deref(), key.1.as_deref());
            self.spare = Some(i);
            m
        });
        let m = m.map(|m| Meta { exact, ..m });
        // Files loaded for the first time are watched from now on.
        self.seen = self.files();
        self.metas.insert(key, m.clone());
        m
    }

    fn frame(&mut self, id: String, props: Option<String>, index: u64) -> Result<(Vec<u8>, u32, u32), String> {
        let key = (id, props);
        if self.preview.as_ref().is_none_or(|(k, _)| *k != key) {
            let meta = self.meta(Some(key.0.clone()), key.1.clone())?;
            let script = self.script.clone()?;
            if self.gpu.is_none() {
                self.gpu = Some(Gpu::new()?);
            }
            let gpu = self.gpu.as_ref().unwrap();
            self.preview = Some((key.clone(), Preview::new(gpu, &script, &meta, self.spare.take())));
            self.seen = self.files();
        }
        let preview = match &mut self.preview {
            Some((_, Ok(p))) => p,
            Some((_, Err(e))) => return Err(e.clone()),
            None => unreachable!(),
        };
        let index = index.min(preview.meta.frames.saturating_sub(1));
        let rgba = preview.frame(index);
        let (w, h) = (preview.meta.width, preview.meta.height);
        // A failed frame may leave the drawing half done: start afresh.
        if rgba.is_err() {
            self.preview = None;
        }
        Ok((rgba?, w, h))
    }

    fn answer(&mut self, (method, path, query): Request, stream: &mut TcpStream) -> Result<(), String> {
        let q = |name: &str| query.iter().find(|(k, _)| k == name).map(|(_, v)| v.clone()).filter(|v| !v.is_empty());
        let props = q("props").or_else(|| self.props.clone());
        match (method.as_str(), path.as_str()) {
            ("GET", "/") => respond(stream, "200 OK", "text/html; charset=utf-8", PAGE.as_bytes()),
            ("GET", "/api/state") => {
                self.check();
                let job = self.job.lock().unwrap();
                let render = job.started.map(|t| {
                    serde_json::json!({
                        "id": job.id, "out": job.out, "done": job.done,
                        "seconds": if job.done { job.seconds } else { t.elapsed().as_secs_f64() },
                        "encoded": job.progress.load(std::sync::atomic::Ordering::Relaxed).min(job.frames), "frames": job.frames,
                        "ok": job.result.as_ref().and_then(|r| r.as_ref().ok()),
                        "error": job.result.as_ref().and_then(|r| r.as_ref().err()),
                    })
                });
                drop(job);
                let (ids, error) = match self.meta(None, None) {
                    Ok(m) => (if m.ids.is_empty() { vec![m.id.unwrap_or_else(|| "main".into())] } else { m.ids }, None),
                    Err(e) => (Vec::new(), Some(e)),
                };
                let body = serde_json::json!({
                    "version": self.version,
                    "entry": self.entry.file_name().map(|n| n.to_string_lossy().to_string()),
                    "project": self.script.as_ref().ok().map(|s| s.project.clone()),
                    "ids": ids,
                    "first": self.first,
                    "props": self.props,
                    "error": error,
                    "render": render,
                });
                respond(stream, "200 OK", "application/json", body.to_string().as_bytes())
            }
            ("GET", "/api/meta") => match self.meta(q("id"), props) {
                Ok(m) => {
                    let body = serde_json::json!({
                        "id": m.id, "width": m.width, "height": m.height, "fps": m.fps, "frames": m.frames, "props": m.resolved_props,
                    });
                    respond(stream, "200 OK", "application/json", body.to_string().as_bytes())
                }
                Err(e) => respond(stream, "500 Internal Server Error", "text/plain; charset=utf-8", e.as_bytes()),
            },
            ("GET", "/api/frame") => {
                let id = q("id").ok_or("which composition?")?;
                let index: u64 = q("f").and_then(|f| f.parse().ok()).unwrap_or(0);
                match self.frame(id, props, index) {
                    Ok((rgba, w, h)) => {
                        let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
                        let mut jpeg = Vec::new();
                        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90)
                            .encode(&rgb, w, h, image::ExtendedColorType::Rgb8)
                            .map_err(|e| e.to_string())?;
                        respond(stream, "200 OK", "image/jpeg", &jpeg)
                    }
                    Err(e) => respond(stream, "500 Internal Server Error", "text/plain; charset=utf-8", e.as_bytes()),
                }
            }
            ("POST", "/api/render") => {
                let id = q("id").ok_or("which composition?")?;
                let meta = self.meta(Some(id.clone()), props)?;
                let script = self.script.clone()?;
                let mut job = self.job.lock().unwrap();
                if job.started.is_some() && !job.done {
                    return respond(stream, "409 Conflict", "text/plain; charset=utf-8", b"a render is running");
                }
                let out = script.project.join("out").join(format!("{id}.mp4"));
                std::fs::create_dir_all(out.parent().unwrap()).map_err(|e| e.to_string())?;
                *job = Job { id, out: out.clone(), started: Some(Instant::now()), frames: meta.frames, ..Job::default() };
                let progress = job.progress.clone();
                drop(job);
                let job = self.job.clone();
                std::thread::spawn(move || {
                    let scale = (meta.width * meta.height) as f64 * meta.fps as f64 / (1920.0 * 1080.0 * 30.0);
                    let settings = Settings {
                        out: out.clone(),
                        codec: crate::encode::vt::Codec::H264,
                        container: crate::encode::mp4::Container::Mp4,
                        workers: 2,
                        vt: true,
                        x264: cfg!(feature = "x264"),
                        chunk: 60,
                        vt_bitrate: (12.0 * scale * 1e6) as i64,
                        preset: "veryfast".into(),
                        crf: 18.0,
                        x264_threads: None,
                        progress,
                    };
                    let started = Instant::now();
                    let result = pipeline::render(&script, &meta, &settings).map(|r| {
                        format!("{} frames in {:.2} s ({:.0} fps), {:.1} MB", r.frames, r.seconds, r.frames as f64 / r.seconds, r.bytes as f64 / 1e6)
                    });
                    let mut j = job.lock().unwrap();
                    j.seconds = started.elapsed().as_secs_f64();
                    j.done = true;
                    j.result = Some(result);
                });
                respond(stream, "202 Accepted", "application/json", b"{}")
            }
            _ => respond(stream, "404 Not Found", "text/plain", b"not found"),
        }
    }
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>, limit: usize) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        if out.len() >= limit {
            return;
        }
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&p, out, limit),
            Ok(t) if t.is_file() => out.push(p),
            _ => {}
        }
    }
}

fn time_of_day() -> String {
    let s = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    // Local time without a time zone database: what `date` says.
    std::process::Command::new("date")
        .arg("+%H:%M:%S")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|t| t.trim().to_string())
        .unwrap_or_else(|| format!("{s}"))
}

/// The method, path and query of a request (its body, if any, is unread).
fn read_request(stream: &mut TcpStream) -> Result<Request, String> {
    let mut head = Vec::new();
    let mut buf = [0u8; 4096];
    while !head.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = stream.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("closed".into());
        }
        head.extend_from_slice(&buf[..n]);
        if head.len() > 1 << 20 {
            return Err("request too large".into());
        }
    }
    let head = String::from_utf8_lossy(&head);
    let line = head.lines().next().unwrap_or("");
    let mut parts = line.split(' ');
    let method = parts.next().unwrap_or("").to_string();
    let target = parts.next().unwrap_or("/");
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let query = query
        .split('&')
        .filter(|p| !p.is_empty())
        .map(|p| {
            let (k, v) = p.split_once('=').unwrap_or((p, ""));
            (decode(k), decode(v))
        })
        .collect();
    Ok((method, path.to_string(), query))
}

fn decode(s: &str) -> String {
    String::from_utf8_lossy(&crate::fetch::percent_decode(&s.replace('+', " "))).into_owned()
}

fn respond(stream: &mut TcpStream, status: &str, kind: &str, body: &[u8]) -> Result<(), String> {
    let head = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n", body.len());
    stream.write_all(head.as_bytes()).and_then(|_| stream.write_all(body)).map_err(|e| e.to_string())
}
