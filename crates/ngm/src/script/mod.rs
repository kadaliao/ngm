//! Compositions are TypeScript or JavaScript modules, with JSX. Each file is
//! turned into plain JavaScript once (oxc: types stripped, JSX compiled for
//! React's automatic runtime); each drawing thread then runs the modules in
//! a QuickJS instance of its own and asks it for frames by number.
//!
//! The modules a composition can import:
//! - its own files, by relative path (`./Card`, `../lib/util.ts`);
//! - "ngm" (the React API) and "ngm/draw" (the drawing API);
//! - "react", "react/jsx-runtime": the React that ngm embeds;
//! - "remotion": the same as "ngm", so components written for Remotion run
//!   with their imports unchanged;
//! - npm packages from node_modules, ES modules or CommonJS, resolved as a
//!   bundler targeting the browser would;
//! - CSS files, which become the page's style sheets (Tailwind's included,
//!   see `styles`), and pictures, fonts and JSON.

mod barrel;
mod npm;
pub(crate) mod styles;
mod tailwind;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use oxc::allocator::Allocator;
use oxc::codegen::{Codegen, CodegenOptions};
use oxc::parser::Parser;
use oxc::semantic::SemanticBuilder;
use oxc::span::SourceType;
use oxc::transformer::{TransformOptions, Transformer};
use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{CatchResultExt, Context, Ctx, Function, Module, Runtime};
use serde::Deserialize;

use crate::display::{Meta, Node};
use crate::dom::DomNode;

const RUNTIME: &str = include_str!("runtime.js");

/// RUNTIME as this QuickJS's bytecode (build.rs). QuickJS reads it in
/// place, so it is aligned as its words are.
#[repr(C, align(8))]
struct Aligned<T: ?Sized>(T);
static RUNTIME_BYTECODE: &Aligned<[u8]> = &Aligned(*include_bytes!(concat!(env!("OUT_DIR"), "/runtime.qjsbc")));
const REACT_EXPORTS: &str = include_str!("react-exports.txt");

/// What "ngm" (and "remotion") export.
const API: &[&str] = &[
    "AbsoluteFill", "Audio", "Composition", "Easing", "Folder", "Freeze", "Html5Audio", "Html5Video", "Img", "Interactive", "Loop", "OffthreadVideo",
    "Sequence", "Series", "Still", "Track", "Video", "cancelRender", "composition", "continueRender", "delayRender", "getInputProps",
    "getMediaInfo", "getRemotionEnvironment", "interpolate", "interpolateColors", "measureSpring", "prefetch", "random",
    "registerRoot", "spring", "staticFile", "useCurrentFrame", "useCurrentScale", "useDelayRender", "useRemotionEnvironment",
    "useVideoConfig",
];

/// What "ngm/draw" exports.
const DRAW: &[&str] = &[
    "rect", "circle", "path", "text", "group", "blur", "shadow", "glow", "linear", "radial", "clamp", "mix", "ease",
    "progress", "interpolate", "spring", "random",
];

/// The source of a module ngm provides, by the name it is imported as.
fn builtin(name: &str) -> Option<String> {
    Some(match name {
        "ngm:runtime" => RUNTIME.to_string(),
        "ngm" => format!("export {{ {} }} from \"ngm:runtime\";", API.join(", ")),
        "ngm/draw" => format!(
            "import {{ draw }} from \"ngm:runtime\";\nexport {{ composition }} from \"ngm:runtime\";\nexport const {{ {} }} = draw;",
            DRAW.join(", ")
        ),
        "react" => {
            let names: Vec<&str> = REACT_EXPORTS.lines().filter(|l| !l.is_empty()).collect();
            format!("import {{ React }} from \"ngm:runtime\";\nexport default React;\nexport const {{ {} }} = React;", names.join(", "))
        }
        "react/jsx-runtime" | "react/jsx-dev-runtime" | "ngm/jsx-runtime" => {
            "export { jsx, jsxs, Fragment, jsx as jsxDEV } from \"ngm:runtime\";".to_string()
        }
        "react-dom" => "import { reactDom } from \"ngm:runtime\";\nexport default reactDom;\nexport const { createPortal, flushSync, unstable_batchedUpdates, findDOMNode, preload, preconnect, prefetchDNS, preinit, version } = reactDom;".to_string(),
        "ngm:boot" => "import \"ngm:runtime\";".to_string(),
        // What a package's `browser` field swaps for nothing.
        EMPTY => "export default {};".to_string(),
        "@remotion/fonts" => "import { loadFontFile } from \"ngm:runtime\";\nexport const loadFont = loadFontFile;".to_string(),
        "@remotion/google-fonts" => "export { getAvailableFonts } from \"ngm:runtime\";".to_string(),
        "@remotion/transitions" => format!("import {{ transitions }} from \"ngm:runtime\";\nexport const {{ {} }} = transitions;", TRANSITIONS.join(", ")),
        _ if name.starts_with("@remotion/transitions/") => {
            let (_, export) = PRESENTATIONS.iter().find(|(path, _)| name.ends_with(&format!("/{path}")))?;
            format!("import {{ transitions }} from \"ngm:runtime\";\nexport const {{ {export} }} = transitions;")
        }
        _ => {
            let family = name.strip_prefix("@remotion/google-fonts/")?;
            format!(
                "import {{ googleFont }} from \"ngm:runtime\";\nconst f = googleFont({});\nexport const {{ fontFamily, loadFont, loadVariableFont, getInfo }} = f;",
                serde_json::to_string(family).unwrap()
            )
        }
    })
}

/// The Remotion packages ngm has its own version of, besides "remotion".
const REMOTION_PACKAGES: &[&str] = &["@remotion/fonts", "@remotion/google-fonts", "@remotion/transitions"];

/// What "@remotion/transitions" exports.
const TRANSITIONS: &[&str] = &["TransitionSeries", "linearTiming", "springTiming", "useTransitionProgress"];

/// The presentations, each a module of its own ("@remotion/transitions/fade")
/// and what it exports.
const PRESENTATIONS: &[(&str, &str)] =
    &[("fade", "fade"), ("slide", "slide"), ("wipe", "wipe"), ("flip", "flip"), ("clock-wipe", "clockWipe"), ("iris", "iris"), ("none", "none")];

/// The names a builtin can be imported by.
fn builtin_name(name: &str) -> Option<String> {
    if REMOTION_PACKAGES.contains(&name) {
        return Some(name.to_string());
    }
    if let Some(presentation) = name.strip_prefix("@remotion/transitions/") {
        if PRESENTATIONS.iter().any(|(path, _)| *path == presentation) {
            return Some(name.to_string());
        }
    }
    if let Some(family) = name.strip_prefix("@remotion/google-fonts/") {
        if !family.is_empty() && family.chars().all(|c| c.is_ascii_alphanumeric()) {
            return Some(name.to_string());
        }
    }
    Some(match name {
        "ngm:runtime" => "ngm:runtime",
        "ngm" | "remotion" => "ngm",
        "ngm/draw" => "ngm/draw",
        "react" => "react",
        "react/jsx-runtime" => "react/jsx-runtime",
        "react/jsx-dev-runtime" => "react/jsx-dev-runtime",
        "ngm/jsx-runtime" => "ngm/jsx-runtime",
        "react-dom" | "react-dom/client" => "react-dom",
        "ngm:boot" => "ngm:boot",
        EMPTY => EMPTY,
        _ => return None,
    }
    .to_string())
}

/// Whether `name` is one of Remotion's packages. ngm never runs their code
/// (it is under the Remotion License, not an open source one): it uses its
/// own versions, and those it doesn't have are an error.
fn is_remotion(name: &str) -> bool {
    name == "remotion" || name.starts_with("remotion/") || name.starts_with("@remotion/")
}

/// What to write instead of a Remotion package ngm has no version of, for
/// those agents write most (in December 2026, all 12 videos with media
/// that agents with Remotion's skills wrote imported "@remotion/media").
fn instead_of(name: &str) -> Option<&'static str> {
    let package = name.splitn(3, '/').take(2).collect::<Vec<_>>().join("/");
    Some(match package.as_str() {
        "@remotion/media" => {
            "its <Video> and <Audio> are \"remotion\"'s: import { Video, Audio } from \"remotion\", with the same props (objectFit goes in style; freeze as a <Freeze> around it)"
        }
        "@remotion/media-parser" => "ngm doesn't read files' metadata in code: put each file's length (and size) in the project as a number",
        "@remotion/media-utils" => {
            "ngm has no audio analysis (useAudioData, useWindowedAudioData, visualizeAudio): work the levels out beforehand and import them as JSON"
        }
        "@remotion/captions" => "captions are data: keep them in the project as an array of { text, startMs, endMs } and show the one for the frame",
        _ => return None,
    })
}

/// Files imported for their path, as a bundler would give their URL.
const ASSETS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "svg", "mp3", "wav", "m4a", "aac", "ogg", "mp4", "mov", "webm", "ttf", "otf", "woff", "woff2"];

/// Node's own modules, which have no place in a video.
const NODE_BUILTINS: &[&str] = &[
    "fs", "path", "os", "crypto", "child_process", "http", "https", "net", "tls", "zlib", "stream", "util", "events",
    "url", "buffer", "assert", "worker_threads", "module", "readline", "vm", "process", "querystring", "dns", "tty",
];

/// The file a relative import names: as written, with an extension added,
/// or as a folder's index.
fn find_file(base: &Path, name: &str) -> Option<PathBuf> {
    let dir = base.parent()?;
    npm::find_file(&dir.join(name))
}

/// What an import or require() of `name` from the file `base` gets: a
/// builtin's name or a file's path.
/// The module a package's `browser` field swaps a file or module for
/// when it says `false`: nothing in it.
const EMPTY: &str = "ngm:empty";

fn resolve_name(base: &str, name: &str, kind: npm::Kind) -> Result<String, String> {
    let found = find_name(base, name, kind)?;
    if found == EMPTY || builtin_name(name).is_some() {
        return Ok(found);
    }
    // A file a package swaps for another in a browser (its `browser`
    // field, as an object).
    Ok(match npm::swap_file(Path::new(&found)) {
        Some(npm::Swap::Empty) => EMPTY.to_string(),
        Some(npm::Swap::File(f)) => f.to_string_lossy().into_owned(),
        Some(npm::Swap::Module(m)) => find_name(base, &m, kind)?,
        None => found,
    })
}

fn find_name(base: &str, name: &str, kind: npm::Kind) -> Result<String, String> {
    if let Some(b) = builtin_name(name) {
        return Ok(b);
    }
    // A module the importing file's package swaps for another.
    if !name.starts_with('.') && !name.starts_with('/') {
        match npm::swap_module(Path::new(base), name) {
            Some(npm::Swap::Empty) => return Ok(EMPTY.to_string()),
            Some(npm::Swap::File(f)) => return Ok(f.to_string_lossy().into_owned()),
            Some(npm::Swap::Module(m)) if m != name => return find_name(base, &m, kind),
            _ => {}
        }
    }
    if let Some(presentation) = name.strip_prefix("@remotion/transitions/") {
        return Err(format!(
            "{name}: ngm's own @remotion/transitions has no \"{presentation}\" presentation yet. It has {}; any other can be written as a custom one: \
             presentation={{{{ component, props }}}}, the component given presentationProgress and presentationDirection",
            PRESENTATIONS.iter().map(|(path, _)| *path).collect::<Vec<_>>().join(", ")
        ));
    }
    if is_remotion(name) {
        return Err(format!(
            "{name} is a Remotion package that ngm has no version of yet. ngm doesn't run Remotion's own code (it is under the Remotion License); \
             it has its own \"remotion\", {}{}",
            REMOTION_PACKAGES.join(", "),
            instead_of(name).map(|what| format!(". Instead: {what}")).unwrap_or_default()
        ));
    }
    if name.starts_with("./") || name.starts_with("../") || name.starts_with('/') || name == "." || name == ".." {
        let name = if name == "." || name == ".." { format!("{name}/") } else { name.to_string() };
        return find_file(Path::new(base), &name).map(|f| f.to_string_lossy().into_owned()).ok_or_else(|| "no such file".to_string());
    }
    let bare = name.strip_prefix("node:").unwrap_or(name);
    if name.starts_with("node:") || NODE_BUILTINS.contains(&bare.split('/').next().unwrap_or(bare)) {
        return Err(format!("{name} is part of Node, which a video doesn't run in"));
    }
    // A package's own imports (`#name`, from "imports" in its
    // package.json). A project may use `#` for a tsconfig alias instead,
    // so one that isn't there goes on to those.
    let mut own = None;
    if name.starts_with('#') {
        match npm::own_import(Path::new(base), name, kind) {
            Ok(npm::Swap::File(f)) => return Ok(f.to_string_lossy().into_owned()),
            Ok(npm::Swap::Module(m)) if m != name => return find_name(base, &m, kind),
            Ok(_) => return Ok(EMPTY.to_string()),
            Err(e) => own = Some(e),
        }
    }
    // The project's own aliases (tsconfig.json `paths`), as TypeScript
    // and most bundler setups resolve them; where none of an alias's
    // places exists, the name is looked for as usual.
    let aliased = npm::alias(Path::new(base), name);
    if let Some(Ok(f)) = aliased {
        return Ok(f.to_string_lossy().into_owned());
    }
    let from = Path::new(base).parent().unwrap_or(Path::new("/"));
    match npm::resolve(from, name, kind) {
        Ok(f) => Ok(f.to_string_lossy().into_owned()),
        Err(e) => npm::from_base_url(Path::new(base), name)
            .map(|f| f.to_string_lossy().into_owned())
            .ok_or_else(|| match (aliased, own) {
                (Some(Err(a)), _) => a,
                (_, Some(own)) => own,
                _ => e,
            }),
    }
}

fn in_node_modules(path: &Path) -> bool {
    path.components().any(|c| c.as_os_str() == "node_modules")
}

/// A composition: its entry file and every file it imports, as JavaScript.
/// Cheap to clone; the drawing threads share the compiled files.
#[derive(Clone)]
pub struct Script {
    pub entry: PathBuf,
    /// The folder with the nearest package.json above the entry (or the
    /// entry's own).
    pub project: PathBuf,
    /// The folder `staticFile()` names files in: the project's `public/`.
    pub public: PathBuf,
    compiled: Arc<Mutex<HashMap<PathBuf, String>>>,
    /// For each compiled file: where its code came from, as (line, column
    /// compiled, line, column written), 0-based, in order.
    maps: Arc<Mutex<HashMap<PathBuf, Arc<Vec<[u32; 4]>>>>>,
    commonjs: Arc<Mutex<HashMap<PathBuf, bool>>>,
    styles: Arc<Mutex<HashMap<(Vec<PathBuf>, u32, u32), crate::dom::sheet::Styles>>>,
}

impl Script {
    pub fn load(path: &Path) -> Result<Script, String> {
        let entry = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = entry.parent().unwrap_or(Path::new("/")).to_path_buf();
        let project = dir.ancestors().find(|d| d.join("package.json").is_file()).unwrap_or(&dir).to_path_buf();
        let script = Script { entry: entry.clone(), public: project.join("public"), project, compiled: Arc::default(), maps: Arc::default(), commonjs: Arc::default(), styles: Arc::default() };
        // Compile the entry now, so its errors show before anything starts.
        script.source(&entry)?;
        Ok(script)
    }

    /// Whether a .js file is CommonJS rather than an ES module.
    fn is_commonjs(&self, path: &Path) -> bool {
        if let Some(&c) = self.commonjs.lock().unwrap().get(path) {
            return c;
        }
        let c = std::fs::read_to_string(path).is_ok_and(|text| npm::is_commonjs(path, &text));
        self.commonjs.lock().unwrap().insert(path.to_path_buf(), c);
        c
    }

    /// The files of the composition (not packages') that have been loaded.
    pub fn own_files(&self) -> Vec<PathBuf> {
        let mut files: Vec<PathBuf> = self.compiled.lock().unwrap().keys().filter(|p| !in_node_modules(p)).cloned().collect();
        files.sort();
        files
    }

