//! Finding npm packages' files the way a bundler targeting the browser
//! does: node_modules folders up the tree, then `exports` (with the
//! browser, import and production conditions), `browser`, `module`,
//! `main`.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// What a file is wanted for, which decides the conditions a bundler for
/// the browser matches `exports` against.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Import,
    Require,
    /// A style sheet: `@import "pkg"` in CSS.
    Style,
}

fn conditions(kind: Kind) -> &'static [&'static str] {
    match kind {
        Kind::Import => &["browser", "import", "module", "production", "default"],
        Kind::Require => &["browser", "require", "module", "production", "default"],
        Kind::Style => &["style", "browser", "import", "default"],
    }
}

pub const EXTENSIONS: &[&str] = &["tsx", "ts", "jsx", "js", "mts", "mjs", "cjs", "json"];

/// A file as written, with an extension added, or as a folder's index.
/// `a/./b/../c` as `a/c`, without asking the file system: one file, one
/// name, so a module imported two ways is still one module.
pub fn clean(path: &Path) -> PathBuf {
    use std::path::Component;
    let mut out = PathBuf::new();
    for c in path.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::Normal(_))) => {
                out.pop();
            }
            Component::ParentDir if matches!(out.components().next_back(), Some(Component::RootDir)) => {}
            other => out.push(other.as_os_str()),
        }
    }
    out
}

pub fn find_file(path: &Path) -> Option<PathBuf> {
    let path = &clean(path);
    if path.is_file() {
        return Some(path.to_path_buf());
    }
    for ext in EXTENSIONS {
        let with = PathBuf::from(format!("{}.{ext}", path.display()));
        if with.is_file() {
            return Some(with);
        }
    }
    if path.is_dir() {
        // A folder with a package.json of its own (`lib/esm/package.json`).
        if let Some(entry) = package_entry(path, Kind::Import) {
            return Some(entry);
        }
        for ext in EXTENSIONS {
            let index = path.join(format!("index.{ext}"));
            if index.is_file() {
                return Some(index);
            }
        }
    }
    None
}

/// `@scope/name/sub/path` as (`@scope/name`, `./sub/path`).
pub fn split_specifier(spec: &str) -> (&str, String) {
    let mut parts = spec.splitn(if spec.starts_with('@') { 3 } else { 2 }, '/');
    let first = parts.next().unwrap_or("");
    let name_len = if spec.starts_with('@') { first.len() + 1 + parts.next().map_or(0, str::len) } else { first.len() };
    let name = &spec[..name_len.min(spec.len())];
    let rest = &spec[name_len.min(spec.len())..];
    (name, if rest.is_empty() { ".".to_string() } else { format!(".{rest}") })
}

/// The folder of package `name` that a file in `from` would get.
pub fn package_dir(from: &Path, name: &str) -> Option<PathBuf> {
    for dir in from.ancestors() {
        let candidate = dir.join("node_modules").join(name);
        if candidate.join("package.json").is_file() || candidate.is_dir() {
            return Some(candidate);
        }
    }
    None
}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(path).ok()?).ok()
}

/// What a package's `exports` maps `subpath` to, if it has `exports`
/// (Some(None) if they don't allow it).
fn exports_target(exports: &Value, subpath: &str, kind: Kind) -> Option<Option<String>> {
    // `exports: "./index.js"` or a condition object stands for ".".
    let map = match exports {
        Value::Object(m) if m.keys().any(|k| k.starts_with('.')) => m.clone(),
        other => {
            let mut m = serde_json::Map::new();
            m.insert(".".into(), other.clone());
            m
        }
    };
    if let Some(target) = map.get(subpath) {
        return Some(pick(target, kind, None));
    }
    // Patterns: "./*": "./dist/*.js", and folders: "./lib/": "./lib/".
    let mut best: Option<(usize, &Value, String)> = None;
    for (key, target) in &map {
        if let Some(star) = key.find('*') {
            let (prefix, suffix) = (&key[..star], &key[star + 1..]);
            if subpath.starts_with(prefix) && subpath.ends_with(suffix) && subpath.len() >= prefix.len() + suffix.len() {
                let matched = subpath[prefix.len()..subpath.len() - suffix.len()].to_string();
                if best.as_ref().is_none_or(|(len, _, _)| prefix.len() > *len) {
                    best = Some((prefix.len(), target, matched));
                }
            }
        } else if key.ends_with('/') && subpath.starts_with(key.as_str()) && best.as_ref().is_none_or(|(len, _, _)| key.len() > *len) {
            best = Some((key.len(), target, format!("\u{0}{}", &subpath[key.len()..])));
        }
    }
    match best {
        Some((_, target, matched)) => Some(pick(target, kind, Some(&matched))),
        None => Some(None),
    }
}

/// A target with its conditions resolved and `*` filled in.
fn pick(target: &Value, kind: Kind, matched: Option<&str>) -> Option<String> {
    match target {
        Value::String(s) => Some(match matched {
            Some(m) if m.starts_with('\u{0}') => format!("{s}{}", &m[1..]),
            Some(m) => s.replace('*', m),
            None => s.clone(),
        }),
        Value::Array(list) => list.iter().find_map(|t| pick(t, kind, matched)),
        Value::Object(m) => {
            for (cond, t) in m {
                if conditions(kind).contains(&cond.as_str()) {
                    if let Some(found) = pick(t, kind, matched) {
                        return Some(found);
                    }
                }
            }
            None
        }
        _ => None,
    }
}

