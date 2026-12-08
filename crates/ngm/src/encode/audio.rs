//! The soundtrack, mixed from what each frame plays: for every `<Audio>`
//! and `<Video>` on screen, which file, from what time in it, how loud and
//! how fast.

use std::path::PathBuf;

use crate::media::{self, RATE};

/// One sound playing during one frame.
#[derive(Clone, Debug)]
pub struct Cue {
    pub frame: u64,
    pub path: PathBuf,
    /// Seconds into the file at the start of the frame.
    pub time: f64,
    pub volume: f32,
    pub rate: f64,
}

/// Mixes `cues` over `frames` frames at `fps`: interleaved stereo at 48 kHz,
/// or None if nothing plays.
pub fn mix(cues: &mut [Cue], frames: u64, fps: u32) -> Result<Option<Vec<f32>>, String> {
    if cues.iter().all(|c| c.volume <= 0.0) {
        return Ok(None);
    }
    cues.sort_by(|a, b| (a.frame, &a.path).cmp(&(b.frame, &b.path)).then(a.time.total_cmp(&b.time)));
    let at = |f: u64| (f as f64 * RATE as f64 / fps as f64).round() as usize;
    let total = at(frames);
    let mut out = vec![0f32; total * 2];
    let mut any = false;
    for (i, c) in cues.iter().enumerate() {
        if c.volume <= 0.0 && !next_louder(cues, i, fps) {
            continue;
        }
        let pcm = media::pcm(&c.path)?;
        if pcm.is_empty() {
            continue;
        }
        any = true;
        // The same sound next frame: its volume, to ramp to over this
        // frame rather than step.
        let end_volume = continuation(cues, i, fps).map_or(c.volume, |n| n.volume);
        let (s0, s1) = (at(c.frame), at(c.frame + 1).min(total));
        let n = s1.saturating_sub(s0);
        let src_frames = pcm.len() / 2;
        for k in 0..n {
            let pos = c.time * RATE as f64 + k as f64 * c.rate;
            let j = pos.floor();
            if j < 0.0 {
                continue;
            }
            let j = j as usize;
            if j >= src_frames {
                break;
            }
            let frac = (pos - j as f64) as f32;
            let v = c.volume + (end_volume - c.volume) * (k as f32 / n as f32);
            for ch in 0..2 {
                let a = pcm[j * 2 + ch];
                let b = if j + 1 < src_frames { pcm[(j + 1) * 2 + ch] } else { a };
                out[(s0 + k) * 2 + ch] += (a + (b - a) * frac) * v;
            }
        }
    }
    if !any {
        return Ok(None);
    }
    for s in &mut out {
        *s = s.clamp(-1.0, 1.0);
    }
    Ok(Some(out))
}

/// The cue that carries `cues[i]` on into the next frame: same file, at
/// the time it reaches.
fn continuation(cues: &[Cue], i: usize, fps: u32) -> Option<&Cue> {
    let c = &cues[i];
    let expect = c.time + c.rate / fps as f64;
    cues[i + 1..]
        .iter()
        .take_while(|n| n.frame <= c.frame + 1)
        .find(|n| n.frame == c.frame + 1 && n.path == c.path && (n.time - expect).abs() < 1e-3)
}

fn next_louder(cues: &[Cue], i: usize, fps: u32) -> bool {
    continuation(cues, i, fps).is_some_and(|n| n.volume > 0.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_none() {
        let mut cues = vec![Cue { frame: 0, path: PathBuf::from("/nonexistent"), time: 0.0, volume: 0.0, rate: 1.0 }];
        assert!(mix(&mut cues, 1, 30).unwrap().is_none());
    }
}

#[cfg(test)]
mod mixing {
    use super::*;

    #[test]
    fn volume_ramps_within_a_frame() {
        let dir = std::env::temp_dir().join(format!("ngm-mix-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("one.wav");
        // A stereo-ish constant: a mono WAV at full scale.
        let mut b = Vec::new();
        let n = RATE as usize;
        b.extend_from_slice(b"RIFF");
        b.extend_from_slice(&(36 + n as u32 * 2).to_le_bytes());
        b.extend_from_slice(b"WAVEfmt ");
        for v in [16u32] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        for v in [1u16, 1] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(&RATE.to_le_bytes());
        b.extend_from_slice(&(RATE * 2).to_le_bytes());
        for v in [2u16, 16] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        b.extend_from_slice(b"data");
        b.extend_from_slice(&(n as u32 * 2).to_le_bytes());
        for _ in 0..n {
            b.extend_from_slice(&16384i16.to_le_bytes());
        }
        std::fs::write(&path, b).unwrap();
        let cue = |frame: u64, volume: f32| Cue { frame, path: path.clone(), time: frame as f64 / 30.0, volume, rate: 1.0 };
        let mut cues = vec![cue(0, 0.0), cue(1, 1.0), cue(2, 1.0)];
        let out = mix(&mut cues, 3, 30).unwrap().unwrap();
        let level = 0.5 * std::f32::consts::FRAC_1_SQRT_2;
        // Frame 0 ramps from 0 to 1; frames 1 and 2 hold.
        assert!(out[0].abs() < 1e-3);
        assert!((out[800 * 2] - level * 0.5).abs() < 2e-3, "{}", out[800 * 2]);
        assert!((out[2000 * 2] - level).abs() < 1e-3);
        assert_eq!(out.len(), 3 * 1600 * 2);
    }
}
