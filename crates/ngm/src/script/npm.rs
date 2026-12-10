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
    // TypeScript's way for ES modules: `./util.js` names `util.ts` (as
    // tsc and bundlers resolve it), `.jsx` `.tsx`, `.mjs` `.mts`, `.cjs` `.cts`.
    let ts = match path.extension().and_then(|e| e.to_str()) {
        Some("js") => &["ts", "tsx"][..],
        Some("jsx") => &["tsx"][..],
        Some("mjs") => &["mts"][..],
        Some("cjs") => &["cts"][..],
        _ => &[][..],
    };
    for ext in ts {
        let with = path.with_extension(ext);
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
    Some(map_target(&map, subpath, kind))
}

/// What a map of subpaths (`exports`, `imports`) gives for one: its own
/// key's target, else that of the pattern or folder with the longest
/// prefix, and of those the longest key (Node's `PATTERN_KEY_COMPARE`:
/// `"./*.css"` before `"./*"`, as @fontsource's `700.css` needs).
fn map_target(map: &serde_json::Map<String, Value>, subpath: &str, kind: Kind) -> Option<String> {
    if let Some(target) = map.get(subpath) {
        return pick(target, kind, None);
    }
    // Patterns: "./*": "./dist/*.js", and folders: "./lib/": "./lib/".
    let mut best: Option<((usize, usize), &Value, String)> = None;
    for (key, target) in map {
        if let Some(star) = key.find('*') {
            let (prefix, suffix) = (&key[..star], &key[star + 1..]);
            if subpath.starts_with(prefix) && subpath.ends_with(suffix) && subpath.len() >= prefix.len() + suffix.len() {
                let matched = subpath[prefix.len()..subpath.len() - suffix.len()].to_string();
                let rank = (star + 1, key.len());
                if best.as_ref().is_none_or(|(r, _, _)| rank > *r) {
                    best = Some((rank, target, matched));
                }
            }
        } else if key.ends_with('/') && subpath.starts_with(key.as_str()) {
            let rank = (key.len(), key.len());
            if best.as_ref().is_none_or(|(r, _, _)| rank > *r) {
                best = Some((rank, target, format!("\u{0}{}", &subpath[key.len()..])));
            }
        }
    }
    best.and_then(|(_, target, matched)| pick(target, kind, Some(&matched)))
}

/// What `#name` is for a file: an entry of its package's `imports`
/// (Node's subpath imports; vfile's `#minpath` is its browser file here).
/// One of the package's files, or another module by name.
pub fn own_import(file: &Path, spec: &str, kind: Kind) -> Result<Swap, String> {
    for dir in file.ancestors().skip(1) {
        if dir.file_name().is_some_and(|n| n == "node_modules") {
            break;
        }
        let Some(pkg) = read_json(&dir.join("package.json")) else { continue };
        let Some(Value::Object(imports)) = pkg.get("imports") else {
            // Folders like `lib/esm/` have a package.json that only says `"type"`.
            if pkg.get("name").is_some() {
                break;
            }
            continue;
        };
        return match map_target(imports, spec, kind) {
            Some(target) if target.starts_with("./") => {
                find_file(&dir.join(&target)).map(Swap::File).ok_or_else(|| format!("{} doesn't exist (\"imports\" in {})", dir.join(&target).display(), dir.join("package.json").display()))
            }
            Some(target) => Ok(Swap::Module(target)),
            None => Err(format!("\"imports\" in {} has no {spec} for a browser", dir.join("package.json").display())),
        };
    }
    Err(format!("{spec} is one of a package's own imports, and the package.json above this file has no \"imports\""))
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

/// What a package's `browser` field, in its object form, puts in place
/// of one of its files or of a module its files import.
#[derive(Debug, PartialEq)]
pub enum Swap {
    /// Nothing (`false`): an empty module.
    Empty,
    File(PathBuf),
    /// Another module, by name.
    Module(String),
}

/// The folder of the package a file is in: the nearest package.json up
/// from it with a name (folders like `lib/esm/` have ones that only say
/// `"type"`), not past a node_modules folder.
fn package_root(file: &Path) -> Option<PathBuf> {
    for dir in file.ancestors().skip(1) {
        if dir.file_name().is_some_and(|n| n == "node_modules") {
            return None;
        }
        if let Some(pkg) = read_json(&dir.join("package.json")) {
            if pkg.get("name").is_some() {
                return Some(dir.to_path_buf());
            }
        }
    }
    None
}

/// The `browser` object of the package `file` is in, with its folder.
fn browser_map(file: &Path) -> Option<(PathBuf, serde_json::Map<String, Value>)> {
    let root = package_root(file)?;
    match read_json(&root.join("package.json"))?.get("browser")? {
        Value::Object(m) => Some((root, m.clone())),
        _ => None,
    }
}

fn swap_target(root: &Path, v: &Value) -> Option<Swap> {
    match v {
        Value::Bool(false) => Some(Swap::Empty),
        Value::String(s) if s.starts_with('.') => find_file(&root.join(s)).map(Swap::File),
        Value::String(s) => Some(Swap::Module(s.clone())),
        _ => None,
    }
}

/// What `file`'s package swaps it for in a browser, if anything.
pub fn swap_file(file: &Path) -> Option<Swap> {
    let (root, map) = browser_map(file)?;
    let file = clean(file);
    map.iter()
        .filter(|(k, _)| k.starts_with('.'))
        .find(|(k, _)| {
            let named = clean(&root.join(k));
            named == file || find_file(&named).is_some_and(|f| f == file)
        })
        .and_then(|(_, v)| swap_target(&root, v))
}

/// What the package `from` is in swaps the module `spec` for when its
/// files import it, if anything.
pub fn swap_module(from: &Path, spec: &str) -> Option<Swap> {
    let (root, map) = browser_map(from)?;
    swap_target(&root, map.get(spec)?)
}

/// A tsconfig.json's (or jsconfig.json's) `paths`, as TypeScript reads
/// them: patterns with at most one `*`, each to a list of places, from
/// `baseUrl` (or the file's own folder).
#[derive(Clone, Debug, Default)]
struct Aliases {
    base: Option<PathBuf>,
    paths: Vec<(String, Vec<String>)>,
}

/// JSON with comments and trailing commas, as tsconfig files are.
fn read_jsonc(path: &Path) -> Option<Value> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    let mut in_string = false;
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '/' if chars.peek() == Some(&'/') => {
                while chars.next().is_some_and(|c| c != '\n') {}
                out.push('\n');
            }
            '/' if chars.peek() == Some(&'*') => {
                chars.next();
                let mut last = ' ';
                for c in chars.by_ref() {
                    if last == '*' && c == '/' {
                        break;
                    }
                    last = c;
                }
                out.push(' ');
            }
            _ => out.push(c),
        }
    }
    // Trailing commas: a comma with only white space before `}` or `]`.
    let mut cleaned = String::with_capacity(out.len());
    let bytes: Vec<char> = out.chars().collect();
    let mut in_string = false;
    for (i, &c) in bytes.iter().enumerate() {
        if in_string {
            if c == '"' && bytes[..i].iter().rev().take_while(|&&b| b == '\\').count() % 2 == 0 {
                in_string = false;
            }
        } else if c == '"' {
            in_string = true;
        } else if c == ',' && bytes[i + 1..].iter().find(|b| !b.is_whitespace()).is_some_and(|&b| b == '}' || b == ']') {
            continue;
        }
        cleaned.push(c);
    }
    serde_json::from_str(&cleaned).ok()
}

