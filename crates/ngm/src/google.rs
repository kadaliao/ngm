//! Google Fonts by the names `@remotion/google-fonts/<Name>` imports them
//! (the family's name without spaces), from Google's own public metadata and
//! CSS API. This is ngm's implementation of that package's documented
//! interface; it doesn't use the package.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::fetch;
use crate::fonts::Face;

const METADATA: &str = "https://fonts.google.com/metadata/fonts";

#[derive(Deserialize, Clone, Debug)]
pub struct Family {
    pub family: String,
    #[serde(default)]
    pub subsets: Vec<String>,
    /// "400", "400i", …
    #[serde(default)]
    pub fonts: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    pub axes: Vec<Axis>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Axis {
    pub tag: String,
    pub min: f32,
    pub max: f32,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Metadata {
    family_metadata_list: Vec<Family>,
}

/// The name a family is imported by: its name with only letters and digits.
pub fn import_name(family: &str) -> String {
    family.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

fn metadata(fresh: bool) -> Result<Vec<Family>, String> {
    if fresh {
        let _ = std::fs::remove_file(fetch::cached(METADATA));
    }
    let path = fetch::get(METADATA)?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let start = text.find('{').ok_or("Google Fonts metadata: not JSON")?;
    let m: Metadata = serde_json::from_str(&text[start..]).map_err(|e| format!("Google Fonts metadata: {e}"))?;
    Ok(m.family_metadata_list)
}

/// Every family, for `getAvailableFonts()`.
pub fn families() -> Result<Vec<Family>, String> {
    metadata(false)
}

/// The family imported as `name` ("RobotoMono": "Roboto Mono").
pub fn family(name: &str) -> Result<Family, String> {
    for fresh in [false, true] {
        if let Some(f) = metadata(fresh)?.into_iter().find(|f| import_name(&f.family) == name) {
            return Ok(f);
        }
    }
    Err(format!("Google Fonts has no family imported as {name:?}"))
}

#[derive(Deserialize, Default)]
pub struct Options {
    pub weights: Option<Vec<String>>,
    pub subsets: Option<Vec<String>>,
}

/// What `loadFont()` gives back, and the faces to add.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Loaded {
    pub font_family: String,
    /// style -> weight -> subset -> URL.
    pub fonts: BTreeMap<String, BTreeMap<String, BTreeMap<String, String>>>,
    pub unicode_ranges: BTreeMap<String, String>,
    pub url: String,
    pub faces: Vec<Face>,
}

/// The faces of `family`: `style` ("normal", "italic", or both), the
/// weights and subsets asked for (all, if not). `variable` asks for the
/// whole weight range in one font, where the family has one.
pub fn load(family: &Family, style: Option<&str>, options: &Options, variable: bool) -> Result<Loaded, String> {
    let has = |w: &str, italic: bool| family.fonts.contains_key(&format!("{w}{}", if italic { "i" } else { "" }));
    let styles: Vec<bool> = match style {
        Some("italic") => vec![true],
        Some("normal") => vec![false],
        Some(other) => return Err(format!("{}: no style {other:?}", family.family)),
        None => [false, true].into_iter().filter(|&i| family.fonts.keys().any(|k| k.ends_with('i') == i)).collect(),
    };
    let wght = family.axes.iter().find(|a| a.tag == "wght");
    let mut tuples: Vec<String> = Vec::new();
    for &italic in &styles {
        let ital = if italic { 1 } else { 0 };
        if variable && let Some(a) = wght {
            tuples.push(format!("{ital},{}..{}", a.min, a.max));
            continue;
        }
        let weights: Vec<String> = match &options.weights {
            Some(w) => w.clone(),
            None => family.fonts.keys().filter(|k| k.ends_with('i') == italic).map(|k| k.trim_end_matches('i').to_string()).collect(),
        };
        let mut weights: Vec<u32> = weights.iter().filter_map(|w| w.parse().ok()).collect();
        weights.sort();
        weights.dedup();
        for w in weights {
            if !has(&w.to_string(), italic) {
                return Err(format!("{}: no weight {w} in style {}", family.family, if italic { "italic" } else { "normal" }));
            }
            tuples.push(format!("{ital},{w}"));
        }
    }
    if tuples.is_empty() {
        return Err(format!("{}: nothing to load", family.family));
    }
    let url = format!("https://fonts.googleapis.com/css2?family={}:ital,wght@{}", family.family.replace(' ', "+"), tuples.join(";"));
    let path = fetch::get(&url)?;
    let css = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut faces = Vec::new();
    let mut out = Loaded { font_family: family.family.clone(), fonts: BTreeMap::new(), unicode_ranges: BTreeMap::new(), url, faces: Vec::new() };
    // An @font-face follows a comment naming its subset; a family split in
    // numbered chunks (CJK) has them with no comment, and every chunk goes
    // with the subsets the CSS doesn't name. The text engine fetches a chunk
    // only when the text has a character in it.
    let mut subset = String::new();
    let mut rest = css.as_str();
    while let Some(i) = rest.find(['/', '@']) {
        rest = &rest[i..];
        if let Some(r) = rest.strip_prefix("/*") {
            let end = r.find("*/").unwrap_or(r.len());
            subset = r[..end].trim().to_string();
            rest = &r[(end + 2).min(r.len())..];
        } else if let Some(r) = rest.strip_prefix("@font-face") {
            let open = r.find('{').unwrap_or(0);
            let close = r.find('}').unwrap_or(r.len());
            let body = &r[open + 1..close];
            rest = &r[(close + 1).min(r.len())..];
            let label = std::mem::take(&mut subset);
            let chunk = label.is_empty() || label.starts_with('[');
            let subset = if chunk {
                let n = body.split(".woff2").next().and_then(|u| u.rsplit('.').next()).filter(|n| n.chars().all(|c| c.is_ascii_digit())).unwrap_or("0");
                format!("[{n}]")
            } else {
                label
            };
            let wanted = match &options.subsets {
                None => true,
                Some(list) => list.contains(&subset) || (chunk && list.iter().any(|s| !css.contains(&format!("/* {s} */")))),
            };
            if !wanted {
                continue;
            }
            let decls: Vec<(String, String)> = body
                .split(';')
                .filter_map(|d| d.split_once(':').map(|(k, v)| (camel(k.trim()), v.trim().to_string())))
                .collect();
            let Some(face) = Face::from_decls(decls.iter().map(|(k, v)| (k.as_str(), v.as_str())), None) else { continue };
            let src_url = face.src.split("url(").nth(1).and_then(|u| u.split(')').next()).unwrap_or("").to_string();
            out.fonts
                .entry(face.style.clone())
                .or_default()
                .entry(face.weight.clone())
                .or_default()
                .insert(subset.clone(), src_url);
            out.unicode_ranges.insert(subset.clone(), face.unicode_range.clone());
            faces.push(face);
        } else {
            rest = &rest[1..];
        }
    }
    out.faces = faces;
    Ok(out)
}

fn camel(s: &str) -> String {
    let mut out = String::new();
    let mut up = false;
    for c in s.chars() {
        if c == '-' {
            up = true;
        } else if up {
            out.push(c.to_ascii_uppercase());
            up = false;
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(import_name("Roboto Mono"), "RobotoMono");
        assert_eq!(import_name("M PLUS 1p"), "MPLUS1p");
        assert_eq!(camel("unicode-range"), "unicodeRange");
    }
}
