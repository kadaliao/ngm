//! Web fonts: the faces a composition adds (`@font-face` in its sheets,
//! `FontFace` and `document.fonts.add()` in its code, as
//! `@remotion/google-fonts` and `@remotion/fonts` do), fetched and decoded
//! so the text engine can use them as a browser would.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use crate::fetch;

/// A face as `@font-face` or `FontFace` describes it.
#[derive(Deserialize, Serialize, Debug, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct Face {
    pub family: String,
    /// The `src` list: `url(…) format(…)`, `local(…)`.
    pub src: String,
    #[serde(default)]
    pub weight: String,
    #[serde(default)]
    pub style: String,
    #[serde(default)]
    pub stretch: String,
    #[serde(default)]
    pub unicode_range: String,
    /// Where relative URLs in `src` are from.
    #[serde(skip)]
    pub base: Option<PathBuf>,
    /// The font itself, when the code handed over its bytes.
    #[serde(skip)]
    pub data: Option<Arc<Vec<u8>>>,
}

/// A face ready for the text engine: an OpenType font and how to match it.
#[derive(Clone, Debug)]
pub struct Loaded {
    pub family: String,
    pub data: Arc<Vec<u8>>,
    /// The weight it is for (None: the font's own, as for a range).
    pub weight: Option<f32>,
    /// 0 normal, 1 italic, 2 oblique; None: the font's own.
    pub style: Option<u8>,
    /// The width it is for, as a ratio (None: the font's own).
    pub width: Option<f32>,
    pub ranges: Option<Vec<(u32, u32)>>,
    /// The weight and slant its rule declares, which Chromium synthesizes
    /// bold and italic from.
    pub declared: crate::coretext::Declared,
    /// What tells this face from others: the same face added twice is
    /// registered once.
    pub key: String,
}

impl Face {
    /// A face from an `@font-face` rule's declarations (camelCase names).
    pub fn from_decls<'a>(decls: impl Iterator<Item = (&'a str, &'a str)>, base: Option<&Path>) -> Option<Face> {
        let mut f = Face { base: base.map(Path::to_path_buf), ..Face::default() };
        for (name, value) in decls {
            let v = value.trim().to_string();
            match name {
                "fontFamily" => f.family = unquote(&v),
                "src" => f.src = v,
                "fontWeight" => f.weight = v,
                "fontStyle" => f.style = v,
                "fontStretch" => f.stretch = v,
                "unicodeRange" => f.unicode_range = v,
                _ => {}
            }
        }
        (!f.family.is_empty() && (!f.src.is_empty() || f.data.is_some())).then_some(f)
    }
}

fn unquote(s: &str) -> String {
    s.trim().trim_matches(|c| c == '"' || c == '\'').to_string()
}

/// One entry of a `src` list.
#[derive(Debug, PartialEq)]
enum Src {
    Url(String, Option<String>),
    Local(String),
}

fn sources(src: &str) -> Vec<Src> {
    let mut out = Vec::new();
    for part in crate::dom::css::split(src, ',') {
        let part = part.trim();
        let func = |name: &str| -> Option<(String, &str)> {
            let r = part.strip_prefix(name)?;
            let close = r.find(')')?;
            Some((unquote(&r[..close]), r[close + 1..].trim()))
        };
        if let Some((url, rest)) = func("url(") {
            let format = rest.strip_prefix("format(").and_then(|r| r.find(')').map(|c| unquote(&r[..c]).to_lowercase()));
            out.push(Src::Url(url, format));
        } else if let Some((name, _)) = func("local(") {
            out.push(Src::Local(name));
        } else if part.starts_with('"') || part.starts_with('\'') {
            // FontFace("x", "path") with no url(): a URL as written.
            out.push(Src::Url(unquote(part), None));
        }
    }
    out
}