    /// A file's JavaScript, compiled the first time it is asked for.
    fn source(&self, path: &Path) -> Result<String, String> {
        if let Some(js) = self.compiled.lock().unwrap().get(path) {
            return Ok(js.clone());
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let js = if ext == "css" {
            // Style sheets join the page's; CSS modules' class names are
            // left as written, so each name maps to itself.
            let path_js = serde_json::to_string(&path.to_string_lossy()).unwrap();
            let module = path.file_name().is_some_and(|n| n.to_string_lossy().ends_with(".module.css"));
            format!(
                "globalThis.__ngm_css({path_js});\nexport default {};",
                if module { "new Proxy({}, { get: (_, k) => (typeof k === \"string\" ? k : undefined) })" } else { "{}" }
            )
        } else if ext == "json" {
            // JSON modules export their value.
            let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            serde_json::from_str::<serde_json::Value>(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            format!("export default {text};")
        } else if ASSETS.contains(&ext.as_str()) {
            // Other files export their path, which <Img> and staticFile-style
            // `src` values take.
            format!("export default {};", serde_json::to_string(&path.to_string_lossy()).unwrap())
        } else {
            let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
            if in_node_modules(path) && matches!(ext.as_str(), "js" | "mjs" | "cjs") {
                // Packages ship plain JavaScript already; those that use
                // Remotion's API have their imports of it checked.
                if source.contains("remotion\"") || source.contains("remotion'") {
                    let allocator = Allocator::default();
                    let source_type = SourceType::from_path(path).unwrap_or_default().with_jsx(true);
                    let parsed = Parser::new(&allocator, &source, source_type).parse();
                    check_remotion_imports(path, &source, &parsed.program, self.remotion_version().as_deref())?;
                }
                source
            } else {
                let (js, map) = compile(path, &source, self.remotion_version().as_deref())?;
                self.maps.lock().unwrap().insert(path.to_path_buf(), Arc::new(map));
                js
            }
        };
        self.compiled.lock().unwrap().insert(path.to_path_buf(), js.clone());
        Ok(js)
    }

    /// The version of remotion the project has installed (else the one
    /// its package.json asks for): Remotion's `VERSION`.
    fn remotion_version(&self) -> Option<String> {
        npm::version(&self.project, "remotion").or_else(|| {
            let pkg: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(self.project.join("package.json")).ok()?).ok()?;
            let v = ["dependencies", "devDependencies"].iter().find_map(|k| pkg.get(*k)?.get("remotion")?.as_str())?;
            let v = v.trim_start_matches(|c: char| !c.is_ascii_digit());
            (!v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')).then(|| v.to_string())
        })
    }

    /// Where a place in a compiled file (1-based line and column, as
    /// QuickJS gives them) was in the file as written.
    fn original(&self, path: &Path, line: u32, col: u32) -> Option<(u32, u32)> {
        let map = self.maps.lock().unwrap().get(path)?.clone();
        let (l, c) = (line.checked_sub(1)?, col.saturating_sub(1));
        let i = map.partition_point(|t| (t[0], t[1]) <= (l, c));
        let t = map.get(i.checked_sub(1)?)?;
        (t[0] == l).then_some((t[2] + 1, t[3] + 1))
    }

    /// An error as the person who wrote the code wants it: places in their
    /// files as written (not compiled), the runtime's own frames left out,
    /// paths from the project, and the first line of theirs shown.
    pub fn explain(&self, message: &str) -> String {
        let files: Vec<PathBuf> = self.maps.lock().unwrap().keys().cloned().collect();
        let mut first: Option<(PathBuf, u32, u32)> = None;
        let mut out = String::new();
        for line in message.lines() {
            let trimmed = line.trim_start();
            // ngm's own frames go, and anonymous ones that aren't in a
            // file (an arrow function in useEffect is in one).
            let in_file = files.iter().any(|f| trimmed.contains(&*f.to_string_lossy()));
            if trimmed.starts_with("at ") && (trimmed.contains("(ngm:") || trimmed.contains(" ngm:") || (trimmed.contains("<anonymous>") && !in_file)) {
                continue;
            }
            let mut line = line.to_string();
            for f in &files {
                let name = f.to_string_lossy();
                let mut from = 0;
                while let Some(at) = line[from..].find(&*name).map(|i| i + from) {
                    let rest = &line[at + name.len()..];
                    let nums: Vec<&str> = rest.strip_prefix(':').map(|r| r.splitn(3, |c: char| !c.is_ascii_digit()).take(2).collect()).unwrap_or_default();
                    let parsed = match nums.as_slice() {
                        [l, c] if rest[1 + l.len()..].starts_with(':') => l.parse::<u32>().ok().zip(c.parse::<u32>().ok()).map(|p| (p, 2 + l.len() + c.len())),
                        _ => None,
                    };
                    let shown = f.strip_prefix(&self.project).map(|p| p.to_string_lossy().into_owned()).unwrap_or_else(|_| name.to_string());
                    let (replacement, used) = match parsed.and_then(|((l, c), used)| self.original(f, l, c).map(|o| (o, used))) {
                        Some(((l, c), used)) => {
                            if first.is_none() && !in_node_modules(f) {
                                first = Some((f.clone(), l, c));
                            }
                            (format!("{shown}:{l}:{c}"), used)
                        }
                        None => (shown, 0),
                    };
                    line.replace_range(at..at + name.len() + used, &replacement);
                    from = at + replacement.len();
                }
            }
            out.push_str(&line);
            out.push('\n');
        }
        // A heading whose lines were all ngm's own goes too.
        let lines: Vec<&str> = out.lines().collect();
        let kept: Vec<&str> = lines
            .iter()
            .enumerate()
            .filter(|(i, l)| l.trim() != "in the component tree:" || lines.get(i + 1).is_some_and(|n| n.starts_with("    ")))
            .map(|(_, l)| *l)
            .collect();
        // Other places in the project, from it too.
        let project = format!("{}/", self.project.display());
        let mut out = kept.join("\n").trim_end().replace(&project, "");
        if let Some((path, l, c)) = first {
            if let Ok(text) = std::fs::read_to_string(&path) {
                let lines: Vec<&str> = text.lines().collect();
                let width = (l + 1).to_string().len();
                out.push_str("\n");
                for n in l.saturating_sub(2).max(1)..=(l + 1).min(lines.len() as u32) {
                    let mark = if n == l { ">" } else { " " };
                    out.push_str(&format!("\n {mark} {n:>width$} | {}", lines[n as usize - 1]));
                    if n == l {
                        let pad: String = lines[n as usize - 1].chars().take(c as usize - 1).map(|ch| if ch == '\t' { '\t' } else { ' ' }).collect();
                        out.push_str(&format!("\n   {:>width$} | {pad}^", ""));
                    }
                }
            }
        }
        out
    }
}

/// TypeScript and JSX to plain JavaScript (nothing else is lowered), and
/// where each piece came from.
/// What a file imports from "remotion" (or "ngm") by name, values only
/// (imports used only as types are gone after the transform), with where.
fn remotion_imports(program: &oxc::ast::ast::Program) -> Vec<(String, u32)> {
    use oxc::ast::ast::{ImportDeclarationSpecifier, Statement};
    let from_remotion = |s: oxc::str::JSStr| s == "remotion" || s == "ngm";
    let mut out = Vec::new();
    for stmt in &program.body {
        match stmt {
            Statement::ImportDeclaration(d) if from_remotion(d.source.value) && !d.import_kind.is_type() => {
                for s in d.specifiers.iter().flatten() {
                    match s {
                        ImportDeclarationSpecifier::ImportSpecifier(s) if !s.import_kind.is_type() => out.push((s.imported.name().to_string(), s.span.start)),
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => out.push(("default".to_string(), s.span.start)),
                        _ => {}
                    }
                }
            }
            Statement::ExportFromDeclaration(d) if from_remotion(d.source.value) && !d.export_kind.is_type() => {
                for s in &d.specifiers {
                    if !s.export_kind.is_type() {
                        out.push((s.local.name().to_string(), s.span.start));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

/// Each name a file imports from "remotion" that ngm's version doesn't
/// have, said where it is imported (QuickJS would say only which).
fn check_remotion_imports(path: &Path, source: &str, program: &oxc::ast::ast::Program, version: Option<&str>) -> Result<(), String> {
    for (name, at) in remotion_imports(program) {
        if API.contains(&name.as_str()) || (name == "VERSION" && version.is_some()) {
            continue;
        }
        let before = &source[..(at as usize).min(source.len())];
        let line = before.matches('\n').count() + 1;
        let col = before.rsplit('\n').next().map_or(0, |l| l.chars().count()) + 1;
        let why = if name == "VERSION" {
            "it is the version of remotion the project has installed, and it has none (nor one in package.json)".to_string()
        } else if name == "default" {
            "\"remotion\" has no default export; import names from it".to_string()
        } else {
            format!(
                "ngm runs its own version of Remotion's API, written from its docs, and that isn't in it yet. It has: {}",
                API.join(", ")
            )
        };
        return Err(format!("{}:{line}:{col}: {name} from \"remotion\": {why}", path.display()));
    }
    Ok(())
}

fn compile(path: &Path, source: &str, version: Option<&str>) -> Result<(String, Vec<[u32; 4]>), String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !matches!(ext, "ts" | "mts" | "tsx" | "jsx" | "js" | "mjs") {
        return Err(format!("{}: can't import a .{ext} file (yet)", path.display()));
    }
    let allocator = Allocator::default();
    // JSX in .js too, as Remotion's bundler takes it; not in .ts, where
    // `<T>(x: T) => x` is a generic and `<T>x` a type assertion.
    let source_type = SourceType::from_path(path).map_err(|e| format!("{}: {e}", path.display()))?.with_jsx(!matches!(ext, "ts" | "mts"));
    let parsed = Parser::new(&allocator, source, source_type).parse();
    if let Some(e) = parsed.diagnostics.errors().next() {
        return Err(format!("{}: {}", path.display(), e.clone().with_source_code(source.to_string())));
    }
    let mut program = parsed.program;
    let scoping = SemanticBuilder::new().build(&program).semantic.into_scoping();
    let transformed = Transformer::new(&allocator, path, &TransformOptions::default()).build_with_scoping(scoping, &mut program);
    if let Some(e) = transformed.diagnostics.errors().next() {
        return Err(format!("{}: {}", path.display(), e.clone().with_source_code(source.to_string())));
    }
    check_remotion_imports(path, source, &program, version)?;
    barrel::narrow(path, &allocator, &mut program);
    let options = CodegenOptions { source_map_path: Some(path.to_path_buf()), ..CodegenOptions::default() };
    let out = Codegen::new().with_options(options).build(&program);
    let mut map: Vec<[u32; 4]> = out.map.map(|m| m.get_tokens().map(|t| [t.get_dst_line(), t.get_dst_col(), t.get_src_line(), t.get_src_col()]).collect()).unwrap_or_default();
    map.sort_unstable();
    Ok((out.code, map))
}

struct Modules {
    script: Script,
}

thread_local! {
    /// The last import that failed, whole: QuickJS cuts the messages it
    /// throws at a couple of hundred bytes.
    static IMPORT_ERROR: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

fn import_error(message: String) -> String {
    IMPORT_ERROR.with(|e| *e.borrow_mut() = Some(message.clone()));
    message
}

impl Resolver for Modules {
    fn resolve<'js>(&mut self, _ctx: &Ctx<'js>, base: &str, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<String> {
        if name.starts_with(barrel::PREFIX) {
            return Ok(name.to_string());
        }
        resolve_name(base, name, npm::Kind::Import).map_err(|e| {
            import_error(format!("{base}: import {name:?}: {e}"));
            rquickjs::Error::new_resolving_message(base, name, e)
        })
    }
}

impl Loader for Modules {
    fn load<'js>(&mut self, ctx: &Ctx<'js>, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<Module<'js, Declared>> {
        if name == "ngm:runtime" {
            // SAFETY: build.rs wrote these bytes with the QuickJS linked
            // here, from the runtime.js above; they live for the process.
            match unsafe { Module::load(ctx.clone(), &RUNTIME_BYTECODE.0) } {
                Ok(m) => return Ok(m),
                Err(_) => drop(ctx.catch()),
            }
        }
        let source = match builtin(name) {
            // Remotion's VERSION, where the project has one.
            Some(s) if name == "ngm" => match self.script.remotion_version() {
                Some(v) => format!("{s}\nexport const VERSION = {};", serde_json::to_string(&v).unwrap()),
                None => s,
            },
            Some(s) => s,
            None if name.starts_with(barrel::PREFIX) => barrel::module(name).map_err(|e| rquickjs::Error::new_loading_message(name, import_error(e)))?,
            None => {
                let path = Path::new(name);
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if matches!(ext, "js" | "cjs") && self.script.is_commonjs(path) {
                    commonjs_wrapper(ctx, name)?
                } else {
                    self.script.source(path).map_err(|e| rquickjs::Error::new_loading_message(name, import_error(e)))?
                }
            }
        };
        Module::declare(ctx.clone(), name, source)
    }
}

const RESERVED: &[&str] = &[
    "break", "case", "catch", "class", "const", "continue", "debugger", "default", "delete", "do", "else", "enum", "export",
    "extends", "false", "finally", "for", "function", "if", "import", "in", "instanceof", "new", "null", "return", "super",
    "switch", "this", "throw", "true", "try", "typeof", "var", "void", "while", "with", "yield", "let", "static",
    "implements", "interface", "package", "private", "protected", "public", "await", "arguments", "eval",
];

/// An ES module standing for a CommonJS one: it runs the module (now, to
/// learn what it exports) and exports `module.exports` as the default and
/// its properties by name, as bundlers do.
fn commonjs_wrapper(ctx: &Ctx, path: &str) -> rquickjs::Result<String> {
    let path_js = serde_json::to_string(path).unwrap();
    let keys: Vec<String> = ctx
        .eval(format!("(() => {{ const m = __ngm_require({path_js}); return m !== null && (typeof m === 'object' || typeof m === 'function') ? Object.keys(m) : []; }})()"))
        .map_err(|e| rquickjs::Error::new_loading_message(path, js_error(ctx, e)))?;
    // A reserved word is a fine export name (zod's `enum`), but not a
    // variable's: those are exported from variables of other names.
    let (reserved, names): (Vec<&String>, Vec<&String>) = keys
        .iter()
        .filter(|k| {
            k.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
                && k.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
                && *k != "default"
                && *k != "__esModule"
        })
        .partition(|k| RESERVED.contains(&k.as_str()));
    let mut out = format!("const m = __ngm_require({path_js});\nexport default m && m.__esModule && \"default\" in m ? m.default : m;\n");
    if !names.is_empty() {
        out += &format!("export const {{ {} }} = m;\n", names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
    }
    for (i, name) in reserved.iter().enumerate() {
        out += &format!("const __ngm_reserved_{i} = m[\"{name}\"];\nexport {{ __ngm_reserved_{i} as {name} }};\n");
    }
    Ok(out)
}

/// What require() runs for a file: its CommonJS source wrapped in a
/// function of `exports, require, module, __filename, __dirname`.
fn commonjs_source(script: &Script, path: &str) -> Result<String, String> {
    let p = Path::new(path);
    let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    let body = if ext == "json" {
        format!("module.exports = {};", std::fs::read_to_string(p).map_err(|e| format!("{path}: {e}"))?)
    } else if ext == "css" {
        format!("globalThis.__ngm_css({});", serde_json::to_string(path).unwrap())
    } else if ASSETS.contains(&ext.as_str()) {
        format!("module.exports = {};", serde_json::to_string(path).unwrap())
    } else {
        let text = std::fs::read_to_string(p).map_err(|e| format!("{path}: {e}"))?;
        if !script.is_commonjs(p) {
            return Err(format!("{path} is an ES module, which require() can't load; import it instead"));
        }
        if in_node_modules(p) { text } else { compile(p, &text, script.remotion_version().as_deref())?.0 }
    };
    Ok(format!("(function (exports, require, module, __filename, __dirname) {{\n{body}\n}})"))
}

/// Sets up what packages expect of their surroundings (`process.env`,
/// `global`, require()) and of the page (style sheets imported).
/// Timers, text encoding, base64 and fetch(), as a page has them.
const WEB: &str = include_str!("web.js");
/// Intl (numbers, plurals, dates), with its locale tables: a line per
/// locale, the tag and a tab first (made by intl-data.mjs).
const INTL: &str = include_str!("intl.js");
const INTL_DATA: &str = include_str!("intl.data");

/// A locale's line of `INTL_DATA`, or "".
fn intl_data(key: &str) -> &'static str {
    INTL_DATA
        .lines()
        .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('\t')))
        .unwrap_or("")
}

/// A CSS color as a canvas takes it, `#rrggbbaa`; None if it isn't one.
fn canvas_color(s: String) -> Option<String> {
    crate::dom::css::color(&s).map(crate::dom::css::hex)
}

/// A canvas's `filter` as JSON: `{"effects": [...]}`, `{"error": "..."}`
/// for one ngm can't draw, or null for a value Chromium doesn't take.
fn canvas_filter(s: String) -> String {
    match crate::dom::canvas_filter(&s) {
        None => "null".into(),
        Some(Ok(effects)) => serde_json::json!({ "effects": effects }).to_string(),
        Some(Err(error)) => serde_json::json!({ "error": error }).to_string(),
    }
}

/// SVG path data as `Path2D` reads it: absolute, its arcs and short forms
/// made cubics and lines, in M, L, Q, C and Z. Up to the first command
/// that doesn't read, as a browser draws it.
fn svg_path(d: String) -> String {
    use vello::kurbo::PathEl;
    let path = crate::dom::svg::path_data(&d);
    let mut out = String::new();
    for el in path.elements() {
        let s = match *el {
            PathEl::MoveTo(p) => format!("M {} {} ", p.x, p.y),
            PathEl::LineTo(p) => format!("L {} {} ", p.x, p.y),
            PathEl::QuadTo(a, p) => format!("Q {} {} {} {} ", a.x, a.y, p.x, p.y),
            PathEl::CurveTo(a, b, p) => format!("C {} {} {} {} {} {} ", a.x, a.y, b.x, b.y, p.x, p.y),
            PathEl::ClosePath => "Z ".to_string(),
        };
        out.push_str(&s);
    }
    out
}

/// A shape's length, a point along it and its box (`svg::measure`), as
/// JSON; else the error, which `element.js` throws.
fn svg_shape(tag: String, props: String, at: f64) -> String {
    match crate::dom::svg::measure(&tag, &props, at) {
        Ok(m) => serde_json::to_string(&m).unwrap_or_default(),
        Err(e) => e,
    }
}

/// The computer's time zone, as dates in it are named: TZ, or where
/// /etc/localtime points ("" if neither says).
fn time_zone() -> String {
    if let Ok(tz) = std::env::var("TZ") {
        let tz = tz.trim_start_matches(':');
        if !tz.is_empty() && !tz.starts_with('/') {
            return tz.to_string();
        }
    }
    std::fs::read_link("/etc/localtime")
        .ok()
        .and_then(|p| p.to_str().and_then(|s| s.split_once("zoneinfo/").map(|(_, z)| z.to_string())))
        .unwrap_or_default()
}

const PRELUDE: &str = r#"
globalThis.queueMicrotask ??= (f) => Promise.resolve().then(f);
globalThis.global ??= globalThis;
globalThis.process ??= { env: { NODE_ENV: "production" }, browser: true, platform: "browser", version: "", versions: {}, argv: [], cwd: () => "/", nextTick: (f, ...a) => Promise.resolve().then(() => f(...a)) };
globalThis.__ngm_css_files = [];
globalThis.__ngm_css = (path) => {
  if (!__ngm_css_files.includes(path)) __ngm_css_files.push(path);
};
{
  const cache = new Map();
  const load = (path) => {
    const cached = cache.get(path);
    if (cached) return cached.exports;
    const module = { exports: {}, id: path, filename: path, loaded: false };
    cache.set(path, module);
    const dir = path.slice(0, path.lastIndexOf("/"));
    const fn = (0, eval)(__ngm_cjs_source(path));
    const require = (spec) => {
      const r = __ngm_resolve(spec, path);
      return r.startsWith("builtin:") ? __ngm_builtin(r.slice(8)) : load(r);
    };
    require.resolve = (spec) => __ngm_resolve(spec, path);
    fn.call(module.exports, module.exports, require, module, path, dir);
    module.loaded = true;
    return module.exports;
  };
  globalThis.__ngm_require = load;
}
"#;

/// What a frame is made of: the drawing API's nodes, or React's elements
/// (laid out and turned into nodes by `dom`).
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Frame {
    Nodes(Vec<Node>),
    Dom(Vec<DomNode>),
}

/// One QuickJS instance running a composition.
pub struct Instance {
    _runtime: Runtime,
    context: Context,
    /// The CSS files the composition imported, in the order it did.
    pub stylesheets: Vec<PathBuf>,
    /// Fonts the code handed over as bytes, by number.
    font_bytes: Arc<Mutex<Vec<Arc<Vec<u8>>>>>,
    /// The faces handed to the renderer so far, for measuring text.
    handed: Arc<Mutex<Vec<crate::fonts::Face>>>,
    /// For errors: where the compiled code came from.
    script: Script,
}

fn js_error(ctx: &rquickjs::Ctx, e: rquickjs::Error) -> String {
    let caught = Err::<(), _>(e).catch(ctx).unwrap_err().to_string();
    // An import that failed: its message whole.
    if caught.contains("Error loading module") || caught.contains("Error resolving module") {
        if let Some(whole) = IMPORT_ERROR.with(|e| e.borrow_mut().take()) {
            return format!("Error: {whole}");
        }
    }
    caught
}

impl Instance {
    pub fn new(script: &Script) -> Result<Instance, String> {
        Instance::start(script).map_err(|e| script.explain(&e))
    }

    fn start(script: &Script) -> Result<Instance, String> {
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        runtime.set_max_stack_size(4 << 20);
        runtime.set_loader(Modules { script: script.clone() }, Modules { script: script.clone() });
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        let entry = script.entry.to_string_lossy().into_owned();
        let source = script.source(&script.entry)?;
        let font_bytes: Arc<Mutex<Vec<Arc<Vec<u8>>>>> = Arc::default();
        let bytes = font_bytes.clone();
        let handed: Arc<Mutex<Vec<crate::fonts::Face>>> = Arc::default();
        let stylesheets = context.with(|ctx| -> Result<Vec<PathBuf>, String> {
            let globals = ctx.globals();
            let resolve = Function::new(ctx.clone(), |ctx: Ctx<'_>, spec: String, from: String| -> rquickjs::Result<String> {
                match resolve_name(&from, &spec, npm::Kind::Require) {
                    Ok(r) if r == EMPTY => Ok("builtin:node".to_string()),
                    Ok(r) if builtin_name(&spec).is_some() => Ok(format!("builtin:{r}")),
                    Ok(r) => Ok(r),
                    // Node's modules: packages that require() them mostly
                    // only use them on Node.
                    Err(_) if NODE_BUILTINS.contains(&spec.strip_prefix("node:").unwrap_or(&spec)) => Ok("builtin:node".to_string()),
                    Err(e) => Err(rquickjs::Exception::throw_message(&ctx, &format!("require({spec:?}) from {from}: {e}"))),
                }
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_resolve", resolve).map_err(|e| e.to_string())?;
            let s = script.clone();
            let cjs = Function::new(ctx.clone(), move |ctx: Ctx<'_>, path: String| -> rquickjs::Result<String> {
                commonjs_source(&s, &path).map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_cjs_source", cjs).map_err(|e| e.to_string())?;
            fonts_natives(&ctx, &bytes).map_err(|e| e.to_string())?;
            let public = script.public.clone();
            let media_info = Function::new(ctx.clone(), move |ctx: Ctx<'_>, src: String| -> rquickjs::Result<String> {
                let run = || -> Result<String, String> {
                    let path = crate::media::resolve(&src, &public)?;
                    let i = crate::media::info(&path)?;
                    Ok(serde_json::json!({ "duration": i.duration, "width": i.width, "height": i.height, "fps": i.fps, "path": path.to_string_lossy() }).to_string())
                };
                run().map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_media_info", media_info).map_err(|e| e.to_string())?;
            // A picture for a canvas (`new Image()`, an <img>): its file and
            // size, found as an <img>'s are.
            let assets = std::sync::Arc::new(crate::dom::Assets::new(script.public.clone()));
            let image = Function::new(ctx.clone(), move |ctx: Ctx<'_>, src: String| -> rquickjs::Result<String> {
                let run = || -> Result<String, String> {
                    let path = assets.path(&src)?;
                    if let Some(svg) = assets.svg(&path)? {
                        // Its natural size, as an <img>'s (300 by 150 without one).
                        let (w, h, ratio) = svg.natural();
                        let (w, h) = match (w, h, ratio) {
                            (Some(w), Some(h), _) => (w, h),
                            (Some(w), None, Some(r)) => (w, w / r),
                            (None, Some(h), Some(r)) => (h * r, h),
                            _ => (300.0, 150.0),
                        };
                        return Ok(serde_json::json!({ "path": path, "width": w, "height": h, "svg": true }).to_string());
                    }
                    let (width, height) = assets.size(&src, &path)?;
                    Ok(serde_json::json!({ "path": path, "width": width, "height": height }).to_string())
                };
                run().map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_image", image).map_err(|e| e.to_string())?;
            let public = script.public.clone();
            let fetch = Function::new(
                ctx.clone(),
                linked(move |ctx, url: String, method: String, headers: String, body: Option<String>| {
                    let headers: Vec<(String, String)> = serde_json::from_str::<std::collections::BTreeMap<String, String>>(&headers).unwrap_or_default().into_iter().collect();
                    let r = crate::fetch::request(&url, &method, &headers, body.as_deref(), &public).map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))?;
                    let o = rquickjs::Object::new(ctx.clone())?;
                    o.set("status", r.status)?;
                    o.set("statusText", r.status_text)?;
                    let h: std::collections::BTreeMap<_, _> = r.headers.into_iter().collect();
                    o.set("headers", serde_json::to_string(&h).unwrap_or_default())?;
                    o.set("body", rquickjs::ArrayBuffer::new(ctx.clone(), r.body.as_slice().to_vec())?)?;
                    Ok(o)
                }),
            )
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_fetch", fetch).map_err(|e| e.to_string())?;
            let log = Function::new(ctx.clone(), |level: String, text: String| {
                // React's development warnings say nothing a video needs.
                if level == "debug" && std::env::var_os("NGM_DEBUG").is_none() {
                    return;
                }
                let tag = match level.as_str() {
                    "warn" => "warning: ",
                    "error" => "error: ",
                    _ => "",
                };
                eprintln!("{tag}{text}");
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_log", log).map_err(|e| e.to_string())?;
            let data = Function::new(ctx.clone(), |key: String| intl_data(&key)).map_err(|e| e.to_string())?;
            globals.set("__ngm_intl_data", data).map_err(|e| e.to_string())?;
            let zone = Function::new(ctx.clone(), time_zone).map_err(|e| e.to_string())?;
            globals.set("__ngm_time_zone", zone).map_err(|e| e.to_string())?;
            let color = Function::new(ctx.clone(), canvas_color).map_err(|e| e.to_string())?;
            globals.set("__ngm_color", color).map_err(|e| e.to_string())?;
            let filter = Function::new(ctx.clone(), canvas_filter).map_err(|e| e.to_string())?;
            globals.set("__ngm_canvas_filter", filter).map_err(|e| e.to_string())?;
            let path = Function::new(ctx.clone(), svg_path).map_err(|e| e.to_string())?;
            globals.set("__ngm_svg_path", path).map_err(|e| e.to_string())?;
            let shape = Function::new(ctx.clone(), svg_shape).map_err(|e| e.to_string())?;
            globals.set("__ngm_shape", shape).map_err(|e| e.to_string())?;
            let media = Function::new(ctx.clone(), |query: String, width: f64, height: f64| crate::dom::sheet::media(&query, crate::dom::sheet::Env { viewport: (width as f32, height as f32) }))
                .map_err(|e| e.to_string())?;
            globals.set("__ngm_media", media).map_err(|e| e.to_string())?;
            let measurer: Rc<RefCell<Option<Measurer>>> = Default::default();
            let measure = measure_text(&ctx, measurer.clone(), handed.clone(), bytes.clone(), script.public.clone()).map_err(|e| e.to_string())?;
            globals.set("__ngm_measure_text", measure).map_err(|e| e.to_string())?;
            let layout = measure_layout(&ctx, measurer, handed.clone(), bytes.clone(), script.clone()).map_err(|e| e.to_string())?;
            globals.set("__ngm_layout", layout).map_err(|e| e.to_string())?;
            let (pixels, png) = canvas_pixels(&ctx, Default::default(), handed.clone(), bytes.clone(), script.clone()).map_err(|e| e.to_string())?;
            globals.set("__ngm_canvas_pixels", pixels).map_err(|e| e.to_string())?;
            globals.set("__ngm_canvas_png", png).map_err(|e| e.to_string())?;
            let put = Function::new(ctx.clone(), |ctx: Ctx<'_>, buffer: rquickjs::ArrayBuffer<'_>, w: u32, h: u32| -> rquickjs::Result<String> {
                let data = unsafe { buffer.as_bytes() }.map(<[u8]>::to_vec).unwrap_or_default();
                if data.len() != w as usize * h as usize * 4 {
                    return Err(rquickjs::Exception::throw_message(&ctx, "putImageData: the pixels aren't as many as the size says"));
                }
                Ok(crate::pixels::put(data, w, h))
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_pixels", put).map_err(|e| e.to_string())?;
            ctx.eval::<(), _>(PRELUDE).map_err(|e| js_error(&ctx, e))?;
            ctx.eval::<(), _>(WEB).map_err(|e| js_error(&ctx, e))?;
            ctx.eval::<(), _>(INTL).map_err(|e| js_error(&ctx, e))?;
            // The runtime first, so require() can hand out React.
            Module::evaluate(ctx.clone(), "ngm:boot-entry", "import \"ngm:boot\";")
                .and_then(|p| p.finish::<()>())
                .map_err(|e| js_error(&ctx, e))?;
            ctx.eval::<(), _>("{ const b = __ngm_builtin; globalThis.__ngm_builtin = (n) => (n === \"node\" ? {} : b(n)); }").map_err(|e| js_error(&ctx, e))?;
            let promise = Module::evaluate(ctx.clone(), entry, source).map_err(|e| js_error(&ctx, e))?;
            promise.finish::<()>().map_err(|e| js_error(&ctx, e))?;
            drain(&ctx)?;
            let files: Vec<String> = ctx.eval("__ngm_css_files").map_err(|e| js_error(&ctx, e))?;
            Ok(files.into_iter().map(PathBuf::from).collect())
        })?;
        Ok(Instance { _runtime: runtime, context, stylesheets, font_bytes, handed, script: script.clone() })
    }

    /// Picks the composition (by id, or the first), gives it `props` (a
    /// JSON object) over its defaults, and returns it. Call it before
    /// `frame`.
    pub fn meta(&self, id: Option<&str>, props: Option<&str>) -> Result<Meta, String> {
        let json: String = self
            .context
            .with(|ctx| {
                let f: Function = ctx.globals().get("__ngm_meta").map_err(|e| js_error(&ctx, e))?;
                let first: String = f.call((id, props)).map_err(|e| js_error(&ctx, e))?;
                settle(&ctx, first, "__ngm_meta_result", "calculateMetadata()")
            })
            .map_err(|e| self.script.explain(&e))?;
        let mut meta: Meta = serde_json::from_str(&json).map_err(|e| format!("composition: {e}"))?;
        meta.props = props.map(str::to_string);
        Ok(meta)
    }

    pub fn frame(&self, index: u64) -> Result<Frame, String> {
        let json: String = self
            .context
            .with(|ctx| {
                let f: Function = ctx.globals().get("__ngm_frame").map_err(|e| js_error(&ctx, e))?;
                let first: String = f.call((index as f64,)).map_err(|e| js_error(&ctx, e))?;
                drain(&ctx)?;
                settle(&ctx, first, "__ngm_frame_settle", "the component")
            })
            .map_err(|e| format!("frame {index}: {}", self.script.explain(&e)))?;
        serde_json::from_str(&json).map_err(|e| format!("frame {index}: {e}"))
    }
}

/// Runs the promise callbacks waiting: what code started (a font loading)
/// is done before the frame is drawn.
fn drain(ctx: &Ctx) -> Result<(), String> {
    ctx.drain_jobs().map_err(|e| format!("in a promise callback: {e:?}"))
}

/// Ties the object a native function returns to the context it was given.
fn linked<F>(f: F) -> F
where
    F: for<'js> Fn(Ctx<'js>, String, String, String, Option<String>) -> rquickjs::Result<rquickjs::Object<'js>>,
{
    f
}

/// How long a frame may wait for its data (Remotion's delayRender() timeout).
const WAIT: std::time::Duration = std::time::Duration::from_secs(30);

/// `first`, or (while it is "", waiting on promises, timers or a
/// delayRender()) what `poll` gives once the waiting work has run: promise
/// callbacks first, then timers in order, with no real time passing.
fn settle(ctx: &Ctx, first: String, poll: &str, what: &str) -> Result<String, String> {
    if !first.is_empty() {
        return Ok(first);
    }
    let poll: Function = ctx.globals().get(poll).map_err(|e| js_error(ctx, e))?;
    let timer: Function = ctx.globals().get("__ngm_run_timer").map_err(|e| js_error(ctx, e))?;
    let started = std::time::Instant::now();
    loop {
        drain(ctx)?;
        let out: String = poll.call(()).map_err(|e| js_error(ctx, e))?;
        if !out.is_empty() {
            return Ok(out);
        }
        let ran: bool = timer.call((true,)).map_err(|e| js_error(ctx, e))?;
        if !ran || started.elapsed() > WAIT {
            drain(ctx)?;
            let out: String = poll.call(()).map_err(|e| js_error(ctx, e))?;
            if !out.is_empty() {
                return Ok(out);
            }
            let pending: String = ctx.eval("__ngm_pending()").map_err(|e| js_error(ctx, e))?;
            let why = if ran { format!("still waiting after {} s", WAIT.as_secs()) } else { "nothing left to wait for".to_string() };
            return Err(if pending.is_empty() {
                format!("{what} never finished ({why}): a promise it waits on never settles")
            } else {
                format!("delayRender() never continued ({why}): {pending}")
            });
        }
    }
}

/// What fonts.js asks of the host: Google Fonts' families and faces, and a
/// place for fonts handed over as bytes.
fn fonts_natives(ctx: &Ctx, bytes: &Arc<Mutex<Vec<Arc<Vec<u8>>>>>) -> rquickjs::Result<()> {
    let globals = ctx.globals();
    let throw = |ctx: &Ctx, e: String| rquickjs::Exception::throw_message(ctx, &e);
    globals.set(
        "__ngm_google_family",
        Function::new(ctx.clone(), move |ctx: Ctx<'_>, name: String| -> rquickjs::Result<String> {
            crate::google::family(&name).map(|f| f.family).map_err(|e| throw(&ctx, e))
        })?,
    )?;
    globals.set(
        "__ngm_google_font",
        Function::new(ctx.clone(), move |ctx: Ctx<'_>, name: String, style: String, options: String, variable: bool, load: bool| -> rquickjs::Result<String> {
            let run = || -> Result<String, String> {
                let family = crate::google::family(&name)?;
                let options: crate::google::Options = serde_json::from_str(&options).map_err(|e| e.to_string())?;
                let mut out = crate::google::load(&family, (!style.is_empty()).then_some(style.as_str()), &options, variable)?;
                if !load {
                    out.faces.clear();
                }
                serde_json::to_string(&out).map_err(|e| e.to_string())
            };
            run().map_err(|e| throw(&ctx, format!("{name}: {e}")))
        })?,
    )?;
    globals.set(
        "__ngm_google_list",
        Function::new(ctx.clone(), move |ctx: Ctx<'_>| -> rquickjs::Result<String> {
            let list = crate::google::families().map_err(|e| throw(&ctx, e))?;
            let out: Vec<serde_json::Value> = list
                .iter()
                .map(|f| serde_json::json!({ "fontFamily": f.family, "importName": crate::google::import_name(&f.family) }))
                .collect();
            Ok(serde_json::Value::Array(out).to_string())
        })?,
    )?;
    let store = bytes.clone();
    globals.set(
        "__ngm_font_bytes",
        Function::new(ctx.clone(), move |buffer: rquickjs::ArrayBuffer<'_>| -> String {
            // Copied before any JavaScript runs again.
            let data = unsafe { buffer.as_bytes() }.map(<[u8]>::to_vec).unwrap_or_default();
            let mut s = store.lock().unwrap();
            s.push(Arc::new(data));
            format!("ngm-bytes:{}", s.len() - 1)
        })?,
    )?;
    Ok(())
}

impl Instance {
    /// The font faces the code added since the last call.
    pub fn take_fonts(&self) -> Result<Vec<crate::fonts::Face>, String> {
        let json: String = self.context.with(|ctx| {
            ctx.eval::<String, _>("(() => { const f = globalThis.__ngm_fonts; if (!f || !f.length) return \"\"; const s = JSON.stringify(f); f.length = 0; return s; })()")
                .map_err(|e| js_error(&ctx, e))
        })?;
        if json.is_empty() {
            return Ok(Vec::new());
        }
        let faces = read_faces(&json, &self.font_bytes)?;
        self.handed.lock().unwrap().extend(faces.iter().cloned());
        Ok(faces)
    }
}

/// Faces as fonts.js lists them, with the bytes the code handed over.
fn read_faces(json: &str, bytes: &Mutex<Vec<Arc<Vec<u8>>>>) -> Result<Vec<crate::fonts::Face>, String> {
    let mut faces: Vec<crate::fonts::Face> = serde_json::from_str(json).map_err(|e| format!("fonts: {e}"))?;
    let bytes = bytes.lock().unwrap();
    for f in &mut faces {
        if let Some(n) = f.src.split("ngm-bytes:").nth(1).and_then(|r| r.trim_end_matches(['"', ')', '\'']).parse::<usize>().ok()) {
            f.data = bytes.get(n).cloned();
        }
    }
    Ok(faces)
}

/// `__ngm_measure_text(json)`: one line of a canvas's text, laid out as
/// the renderer will lay it out (`Text::line_metrics`), with the fonts
/// the code has added so far. The families come back as the fonts know
/// them (`font`).
/// What a script measures with (`measureText`, `getBoundingClientRect()`):
/// a text engine of its own, with the fonts the page has, and pictures'
/// sizes.
struct Measurer {
    text: crate::text::Text,
    assets: crate::dom::Assets,
    seen: std::collections::HashSet<String>,
}

impl Measurer {
    /// The measurer, with the fonts handed over so far and those waiting
    /// in the script (`__ngm_fonts`), and `more`.
    fn ready<'a>(
        slot: &'a mut Option<Measurer>,
        ctx: &Ctx<'_>,
        handed: &Mutex<Vec<crate::fonts::Face>>,
        bytes: &Mutex<Vec<Arc<Vec<u8>>>>,
        public: &Path,
        more: Vec<crate::fonts::Face>,
    ) -> Result<&'a mut Measurer, String> {
        let faces = faces_now(ctx, handed, bytes, more)?;
        let m = slot.get_or_insert_with(|| Measurer { text: crate::text::Text::default(), assets: crate::dom::Assets::new(public.to_path_buf()), seen: Default::default() });
        let new: Vec<crate::fonts::Face> = faces.into_iter().filter(|f| m.seen.insert(face_key(f))).collect();
        if !new.is_empty() {
            m.text.add_faces(new, public)?;
        }
        Ok(m)
    }
}

/// The fonts handed over so far, those waiting in the script
/// (`__ngm_fonts`), and `more`.
fn faces_now(ctx: &Ctx<'_>, handed: &Mutex<Vec<crate::fonts::Face>>, bytes: &Mutex<Vec<Arc<Vec<u8>>>>, more: Vec<crate::fonts::Face>) -> Result<Vec<crate::fonts::Face>, String> {
    let waiting: String = ctx.eval("JSON.stringify(globalThis.__ngm_fonts || [])").map_err(|e| js_error(ctx, e))?;
    let mut faces = handed.lock().unwrap().clone();
    faces.extend(read_faces(&waiting, bytes)?);
    faces.extend(more);
    Ok(faces)
}

fn face_key(f: &crate::fonts::Face) -> String {
    format!("{}|{}|{}|{}|{}", f.family, f.src, f.weight, f.style, f.unicode_range)
}

/// What a canvas's pixels are read back with (`getImageData`,
/// `toDataURL`): a painter of its own, on the GPU frames are drawn on,
/// made the first time and as big as the largest canvas read so far.
struct Readback {
    painter: crate::render::Painter,
    output: crate::render::output::Output,
    buffer: vello::wgpu::Buffer,
    seen: std::collections::HashSet<String>,
}

impl Readback {
    fn ready<'a>(slot: &'a mut Option<Readback>, (w, h): (u32, u32), faces: Vec<crate::fonts::Face>, public: &Path) -> Result<&'a mut Readback, String> {
        let had = slot.as_ref().map_or((0, 0), |r| r.painter.size());
        if had.0 < w || had.1 < h {
            // Even sides: the output's planes are 4:2:0.
            let (w, h) = ((w.max(had.0) + 1) & !1, (h.max(had.1) + 1) & !1);
            let gpu = crate::gpu::current()?;
            let meta = Meta {
                id: None,
                ids: Vec::new(),
                props: None,
                exact: false,
                transparent: true,
                width: w,
                height: h,
                fps: 30.0,
                frames: 1,
                background: None,
                finish: Default::default(),
                resolved_props: None,
            };
            let painter = crate::render::Painter::new(gpu.clone(), &meta)?;
            let output = crate::render::output::Output::new(&gpu.device, &painter.frame_view, w, h, meta.finish);
            let buffer = gpu.device.create_buffer(&vello::wgpu::BufferDescriptor {
                label: Some("canvas pixels"),
                size: output.rgba_buffer.size(),
                usage: vello::wgpu::BufferUsages::COPY_DST | vello::wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            });
            *slot = Some(Readback { painter, output, buffer, seen: Default::default() });
        }
        let r = slot.as_mut().expect("made above");
        let new: Vec<crate::fonts::Face> = faces.into_iter().filter(|f| r.seen.insert(face_key(f))).collect();
        if !new.is_empty() {
            r.painter.text.add_faces(new, public)?;
        }
        Ok(r)
    }

    /// A canvas's `nodes` (its bitmap, `w` by `h`, as a group) drawn, and
    /// the pixels of `region` in it: rows of RGBA, alpha not multiplied
    /// in, transparent outside the bitmap.
    fn read(&mut self, mut nodes: Vec<Node>, (w, h): (u32, u32), (sx, sy, sw, sh): (i64, i64, u32, u32)) -> Result<Vec<u8>, String> {
        self.painter.prepare(&mut nodes)?;
        self.painter.draw(&nodes)?;
        if let Some(e) = self.painter.text.take_error() {
            return Err(e);
        }
        let gpu = self.painter.gpu.clone();
        let mut enc = gpu.device.create_command_encoder(&Default::default());
        self.output.rgba(&mut enc);
        enc.copy_buffer_to_buffer(&self.output.rgba_buffer, 0, &self.buffer, 0, self.buffer.size());
        gpu.wait(gpu.queue.submit([enc.finish()]))?;
        crate::encode::pipeline::map(&gpu.device, &self.buffer)?;
        let mut out = vec![0u8; sw as usize * sh as usize * 4];
        {
            let data = self.buffer.slice(..).get_mapped_range().map_err(|e| format!("mapped range: {e}"))?;
            let stride = self.painter.size().0 as usize * 4;
            let (x0, x1) = (sx.max(0), (sx + sw as i64).min(w as i64));
            for row in 0..sh as i64 {
                let y = sy + row;
                if y < 0 || y >= h as i64 || x1 <= x0 {
                    continue;
                }
                let from = y as usize * stride + x0 as usize * 4;
                let to = (row as usize * sw as usize + (x0 - sx) as usize) * 4;
                let n = (x1 - x0) as usize * 4;
                out[to..to + n].copy_from_slice(&data[from..from + n]);
            }
        }
        self.buffer.unmap();
        Ok(out)
    }
}

/// `__ngm_canvas_pixels(nodes, w, h, [sx, sy, sw, sh])`: what a canvas
/// holds (its nodes as a bitmap group, JSON), read back: the region's
/// pixels as an ArrayBuffer of RGBA rows (`getImageData`). With `png`
/// (`__ngm_canvas_png(nodes, w, h, type, quality)`), the whole bitmap as a
/// data: URL (`toDataURL`).
fn canvas_pixels<'js>(
    ctx: &Ctx<'js>,
    slot: Rc<RefCell<Option<Readback>>>,
    handed: Arc<Mutex<Vec<crate::fonts::Face>>>,
    bytes: Arc<Mutex<Vec<Arc<Vec<u8>>>>>,
    script: Script,
) -> rquickjs::Result<(Function<'js>, Function<'js>)> {
    let read = {
        let (slot, handed, bytes, script) = (slot.clone(), handed.clone(), bytes.clone(), script.clone());
        move |ctx: &Ctx<'_>, nodes: &str, w: u32, h: u32, region: (i64, i64, u32, u32)| -> Result<Vec<u8>, String> {
            if w == 0 || h == 0 || w > 16384 || h > 16384 {
                return Err(format!("ngm can't read back a <canvas> of {w}x{h}"));
            }
            let files: Vec<String> = ctx.eval("globalThis.__ngm_css_files || []").map_err(|e| js_error(ctx, e))?;
            let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
            let styles = script.styles(&files, (w as f32, h as f32))?;
            let faces = faces_now(ctx, &handed, &bytes, styles.font_faces())?;
            let nodes: Vec<Node> = serde_json::from_str(nodes).map_err(|e| format!("what is drawn on a <canvas>: {e}"))?;
            let mut slot = slot.borrow_mut();
            let r = Readback::ready(&mut slot, (w, h), faces, &script.public)?;
            r.read(nodes, (w, h), region)
        }
    };
    let read = Rc::new(read);
    let pixels = {
        let read = read.clone();
        Function::new(ctx.clone(), move |ctx: Ctx<'js>, nodes: String, w: u32, h: u32, region: Vec<f64>| -> rquickjs::Result<rquickjs::ArrayBuffer<'js>> {
            let [sx, sy, sw, sh] = region[..] else { return Err(rquickjs::Exception::throw_message(&ctx, "getImageData: a region of four numbers")) };
            let out = read(&ctx, &nodes, w, h, (sx as i64, sy as i64, sw as u32, sh as u32)).map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))?;
            rquickjs::ArrayBuffer::new(ctx.clone(), out)
        })?
    };
    let png = Function::new(ctx.clone(), move |ctx: Ctx<'js>, nodes: String, w: u32, h: u32, kind: String, quality: f64| -> rquickjs::Result<String> {
        let run = || -> Result<String, String> {
            use base64::Engine;
            let rgba = read(&ctx, &nodes, w, h, (0, 0, w, h))?;
            let mut out = std::io::Cursor::new(Vec::new());
            let image = image::RgbaImage::from_raw(w, h, rgba).ok_or("a canvas's pixels")?;
            let kind = if kind == "image/jpeg" {
                // JPEG has no alpha: Chromium puts the canvas on black.
                let rgb = image::DynamicImage::ImageRgba8(image).to_rgb8();
                let q = if (0.0..=1.0).contains(&quality) { (quality * 100.0).round() as u8 } else { 92 };
                image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, q.max(1)).encode_image(&rgb).map_err(|e| e.to_string())?;
                "image/jpeg"
            } else {
                image.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
                "image/png"
            };
            Ok(format!("data:{kind};base64,{}", base64::engine::general_purpose::STANDARD.encode(out.into_inner())))
        };
        run().map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
    })?;
    Ok((pixels, png))
}

