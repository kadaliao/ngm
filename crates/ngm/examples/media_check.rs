//! Decodes a few media files and prints what came out: a check of
//! ngm::media outside a render.

use std::path::Path;

fn main() {
    for arg in std::env::args().skip(1) {
        let path = Path::new(&arg);
        let t0 = std::time::Instant::now();
        match ngm::media::info(path) {
            Ok(i) => println!("{arg}: {:.3} s, {}x{}, {:.2} fps, video {}, audio {}", i.duration, i.width, i.height, i.fps, i.video, i.audio),
            Err(e) => {
                println!("{arg}: {e}");
                continue;
            }
        }
        // NGM_DECODE=browser: frames as Chromium's <video> has them.
        let decode = if std::env::var("NGM_DECODE").as_deref() == Ok("browser") { ngm::media::Decode::Browser } else { ngm::media::Decode::Offthread };
        if let Ok(mut r) = ngm::media::VideoReader::open(path, decode) {
            let mut n = 0;
            for k in 0..60 {
                let f = r.frame_at(k as f64 / 30.0).unwrap();
                n += 1;
                if k == 30 {
                    let px = |x: u32, y: u32| &f.rgba[((y * f.width + x) * 4) as usize..][..4];
                    println!("  frame 1.0 s: {}x{}, corner {:?}, center {:?}", f.width, f.height, px(0, 0), px(f.width / 2, f.height / 2));
                }
            }
            let back = r.frame_at(0.5).unwrap();
            println!("  {n} frames + a seek back in {:.0} ms ({} bytes)", t0.elapsed().as_secs_f64() * 1000.0, back.rgba.len());
        }
        let t1 = std::time::Instant::now();
        match ngm::media::pcm(path) {
            Ok(p) => {
                let peak = p.iter().fold(0f32, |m, v| m.max(v.abs()));
                println!("  audio: {:.3} s, peak {peak:.3}, decoded in {:.0} ms", p.len() as f64 / 2.0 / 48000.0, t1.elapsed().as_secs_f64() * 1000.0);
                if let Some(dir) = std::env::var_os("MEDIA_CHECK_DUMP") {
                    let bytes: Vec<u8> = p.iter().flat_map(|v| v.to_le_bytes()).collect();
                    let name = path.file_name().unwrap().to_string_lossy().to_string() + ".f32";
                    std::fs::write(std::path::Path::new(&dir).join(name), bytes).unwrap();
                }
            }
            Err(e) => println!("  audio: {e}"),
        }
    }
}