/// `unicode-range`: `U+0-7F, U+0131, U+4??`.
pub fn unicode_ranges(v: &str) -> Option<Vec<(u32, u32)>> {
    let mut out = Vec::new();
    for part in v.split(',') {
        let p = part.trim();
        let p = p.strip_prefix("U+").or_else(|| p.strip_prefix("u+"))?;
        let range = if let Some((a, b)) = p.split_once('-') {
            (u32::from_str_radix(a, 16).ok()?, u32::from_str_radix(b, 16).ok()?)
        } else if p.contains('?') {
            (u32::from_str_radix(&p.replace('?', "0"), 16).ok()?, u32::from_str_radix(&p.replace('?', "F"), 16).ok()?)
        } else {
            let c = u32::from_str_radix(p, 16).ok()?;
            (c, c)
        };
        out.push(range);
    }
    (!out.is_empty()).then_some(out)
}

fn weight(v: &str) -> Option<f32> {
    let parts: Vec<&str> = v.split_whitespace().collect();
    match parts.as_slice() {
        ["normal"] => Some(400.0),
        ["bold"] => Some(700.0),
        [w] => w.parse().ok(),
        // A range: the font's own (a variable font covers it).
        _ => None,
    }
}

/// A font-stretch value as a ratio of the normal width: a keyword or a
/// percentage. None for anything else (a range: the font's own).
pub fn stretch(v: &str) -> Option<f32> {
    Some(match v.trim() {
        "ultra-condensed" => 0.5,
        "extra-condensed" => 0.625,
        "condensed" => 0.75,
        "semi-condensed" => 0.875,
        "normal" => 1.0,
        "semi-expanded" => 1.125,
        "expanded" => 1.25,
        "extra-expanded" => 1.5,
        "ultra-expanded" => 2.0,
        p => p.strip_suffix('%')?.trim().parse::<f32>().ok().filter(|r| *r >= 0.0)? / 100.0,
    })
}

fn style(v: &str) -> Option<u8> {
    match v.split_whitespace().next() {
        Some("normal") => Some(0),
        Some("italic") => Some(1),
        Some("oblique") => Some(2),
        _ => None,
    }
}

/// An OpenType font from what a file holds: WOFF and WOFF2 unpacked.
pub fn decode(bytes: Vec<u8>) -> Result<Vec<u8>, String> {
    match bytes.get(..4) {
        Some(b"wOF2") => wuff::decompress_woff2(&bytes).map_err(|e| format!("WOFF2: {e:?}")),
        Some(b"wOFF") => wuff::decompress_woff1(&bytes).map_err(|e| format!("WOFF: {e:?}")),
        _ => Ok(bytes),
    }
}

/// Fonts already decoded in this process, by where they came from.
fn decoded() -> &'static Mutex<HashMap<String, Arc<Vec<u8>>>> {
    static CACHE: std::sync::OnceLock<Mutex<HashMap<String, Arc<Vec<u8>>>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Where a URL in a `src` list points.
enum Location {
    Remote(String),
    File(PathBuf),
    Data(Vec<u8>),
}

fn locate(url: &str, base: Option<&Path>, public: &Path) -> Result<Location, String> {
    if url.starts_with("http://") || url.starts_with("https://") {
        return Ok(Location::Remote(url.to_string()));
    }
    if let Some(rest) = url.strip_prefix("//") {
        return Ok(Location::Remote(format!("https://{rest}")));
    }
    if url.starts_with("data:") {
        return fetch::data_url(url).map(Location::Data).ok_or_else(|| "a data: URL that can't be read".to_string());
    }
    if let Some(name) = url.strip_prefix("ngm-static:") {
        return Ok(Location::File(public.join(name.trim_start_matches('/'))));
    }
    let path = Path::new(url);
    if path.is_absolute() && path.is_file() {
        return Ok(Location::File(path.to_path_buf()));
    }
    if let Some(base) = base.filter(|_| !url.starts_with('/')) {
        let p = base.join(url);
        if p.is_file() {
            return Ok(Location::File(p));
        }
    }
    let p = public.join(url.trim_start_matches('/'));
    if p.is_file() {
        return Ok(Location::File(p));
    }
    Err(format!("{url}: no such file"))
}

