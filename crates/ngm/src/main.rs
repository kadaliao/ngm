use std::path::{Path, PathBuf};

use ngm::encode::pipeline::{self, Container, Settings};
use ngm::encode::vt::Codec;
use ngm::script::{Instance, Script};

const USAGE: &str = "\
ngm: code-driven video, drawn on the GPU

usage:
  ngm render [entry.tsx] [composition-id] [out.mp4 | .mov | .gif | frames/] [options]
  ngm still [entry.tsx] [composition-id] [out.png] [--frame N | --time SECONDS]
  ngm preview [entry.tsx] [composition-id] [--port N] [--open no]

The entry is a file that registers compositions (registerRoot, as in
Remotion) or exports one; without one, the one package.json's scripts
give `remotion`, or remotion.config's setEntryPoint, or src/index.ts (or
.tsx, .js, .jsx, or src/remotion/, remotion/) is used. Without an id, the first
composition is. A video goes to out/<id>.mp4, a still to out/<id>.png,
unless given (or -o PATH). A video is what its path says: .mp4 is H.264
with AAC sound (HEVC with --codec hevc), .mov ProRes 422 HQ (4444 with
--transparent; HEVC with --codec hevc) with AAC sound, .gif a looping GIF,
and a folder (a path ending in /) a PNG for each frame.

options (--name value or --name=value):
  --props JSON|FILE  input props, over the composition's defaultProps
  --exact            draw as Chromium does wherever ngm knows how, at a cost
                     in speed: color filters as layers, gradients dithered
                     (otherwise a level or so off there; render, still, preview)
  --transparent      draw on nothing: the composition's background left out
                     and the alpha kept (ProRes 4444, HEVC with alpha, a
                     GIF, PNG frames, a still)

render options:
  --codec h264|hevc|prores   what the video is, where the path allows it
  --encoder hybrid|hardware|x264   who encodes H.264 (default hybrid: both at once)
  --workers N        drawing threads (default 3)
  --preset NAME      x264 preset (default veryfast)
  --crf N            x264 quality (default 18)
  --bitrate MBPS     hardware encoder bitrate (default 12 at 1080p30, scaled;
                     HEVC two thirds of that)
  --chunk N          frames per chunk; each starts on a keyframe (default 60)
";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let Err(e) = run(&args) {
        eprintln!("ngm: {e}");
        std::process::exit(1);
    }
}

struct Options {
    input: PathBuf,
    composition: Option<String>,
    out: Option<PathBuf>,
    flags: Vec<(String, String)>,
}

/// Options that take no value (`--exact`; `--exact=no` turns one off).
const SWITCHES: &[&str] = &["exact", "transparent"];

/// Where a Remotion project's entry usually is, first found first.
const ENTRIES: &[&str] = &["src/index", "src/remotion/index", "remotion/index", "app/remotion/index"];
const SCRIPT_EXTENSIONS: &[&str] = &["ts", "tsx", "js", "jsx", "mjs", "mts"];

/// `outputs`: how many places to write the command takes after the id
/// (a video or a still: one; the preview: none).
fn parse(args: &[String], outputs: usize) -> Result<Options, String> {
    let mut words = Vec::new();
    let mut out = None;
    let mut flags = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-o" || a == "--out" || a == "--output" {
            out = Some(PathBuf::from(it.next().ok_or("-o needs a path")?));
        } else if let Some(name) = a.strip_prefix("--") {
            let (name, value) = match name.split_once('=') {
                Some((n, v)) => (n.to_string(), v.to_string()),
                None if SWITCHES.contains(&name) => (name.to_string(), "yes".to_string()),
                None => (name.to_string(), it.next().ok_or(format!("--{name} needs a value"))?.clone()),
            };
            if matches!(name.as_str(), "out" | "output") {
                out = Some(PathBuf::from(value));
            } else {
                flags.push((name, value));
            }
        } else {
            words.push(a.clone());
        }
    }
    // The entry, if the first word is a file (or names a script); else
    // the project's usual one, and the word is the composition's id.
    let script = |w: &str| Path::new(w).extension().and_then(|e| e.to_str()).is_some_and(|e| SCRIPT_EXTENSIONS.contains(&e));
    let first = words.first().cloned();
    let mut words = words.into_iter();
    let input = match first {
        Some(w) if Path::new(&w).is_file() => PathBuf::from(words.next().unwrap()),
        Some(w) if script(&w) => return Err(format!("{w}: no such file")),
        _ => entry().ok_or(format!(
            "which entry file? package.json's scripts name none for `remotion`, remotion.config sets none (setEntryPoint), and there's no src/index.ts (nor .tsx, .js, .jsx; nor in src/remotion/ or remotion/) here: give it, as in `ngm render src/index.ts`\n\n{USAGE}"
        ))?,
    };
    let composition = words.next();
    for _ in 0..outputs {
        if let Some(w) = words.next() {
            if out.is_some() {
                return Err(format!("two places to write to: {w} and -o {}", out.unwrap().display()));
            }
            out = Some(PathBuf::from(w));
        }
    }
    if let Some(w) = words.next() {
        return Err(format!("unexpected argument {w}\n\n{USAGE}"));
    }
    Ok(Options { input, composition, out, flags })
}

