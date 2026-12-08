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

/// A name no other download (in this process or another) is writing to.
fn part(path: &Path) -> PathBuf {
    static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    path.with_extension(format!("part{}-{n}", std::process::id()))
}

fn download(url: &str, path: &Path) -> Result<(), String> {
    let tmp = part(path);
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
            "{url}: download failed ({}); ngm downloads each file once, then keeps it in {}",
            String::from_utf8_lossy(&out.stderr).trim(),
            cache_dir().display()
        ));
    }
    std::fs::rename(&tmp, path).map_err(|e| format!("{}: {e}", path.display()))
}

/// A file holding what a `data:` URL holds (written once, kept with the
/// downloads), for what reads files.
pub fn data_file(url: &str) -> Result<PathBuf, String> {
    let path = cache_dir().join("data").join(hash(url));
    if path.is_file() {
        return Ok(path);
    }
    let bytes = data_url(url).ok_or_else(|| format!("{}…: a data: URL that can't be read", &url[..url.len().min(40)]))?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| format!("{}: {e}", path.display()))?;
    let tmp = part(&path);
    std::fs::write(&tmp, bytes).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(path)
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

pub fn percent_decode(s: &str) -> Vec<u8> {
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

/// A response to `fetch()`.
#[derive(Clone)]
pub struct Response {
    pub status: u16,
    pub status_text: String,
    pub headers: Vec<(String, String)>,
    pub body: std::sync::Arc<Vec<u8>>,
}

/// What `fetch()` gets: a file of the project (`staticFile()` names and
/// `/`-paths are in `public/`), or a request over the network. A GET is
/// made once per run, so every frame and every drawing thread sees the
/// same answer.
pub fn request(url: &str, method: &str, headers: &[(String, String)], body: Option<&str>, public: &Path) -> Result<Response, String> {
    let local = if let Some(name) = url.strip_prefix("ngm-static:") {
        Some(public.join(name.trim_start_matches('/')))
    } else if let Some(p) = url.strip_prefix("file://") {
        Some(PathBuf::from(p))
    } else if url.starts_with('/') && !url.starts_with("//") {
        let p = PathBuf::from(url);
        Some(if p.is_file() { p } else { public.join(url.trim_start_matches('/')) })
    } else if !url.contains("://") && !url.starts_with("//") {
        Some(public.join(url.trim_start_matches("./")))
    } else {
        None
    };
    if let Some(path) = local {
        let path = PathBuf::from(path.to_string_lossy().split(['?', '#']).next().unwrap_or_default());
        return match std::fs::read(&path) {
            Ok(b) => Ok(Response { status: 200, status_text: "OK".into(), headers: vec![("content-type".into(), content_type(&path).into())], body: b.into() }),
            Err(_) => Ok(Response { status: 404, status_text: "Not Found".into(), headers: Vec::new(), body: Vec::new().into() }),
        };
    }
    let url = if let Some(r) = url.strip_prefix("//") { format!("https://{r}") } else { url.to_string() };
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Response>>> = std::sync::OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    let key = format!("{url}\n{headers:?}");
    let get = method == "GET" || method == "HEAD";
    if get {
        if let Some(r) = cache.lock().unwrap().get(&key) {
            return Ok(r.clone());
        }
    }
    let mut cmd = Command::new("curl");
    cmd.args(["-sS", "-i", "-L", "--compressed", "--connect-timeout", "20", "--max-time", "120", "-A", USER_AGENT, "-X", method]);
    for (k, v) in headers {
        cmd.arg("-H").arg(format!("{k}: {v}"));
    }
    if body.is_some() {
        cmd.args(["--data-binary", "@-"]);
    }
    cmd.arg(&url).stdin(std::process::Stdio::piped()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| format!("can't run curl: {e}"))?;
    if let Some(b) = body {
        use std::io::Write;
        child.stdin.take().unwrap().write_all(b.as_bytes()).map_err(|e| e.to_string())?;
    } else {
        drop(child.stdin.take());
    }
    let out = child.wait_with_output().map_err(|e| e.to_string())?;
    if !out.status.success() || out.stdout.is_empty() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().to_string());
    }
    // Header blocks (one per redirect), then the body.
    let mut rest: &[u8] = &out.stdout;
    let mut head: &[u8] = &[];
    while rest.starts_with(b"HTTP/") {
        let end = rest.windows(4).position(|w| w == b"\r\n\r\n").map(|i| (i, 4)).or_else(|| rest.windows(2).position(|w| w == b"\n\n").map(|i| (i, 2)));
        let Some((i, n)) = end else { break };
        head = &rest[..i];
        rest = &rest[i + n..];
    }
    let head = String::from_utf8_lossy(head);
    let mut lines = head.lines();
    let status_line = lines.next().unwrap_or("");
    let mut parts = status_line.splitn(3, ' ');
    let _ = parts.next();
    let status: u16 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let status_text = parts.next().unwrap_or("").trim().to_string();
    let headers = lines.filter_map(|l| l.split_once(':').map(|(k, v)| (k.trim().to_ascii_lowercase(), v.trim().to_string()))).collect();
    let r = Response { status, status_text, headers, body: rest.to_vec().into() };
    if get {
        cache.lock().unwrap().insert(key, r.clone());
    }
    Ok(r)
}

fn content_type(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "json" => "application/json",
        "txt" | "md" | "csv" | "srt" | "vtt" => "text/plain",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "html" => "text/html",
        _ => "application/octet-stream",
    }
}