/// The faces, fetched (several at once) and decoded. A face with no `src`
/// it can use is skipped, as a browser would; one that fails to download
/// is an error, as a render that waits on it would be.
pub fn load(faces: &[Face], public: &Path) -> Result<Vec<Loaded>, String> {
    // Each face's first source in a format there is a decoder for.
    let mut picked: Vec<(usize, String, Location)> = Vec::new();
    for (i, f) in faces.iter().enumerate() {
        if let Some(data) = &f.data {
            let key = format!("bytes:{:p}", Arc::as_ptr(data));
            decoded().lock().unwrap().entry(key.clone()).or_insert_with(|| Arc::new(decode((**data).clone()).unwrap_or_default()));
            picked.push((i, key, Location::Data(Vec::new())));
            continue;
        }
        let mut tried = Vec::new();
        for s in sources(&f.src) {
            let Src::Url(url, format) = s else { continue };
            if format.as_deref().is_some_and(|f| !["woff2", "woff", "truetype", "opentype", "woff2-variations", "truetype-variations", "opentype-variations", "woff-variations", "collection"].contains(&f)) {
                continue;
            }
            match locate(&url, f.base.as_deref(), public) {
                Ok(loc) => {
                    let key = match &loc {
                        Location::Remote(u) => u.clone(),
                        Location::File(p) => p.to_string_lossy().into_owned(),
                        Location::Data(_) => format!("data:{}", fetch::cached(&url).display()),
                    };
                    picked.push((i, key, loc));
                    tried.clear();
                    break;
                }
                Err(e) => tried.push(e),
            }
        }
        // Only `local()` names, or formats there is no decoder for: the
        // system's fonts stand in, as in a browser. URLs that all fail are
        // an error: the video would come out in another font.
        if !tried.is_empty() {
            return Err(format!("font {:?}: {}", f.family, tried.join("; ")));
        }
    }
    let remote: Vec<String> = {
        let have = decoded().lock().unwrap();
        let mut v: Vec<String> = picked.iter().filter_map(|(_, k, l)| matches!(l, Location::Remote(_)).then(|| k.clone())).filter(|k| !have.contains_key(k)).collect();
        v.dedup();
        v
    };
    let paths: HashMap<String, PathBuf> = remote.iter().cloned().zip(fetch::get_all(&remote)?).collect();
    let mut out = Vec::new();
    for (i, key, loc) in picked {
        let f = &faces[i];
        let cached = decoded().lock().unwrap().get(&key).cloned();
        let data = match cached {
            Some(d) => d,
            None => {
                let bytes = match loc {
                    Location::Remote(u) => std::fs::read(&paths[&u]).map_err(|e| format!("{u}: {e}"))?,
                    Location::File(p) => std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display()))?,
                    Location::Data(b) => b,
                };
                let d = Arc::new(decode(bytes).map_err(|e| format!("font {:?} ({key}): {e}", f.family))?);
                decoded().lock().unwrap().insert(key.clone(), d.clone());
                d
            }
        };
        if data.is_empty() {
            continue;
        }
        out.push(Loaded {
            family: f.family.clone(),
            data,
            weight: weight(&f.weight),
            style: style(&f.style),
            width: stretch(&f.stretch),
            ranges: unicode_ranges(&f.unicode_range),
            declared: crate::coretext::declared_of(&f.weight, &f.style),
            key: format!("{}|{key}|{}|{}|{}|{}", f.family, f.weight, f.style, f.stretch, f.unicode_range),
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn descriptors() {
        assert_eq!(
            sources("url(\"a.woff2\") format(\"woff2\"), url(b.ttf) format('truetype'), local(Foo)"),
            vec![Src::Url("a.woff2".into(), Some("woff2".into())), Src::Url("b.ttf".into(), Some("truetype".into())), Src::Local("Foo".into())]
        );
        assert_eq!(unicode_ranges("U+0000-00FF, U+0131, U+4??"), Some(vec![(0, 0xff), (0x131, 0x131), (0x400, 0x4ff)]));
        assert_eq!(weight("100 900"), None);
        assert_eq!(weight("bold"), Some(700.0));
        assert_eq!(style("oblique 10deg"), Some(2));
        assert_eq!([stretch("semi-condensed"), stretch("62.5%"), stretch("ultra-expanded")], [Some(0.875), Some(0.625), Some(2.0)]);
        // A range is the font's own.
        assert_eq!(stretch("62.5% 100%"), None);
    }
}