/// The project's entry in the working directory, where Remotion keeps it.
/// The project's entry: the one its package.json scripts give Remotion's
/// commands (`remotion studio src/video/index.ts`), else the one its
/// remotion.config sets (`Config.setEntryPoint(…)`), else the usual one.
fn entry() -> Option<PathBuf> {
    let is_script = |w: &str| Path::new(w).extension().and_then(|e| e.to_str()).is_some_and(|e| SCRIPT_EXTENSIONS.contains(&e));
    let from_scripts = std::fs::read_to_string("package.json")
        .ok()
        .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
        .and_then(|pkg| {
            let scripts = pkg.get("scripts")?.as_object()?.clone();
            scripts.values().filter_map(|v| v.as_str()).find_map(|cmd| {
                // Each command of the script (`a && b`), from its `remotion`.
                cmd.split(['&', ';', '|']).find_map(|part| {
                    let words: Vec<&str> = part.split_whitespace().collect();
                    let at = words.iter().position(|w| *w == "remotion" || w.ends_with("/remotion"))?;
                    words[at + 1..].iter().map(|w| w.trim_matches(|c| c == '"' || c == '\'')).find(|w| is_script(w) && Path::new(w).is_file()).map(PathBuf::from)
                })
            })
        });
    let from_config = || {
        SCRIPT_EXTENSIONS.iter().find_map(|ext| {
            let config = std::fs::read_to_string(format!("remotion.config.{ext}")).ok()?;
            let at = config.find("setEntryPoint(")? + "setEntryPoint(".len();
            let rest = config[at..].trim_start();
            let quote = rest.chars().next().filter(|c| matches!(c, '"' | '\'' | '`'))?;
            let path = &rest[1..][..rest[1..].find(quote)?];
            Some(PathBuf::from(path)).filter(|p| p.is_file())
        })
    };
    from_scripts
        .or_else(from_config)
        .or_else(|| ENTRIES.iter().flat_map(|base| SCRIPT_EXTENSIONS.iter().map(move |ext| PathBuf::from(format!("{base}.{ext}")))).find(|p| p.is_file()))
}

impl Options {
    fn get(&self, name: &str) -> Option<&str> {
        self.flags.iter().rev().find(|(n, _)| n == name).map(|(_, v)| v.as_str())
    }

    fn number<T: std::str::FromStr>(&self, name: &str, default: T) -> Result<T, String> {
        match self.get(name) {
            Some(v) => v.parse().map_err(|_| format!("--{name}: not a number: {v}")),
            None => Ok(default),
        }
    }

    /// A switch (`SWITCHES`): given, or `=yes`, `=no`.
    fn switch(&self, name: &str) -> Result<bool, String> {
        match self.get(name) {
            None | Some("no" | "false" | "0") => Ok(false),
            Some("yes" | "true" | "1") => Ok(true),
            Some(v) => Err(format!("--{name}={v}: give yes or no")),
        }
    }

    /// The composition the options pick, with its props.
    fn meta(&self, script: &Script) -> Result<ngm::display::Meta, String> {
        self.metadata(script).map(|(_, meta)| meta)
    }

    /// The composition's metadata, and the instance that gave it.
    fn metadata(&self, script: &Script) -> Result<(Instance, ngm::display::Meta), String> {
        let props = match self.get("props") {
            None => None,
            Some(v) if v.trim_start().starts_with('{') => Some(v.to_string()),
            Some(path) => Some(std::fs::read_to_string(path).map_err(|e| format!("--props {path}: {e}"))?),
        };
        let id = self.composition.as_deref().or(self.get("composition"));
        let instance = Instance::new(script)?;
        let meta = instance.meta(id, props.as_deref())?;
        Ok((instance, ngm::display::Meta { exact: self.switch("exact")?, transparent: self.switch("transparent")?, ..meta }))
    }

