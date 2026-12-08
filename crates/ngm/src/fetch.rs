//! Files from the network, as a browser would get them: downloaded once
//! (with curl, which uses the system's certificates and proxy settings)
//! and kept in a cache folder between runs.

use std::path::{Path, PathBuf};
use std::process::Command;

/// What servers that vary by browser (Google Fonts) are told: they then
/// send what they send Chromium, as Remotion would get.
const USER_AGENT: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

/// Where downloads are kept.
pub fn cache_dir() -> PathBuf {
    if let Some(dir) = std::env::var_os("NGM_CACHE") {
        return PathBuf::from(dir);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    if cfg!(target_os = "macos") {
        return home.join("Library/Caches/ngm");
    }
    std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".cache")).join("ngm")
}

/// A stable name for `url`: FNV-1a, so it is the same in every build.
fn hash(url: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

/// Where `url` is kept once downloaded.
pub fn cached(url: &str) -> PathBuf {
    let name = url.split(['?', '#']).next().unwrap_or("").rsplit('/').next().unwrap_or("");
    let ext: String = Path::new(name).extension().and_then(|e| e.to_str()).unwrap_or("").chars().filter(|c| c.is_ascii_alphanumeric()).take(8).collect();
    let file = if ext.is_empty() { hash(url) } else { format!("{}.{ext}", hash(url)) };
    cache_dir().join("fetch").join(file)
}

/// Downloads each of `urls` not already in the cache, several at once.
/// Returns the paths, in the same order.
pub fn get_all(urls: &[String]) -> Result<Vec<PathBuf>, String> {
    let paths: Vec<PathBuf> = urls.iter().map(|u| cached(u)).collect();
    let missing: Vec<(String, PathBuf)> = urls.iter().zip(&paths).filter(|(_, p)| !p.is_file()).map(|(u, p)| (u.clone(), p.clone())).collect();
    if missing.is_empty() {
        return Ok(paths);
    }
    let dir = cache_dir().join("fetch");
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for chunk in missing.chunks(8) {
        let jobs: Vec<_> = chunk
            .iter()
            .map(|(url, path)| {
                let (url, path) = (url.clone(), path.clone());
                std::thread::spawn(move || download(&url, &path))
            })
            .collect();
        for j in jobs {
            j.join().map_err(|_| "a download thread failed".to_string())??;
        }
    }
    Ok(paths)
}

pub fn get(url: &str) -> Result<PathBuf, String> {
    Ok(get_all(&[url.to_string()])?.remove(0))
}

fn download(url: &str, path: &Path) -> Result<(), String> {
    let tmp = path.with_extension(format!("part{}", std::process::id()));
    let out = Command::new("curl")
        .args(["-fsSL", "--compressed", "--retry", "2", "--connect-timeout", "20", "--max-time", "120", "-A", USER_AGENT, "-o"])
        .arg(&tmp)
        .arg(url)
        .output()
        .map_err(|e| format!("{url}: can't run curl: {e}"))?;
    // curl can report success with --retry after a failed connection, and
    // write nothing: the file is the test.
    if !out.status.success() || !tmp.is_file() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "{url}: download failed ({}); ngm downloads web fonts once, then keeps them in {}",
            String::from_utf8_lossy(&out.stderr).trim(),
            cache_dir().display()
        ));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// The bytes of a `data:` URL.
pub fn data_url(url: &str) -> Option<Vec<u8>> {
    use base64::Engine;
    let rest = url.strip_prefix("data:")?;
    let (meta, body) = rest.split_once(',')?;
    if meta.ends_with(";base64") {
        let clean: String = body.chars().filter(|c| !c.is_whitespace()).collect();
        base64::engine::general_purpose::STANDARD.decode(clean).ok()
    } else {
        Some(percent_decode(body))
    }
}

fn percent_decode(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(v);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_data() {
        assert!(cached("https://fonts.gstatic.com/s/inter/v20/abc.woff2?x=1").to_string_lossy().ends_with(".woff2"));
        assert_ne!(cached("https://a/x.png"), cached("https://b/x.png"));
        assert_eq!(data_url("data:text/plain;base64,aGk="), Some(b"hi".to_vec()));
        assert_eq!(data_url("data:,a%20b"), Some(b"a b".to_vec()));
    }
}