/// The file a package folder's package.json points at for `.`.
fn package_entry(dir: &Path, kind: Kind) -> Option<PathBuf> {
    let pkg = read_json(&dir.join("package.json"))?;
    if let Some(exports) = pkg.get("exports") {
        if let Some(Some(target)) = exports_target(exports, ".", kind) {
            return find_file(&dir.join(target));
        }
    }
    let fields: &[&str] = if kind == Kind::Style { &["style", "main"] } else { &["browser", "module", "main"] };
    for field in fields {
        if let Some(Value::String(f)) = pkg.get(*field) {
            if let Some(found) = find_file(&dir.join(f)) {
                return Some(found);
            }
        }
    }
    None
}

/// The file `spec` (a package name with an optional subpath) names for a
/// file in `from`.
pub fn resolve(from: &Path, spec: &str, kind: Kind) -> Result<PathBuf, String> {
    let (name, subpath) = split_specifier(spec);
    let dir = package_dir(from, name).ok_or_else(|| format!("can't find package {name:?}; is it installed (npm install)?"))?;
    let pkg = read_json(&dir.join("package.json")).unwrap_or(Value::Null);
    if let Some(exports) = pkg.get("exports") {
        return match exports_target(exports, &subpath, kind) {
            Some(Some(target)) => find_file(&dir.join(&target)).ok_or_else(|| format!("{spec}: {} doesn't exist", dir.join(target).display())),
            _ => Err(format!("{spec}: package {name} doesn't export {subpath}")),
        };
    }
    if subpath == "." {
        return package_entry(&dir, kind).or_else(|| find_file(&dir.join("index"))).ok_or_else(|| format!("{spec}: no entry file"));
    }
    find_file(&dir.join(&subpath)).ok_or_else(|| format!("{spec}: no such file in {name}"))
}

/// The version of package `name` installed for `from`.
pub fn version(from: &Path, name: &str) -> Option<String> {
    let pkg = read_json(&package_dir(from, name)?.join("package.json"))?;
    pkg.get("version")?.as_str().map(str::to_string)
}

/// Whether a .js file is a CommonJS one: by its extension, its package's
/// `type`, then by looking for import and export statements.
pub fn is_commonjs(path: &Path, source: &str) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some("cjs") => return true,
        Some("mjs" | "mts" | "ts" | "tsx" | "jsx") => return false,
        _ => {}
    }
    for dir in path.ancestors().skip(1) {
        let pkg = dir.join("package.json");
        if pkg.is_file() {
            if let Some(Value::String(t)) = read_json(&pkg).and_then(|p| p.get("type").cloned()) {
                if t == "module" {
                    return false;
                }
            }
            break;
        }
    }
    !has_module_syntax(source)
}

/// Whether source text has `import`/`export` statements, by a quick scan
/// that skips strings and comments.
fn has_module_syntax(source: &str) -> bool {
    let b = source.as_bytes();
    let mut i = 0;
    let mut line_start = true;
    while i < b.len() {
        match b[i] {
            b'/' if b.get(i + 1) == Some(&b'/') => {
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
                continue;
            }
            b'/' if b.get(i + 1) == Some(&b'*') => {
                i += 2;
                while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                    i += 1;
                }
                i += 2;
                continue;
            }
            q @ (b'"' | b'\'' | b'`') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
                line_start = false;
            }
            b'\n' | b';' | b'}' => line_start = true,
            c if c.is_ascii_whitespace() => {}
            _ => {
                if line_start {
                    let rest = &source[i..];
                    for kw in ["import", "export"] {
                        if rest.starts_with(kw) {
                            let next = rest.as_bytes().get(kw.len()).copied().unwrap_or(b' ');
                            // `import(` is a dynamic import, allowed in CommonJS.
                            if next == b' ' || next == b'{' || next == b'*' || next == b'"' || next == b'\'' || next == b'\n' || next == b'\t' {
                                return true;
                            }
                        }
                    }
                }
                line_start = false;
            }
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_paths() {
        assert_eq!(clean(Path::new("/a/src/./b/../c.tsx")), PathBuf::from("/a/src/c.tsx"));
        assert_eq!(clean(Path::new("/a/../../b")), PathBuf::from("/b"));
    }
    use serde_json::json;

    #[test]
    fn specifiers() {
        assert_eq!(split_specifier("react"), ("react", ".".to_string()));
        assert_eq!(split_specifier("@remotion/google-fonts/Inter"), ("@remotion/google-fonts", "./Inter".to_string()));
        assert_eq!(split_specifier("tailwindcss/theme.css"), ("tailwindcss", "./theme.css".to_string()));
    }

    #[test]
    fn exports() {
        let e = json!({ ".": { "types": "./a.d.ts", "import": "./esm/index.mjs", "require": "./cjs/index.js" }, "./icons/*": "./dist/icons/*.js", "./package.json": "./package.json" });
        assert_eq!(exports_target(&e, ".", Kind::Import), Some(Some("./esm/index.mjs".into())));
        assert_eq!(exports_target(&e, ".", Kind::Require), Some(Some("./cjs/index.js".into())));
        assert_eq!(exports_target(&e, "./icons/check", Kind::Import), Some(Some("./dist/icons/check.js".into())));
        assert_eq!(exports_target(&e, "./nope", Kind::Import), Some(None));
        assert_eq!(exports_target(&json!("./main.js"), ".", Kind::Import), Some(Some("./main.js".into())));
    }

    #[test]
    fn module_syntax() {
        assert!(has_module_syntax("const a = 1;\nexport const b = 2;"));
        assert!(has_module_syntax("import x from 'y'"));
        assert!(!has_module_syntax("// import x from 'y'\nmodule.exports = { a: 'export b' };"));
        assert!(!has_module_syntax("const m = import('x');"));
    }
}