    fn check(&self, known: &[&str]) -> Result<(), String> {
        for (n, _) in &self.flags {
            if !known.contains(&n.as_str()) {
                return Err(format!("unknown option --{n}\n\n{USAGE}"));
            }
        }
        Ok(())
    }
}

/// Where a render goes: the path given, or out/<id>.<ext>; the folder is
/// made if it isn't there. A path given must end in .<ext> (or `also`).
fn output(o: &Options, meta: &ngm::display::Meta, ext: &str, also: &[&str], what: &str) -> Result<PathBuf, String> {
    let path = match &o.out {
        Some(p) => {
            let given = p.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
            if !given.as_deref().is_some_and(|e| e == ext || also.contains(&e)) {
                return Err(format!("{}: ngm writes {what}; give a path ending in .{ext}", p.display()));
            }
            p.clone()
        }
        None => PathBuf::from("out").join(format!("{}.{ext}", meta.id.as_deref().unwrap_or("main"))),
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    Ok(path)
}

/// Shows how far a render is, on one line of the terminal, until `stop`.
fn progress(count: std::sync::Arc<std::sync::atomic::AtomicU64>, total: u64, stop: std::sync::mpsc::Receiver<()>) -> std::thread::JoinHandle<()> {
    use std::io::Write;
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let mut first: Option<(std::time::Instant, u64)> = None;
        let mut shown = false;
        while stop.recv_timeout(std::time::Duration::from_millis(250)).is_err() {
            let done = count.load(std::sync::atomic::Ordering::Relaxed).min(total);
            let line = if done == 0 {
                format!("starting… {:.1} s", started.elapsed().as_secs_f64())
            } else {
                // The rate from the first frame out, so setup doesn't count.
                let (t0, d0) = *first.get_or_insert((std::time::Instant::now(), done));
                let rate = (done - d0) as f64 / t0.elapsed().as_secs_f64().max(1e-3);
                let left = if rate > 0.0 { format!(", {:.0} s left", (total - done) as f64 / rate) } else { String::new() };
                format!("{done}/{total} frames ({:.0}%){}{left}", done as f64 * 100.0 / total as f64, if rate > 0.0 { format!(", {rate:.0} fps") } else { String::new() })
            };
            eprint!("\r\x1b[2K{line}");
            let _ = std::io::stderr().flush();
            shown = true;
        }
        if shown {
            eprint!("\r\x1b[2K");
            let _ = std::io::stderr().flush();
        }
    })
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first() else {
        print!("{USAGE}");
        return Ok(());
    };
    // `ngm render --help` and the like: the usage, not an error.
    if args.iter().any(|a| a == "-h" || a == "--help") {
        print!("{USAGE}");
        return Ok(());
    }
    match command.as_str() {
        "render" => render(&parse(&args[1..], 1)?),
        "still" => still(&parse(&args[1..], 1)?),
        "preview" => preview(&parse(&args[1..], 0)?),
        "help" => {
            print!("{USAGE}");
            Ok(())
        }
        "-V" | "--version" => {
            println!("ngm {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        other => Err(format!("unknown command {other}\n\n{USAGE}")),
    }
}

/// What `ngm render` writes.
enum Video {
    /// A video file: an MP4 (H.264 or HEVC) or a QuickTime movie
    /// (ProRes or HEVC), with AAC sound.
    File(PathBuf, Container, Codec),
    /// An animated GIF.
    Gif(PathBuf),
    /// A PNG for each frame, in a folder.
    Frames(PathBuf),
}

/// The video the options ask for, from its path and `--codec` (or, where
/// no path is given, `--codec` and `--transparent`).
fn video(o: &Options, meta: &ngm::display::Meta) -> Result<Video, String> {
    let codec = o.get("codec");
    let transparent = meta.transparent;
    let path = match &o.out {
        Some(p) => p.clone(),
        None => {
            let ext = match codec {
                Some("prores") => "mov",
                Some("gif") => "gif",
                Some(_) => "mp4",
                None if transparent => "mov",
                None => "mp4",
            };
            PathBuf::from("out").join(format!("{}.{ext}", meta.id.as_deref().unwrap_or("main")))
        }
    };
    let shown = path.display();
    let ext = path.extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    let folder = path.as_os_str().to_string_lossy().ends_with('/') || path.is_dir();
    let hevc = if transparent { Codec::HevcAlpha } else { Codec::Hevc };
    let wrong = |what: &str, takes: &str| Err(format!("--codec {}: {shown} is {what}, which takes {takes}", codec.unwrap_or("")));
    let video = match (folder, ext.as_deref(), codec) {
        (true, _, None | Some("png")) => Video::Frames(path.clone()),
        (true, _, Some(_)) => return wrong("a folder of PNG frames", "no --codec"),
        (false, Some("mp4" | "m4v"), None | Some("h264")) if transparent => {
            return Err(format!("--transparent: H.264 has no alpha: write {shown} with --codec hevc (HEVC with alpha, as Safari plays it), or a .mov (ProRes 4444), or PNG frames (a folder, as out/frames/)"));
        }
        (false, Some("mp4" | "m4v"), None | Some("h264")) => Video::File(path.clone(), Container::Mp4, Codec::H264),
        (false, Some("mp4" | "m4v"), Some("hevc" | "h265")) => Video::File(path.clone(), Container::Mp4, hevc),
        (false, Some("mp4" | "m4v"), Some(_)) => return wrong("an MP4", "h264 or hevc"),
        (false, Some("mov"), None | Some("prores")) => Video::File(path.clone(), Container::Mov, if transparent { Codec::ProRes4444 } else { Codec::ProRes422 }),
        (false, Some("mov"), Some("hevc" | "h265")) => Video::File(path.clone(), Container::Mov, hevc),
        (false, Some("mov"), Some(_)) => return wrong("a QuickTime movie", "prores or hevc"),
        (false, Some("gif"), None | Some("gif")) => Video::Gif(path.clone()),
        (false, Some("gif"), Some(_)) => return wrong("a GIF", "no other --codec"),
        _ => {
            return Err(format!(
                "{shown}: ngm writes MP4s (.mp4: H.264, or HEVC with --codec hevc), QuickTime movies (.mov: ProRes, or HEVC), GIFs (.gif) and PNG frames (a folder: a path ending in /)"
            ));
        }
    };
    let (what, not): (&str, &[&str]) = match &video {
        Video::File(_, _, Codec::H264) => ("H.264", &[]),
        Video::File(_, _, Codec::Hevc | Codec::HevcAlpha) => ("HEVC", &["encoder", "preset", "crf"]),
        Video::File(..) => ("ProRes", &["encoder", "preset", "crf", "bitrate", "chunk"]),
        Video::Gif(_) => ("a GIF", &["encoder", "preset", "crf", "bitrate", "chunk"]),
        Video::Frames(_) => ("PNG frames", &["encoder", "preset", "crf", "bitrate", "chunk"]),
    };
    if let Some(name) = not.iter().find(|n| o.get(n).is_some()) {
        return Err(format!("--{name} isn't for {what} ({shown})"));
    }
    if let Video::File(p, ..) | Video::Gif(p) = &video {
        if let Some(dir) = p.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        }
    }
    Ok(video)
}