/// The `paths` and `baseUrl` a tsconfig file has, its `extends` followed.
fn tsconfig_aliases(path: &Path, depth: u32) -> Aliases {
    let Some(json) = read_jsonc(path) else { return Aliases::default() };
    let dir = path.parent().unwrap_or(Path::new("/"));
    let mut aliases = match json.get("extends") {
        Some(Value::String(e)) if depth < 8 => {
            let parent = if e.starts_with('.') || e.starts_with('/') {
                let p = dir.join(e);
                if p.extension().is_some() { Some(p) } else { Some(p.with_extension("json")) }
            } else {
                resolve(dir, e, Kind::Require).ok().or_else(|| package_dir(dir, e).map(|d| d.join("tsconfig.json")))
            };
            parent.map(|p| tsconfig_aliases(&clean(&p), depth + 1)).unwrap_or_default()
        }
        _ => Aliases::default(),
    };
    let options = json.get("compilerOptions");
    if let Some(Value::String(b)) = options.and_then(|o| o.get("baseUrl")) {
        aliases.base = Some(clean(&dir.join(b)));
    }
    if let Some(Value::Object(paths)) = options.and_then(|o| o.get("paths")) {
        // Places in `paths` are from baseUrl, or from this file without one.
        let from = aliases.base.clone().unwrap_or_else(|| dir.to_path_buf());
        aliases.paths = paths
            .iter()
            .map(|(k, v)| {
                let places = v.as_array().map(|a| a.iter().filter_map(|p| p.as_str()).map(|p| from.join(p).to_string_lossy().into_owned()).collect()).unwrap_or_default();
                (k.clone(), places)
            })
            .collect();
    }
    aliases
}

/// The aliases for a file of the project (not one in node_modules): those
/// of the nearest tsconfig.json or jsconfig.json above it.
fn aliases_for(file: &Path) -> Option<Aliases> {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static CACHE: Mutex<Option<HashMap<PathBuf, Option<Aliases>>>> = Mutex::new(None);
    if file.components().any(|c| c.as_os_str() == "node_modules") {
        return None;
    }
    let dir = file.parent()?.to_path_buf();
    if let Some(found) = CACHE.lock().unwrap().get_or_insert_with(HashMap::new).get(&dir) {
        return found.clone();
    }
    let found = dir
        .ancestors()
        .find_map(|d| ["tsconfig.json", "jsconfig.json"].iter().map(|n| d.join(n)).find(|p| p.is_file()))
        .map(|p| tsconfig_aliases(&p, 0));
    CACHE.lock().unwrap().get_or_insert_with(HashMap::new).insert(dir, found.clone());
    found
}

