//! Pixels code puts on a canvas (`putImageData`), kept by what they hold
//! for the painter on the same thread: a drawing thread runs its instance
//! and draws what it makes. The canvas's nodes name them
//! (`ngm-pixels:…`); a canvas keeps its nodes from frame to frame, so
//! they are kept as long as there is room, the ones used longest ago let
//! go first.

use std::cell::RefCell;
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use vello::peniko::{Blob, ImageAlphaType, ImageData, ImageFormat};

/// The most kept on a thread, in bytes.
const ROOM: usize = 512 << 20;

struct Entry {
    image: ImageData,
    used: u64,
}

#[derive(Default)]
struct Kept {
    map: HashMap<String, Entry>,
    bytes: usize,
    tick: u64,
}

thread_local! {
    static KEPT: RefCell<Kept> = RefCell::default();
}

/// Keeps `rgba` (`width` by `height`, alpha not multiplied in, as
/// ImageData has it) and names it. The same pixels get the same name, so
/// a picture put each frame is uploaded once.
pub fn put(rgba: Vec<u8>, width: u32, height: u32) -> String {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    (width, height).hash(&mut h);
    rgba.hash(&mut h);
    let name = format!("ngm-pixels:{:016x}", h.finish());
    KEPT.with_borrow_mut(|kept| {
        kept.tick += 1;
        let tick = kept.tick;
        if let Some(e) = kept.map.get_mut(&name) {
            e.used = tick;
            return;
        }
        kept.bytes += rgba.len();
        let image = ImageData { data: Blob::new(Arc::new(rgba)), format: ImageFormat::Rgba8, alpha_type: ImageAlphaType::Alpha, width, height };
        kept.map.insert(name.clone(), Entry { image, used: tick });
        while kept.bytes > ROOM {
            let Some(oldest) = kept.map.iter().filter(|(k, _)| **k != name).min_by_key(|(_, e)| e.used).map(|(k, _)| k.clone()) else { break };
            if let Some(e) = kept.map.remove(&oldest) {
                kept.bytes -= e.image.data.len();
            }
        }
    });
    name
}

/// The pixels `name` names.
pub fn get(name: &str) -> Result<ImageData, String> {
    KEPT.with_borrow_mut(|kept| {
        kept.tick += 1;
        let tick = kept.tick;
        match kept.map.get_mut(name) {
            Some(e) => {
                e.used = tick;
                Ok(e.image.clone())
            }
            None => Err(format!(
                "pixels put on a <canvas> (putImageData) were let go of while still drawn: more than {} MB of different pixels were put on canvases; put fewer, or smaller",
                ROOM >> 20
            )),
        }
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_pixels_have_the_same_name() {
        let a = super::put(vec![1, 2, 3, 4], 1, 1);
        assert_eq!(a, super::put(vec![1, 2, 3, 4], 1, 1));
        assert_ne!(a, super::put(vec![1, 2, 3, 5], 1, 1));
        assert_ne!(a, super::put(vec![1, 2, 3, 4, 1, 2, 3, 4], 2, 1));
        assert_eq!(super::get(&a).unwrap().width, 1);
        assert!(super::get("ngm-pixels:0").is_err());
    }
}