fn render(o: &Options) -> Result<(), String> {
    o.check(&["encoder", "workers", "preset", "crf", "bitrate", "chunk", "props", "composition", "codec", "exact", "transparent"])?;
    ngm::gpu::warm();
    let script = Script::load(&o.input)?;
    let meta = o.meta(&script)?;
    let video = video(o, &meta)?;
    use std::io::IsTerminal;
    let count = std::sync::Arc::<std::sync::atomic::AtomicU64>::default();
    // Shows the progress while `f` runs.
    let shown = |total: u64, f: &dyn Fn() -> Result<pipeline::Report, String>| {
        let (stop, shown) = std::sync::mpsc::channel();
        let shown = std::io::stderr().is_terminal().then(|| progress(count.clone(), total, shown));
        let r = f();
        let _ = stop.send(());
        if let Some(t) = shown {
            let _ = t.join();
        }
        r
    };
    let workers = o.number("workers", 3)?;
    let (out, container, codec) = match video {
        Video::Frames(dir) => {
            let r = shown(meta.frames, &|| pipeline::frames(&script, &meta, &dir, workers, count.clone()))?;
            println!(
                "{}: {} PNG frames {}x{} in {:.2} s ({:.0} fps; setup {:.2} s), {:.1} MB",
                dir.display(),
                r.frames,
                meta.width,
                meta.height,
                r.seconds,
                r.frames as f64 / r.seconds,
                r.setup,
                r.bytes as f64 / 1e6
            );
            return Ok(());
        }
        Video::Gif(path) => {
            let shown_frames = pipeline::gif_frames(meta.frames, meta.fps).len() as u64;
            let r = shown(shown_frames, &|| pipeline::gif(&script, &meta, &path, workers, count.clone()))?;
            println!(
                "{}: {} frames {}x{}{} in {:.2} s ({:.0} fps; setup {:.2} s), {:.1} MB",
                path.display(),
                r.frames,
                meta.width,
                meta.height,
                if r.frames < meta.frames { format!(" (every {} of {})", meta.frames.div_ceil(r.frames), meta.frames) } else { String::new() },
                r.seconds,
                r.frames as f64 / r.seconds,
                r.setup,
                r.bytes as f64 / 1e6
            );
            return Ok(());
        }
        Video::File(out, container, codec) => (out, container, codec),
    };
    let (vt, x264) = match o.get("encoder").unwrap_or(if cfg!(feature = "x264") && codec == Codec::H264 { "hybrid" } else { "hardware" }) {
        "hybrid" => (true, true),
        "hardware" => (true, false),
        "x264" => (false, true),
        other => return Err(format!("--encoder: {other} is not hybrid, hardware or x264")),
    };
    // HEVC: as good at two thirds of H.264's bitrate.
    let scale = (meta.width * meta.height) as f64 * meta.fps as f64 / (1920.0 * 1080.0 * 30.0) * if codec == Codec::H264 { 1.0 } else { 2.0 / 3.0 };
    let bitrate: f64 = o.number("bitrate", 12.0 * scale)?;
    let settings = Settings {
        out,
        codec,
        container,
        workers,
        vt,
        x264,
        chunk: o.number("chunk", 60)?,
        vt_bitrate: (bitrate * 1e6) as i64,
        preset: o.get("preset").unwrap_or("veryfast").to_string(),
        crf: o.number("crf", 18.0)?,
        x264_threads: None,
        progress: count.clone(),
    };
    let r = shown(meta.frames, &|| pipeline::render(&script, &meta, &settings))?;
    let share = |n: u64| n as f64 * 100.0 / r.frames as f64;
    println!(
        "{}: {} frames {}x{} in {:.2} s ({:.0} fps; setup {:.2} s), {:.1} MB; {}",
        settings.out.display(),
        r.frames,
        meta.width,
        meta.height,
        r.seconds,
        r.frames as f64 / r.seconds,
        r.setup,
        r.bytes as f64 / 1e6,
        match codec {
            Codec::H264 => format!("hardware {:.0}%, x264 {:.0}%", share(r.vt_frames), share(r.x264_frames)),
            Codec::Hevc => "HEVC".into(),
            Codec::HevcAlpha => "HEVC with alpha".into(),
            Codec::ProRes422 => "ProRes 422 HQ".into(),
            Codec::ProRes4444 => "ProRes 4444, with alpha".into(),
        },
    );
    Ok(())
}