/// The file a tsconfig `paths` alias names for `spec`, imported from
/// `file`: the longest pattern before the `*` that matches, its places
/// in order (TypeScript's rule). Err if one matches and none of its
/// places exists.
pub fn alias(file: &Path, spec: &str) -> Option<Result<PathBuf, String>> {
    let aliases = aliases_for(file)?;
    let mut best: Option<(usize, &Vec<String>, String)> = None;
    for (pattern, places) in &aliases.paths {
        let matched = match pattern.find('*') {
            Some(star) => {
                let (pre, post) = (&pattern[..star], &pattern[star + 1..]);
                (spec.len() >= pre.len() + post.len() && spec.starts_with(pre) && spec.ends_with(post)).then(|| (pre.len(), spec[pre.len()..spec.len() - post.len()].to_string()))
            }
            None => (spec == pattern).then(|| (usize::MAX, String::new())),
        };
        if let Some((len, star)) = matched {
            if best.as_ref().is_none_or(|(l, _, _)| len > *l) {
                best = Some((len, places, star));
            }
        }
    }
    let (_, places, star) = best?;
    let tried: Vec<String> = places.iter().map(|p| p.replace('*', &star)).collect();
    Some(
        tried
            .iter()
            .find_map(|p| find_file(Path::new(p)))
            .ok_or_else(|| format!("{spec}: the tsconfig.json alias names {}, which doesn't exist", tried.join(" or "))),
    )
}

/// A bare name from tsconfig's `baseUrl` (`components/Button`), for when
/// no package has it.
pub fn from_base_url(file: &Path, spec: &str) -> Option<PathBuf> {
    find_file(&aliases_for(file)?.base?.join(spec))
}

/// The version of package `name` installed for `from`.
pub fn version(from: &Path, name: &str) -> Option<String> {
    let pkg = read_json(&package_dir(from, name)?.join("package.json"))?;
    pkg.get("version")?.as_str().map(str::to_string)
}

/// Whether the package `file` is in says it has no side effects
/// (`"sideEffects": false` in its package.json).
pub fn side_effect_free(file: &Path) -> bool {
    package_root(file).and_then(|root| read_json(&root.join("package.json"))).is_some_and(|p| p.get("sideEffects") == Some(&Value::Bool(false)))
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
        // Of patterns with the same prefix, the longer key: @fontsource's.
        let e = json!({ ".": "./index.css", "./*": { "sass": "./*.css", "default": "./*.css" }, "./*.css": { "sass": "./*.css", "default": "./*.css" } });
        assert_eq!(exports_target(&e, "./700.css", Kind::Import), Some(Some("./700.css".into())));
        assert_eq!(exports_target(&e, "./700", Kind::Import), Some(Some("./700.css".into())));
    }

    #[test]
    fn own_imports() {
        let root = std::env::temp_dir().join(format!("ngm-imports-{}", std::process::id()));
        let pkg = root.join("node_modules/vfile");
        std::fs::create_dir_all(pkg.join("lib/deep")).unwrap();
        std::fs::write(
            pkg.join("package.json"),
            r##"{ "name": "vfile", "imports": { "#minpath": { "node": "./lib/minpath.js", "default": "./lib/minpath.browser.js" }, "#internal/*": "./lib/deep/*.js", "#dep": "other-package", "#gone": "./lib/gone.js" } }"##,
        )
        .unwrap();
        // A folder's own package.json without a name doesn't end the search.
        std::fs::write(pkg.join("lib/package.json"), r#"{ "type": "module" }"#).unwrap();
        for f in ["lib/index.js", "lib/minpath.js", "lib/minpath.browser.js", "lib/deep/a.js"] {
            std::fs::write(pkg.join(f), "").unwrap();
        }
        let from = pkg.join("lib/index.js");
        assert_eq!(own_import(&from, "#minpath", Kind::Import), Ok(Swap::File(pkg.join("lib/minpath.browser.js"))));
        assert_eq!(own_import(&from, "#internal/a", Kind::Import), Ok(Swap::File(pkg.join("lib/deep/a.js"))));
        assert_eq!(own_import(&from, "#dep", Kind::Import), Ok(Swap::Module("other-package".into())));
        assert!(own_import(&from, "#gone", Kind::Import).unwrap_err().contains("doesn't exist"));
        assert!(own_import(&from, "#nope", Kind::Import).unwrap_err().contains("has no #nope"));
        // Not past node_modules: a file outside any package with imports.
        assert!(own_import(&root.join("node_modules/x.js"), "#minpath", Kind::Import).is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn module_syntax() {
        assert!(has_module_syntax("const a = 1;\nexport const b = 2;"));
        assert!(has_module_syntax("import x from 'y'"));
        assert!(!has_module_syntax("// import x from 'y'\nmodule.exports = { a: 'export b' };"));
        assert!(!has_module_syntax("const m = import('x');"));
    }
}