/// `__ngm_layout(page, width, height)`: the page (a frame's JSON, its
/// elements numbered) laid out in a video of that size, as JSON
/// (`dom::measure`).
fn measure_layout<'js>(
    ctx: &Ctx<'js>,
    measurer: Rc<RefCell<Option<Measurer>>>,
    handed: Arc<Mutex<Vec<crate::fonts::Face>>>,
    bytes: Arc<Mutex<Vec<Arc<Vec<u8>>>>>,
    script: Script,
) -> rquickjs::Result<Function<'js>> {
    Function::new(ctx.clone(), move |ctx: Ctx<'_>, page: String, width: f64, height: f64, styled: rquickjs::function::Opt<bool>, texts: rquickjs::function::Opt<bool>| -> rquickjs::Result<String> {
        let run = || -> Result<String, String> {
            crate::dom::STYLED.set(styled.0.unwrap_or(false));
            crate::dom::TEXTS.set(texts.0.unwrap_or(false));
            let files: Vec<String> = ctx.eval("globalThis.__ngm_css_files || []").map_err(|e| js_error(&ctx, e))?;
            let files: Vec<PathBuf> = files.into_iter().map(PathBuf::from).collect();
            let viewport = (width as f32, height as f32);
            let styles = script.styles(&files, viewport)?;
            let mut slot = measurer.borrow_mut();
            let m = Measurer::ready(&mut slot, &ctx, &handed, &bytes, &script.public, styles.font_faces())?;
            let dom: Vec<crate::dom::DomNode> = serde_json::from_str(&page).map_err(|e| format!("the page to measure: {e}"))?;
            let boxes = crate::dom::measure(&dom, &mut m.text, &m.assets, &styles, viewport.0, viewport.1)?;
            if let Some(e) = m.text.take_error() {
                return Err(e);
            }
            serde_json::to_string(&boxes).map_err(|e| e.to_string())
        };
        run().map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
    })
}

