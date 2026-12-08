use std::path::{Path, PathBuf};

use ngm::encode::pipeline::{self, Settings};
use ngm::script::{Instance, Script};

const USAGE: &str = "\
ngm: code-driven video, drawn on the GPU

usage:
  ngm render <composition.ts> [-o out.mp4] [options]
  ngm still <composition.ts> [--frame N | --time SECONDS] [-o out.png]

render options:
  --encoder hybrid|hardware|x264   who encodes (default hybrid: both at once)
  --workers N        drawing threads (default 2)
  --preset NAME      x264 preset (default veryfast)
  --crf N            x264 quality (default 18)
  --bitrate MBPS     hardware encoder bitrate (default 12 at 1080p30, scaled)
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
    out: Option<PathBuf>,
    flags: Vec<(String, String)>,
}

fn parse(args: &[String]) -> Result<Options, String> {
    let mut input = None;
    let mut out = None;
    let mut flags = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if a == "-o" || a == "--out" {
            out = Some(PathBuf::from(it.next().ok_or("-o needs a path")?));
        } else if let Some(name) = a.strip_prefix("--") {
            let value = it.next().ok_or(format!("--{name} needs a value"))?;
            flags.push((name.to_string(), value.clone()));
        } else if input.is_none() {
            input = Some(PathBuf::from(a));
        } else {
            return Err(format!("unexpected argument {a}\n\n{USAGE}"));
        }
    }
    Ok(Options { input: input.ok_or(format!("no composition given\n\n{USAGE}"))?, out, flags })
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

    fn check(&self, known: &[&str]) -> Result<(), String> {
        for (n, _) in &self.flags {
            if !known.contains(&n.as_str()) {
                return Err(format!("unknown option --{n}\n\n{USAGE}"));
            }
        }
        Ok(())
    }
}

fn with_extension(input: &Path, ext: &str) -> PathBuf {
    input.with_extension(ext).file_name().map(PathBuf::from).unwrap_or_else(|| PathBuf::from(format!("out.{ext}")))
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(command) = args.first() else {
        print!("{USAGE}");
        return Ok(());
    };
    match command.as_str() {
        "render" => render(&parse(&args[1..])?),
        "still" => still(&parse(&args[1..])?),
        "-h" | "--help" | "help" => {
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

fn render(o: &Options) -> Result<(), String> {
    o.check(&["encoder", "workers", "preset", "crf", "bitrate", "chunk"])?;
    let script = Script::load(&o.input)?;
    let meta = Instance::new(&script)?.meta()?;
    let (vt, x264) = match o.get("encoder").unwrap_or(if cfg!(feature = "x264") { "hybrid" } else { "hardware" }) {
        "hybrid" => (true, true),
        "hardware" => (true, false),
        "x264" => (false, true),
        other => return Err(format!("--encoder: {other} is not hybrid, hardware or x264")),
    };
    let scale = (meta.width * meta.height) as f64 * meta.fps as f64 / (1920.0 * 1080.0 * 30.0);
    let bitrate: f64 = o.number("bitrate", 12.0 * scale)?;
    let settings = Settings {
        out: o.out.clone().unwrap_or_else(|| with_extension(&o.input, "mp4")),
        workers: o.number("workers", 2)?,
        vt,
        x264,
        chunk: o.number("chunk", 60)?,
        vt_bitrate: (bitrate * 1e6) as i64,
        preset: o.get("preset").unwrap_or("veryfast").to_string(),
        crf: o.number("crf", 18.0)?,
        x264_threads: None,
    };
    let r = pipeline::render(&script, &meta, &settings)?;
    let share = |n: u64| n as f64 * 100.0 / r.frames as f64;
    println!(
        "{}: {} frames {}x{} in {:.2} s ({:.0} fps; setup {:.2} s), {:.1} MB; hardware {:.0}%, x264 {:.0}%",
        settings.out.display(),
        r.frames,
        meta.width,
        meta.height,
        r.seconds,
        r.frames as f64 / r.seconds,
        r.setup,
        r.bytes as f64 / 1e6,
        share(r.vt_frames),
        share(r.x264_frames),
    );
    Ok(())
}

fn still(o: &Options) -> Result<(), String> {
    o.check(&["frame", "time"])?;
    let script = Script::load(&o.input)?;
    let meta = Instance::new(&script)?.meta()?;
    let frame = match o.get("time") {
        Some(t) => (t.parse::<f64>().map_err(|_| format!("--time: not a number: {t}"))? * meta.fps as f64).round() as u64,
        None => o.number("frame", 0)?,
    };
    if frame >= meta.frames {
        return Err(format!("frame {frame} is past the end ({} frames)", meta.frames));
    }
    let rgba = pipeline::still(&script, &meta, frame)?;
    let out = o.out.clone().unwrap_or_else(|| with_extension(&o.input, "png"));
    let file = std::fs::File::create(&out).map_err(|e| format!("{}: {e}", out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), meta.width, meta.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.write_header().and_then(|mut w| w.write_image_data(&rgba)).map_err(|e| format!("{}: {e}", out.display()))?;
    println!("{}: frame {frame}", out.display());
    Ok(())
}