/// A page in the browser that draws the frames asked for, and follows the
/// code as it changes.
fn preview(o: &Options) -> Result<(), String> {
    o.check(&["port", "open", "props", "composition", "exact"])?;
    ngm::gpu::warm();
    let props = match o.get("props") {
        None => None,
        Some(v) if v.trim_start().starts_with('{') => Some(v.to_string()),
        Some(path) => Some(std::fs::read_to_string(path).map_err(|e| format!("--props {path}: {e}"))?),
    };
    ngm::preview::serve(ngm::preview::Options {
        entry: o.input.clone(),
        composition: o.composition.clone().or(o.get("composition").map(str::to_string)),
        props,
        port: o.number("port", 3100)?,
        open: !matches!(o.get("open"), Some("no" | "false" | "0")),
        exact: o.switch("exact")?,
    })
}

fn still(o: &Options) -> Result<(), String> {
    o.check(&["frame", "time", "props", "composition", "exact", "transparent"])?;
    ngm::gpu::warm();
    let script = Script::load(&o.input)?;
    let (instance, meta) = o.metadata(&script)?;
    let frame = match o.get("time") {
        Some(t) => (t.parse::<f64>().map_err(|_| format!("--time: not a number: {t}"))? * meta.fps as f64).round() as u64,
        None => o.number("frame", 0)?,
    };
    if frame >= meta.frames {
        return Err(format!("frame {frame} is past the end ({} frames)", meta.frames));
    }
    let out = output(o, &meta, "png", &[], "PNG stills")?;
    let rgba = pipeline::still(&script, &meta, frame, Some(instance))?;
    pipeline::png(&out, meta.width, meta.height, &rgba)?;
    println!("{}: frame {frame}", out.display());
    Ok(())
}