fn measure_text<'js>(
    ctx: &Ctx<'js>,
    measurer: Rc<RefCell<Option<Measurer>>>,
    handed: Arc<Mutex<Vec<crate::fonts::Face>>>,
    bytes: Arc<Mutex<Vec<Arc<Vec<u8>>>>>,
    public: PathBuf,
) -> rquickjs::Result<Function<'js>> {
    Function::new(ctx.clone(), move |ctx: Ctx<'_>, spec: String| -> rquickjs::Result<String> {
        let run = || -> Result<String, String> {
            let mut slot = measurer.borrow_mut();
            let m = Measurer::ready(&mut slot, &ctx, &handed, &bytes, &public, Vec::new())?;
            let mut node: crate::display::TextNode = serde_json::from_str(&spec).map_err(|e| format!("measureText: {e}"))?;
            node.font = node.font.map(|f| crate::dom::style::font_family(&f));
            let metrics = m.text.line_metrics(&node)?;
            if let Some(e) = m.text.take_error() {
                return Err(e);
            }
            let mut out = serde_json::to_value(&metrics).map_err(|e| e.to_string())?;
            out["font"] = serde_json::Value::String(node.font.unwrap_or_default());
            Ok(out.to_string())
        };
        run().map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, source: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, source).unwrap();
        path
    }

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ngm-test-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn errors_point_at_the_code_as_written() {
        let dir = temp("errors");
        let path = write(
            &dir,
            "E.tsx",
            "import { composition } from \"ngm\";\n\ntype P = { a?: { b: number } };\nconst C = ({ a }: P) => {\n  return <div>{a.b}</div>;\n};\nexport default composition({ component: C, width: 8, height: 8, fps: 30, durationInFrames: 1 });\n",
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Err(e) = instance.frame(0) else { panic!("no error") };
        assert!(e.contains("E.tsx:5:16"), "{e}");
        assert!(e.contains("> 5 |   return <div>{a.b}</div>;"), "{e}");
        assert!(!e.contains("ngm:runtime"), "{e}");
    }

    #[test]
    fn data_waits_for_promises_and_timers() {
        let dir = temp("data");
        std::fs::create_dir_all(dir.join("public")).unwrap();
        std::fs::write(dir.join("package.json"), "{}").unwrap();
        std::fs::write(dir.join("public/n.json"), "{\"frames\": 12, \"word\": \"late\"}").unwrap();
        let path = write(
            &dir,
            "D.tsx",
            r##"import { Composition, registerRoot, delayRender, continueRender, staticFile } from "remotion";
            import { useState, useEffect } from "react";
            const C = ({ word }: { word: string }) => {
              const [h] = useState(() => delayRender("timer"));
              const [w, setW] = useState("");
              useEffect(() => { setTimeout(() => { setW(word); continueRender(h); }, 5000); }, []);
              return <div>{w}</div>;
            };
            registerRoot(() => <Composition id="D" component={C} width={8} height={8} fps={30} defaultProps={{ word: "" }}
              calculateMetadata={async () => { const d = await (await fetch(staticFile("n.json"))).json(); return { durationInFrames: d.frames, props: { word: d.word } }; }} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        let started = std::time::Instant::now();
        assert_eq!(instance.meta(None, None).unwrap().frames, 12);
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        assert!(format!("{dom:?}").contains("late"), "{dom:?}");
        assert!(started.elapsed().as_secs() < 2, "a timer waited in real time");
    }

    #[test]
    fn springs_move_as_remotions_do() {
        // Values read off Remotion's render of bars as wide as springs:
        // from critical damping up, all move as a critically damped one.
        let dir = temp("springs");
        let path = write(
            &dir,
            "S.tsx",
            r##"import { Composition, registerRoot, spring, measureSpring } from "remotion";
            const fps = 30;
            const at = (frame: number, config: object) => spring({ frame, fps, config }).toFixed(3);
            const C = () => <div>{[
              at(3, { damping: 200 }), at(10, { damping: 200 }), at(10, { damping: 20 }), at(3, {}),
              at(3, { damping: 100, stiffness: 300, mass: 0.5 }),
              spring({ frame: 12, fps, config: { damping: 200 }, durationInFrames: 40 }).toFixed(3),
              measureSpring({ fps, config: { damping: 200 } }), measureSpring({ fps }),
            ].join(" ")}</div>;
            registerRoot(() => <Composition id="S" component={C} width={16} height={16} fps={fps} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        assert!(text.contains("0.264 0.845 0.845 0.340 0.702 0.669 23 28"), "{text}");
    }

    /// The text of each element of `tag` in a frame, in document order.
    fn texts(dom: &impl serde::Serialize, tag: &str) -> Vec<String> {
        fn gather(v: &serde_json::Value, text: &mut String) {
            match v {
                serde_json::Value::String(s) => text.push_str(s),
                serde_json::Value::Number(n) => text.push_str(&n.to_string()),
                serde_json::Value::Array(a) => a.iter().for_each(|c| gather(c, text)),
                serde_json::Value::Object(o) => o.get("c").into_iter().chain(o.get("x")).for_each(|c| gather(c, text)),
                _ => {}
            }
        }
        fn walk(v: &serde_json::Value, tag: &str, out: &mut Vec<String>) {
            match v {
                serde_json::Value::Array(a) => a.iter().for_each(|c| walk(c, tag, out)),
                serde_json::Value::Object(o) if o.get("t").and_then(|t| t.as_str()) == Some(tag) => {
                    let mut text = String::new();
                    o.get("c").into_iter().for_each(|c| gather(c, &mut text));
                    out.push(text);
                }
                serde_json::Value::Object(o) => o.values().for_each(|c| walk(c, tag, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        walk(&serde_json::to_value(dom).unwrap(), tag, &mut out);
        out
    }

    #[test]
    fn interpolate_blends_what_remotions_does() {
        // The docs' examples, and values read off Remotion's render (each
        // as the color of a cell).
        let dir = temp("interpolate");
        let path = write(
            &dir,
            "I.tsx",
            r##"import { Composition, Easing, interpolate, registerRoot, spring } from "remotion";
            const fps = 30;
            const n = (v: number) => v.toFixed(3);
            const C = () => <div>{[
              interpolate(0.5, [0, 1], ["2", "4 3"]),
              interpolate(0.5, [0, 1], ["0px 0px", "100px 50px"]),
              interpolate(0.5, [0, 1], ["0deg", "90deg"]),
              interpolate(0.5, [0, 1], ["left top", "right bottom"]),
              interpolate(0.25, [0, 1], ["0%", "200%"]),
              n(interpolate(0.5, [0, 1], [0, 1], { output: "perceptual-scale" })),
              n(interpolate(35, [0, 10, 30], [0, 100, 200], { extrapolateRight: "wrap" })),
              n(interpolate(40, [10, 30], [0, 1], { easing: Easing.cubic })),
              n(interpolate(2, [0, 40], [0, 1], { posterize: 3 })),
              n(interpolate(15, [0, 20, 40], [0, 1, 0.25], { easing: [Easing.linear, Easing.cubic] })),
              String(interpolate(19, [0, 20, 40], [false, true, false], { easing: Easing.step1 })),
              String(interpolate(20, [0, 20, 40], [false, true, false], { easing: Easing.step1 })),
              interpolate(30, [0, 20, 40], ["a", "b", "c"], { easing: Easing.step1 }),
              interpolate(20, [5, 35], [[0, 1], [1, 0.5]]).map(n).join(","),
              n(interpolate(7, [3], [9])),
              n(Easing.spring({ damping: 200 })(1)),
              n(spring({ frame: 20, fps, config: { damping: 12 }, durationInFrames: 20 })),
              n(spring({ frame: 21, fps, config: { damping: 12 }, durationInFrames: 20 })),
              interpolate(0.5, [0, 1], ["normal", "bold"], { outputType: "font-weight" }),
            ].join(" | ")}</div>;
            const Mixed = () => <div>{interpolate(0, [0, 1], ["10px", "5deg"])}</div>;
            const Held = () => <div>{interpolate(0, [0, 1], ["solid", "dashed"])}</div>;
            registerRoot(() => <>
              <Composition id="I" component={C} width={16} height={16} fps={fps} durationInFrames={1} />
              <Composition id="Mixed" component={Mixed} width={16} height={16} fps={fps} durationInFrames={1} />
              <Composition id="Held" component={Held} width={16} height={16} fps={fps} durationInFrames={1} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let frame = |id: &str| {
            let instance = Instance::new(&script).unwrap();
            instance.meta(Some(id), None).unwrap();
            instance.frame(0).map(|f| match f {
                Frame::Dom(dom) => serde_json::to_string(&dom).unwrap(),
                _ => panic!(),
            })
        };
        let text = frame("I").unwrap();
        let want = "3 2.5 | 50px 25px | 45deg | 50% 50% | 50% | 0.707 | 50.000 | 3.375 | 0.000 | 0.750 | false | true | b | 0.500,0.750 | 9.000 | 1.000 | 0.996 | 1.000 | 550";
        assert!(text.contains(want), "{text}");
        assert!(frame("Mixed").unwrap_err().contains("different kinds"));
        assert!(frame("Held").unwrap_err().contains("Easing.step1"));
    }

    #[test]
    fn refs_measure_svg_shapes() {
        // A line drawn on with its own length, as web code does it.
        let dir = temp("measure");
        let path = write(
            &dir,
            "M.tsx",
            r##"import { useLayoutEffect, useRef, useState } from "react";
            import { Composition, registerRoot } from "remotion";
            const C = () => {
              const ref = useRef<SVGPathElement>(null);
              const [m, setM] = useState("");
              useLayoutEffect(() => {
                const p = ref.current!;
                const at = p.getPointAtLength(35);
                const b = p.getBBox();
                setM([p.getTotalLength(), at.x, at.y, b.width, b.height].join(" "));
              }, []);
              return <svg><path ref={ref} d="M0 0 h30 v40" strokeDasharray={m} /><text>{m}</text></svg>;
            };
            registerRoot(() => <Composition id="M" component={C} width={64} height={64} fps={30} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("M"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        assert!(text.contains("\"70 30 5 30 40\""), "{text}");
    }

    #[test]
    fn what_ngm_cant_do_stops_the_frame_when_caught() {
        // lottie-web catches whatever its frame throws and goes on: the
        // frame would come out without what failed. And namespaced
        // attributes are set as the page has them.
        let dir = temp("caught");
        let path = write(
            &dir,
            "C.tsx",
            r##"import { useLayoutEffect, useRef, useState } from "react";
            import { Composition, registerRoot } from "remotion";
            const C = ({ q }: { q: boolean }) => {
              const ref = useRef<SVGUseElement>(null);
              const [m, setM] = useState("");
              useLayoutEffect(() => {
                const u = ref.current!;
                u.setAttributeNS("http://www.w3.org/1999/xlink", "xlink:href", "#a");
                setM([u.getAttributeNS("http://www.w3.org/1999/xlink", "href"), u.getAttribute("xlink:href"), u.hasAttributeNS(null, "href")].join(" "));
                if (q) try { u.closest(":has(p)"); } catch {}
              }, []);
              return <svg><use ref={ref} /><text>{m}</text></svg>;
            };
            registerRoot(() => <><Composition id="A" component={C} defaultProps={{ q: false }} width={64} height={64} fps={30} durationInFrames={1} /><Composition id="B" component={C} defaultProps={{ q: true }} width={64} height={64} fps={30} durationInFrames={1} /></>);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("A"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        assert!(text.contains("\"#a #a false\""), "{text}");
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("B"), None).unwrap();
        let e = instance.frame(0).err().unwrap();
        assert!(e.contains(":has()") && e.contains("caught"), "{e}");
    }

    #[test]
    fn refs_measure_the_page() {
        // Boxes as laid out (a turned one's bounds, offsets from a
        // positioned box), an inline element's lines, nothing for one not
        // shown; and a ResizeObserver told the size, which then sizes
        // something else, before the frame is read.
        let dir = temp("layout");
        let path = write(
            &dir,
            "L.tsx",
            r##"import { useEffect, useLayoutEffect, useRef, useState } from "react";
            import { Composition, registerRoot } from "remotion";
            const C = () => {
              const a = useRef<HTMLDivElement>(null);
              const b = useRef<HTMLDivElement>(null);
              const s = useRef<HTMLSpanElement>(null);
              const n = useRef<HTMLDivElement>(null);
              const o = useRef<HTMLDivElement>(null);
              const [m, setM] = useState("");
              const [w, setW] = useState(0);
              useLayoutEffect(() => {
                const r = b.current!.getBoundingClientRect();
                const parts = [a.current!.offsetLeft, a.current!.offsetTop, a.current!.offsetWidth, a.current!.clientWidth, a.current!.offsetParent === b.current, Math.round(r.width), s.current!.getClientRects().length, n.current!.getBoundingClientRect().width];
                setM(parts.join(" "));
              }, []);
              useEffect(() => {
                const ro = new ResizeObserver(([e]) => setW(e.contentRect.width));
                ro.observe(o.current!);
                return () => ro.disconnect();
              }, []);
              return (
                <div style={{ fontFamily: "Arial", fontSize: 20 }}>
                  <div ref={b} style={{ position: "relative", margin: 10, width: 100, height: 40, border: "2px solid", transform: "rotate(90deg)" }}>
                    <div ref={a} style={{ marginLeft: 5.5, width: 30, height: 10, border: "3px solid" }} />
                  </div>
                  <p style={{ width: 60 }}><span ref={s}>a few words in it</span></p>
                  <div ref={n} style={{ display: "none" }} />
                  <div ref={o} style={{ width: "50%", padding: 4 }}>{m}</div>
                  <div style={{ width: w }}>{w}</div>
                </div>
              );
            };
            registerRoot(() => <Composition id="L" component={C} width={200} height={200} fps={30} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("L"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        assert!(text.contains("\"6 0 30 24 true 40 3 0\""), "{text}");
        assert!(text.contains("\"92\""), "{text}");
    }

    #[test]
    fn sequences_stamp_their_clock() {
        // CSS animations run on the seconds of the innermost sequence: the
        // runtime stamps them on the elements each one holds.
        let dir = temp("clock");
        let path = write(
            &dir,
            "K.tsx",
            r##"import { AbsoluteFill, Composition, Freeze, Sequence, registerRoot } from "remotion";
            const C = () => <AbsoluteFill>
              <i>root</i>
              <Sequence from={15} layout="none"><b>seq</b><Sequence from={15} layout="none"><u>inner</u></Sequence></Sequence>
              <Freeze frame={3}><s>held</s></Freeze>
            </AbsoluteFill>;
            registerRoot(() => <Composition id="K" component={C} width={640} height={360} fps={30} durationInFrames={60} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("K"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(45).unwrap() else { panic!() };
        let tree = serde_json::to_value(&dom).unwrap();
        fn clock(v: &serde_json::Value, tag: &str, above: Option<f64>) -> Option<f64> {
            match v {
                serde_json::Value::Array(a) => a.iter().find_map(|v| clock(v, tag, above)),
                serde_json::Value::Object(o) => {
                    let k = o.get("k").and_then(|k| k.as_f64()).or(above);
                    if o.get("t").and_then(|t| t.as_str()) == Some(tag) {
                        return k;
                    }
                    o.get("c").and_then(|c| clock(c, tag, k))
                }
                _ => None,
            }
        }
        let at = |tag| clock(&tree, tag, None).map(|k| (k * 1000.0).round() / 1000.0);
        assert_eq!((at("i"), at("b"), at("u"), at("s")), (Some(1.5), Some(1.0), Some(0.5), Some(0.1)), "{tree}");
    }

    #[test]
    fn timing_props_place_children_in_time() {
        // Each child's frame (or its config's length or width) at frame 37,
        // and what a created component is given, as Remotion's render
        // showed them.
        let dir = temp("timing");
        let path = write(
            &dir,
            "T.tsx",
            r##"import { AbsoluteFill, Composition, Freeze, Interactive, Sequence, Track, registerRoot, useCurrentFrame, useVideoConfig } from "remotion";
            const F = ({ what = "frame" }: { what?: string }) => {
              const frame = useCurrentFrame();
              const config = useVideoConfig();
              return <i>{what === "frame" ? frame : what === "length" ? config.durationInFrames : config.width}</i>;
            };
            const Inner = ({ label, name, from, className, width, style }: any) => <i>{[label, name, from, className, width, style?.opacity, useVideoConfig().width].join(",")}</i>;
            const Placed = Interactive.create({ Component: Inner, schema: { label: { type: "string", default: "unused" } } });
            const Boxed = Interactive.create({ Component: Inner, layout: "absolute-fill" });
            const C = () => <AbsoluteFill>
              <Sequence from={30} trimBefore={15}><F /></Sequence>
              <Sequence from={30} durationInFrames={60} trimBefore={10} playbackRate={2}><F /><F what="length" /></Sequence>
              <Sequence durationInFrames={90}><Sequence trimBefore={30} playbackRate={2} durationInFrames={30} loop><F /></Sequence></Sequence>
              <Sequence freeze={20}><F /></Sequence>
              <Track from={5}><F /></Track>
              <AbsoluteFill from={7}><F /></AbsoluteFill>
              <Interactive.Div from={9} durationInFrames={45} name="row"><F /><F what="length" /></Interactive.Div>
              <Sequence from={10} playbackRate={0.5}><Sequence from={4} playbackRate={3}><F /></Sequence></Sequence>
              <Sequence durationInFrames={38}><F /></Sequence>
              <Sequence durationInFrames={37}><F /></Sequence>
              <Sequence from={20} durationInFrames={34} playbackRate={2}><F /></Sequence>
              <Sequence from={20} durationInFrames={35} playbackRate={2}><F /></Sequence>
              <Sequence width={640}><F what="width" /></Sequence>
              <Track width={320}><F what="width" /></Track>
              <Sequence hidden><F /></Sequence>
              <Sequence from={30} trimBefore={15} freeze={3}><F /></Sequence>
              <Sequence from={10} durationInFrames={20} loop><F /></Sequence>
              <Sequence from={10} durationInFrames={20} trimBefore={5} playbackRate={1.5} loop><F /></Sequence>
              <Placed />
              <Placed label="l" name="n" from={3} className="c" width={200} style={{ opacity: 0.5 }} />
              <Boxed label="l" name="n" from={3} className="c" width={200} style={{ opacity: 0.5 }} cropLeft={0.25} />
            </AbsoluteFill>;
            const Held = () => <AbsoluteFill>
              <Sequence freeze={70}><F /></Sequence>
              <Sequence from={10} freeze={70}><F /></Sequence>
              <Sequence durationInFrames={20} freeze={40}><F /></Sequence>
              <Freeze frame={70}><F /></Freeze>
              <Sequence freeze={-5}><F /></Sequence>
              <Sequence freeze={70} trimBefore={10}><F /></Sequence>
              <Sequence freeze={70} playbackRate={2}><F /></Sequence>
              <Sequence from={5} durationInFrames={30}><Sequence from={5} freeze={70}><F /></Sequence></Sequence>
              <Sequence freeze={30.5}><F /></Sequence>
              <Sequence freeze={70}><Sequence from={60}><F /></Sequence></Sequence>
              <Sequence from={20} freeze={5}><F /></Sequence>
            </AbsoluteFill>;
            registerRoot(() => <>
              <Composition id="T" component={C} width={1920} height={1080} fps={30} durationInFrames={120} />
              <Composition id="Held" component={Held} width={1920} height={1080} fps={30} durationInFrames={60} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("T"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(37).unwrap() else { panic!() };
        let want = "22 24 60 44 20 32 30 28 45 28.5 37 34 640 320 3 7 5.5 ,,,,,,1920 l,,,c,200,0.5,1920 l,,,c,,,200";
        assert_eq!(texts(&dom, "i").join(" "), want);
        // A freeze holds the frame around it, within the composition's 60
        // (at frame 15; the last two aren't shown).
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("Held"), None).unwrap();
        let Frame::Dom(held) = instance.frame(15).unwrap() else { panic!() };
        assert_eq!(texts(&held, "i").join(" "), "59 49 40 59 0 69 70 54 30.5");
        // The box of a component laid over its parent clips, and a crop is cut off it.
        let text = serde_json::to_string(&dom).unwrap();
        assert!(text.contains(r#""overflow":"hidden""#) && text.contains(r#""clipPath":"inset(0% 0% 0% 25%)""#), "{text}");
    }

    #[test]
    fn media_takes_the_timing_props() {
        // Where in its file each video is at frame 37 (30 fps), or none
        // when it isn't shown: from, durationInFrames and hidden as on any
        // element, durationInFrames counted from trimBefore.
        let dir = temp("media-timing");
        let path = write(
            &dir,
            "M.tsx",
            r##"import { AbsoluteFill, Composition, Sequence, Video, registerRoot } from "remotion";
            const C = () => <AbsoluteFill>
              <Video id="a" src="a.mp4" from={30} />
              <Video id="b" src="a.mp4" from={30} trimBefore={60} durationInFrames={60} />
              <Video id="c" src="a.mp4" from={40} />
              <Video id="d" src="a.mp4" durationInFrames={37} />
              <Video id="e" src="a.mp4" trimBefore={30} durationInFrames={20} playbackRate={2} />
              <Video id="f" src="a.mp4" hidden />
              <Sequence from={10}><Video id="g" src="a.mp4" from={20} playbackRate={2} /></Sequence>
            </AbsoluteFill>;
            registerRoot(() => <Composition id="M" component={C} width={320} height={180} fps={30} durationInFrames={120} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("M"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(37).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        let time = |id: &str| {
            let at = text.find(&format!(r#""id":"{id}""#))?;
            let object = &text[text[..at].rfind('{')?..];
            let t = object.split(r#""data-ngm-time":"#).nth(1)?;
            Some(t[..t.find([',', '}'])?].parse::<f64>().ok()? * 30.0)
        };
        let frames: Vec<_> = ["a", "b", "c", "d", "e", "f", "g"].iter().map(|id| time(id).map(|f| f.round() as i64)).collect();
        assert_eq!(frames, [Some(7), Some(67), None, None, None, None, Some(14)], "{text}");
        // freeze isn't taken on media: it says to use <Freeze>.
        let path = write(
            &dir,
            "F.tsx",
            r##"import { AbsoluteFill, Composition, Video, registerRoot } from "remotion";
            const C = () => <AbsoluteFill><Video src="a.mp4" freeze={3} /></AbsoluteFill>;
            registerRoot(() => <Composition id="F" component={C} width={320} height={180} fps={30} durationInFrames={120} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("F"), None).unwrap();
        let e = instance.frame(0).err().expect("freeze on a <Video> stops");
        assert!(e.contains("<Freeze"), "{e}");
    }

    #[test]
    fn the_page_is_a_dom() {
        // What libraries reach for: CSS-in-JS writing rules into a
        // <style>'s sheet, finding elements, walking the tree, portals,
        // the window and computed styles.
        let dir = temp("dom");
        let path = write(
            &dir,
            "D.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            import { createPortal } from "react-dom";
            import { useLayoutEffect, useRef, useState } from "react";
            const tag = document.createElement("style");
            tag.setAttribute("data-emotion", "css");
            tag.appendChild(document.createTextNode(""));
            document.head.appendChild(tag);
            tag.sheet.insertRule(".a{color:red}", tag.sheet.cssRules.length);
            tag.sheet.insertRule(".b{color:blue}", 0);
            const C = () => {
              const ref = useRef(null);
              const [got, set] = useState("");
              useLayoutEffect(() => {
                const el = ref.current;
                const li = el.querySelector("ul > li:nth-child(2)");
                const s = getComputedStyle(el);
                set([
                  el.children.length, el.childNodes.length, li.textContent, li.nextSibling.textContent, li.previousElementSibling.tagName,
                  li.closest("section") === el, li.matches(".x, li:not(.y)"), el.querySelectorAll("li").length, document.querySelectorAll("style[data-emotion]").length,
                  innerWidth, matchMedia("(min-width: 300px)").matches, matchMedia("(prefers-color-scheme: dark)").matches,
                  s.width, s.boxSizing, s.color, s.getPropertyValue("--k"), s.fontSize, document.styleSheets[0].cssRules[0].cssText,
                ].join(" "));
              }, []);
              return (
                <section ref={ref} style={{ width: 100, padding: 5, color: "#00ff00", fontSize: "2em", ["--k" as string]: " 4 " }}>
                  <ul><li>one</li><li>two</li><li>three</li></ul>
                  text <i>{got}</i>
                  {createPortal(<b>away</b>, document.body)}
                </section>
              );
            };
            registerRoot(() => <Composition id="D" component={C} width={320} height={180} fps={30} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        // The sheet's rules, in the order inserted; the portal's content
        // after the composition, in the body.
        assert!(text.starts_with(r#"[{"t":"style","a":{"data-emotion":"css"},"c":[".b{color:blue}\n.a{color:red}"]},"#), "{text}");
        assert!(text.ends_with(r#"{"t":"b","c":["away"]}]"#), "{text}");
        assert_eq!(texts(&dom, "i"), ["2 3 two three LI true true 3 1 320 true false 100px border-box rgb(0, 255, 0) 4 32px .b{color:blue}"]);
    }

    #[test]
    fn sheets_put_in_the_head_go_with_every_frame() {
        // As projects load web fonts: a <link> added to the head, the
        // render held until it has loaded.
        let dir = temp("head");
        let path = write(
            &dir,
            "H.tsx",
            r##"import { Composition, continueRender, delayRender, registerRoot } from "remotion";
            let loaded = "no";
            if (!document.getElementById("faces")) {
              const handle = delayRender("fonts");
              const link = document.createElement("link");
              link.id = "faces";
              link.rel = "stylesheet";
              link.href = "https://example.com/faces.css";
              link.onload = () => document.fonts.load('700 20px "Some"', "ab").then(() => { loaded = "yes"; continueRender(handle); });
              document.head.appendChild(link);
              const style = document.createElement("style");
              style.textContent = "i { color: red }";
              document.head.append(style);
            }
            const C = () => <i>{`${loaded} ${document.getElementById("faces") === document.head.children[0]} ${document.getElementById("here")?.tagName}`}<b id="here" /></i>;
            registerRoot(() => <Composition id="H" component={C} width={320} height={180} fps={30} durationInFrames={2} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        for frame in 0..2 {
            let Frame::Dom(dom) = instance.frame(frame).unwrap() else { panic!() };
            let text = serde_json::to_string(&dom).unwrap();
            assert!(text.starts_with(r#"[{"t":"link","a":{"id":"faces","rel":"stylesheet","href":"https://example.com/faces.css"}},{"t":"style","c":["i { color: red }"]},"#), "{text}");
            // Frame 0 was rendered before the sheet's load event let it go.
            assert_eq!(texts(&dom, "i"), [if frame == 0 { "no true undefined" } else { "yes true B" }]);
        }
        // What would be drawn, or run, there isn't taken.
        for (code, want) in [
            (r#"document.head.appendChild(document.createElement("div"));"#, "added to document.head"),
            (r#"const s = document.createElement("script"); s.src = "https://example.com/x.js"; document.head.appendChild(s);"#, "import it instead"),
        ] {
            let path = write(&dir, "E.tsx", &format!(r##"import {{ Composition, registerRoot }} from "remotion"; {code} registerRoot(() => <Composition id="E" component={{() => null}} width={{320}} height={{180}} fps={{30}} durationInFrames={{1}} />);"##));
            let error = Script::load(&path).and_then(|s| Instance::new(&s).map(|_| ())).unwrap_err();
            assert!(error.contains(want), "{error}");
        }
    }

    #[test]
    fn transition_series_times_scenes_as_remotions_does() {
        // Which scenes are there at a frame, their own frames and how far
        // their transitions are: read off Remotion's render.
        let dir = temp("transitions");
        let path = write(
            &dir,
            "T.tsx",
            r##"import { Composition, Easing, registerRoot, useCurrentFrame, useVideoConfig } from "remotion";
            import { TransitionSeries, linearTiming, springTiming, useTransitionProgress } from "@remotion/transitions";
            import { fade } from "@remotion/transitions/fade";
            import { clockWipe } from "@remotion/transitions/clock-wipe";
            const S = ({ id }: { id: string }) => {
              const p = useTransitionProgress();
              return <i>{`${id}${useCurrentFrame()}:${p.entering.toFixed(4)}:${p.exiting.toFixed(4)}`}</i>;
            };
            const O = () => <i>{`O${useCurrentFrame()}/${useVideoConfig().durationInFrames}`}</i>;
            const Mark = ({ children, presentationDirection, presentationProgress, presentationDurationInFrames, passedProps }: any) =>
              <b><i>{`${passedProps.k}${presentationDirection}${presentationProgress.toFixed(4)}/${presentationDurationInFrames}`}</i>{children}</b>;
            const mark = (k: number) => ({ component: Mark, props: { k } });
            const C = () => <TransitionSeries>
              <TransitionSeries.Transition presentation={mark(0)} timing={linearTiming({ durationInFrames: 10 })} />
              <TransitionSeries.Sequence durationInFrames={40}><S id="A" /></TransitionSeries.Sequence>
              <TransitionSeries.Transition presentation={mark(1)} timing={linearTiming({ durationInFrames: 30, easing: Easing.in(Easing.cubic) })} />
              <TransitionSeries.Sequence durationInFrames={60}><S id="B" /></TransitionSeries.Sequence>
              <TransitionSeries.Transition presentation={mark(2)} timing={springTiming({ config: { damping: 200 } })} />
              <TransitionSeries.Sequence durationInFrames={50}><S id="C" /></TransitionSeries.Sequence>
              <TransitionSeries.Overlay durationInFrames={20} offset={4}><O /></TransitionSeries.Overlay>
              <TransitionSeries.Sequence durationInFrames={30}><S id="D" /></TransitionSeries.Sequence>
              <TransitionSeries.Transition presentation={mark(3)} timing={springTiming({ config: { damping: 12 }, durationInFrames: 10, durationRestThreshold: 0.001 })} />
            </TransitionSeries>;
            const Faded = () => <TransitionSeries>
              <TransitionSeries.Sequence durationInFrames={30}><S id="A" /></TransitionSeries.Sequence>
              <TransitionSeries.Transition presentation={fade()} timing={linearTiming({ durationInFrames: 20 })} />
              <TransitionSeries.Sequence durationInFrames={30}><S id="B" /></TransitionSeries.Sequence>
              <TransitionSeries.Transition presentation={clockWipe({ width: 300, height: 170 })} timing={springTiming({ config: { damping: 200 }, reverse: true })} />
              <TransitionSeries.Sequence durationInFrames={30}><S id="C" /></TransitionSeries.Sequence>
            </TransitionSeries>;
            const Twice = () => <TransitionSeries>
              <TransitionSeries.Sequence durationInFrames={30}><S id="A" /></TransitionSeries.Sequence>
              <TransitionSeries.Transition timing={linearTiming({ durationInFrames: 20 })} />
              <TransitionSeries.Transition timing={linearTiming({ durationInFrames: 20 })} />
              <TransitionSeries.Sequence durationInFrames={30}><S id="B" /></TransitionSeries.Sequence>
            </TransitionSeries>;
            registerRoot(() => <>
              <Composition id="T" component={C} width={640} height={360} fps={30} durationInFrames={140} />
              <Composition id="Faded" component={Faded} width={300} height={170} fps={30} durationInFrames={60} />
              <Composition id="Twice" component={Twice} width={300} height={170} fps={30} durationInFrames={60} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let at = |id: &str, frame: u64| {
            let instance = Instance::new(&script).unwrap();
            instance.meta(Some(id), None).unwrap();
            instance.frame(frame).map(|f| match f {
                Frame::Dom(dom) => (texts(&dom, "i").join(" "), serde_json::to_string(&dom).unwrap()),
                _ => panic!(),
            })
        };
        let t = |frame| at("T", frame).unwrap().0;
        // A presentation is around its scene the whole time, the one out
        // of a scene outside the one into it.
        assert_eq!(t(5), "1exiting0.0000/30 0entering0.5000/10 A5:0.5000:0.0000");
        assert_eq!(
            t(25),
            "1exiting0.1250/30 0entering1.0000/10 A25:1.0000:0.1250 2exiting0.0000/23 1entering0.1250/30 B15:0.1250:0.0000"
        );
        assert_eq!(t(48), "2exiting0.0446/23 1entering1.0000/30 B38:1.0000:0.0446 2entering0.0446/23 C1:0.0446:0.0000");
        // A spring goes on settling after its transition.
        assert_eq!(t(70), "2entering0.9959/23 C23:0.9959:0.0000");
        assert_eq!(t(96), "2entering1.0000/23 C49:1.0000:0.0000 O5/20");
        assert_eq!(t(122), "3exiting1.0529/10 D25:1.0000:1.0529");
        assert_eq!(t(127), "");
        // Reversed, the spring's curve from its end (and not yet at rest
        // two frames before it starts); fade() and clockWipe() as styles.
        let (texts, dom) = at("Faded", 15).unwrap();
        assert_eq!(texts, "A15:1.0000:0.2500 B5:0.2500:0.0022");
        assert!(dom.contains(r#""opacity":0.25"#), "{dom}");
        let (texts, dom) = at("Faded", 39).unwrap();
        assert_eq!(texts, "B29:1.0000:0.9554 C22:0.9554:0.0000");
        assert!(dom.contains(r#"path(\"M 150 85 L 150 -87.4"#), "{dom}");
        assert!(at("Twice", 0).unwrap_err().contains("two transitions one after the other"));
        // A presentation ngm doesn't have says which it has.
        let path = write(&dir, "Cube.tsx", "import { cube } from \"@remotion/transitions/cube\";\nexport default cube;");
        let err = match Script::load(&path) {
            Err(e) => e,
            Ok(script) => Instance::new(&script).err().expect("an error"),
        };
        assert!(err.contains("no \"cube\" presentation") && err.contains("clock-wipe"), "{err}");
    }

    #[test]
    fn numbers_and_dates_as_chromium_writes_them() {
        // intl-data.mjs checks intl.js against Chromium case by case; this
        // checks that a render has it, and that what it lacks stops it.
        let dir = temp("intl");
        let path = write(
            &dir,
            "I.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            const C = () => <div>{[
              (1871).toLocaleString(),
              (1234.5).toLocaleString("de-DE", { style: "currency", currency: "EUR" }),
              new Intl.NumberFormat("en", { notation: "compact" }).format(1234),
              (0.256).toLocaleString(undefined, { style: "percent" }),
              new Date(2026, 11, 8, 15, 4, 5).toLocaleString(),
              new Date(2026, 11, 8).toLocaleDateString("en-US", { month: "long", day: "numeric", year: "numeric" }),
              new Intl.DateTimeFormat("zh-CN", { dateStyle: "full", timeZone: "UTC" }).format(Date.UTC(2026, 11, 8)),
              new Intl.PluralRules("en", { type: "ordinal" }).select(22),
            ].join(" | ")}</div>;
            const Bad = () => <div>{(1).toLocaleString("sw-KE")}</div>;
            registerRoot(() => <>
              <Composition id="I" component={C} width={16} height={16} fps={30} durationInFrames={1} />
              <Composition id="Bad" component={Bad} width={16} height={16} fps={30} durationInFrames={1} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("I"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        let expected = "1,871 | 1.234,50\u{a0}€ | 1.2K | 26% | 12/8/2026, 3:04:05 PM | December 8, 2026 | 2026年12月8日星期二 | two";
        assert!(text.contains(expected), "{text}");
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("Bad"), None).unwrap();
        let err = instance.frame(0).err().expect("an unknown locale stops the render");
        assert!(err.contains("can't format for the locale \"sw-KE\""), "{err}");
    }

    #[test]
    fn canvas_filters_and_clips() {
        let dir = temp("canvas-filter");
        let path = write(
            &dir,
            "C.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            import { useEffect, useRef } from "react";
            const Draw = ({ draw }: { draw: (c: CanvasRenderingContext2D) => void }) => {
              const ref = useRef<HTMLCanvasElement>(null);
              useEffect(() => draw(ref.current!.getContext("2d")!), []);
              return <canvas ref={ref} width={40} height={30} />;
            };
            const C = () => <Draw draw={(c) => {
              c.fillRect(0, 0, 40, 30);
              c.save();
              c.rect(10, 10, 10, 10);
              c.clip();
              c.clearRect(0, 0, 40, 30);
              c.restore();
              c.filter = "brightness(1.3) saturate(2) blur(2px)";
              c.filter = "blur(-1px)";
              c.scale(2, 2);
              c.fillRect(1, 1, 2, 2);
            }} />;
            const Svg = () => <Draw draw={(c) => { c.filter = "url(#f)"; c.fillRect(0, 0, 1, 1); }} />;
            registerRoot(() => <>
              <Composition id="C" component={C} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="Svg" component={Svg} width={40} height={30} fps={30} durationInFrames={1} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("C"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        // The clear is inside the clip; the canvas isn't wiped.
        assert!(text.contains(r##""n":[{"k":"rect","x":0,"y":0,"width":40,"height":30"##), "{text}");
        assert!(text.contains(r##"{"k":"group","clip":"##) && text.contains(r##""blend":"destination-out""##), "{text}");
        // The filter (blur(-1px) left it as it was): the blur outside, the
        // color steps in one layer inside it, in the canvas's pixels.
        assert!(text.contains(r##"{"k":"group","effects":[{"k":"blur","radius":4}],"children":[{"k":"group","effects":[{"k":"table","##), "{text}");
        assert!(text.contains(r##"{"k":"color","matrix":"##), "{text}");
        instance.meta(Some("Svg"), None).unwrap();
        let err = instance.frame(0).err().expect("an SVG filter on a canvas stops the render");
        assert!(err.contains("SVG <filter>"), "{err}");
    }

    #[test]
    fn canvas_shadows_and_patterns() {
        let dir = temp("canvas-shadow");
        let path = write(
            &dir,
            "C.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            import { useEffect, useRef } from "react";
            const Draw = ({ draw }: { draw: (c: CanvasRenderingContext2D) => void }) => {
              const ref = useRef<HTMLCanvasElement>(null);
              useEffect(() => draw(ref.current!.getContext("2d")!), []);
              return <canvas ref={ref} width={40} height={30} />;
            };
            const Shadow = () => <Draw draw={(c) => {
              c.shadowColor = "rgba(0, 0, 0, 0.5)";
              c.shadowBlur = 6;
              c.shadowOffsetX = 2;
              c.scale(2, 2);
              c.globalCompositeOperation = "copy";
              c.fillRect(9, 9, 2, 2);
              c.globalCompositeOperation = "source-over";
              c.fillRect(1, 1, 2, 2);
              c.globalCompositeOperation = "lighter";
              c.fillRect(5, 5, 2, 2);
            }} />;
            const None = () => <Draw draw={(c) => { c.shadowBlur = 6; c.fillRect(1, 1, 2, 2); c.shadowColor = "red"; c.shadowBlur = 0; c.fillRect(1, 1, 2, 2); }} />;
            const Pattern = () => <Draw draw={(c) => {
              const t = new OffscreenCanvas(4, 4);
              t.getContext("2d")!.fillRect(0, 0, 2, 2);
              const p = c.createPattern(t, "repeat-x")!;
              p.setTransform({ a: 2, d: 2 });
              c.fillStyle = p;
              c.fillRect(0, 0, 10, 10);
              c.strokeStyle = c.createPattern(t, null)!;
              c.strokeRect(0, 0, 5, 5);
            }} />;
            const BadRepeat = () => <Draw draw={(c) => { c.createPattern(new OffscreenCanvas(2, 2), "both"); }} />;
            registerRoot(() => <>
              <Composition id="Shadow" component={Shadow} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="None" component={None} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="Pattern" component={Pattern} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="BadRepeat" component={BadRepeat} width={40} height={30} fps={30} durationInFrames={1} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let frame = |id: &str| {
            let instance = Instance::new(&script).unwrap();
            instance.meta(Some(id), None).unwrap();
            instance.frame(0).map(|f| match f {
                Frame::Dom(dom) => serde_json::to_string(&dom).unwrap(),
                _ => panic!(),
            })
        };
        let text = frame("Shadow").unwrap();
        // In the canvas's pixels, outside the transform: σ is half of
        // shadowBlur, so the effect's blur (2σ) is shadowBlur.
        let shadow = r##"{"k":"shadow","x":2,"y":0,"blur":6,"color":"#00000080"##;
        assert!(text.contains(&format!(r##"{{"k":"group","effects":[{shadow}"}}],"children":[{{"k":"group","matrix":[2,0,0,2,0,0]"##)), "{text}");
        // lighter: the shadow composited on its own, then the shape.
        assert!(text.contains(&format!(r##"{{"k":"group","blend":"plus-lighter","children":[{{"k":"group","effects":[{shadow}","only":true}}]"##)), "{text}");
        // copy: no shadow.
        assert!(text.contains(r##"{"k":"group","matrix":[2,0,0,2,0,0],"children":[{"k":"rect","x":9,"y":9"##), "{text}");
        assert_eq!(text.matches(r#""k":"shadow""#).count(), 2, "{text}");
        // No color, or no blur and no offset: no shadow.
        assert!(!frame("None").unwrap().contains("shadow"));
        let text = frame("Pattern").unwrap();
        // The fill: the tile's nodes as a bitmap read wrapped around, over
        // the box (in the pattern's space), cut to its height one way and
        // to the shape.
        assert!(text.contains(r##"{"k":"group","clip":{"x":0,"y":0,"width":10,"height":10,"path":"M 0 0 L 10 0 L 10 10 L 0 10 Z","even_odd":false},"children":[{"k":"group","matrix":[2,0,0,2,0,0],"children":[{"k":"group","clip":{"x":-1,"y":0,"width":7,"height":4},"children":[{"k":"group","bitmap":[4,4],"pixelated":false,"children":[{"k":"rect","x":0,"y":0,"width":2,"height":2"##), "{text}");
        assert!(text.contains(r#""tiles":[-1,0,7,4]"#), "{text}");
        // The stroke: the pattern over the canvas, where the stroke covers.
        assert!(text.contains(r##"{"k":"group","mask":[{"k":"path","d":"M 0 0 L 5 0 L 5 5 L 0 5 Z","strokeWidth":1"##), "{text}");
        let err = frame("BadRepeat").err().expect("an unknown repetition throws");
        assert!(err.contains("is not repeat"), "{err}");
    }

    #[test]
    fn canvas_drawing_is_kept_as_nodes() {
        let dir = temp("canvas");
        let path = write(
            &dir,
            "C.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            import { useEffect, useRef } from "react";
            const Draw = ({ draw }: { draw: (c: CanvasRenderingContext2D) => void }) => {
              const ref = useRef<HTMLCanvasElement>(null);
              useEffect(() => draw(ref.current!.getContext("2d")!), []);
              return <canvas ref={ref} width={40} height={30} />;
            };
            const C = () => <Draw draw={(c) => {
              c.fillStyle = "blue";
              c.fillRect(0, 0, 10, 10);
              c.clearRect(0, 0, 40, 30);
              c.fillStyle = "rgb(255 0 0)";
              c.fillStyle = "not a color";
              c.translate(5, 5);
              c.fillRect(0, 0, 10, 10);
              const p = new Path2D("M0 0 h 10 v 10 z");
              c.fill(p, "evenodd");
            }} />;
            const Pixels = () => <Draw draw={(c) => { c.isPointInPath(0, 0); }} />;
            const Gl = () => <Draw draw={(c) => { (c.canvas as HTMLCanvasElement).getContext("webgl"); }} />;
            registerRoot(() => <>
              <Composition id="C" component={C} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="Pixels" component={Pixels} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="Gl" component={Gl} width={40} height={30} fps={30} durationInFrames={1} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("C"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        // The blue square was cleared away; the red one is placed by the
        // transform; the invalid color was ignored; the path is filled even-odd.
        assert!(text.contains(r##""v":{"w":40,"h":30,"n":[{"k":"group","matrix":[1,0,0,1,5,5],"children":[{"k":"rect","x":0,"y":0,"width":10,"height":10,"fill":"#ff0000ff","opacity":1}]}"##), "{text}");
        assert!(!text.contains("#0000ffff"), "{text}");
        assert!(text.contains(r##""d":"M 0 0 L 10 0 L 10 10 Z","fill":"#ff0000ff","opacity":1,"evenOdd":true"##), "{text}");
        for (id, says) in [("Pixels", "isPointInPath"), ("Gl", "can't draw WebGL")] {
            let instance = Instance::new(&script).unwrap();
            instance.meta(Some(id), None).unwrap();
            let err = instance.frame(0).err().expect("stops the render");
            assert!(err.contains(says), "{err}");
        }
    }

    #[test]
    fn canvas_draws_pictures() {
        let dir = temp("draw-image");
        std::fs::create_dir_all(dir.join("public")).unwrap();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 2, image::Rgba([255, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        std::fs::write(dir.join("public/dot.png"), &png).unwrap();
        std::fs::write(dir.join("public/logo.svg"), r#"<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"/>"#).unwrap();
        let path = write(
            &dir,
            "C.tsx",
            r##"import { Composition, registerRoot, staticFile, delayRender, continueRender } from "remotion";
            import { useEffect, useRef, useState } from "react";
            const C = () => {
              const ref = useRef<HTMLCanvasElement>(null);
              const tag = useRef<HTMLImageElement>(null);
              const [loaded, setLoaded] = useState("");
              const [handle] = useState(() => delayRender());
              useEffect(() => {
                const img = new Image();
                img.onload = () => {
                  const c = ref.current!.getContext("2d")!;
                  c.drawImage(img, 1, 2);
                  c.imageSmoothingEnabled = false;
                  c.drawImage(img, 0, 0, 2, 2, 10, 10, 4, 4);
                  c.imageSmoothingEnabled = true;
                  c.imageSmoothingQuality = "high";
                  c.rotate(0.5);
                  c.drawImage(tag.current!, -2, -2, 8, 4);
                  c.resetTransform();
                  const o = new OffscreenCanvas(5, 5);
                  o.getContext("2d")!.fillRect(0, 0, 5, 5);
                  c.drawImage(o, 20, 0, 10, 10);
                  continueRender(handle);
                };
                img.src = staticFile("dot.png");
              }, []);
              return <div>
                <img ref={tag} src={staticFile("dot.png")} onLoad={(e) => setLoaded(`${e.type} ${tag.current!.naturalWidth}x${tag.current!.naturalHeight}`)} />
                <p>{loaded}</p>
                <canvas ref={ref} width={40} height={30} />
              </div>;
            };
            const Missing = () => { useEffect(() => { new Image().src = staticFile("nope.png"); }, []); return null; };
            const Svg = () => {
              const ref = useRef<HTMLCanvasElement>(null);
              useEffect(() => { const i = new Image(); i.src = staticFile("logo.svg"); ref.current!.getContext("2d")!.drawImage(i, 0, 0); }, []);
              return <canvas ref={ref} />;
            };
            registerRoot(() => <>
              <Composition id="C" component={C} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="Missing" component={Missing} width={40} height={30} fps={30} durationInFrames={1} />
              <Composition id="Svg" component={Svg} width={40} height={30} fps={30} durationInFrames={1} />
            </>);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("C"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        // As the page has it: through symlinks (macOS's /var is /private/var).
        let file = dir.join("public/dot.png").canonicalize().unwrap().to_string_lossy().into_owned();
        // The <img>'s load fired, with its natural size.
        assert!(text.contains(r#""t":"p","c":["load 4x2"]"#), "{text}");
        // Whole, at its size: its own edges.
        assert!(text.contains(&format!(r#"{{"k":"image","src":{file:?},"x":1,"y":2,"width":4,"height":2,"smoothing":"low","opacity":1,"upload":[0,"low"],"snap":[true,true,true,true]}}"#)), "{text}");
        // A part (the left half), made twice as big: placed so the part
        // fills the area; all but its right side are the picture's edges.
        assert!(text.contains(r#""x":10,"y":10,"width":8,"height":4,"smoothing":"none","opacity":1,"upload":[0,"low"],"snap":[true,true,false,true],"area":[10,10,4,4]}"#), "{text}");
        // Turned: anti-aliased, no snapping. Each draw is from the upload
        // of the whole picture the first made.
        assert!(text.contains(r#""x":-2,"y":-2,"width":8,"height":4,"smoothing":"high","opacity":1,"upload":[0,"low"]}"#), "{text}");
        // Another canvas: its nodes, as a bitmap placed by the destination.
        assert!(text.contains(r#"{"k":"group","bitmap":[5,5],"pixelated":false,"matrix":[2,0,0,2,20,0],"children":[{"k":"rect""#), "{text}");
        for (id, says) in [("Missing", "public/nope.png: No such file"), ("Svg", "can't draw an SVG picture")] {
            let instance = Instance::new(&script).unwrap();
            instance.meta(Some(id), None).unwrap();
            let err = instance.frame(0).err().expect("stops the render");
            assert!(err.contains(says), "{err}");
        }
    }

    #[test]
    fn what_lottie_web_waits_for() {
        // Data loaded with XMLHttpRequest, an SVG <image>'s load, and SVG
        // text measured (lottie-web measures its fonts with a <text> in
        // a <defs>): each as Chromium has it, or lottie draws nothing.
        let dir = temp("lottie-waits");
        std::fs::create_dir_all(dir.join("public")).unwrap();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(4, 2, image::Rgba([255, 0, 0, 255])).write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        std::fs::write(dir.join("public/dot.png"), &png).unwrap();
        std::fs::write(dir.join("public/d.json"), r#"{"n": 7}"#).unwrap();
        let path = write(
            &dir,
            "W.tsx",
            r##"import { Composition, registerRoot, staticFile, delayRender, continueRender } from "remotion";
            import { useLayoutEffect, useRef, useState } from "react";
            const NS = "http://www.w3.org/2000/svg";
            const C = () => {
              const ref = useRef<SVGSVGElement>(null);
              const [got, setGot] = useState<string[]>([]);
              const [handle] = useState(() => delayRender());
              useLayoutEffect(() => {
                const seen: string[] = [];
                const sync = new XMLHttpRequest();
                sync.open("GET", staticFile("d.json"), false);
                sync.send();
                seen.push(`sync ${sync.status} ${JSON.parse(sync.responseText).n}`);
                const x = new XMLHttpRequest();
                x.responseType = "json";
                x.onreadystatechange = () => { if (x.readyState === 4) seen.push(`async ${x.status} ${x.response.n} ${x.getResponseHeader("content-type") !== undefined}`); };
                x.open("GET", staticFile("d.json"), true);
                x.send();
                const img = document.createElementNS(NS, "image");
                img.addEventListener("load", () => {
                  seen.push("image");
                  setGot([...seen]);
                  continueRender(handle);
                });
                img.setAttributeNS("http://www.w3.org/1999/xlink", "href", staticFile("dot.png"));
                const defs = document.createElementNS(NS, "defs");
                const t = document.createElementNS(NS, "text") as SVGTextElement;
                t.style.fontSize = "100px";
                t.setAttribute("font-family", "Helvetica");
                t.textContent = "ab";
                defs.appendChild(t);
                ref.current!.appendChild(defs);
                const loose = document.createElementNS(NS, "text") as SVGTextElement;
                loose.textContent = "ab";
                seen.push(`text ${t.getComputedTextLength() > 100} ${loose.getComputedTextLength()}`);
              }, []);
              return <div><svg ref={ref} /><p>{got.join(", ")}</p></div>;
            };
            registerRoot(() => <Composition id="C" component={C} width={40} height={30} fps={30} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(Some("C"), None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let text = serde_json::to_string(&dom).unwrap();
        assert!(text.contains(r#""sync 200 7, text true 0, async 200 7 true, image""#), "{text}");
    }

    #[test]
    fn drawing_api_runs() {
        let dir = temp("draw");
        let path = write(
            &dir,
            "t.ts",
            r##"import { composition, rect, group, shadow } from "ngm/draw";
            const size: number = 10;
            export default composition({ width: 64, height: 32, fps: 30, duration: 1,
              render: (t: number) => [rect({ x: t, y: 0, width: size, height: size, fill: "#fff" }),
                group({ effects: [shadow({ y: 2, blur: 4 })] }, [false, rect({ x: 1, y: 1, width: 2, height: 2 })])] });"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        let meta = instance.meta(None, None).unwrap();
        assert_eq!((meta.width, meta.frames), (64, 30));
        let Frame::Nodes(nodes) = instance.frame(15).unwrap() else { panic!() };
        assert_eq!(nodes.len(), 2);
        let Node::Rect { x, .. } = nodes[0] else { panic!() };
        assert_eq!(x, 0.5);
    }

    #[test]
    fn react_with_imports_runs() {
        let dir = temp("react");
        write(
            &dir,
            "Title.tsx",
            r##"import { useCurrentFrame } from "remotion";
            export const Title = ({ text }: { text: string }) => {
              const frame = useCurrentFrame();
              return <div style={{ fontSize: 40, opacity: frame / 10 }}>{text} {frame}</div>;
            };"##,
        );
        let path = write(
            &dir,
            "Root.tsx",
            r##"import { AbsoluteFill, Composition, registerRoot, Sequence } from "remotion";
            import { Title } from "./Title";
            const Video = ({ name }: { name: string }) => (
              <AbsoluteFill style={{ backgroundColor: "white" }}>
                <Sequence from={5}><Title text={name} /></Sequence>
              </AbsoluteFill>
            );
            const Root = () => <><Composition id="Hello" component={Video} width={320} height={180} fps={30}
              durationInFrames={20} defaultProps={{ name: "ngm" }} /></>;
            registerRoot(Root);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        let meta = instance.meta(None, None).unwrap();
        assert_eq!((meta.width, meta.frames), (320, 20));
        let Frame::Dom(before) = instance.frame(2).unwrap() else { panic!() };
        let Frame::Dom(after) = instance.frame(7).unwrap() else { panic!() };
        let json = |d: &Vec<DomNode>| serde_json::to_string(d).unwrap();
        assert!(!json(&before).contains("ngm 2"), "{}", json(&before));
        assert!(json(&after).contains("\"ngm\",\" \",\"2\""), "{}", json(&after));
    }

    #[test]
    fn packages_and_aliases_resolve_as_a_bundler_would() {
        let dir = temp("resolve");
        // A package whose `browser` field blanks out its Node file and a
        // Node module, and swaps one of its files for another.
        let pkg = dir.join("node_modules/media");
        std::fs::create_dir_all(pkg.join("dist")).unwrap();
        write(&pkg, "package.json", r##"{ "name": "media", "type": "module", "module": "./dist/index.js",
            "browser": { "./dist/node.js": false, "node:fs/promises": false, "./dist/slow.js": "./dist/fast.js" },
            "imports": { "#tag": { "node": "./dist/tag.node.js", "default": "./dist/tag.js" } } }"##);
        write(&pkg, "dist/index.js", r##"import * as node from "./node.js"; import * as fs from "node:fs/promises";
            import { speed } from "./slow.js";
            import { tag } from "#tag";
            export const media = () => `${typeof node.fs}/${typeof fs.readFile} ${speed} ${tag}`;"##);
        // Its own import (`#tag`), the file for a browser.
        write(&pkg, "dist/tag.js", r#"export const tag = "tagged";"#);
        write(&pkg, "dist/tag.node.js", r#"export const tag = "node";"#);
        // A CommonJS package with exports named by reserved words.
        let words = dir.join("node_modules/words");
        std::fs::create_dir_all(&words).unwrap();
        write(&words, "package.json", r#"{ "name": "words", "main": "index.js" }"#);
        write(&words, "index.js", r#"exports.enum = (list) => list.join("|"); exports.delete = "deleted"; exports.plain = "plain";"#);
        write(&pkg, "dist/node.js", r#"export * as fs from "node:fs/promises";"#);
        write(&pkg, "dist/slow.js", r#"export const speed = "slow";"#);
        write(&pkg, "dist/fast.js", r#"export const speed = "fast";"#);
        // The project's own aliases, in a tsconfig with comments and
        // trailing commas, one through `extends`.
        std::fs::create_dir_all(dir.join("src/parts")).unwrap();
        write(&dir, "tsconfig.base.json", r#"{ "compilerOptions": { "paths": { "~lib/*": ["./src/parts/*"] } } }"#);
        write(&dir, "tsconfig.json", r#"{
            // The project's
            "extends": "./tsconfig.base.json",
            "compilerOptions": {
              "baseUrl": ".", /* from here */
              "paths": { "@/*": ["./src/*",], "~lib/*": ["./src/parts/*"], },
            },
          }"#);
        write(&dir, "src/parts/label.ts", r#"export const label = "part";"#);
        write(&dir, "src/name.ts", r#"export const name = "aliased";"#);
        let path = write(
            &dir,
            "src/index.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            import { media } from "media";
            import { name } from "@/name";
            import { label } from "~lib/label";
            import { enum as oneOf, delete as gone, plain } from "words";
            const Video = () => <div>{media()} {name} {label} {oneOf(["a", "b"])} {gone} {plain}</div>;
            registerRoot(() => <Composition id="R" component={Video} width={320} height={180} fps={30} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let json = serde_json::to_string(&dom).unwrap();
        assert!(json.contains("undefined/undefined fast tagged") && json.contains("aliased") && json.contains("part"), "{json}");
        assert!(json.contains("a|b") && json.contains("deleted") && json.contains("plain"), "{json}");
        // An alias whose place doesn't exist says so.
        write(&dir, "src/missing.tsx", r#"import { x } from "@/nowhere"; export const y = x;"#);
        let e = find_name(&dir.join("src/missing.tsx").to_string_lossy(), "@/nowhere", npm::Kind::Import).unwrap_err();
        assert!(e.contains("alias") && e.contains("nowhere"), "{e}");
    }

    #[test]
    fn typescript_files_are_not_jsx() {
        // A generic arrow function and a type assertion, which in a .tsx
        // file would be JSX.
        let source = "export const first = <T>(items: T[]): T => items[0];\nexport const n = <number>(first([1]) as unknown);\n";
        compile(Path::new("/p/src/lib.ts"), source, None).unwrap();
        assert!(compile(Path::new("/p/src/lib.tsx"), source, None).is_err());
        compile(Path::new("/p/src/view.js"), "export const V = () => <div />;\n", None).unwrap();
    }

    #[test]
    fn remotion_packages_not_had_say_what_to_write_instead() {
        let e = find_name("/nowhere/src/index.tsx", "@remotion/media", npm::Kind::Import).unwrap_err();
        assert!(e.contains("no version of yet") && e.contains(r#"import { Video, Audio } from "remotion""#), "{e}");
        let e = find_name("/nowhere/src/index.tsx", "@remotion/media-utils", npm::Kind::Import).unwrap_err();
        assert!(e.contains("no audio analysis"), "{e}");
        let e = find_name("/nowhere/src/index.tsx", "@remotion/media-parser", npm::Kind::Import).unwrap_err();
        assert!(e.contains("length (and size)"), "{e}");
        let e = find_name("/nowhere/src/index.tsx", "@remotion/paths", npm::Kind::Import).unwrap_err();
        assert!(e.contains("no version of yet") && !e.contains("Instead"), "{e}");
    }

    #[test]
    fn names_from_an_index_load_only_their_modules() {
        let dir = temp("barrel");
        // Two packages with the same index of re-exports, one of which
        // throws when it is all loaded; only the first says it has no side
        // effects.
        for (name, free) in [("icons", true), ("loud", false)] {
            let pkg = dir.join("node_modules").join(name);
            std::fs::create_dir_all(pkg.join("dist/icons")).unwrap();
            write(&pkg, "package.json", &format!(r#"{{ "name": "{name}", "type": "module", "module": "./dist/index.js", "sideEffects": {} }}"#, !free));
            write(&pkg, "dist/index.js", r#"import * as all from "./icons/all.js";
                export { all as icons };
                export { default as Check, default as CheckIcon } from "./icons/check.js";
                export { default as Boom } from "./icons/boom.js";
                export * as Parts from "./icons/parts.js";
                export * from "./icons/parts.js";"#);
            write(&pkg, "dist/icons/check.js", r#"export default "check";"#);
            write(&pkg, "dist/icons/boom.js", r#"throw new Error("loaded the whole index"); export default "boom";"#);
            write(&pkg, "dist/icons/parts.js", r#"export const part = "part";"#);
            write(&pkg, "dist/icons/all.js", r#"export const count = 3;"#);
        }
        let path = write(
            &dir,
            "index.tsx",
            r##"import { composition } from "ngm";
            import { Check, CheckIcon, Parts, icons } from "icons";
            import Plain from "icons/dist/icons/check.js";
            const C = () => <div>{Check} {String(Check === CheckIcon && Check === Plain)} {Parts.part} {icons.count}</div>;
            export default composition({ component: C, width: 8, height: 8, fps: 30, durationInFrames: 1 });"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let json = serde_json::to_string(&dom).unwrap();
        assert!(json.contains(r#""check"," ","true"," ","part"," ","3""#), "{json}");
        // A name only an `export *` has, or a package with side effects,
        // loads the index as written.
        for (name, import) in [("star", r#"import { part } from "icons";"#), ("loud", r#"import { Check as part } from "loud";"#)] {
            let path = write(
                &dir,
                &format!("{name}.tsx"),
                &format!(
                    r##"import {{ composition }} from "ngm";
                    {import}
                    const C = () => <div>{{part}}</div>;
                    export default composition({{ component: C, width: 8, height: 8, fps: 30, durationInFrames: 1 }});"##
                ),
            );
            let script = Script::load(&path).unwrap();
            let e = Instance::new(&script).err().unwrap_or_default();
            assert!(e.contains("loaded the whole index"), "{name}: {e}");
        }
    }

    #[test]
    fn names_remotion_lacks_are_errors_where_imported() {
        let dir = temp("remotion-names");
        write(&dir, "package.json", r#"{ "dependencies": { "remotion": "^4.0.200" } }"#);
        // VERSION is the version asked for; types are left alone.
        let path = write(
            &dir,
            "index.tsx",
            r##"import { Composition, registerRoot, VERSION, useDelayRender, getRemotionEnvironment, type CalculateMetadataFunction } from "remotion";
            import type { VideoConfig } from "remotion";
            import { label } from "./util.js";
            const Video = () => {
              const { delayRender, continueRender } = useDelayRender();
              continueRender(delayRender());
              return <div>{label(VERSION)}{getRemotionEnvironment().isRendering ? "!" : "?"}</div>;
            };
            registerRoot(() => <Composition id="V" component={Video} width={320} height={180} fps={30} durationInFrames={1} />);"##,
        );
        // `./util.js` is util.ts, as TypeScript has it.
        write(&dir, "util.ts", "export const label = (v: string): string => `v${v}`;");
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        assert!(serde_json::to_string(&dom).unwrap().contains(r#"["v4.0.200","!"]"#), "{}", serde_json::to_string(&dom).unwrap());
        // A name ngm's "remotion" lacks: where it is imported, whole.
        let path = write(
            &dir,
            "other.tsx",
            r##"import { Composition, registerRoot } from "remotion";
            import { useBufferState } from "remotion";
            registerRoot(() => { useBufferState(); return null; });"##,
        );
        let e = Script::load(&path).map(|_| ()).unwrap_err();
        assert!(e.contains("other.tsx:2:22: useBufferState from \"remotion\"") && e.ends_with("useVideoConfig"), "{e}");
    }

    #[test]
    fn refs_are_elements_with_live_styles() {
        let dir = temp("refs");
        let path = write(
            &dir,
            "index.tsx",
            r##"import { useEffect, useRef, useState } from "react";
            import { Composition, registerRoot, useCurrentFrame } from "remotion";
            const Video = () => {
              const frame = useCurrentFrame();
              const a = useRef(null), b = useRef(null);
              const [ready, setReady] = useState("no");
              useEffect(() => {
                a.current.style.filter = `blur(${frame}px)`;
                a.current.style.width = 100; // dropped, as Chromium drops it
                a.current.style.setProperty("background-color", "red");
                b.current.textContent = "word " + frame;
                b.current.classList.add("x");
                setReady("yes");
              }, [frame]);
              return <div style={{ color: "blue", width: frame ? undefined : 50 }} ref={a}>
                <span ref={b} /><i>{ready}</i>
              </div>;
            };
            registerRoot(() => <Composition id="V" component={Video} width={320} height={180} fps={30} durationInFrames={9} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let json = |f| match instance.frame(f).unwrap() {
            Frame::Dom(dom) => serde_json::to_string(&dom).unwrap(),
            _ => panic!(),
        };
        let first = json(0);
        assert!(first.contains(r#""s":{"color":"blue","width":50,"filter":"blur(0px)","backgroundColor":"red"}"#), "{first}");
        assert!(first.contains(r#"{"t":"span","a":{"className":"x"},"c":["word 0"]}"#), "{first}");
        // A state set in an effect is drawn, as Chromium has it before its screenshot.
        assert!(first.contains(r#""c":["yes"]"#), "{first}");
        // React takes away the width it set; what the page set stays, changed.
        let next = json(3);
        assert!(next.contains(r#""s":{"color":"blue","filter":"blur(3px)","backgroundColor":"red"}"#), "{next}");
    }

    #[test]
    fn canvas_text_is_measured_as_chromium_measures_it() {
        let dir = temp("measure-text");
        let path = write(
            &dir,
            "index.tsx",
            r##"import { useEffect, useRef, useState } from "react";
            import { Composition, registerRoot } from "remotion";
            const FONTS = ["16px Arial", "bold 30px Helvetica", "italic 20px 'Times New Roman'", "24px Menlo", "20px sans-serif", "10px serif", "bold 18px Georgia"];
            const Video = () => {
              const ref = useRef(null);
              const [rows, setRows] = useState([]);
              useEffect(() => {
                const c = ref.current.getContext("2d");
                setRows(FONTS.map((f) => {
                  c.font = f;
                  const m = c.measureText("Hello gy");
                  return [c.font, m.width, m.actualBoundingBoxLeft, m.actualBoundingBoxRight, m.actualBoundingBoxAscent, m.actualBoundingBoxDescent,
                    m.fontBoundingBoxAscent, m.fontBoundingBoxDescent, m.hangingBaseline, m.alphabeticBaseline, m.ideographicBaseline];
                }));
              }, []);
              return <div><canvas ref={ref} /><pre>{JSON.stringify(rows)}</pre></div>;
            };
            registerRoot(() => <Composition id="V" component={Video} width={320} height={180} fps={30} durationInFrames={1} />);"##,
        );
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        instance.meta(None, None).unwrap();
        let Frame::Dom(dom) = instance.frame(0).unwrap() else { panic!() };
        let json = serde_json::to_string(&dom).unwrap();
        let at = json.find(r#""t":"pre","c":[""#).expect("no rows") + r#""t":"pre","c":[""#.len();
        let text: String = serde_json::from_str(&format!("\"{}\"", &json[at..at + json[at..].find("\"]").unwrap()])).unwrap();
        let rows: Vec<Vec<serde_json::Value>> = serde_json::from_str(&text).unwrap();
        // Measured in Remotion's Chromium (macOS).
        let chromium: &[(&str, [f64; 10])] = &[
            ("16px Arial", [57.8046875, -1.28125, 57.6640625, 11.453125, 3.3671875, 14.0, 3.0, 11.199999809265137, 0.0, -3.0]),
            ("bold 30px Helvetica", [116.689453125, -2.255859375, 116.1767578125, 21.591796875, 6.533203125, 28.0, 7.0, 22.399999618530273, 0.0, -7.0]),
            ("italic 20px \"Times New Roman\"", [68.310546875, 0.52734375, 68.203125, 13.88671875, 4.31640625, 18.0, 4.0, 14.399999618530273, 0.0, -4.0]),
            ("24px Menlo", [115.59375, -1.60546875, 114.65625, 18.3046875, 5.15625, 22.0, 6.0, 17.600000381469727, 0.0, -6.0]),
            ("20px sans-serif", [72.255859375, -1.6015625, 72.080078125, 14.31640625, 4.208984375, 18.0, 4.0, 14.399999618530273, 0.0, -4.0]),
            ("10px serif", [34.716796875, -0.1708984375, 34.658203125, 6.943359375, 2.158203125, 9.0, 2.0, 7.199999809265137, 0.0, -2.0]),
            ("bold 18px Georgia", [75.6298828125, -0.6064453125, 75.955078125, 13.60546875, 3.90234375, 17.0, 4.0, 13.600000381469727, 0.0, -4.0]),
        ];
        for (row, (font, want)) in rows.iter().zip(chromium) {
            assert_eq!(row[0].as_str(), Some(*font));
            let got: Vec<f64> = row[1..].iter().map(|v| v.as_f64().unwrap()).collect();
            for (g, w) in got.iter().zip(want) {
                assert!((g - w).abs() < 1e-3, "{font}: {got:?}, Chromium {want:?}");
            }
        }
        assert_eq!(rows.len(), chromium.len());
    }
}
