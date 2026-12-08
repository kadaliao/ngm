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

mod npm;
mod styles;
mod tailwind;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use oxc::allocator::Allocator;
use oxc::codegen::Codegen;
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
const REACT_EXPORTS: &str = include_str!("react-exports.txt");

/// What "ngm" (and "remotion") export.
const API: &[&str] = &[
    "AbsoluteFill", "Audio", "Composition", "Easing", "Folder", "Freeze", "Html5Audio", "Html5Video", "Img", "Loop", "OffthreadVideo", "Sequence",
    "Series", "Still", "Video", "cancelRender", "composition", "continueRender", "delayRender", "getInputProps",
    "getMediaInfo", "interpolate", "interpolateColors", "measureSpring", "random", "registerRoot", "spring", "staticFile",
    "useCurrentFrame", "useCurrentScale", "useVideoConfig",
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
        "@remotion/fonts" => "import { loadFontFile } from \"ngm:runtime\";\nexport const loadFont = loadFontFile;".to_string(),
        "@remotion/google-fonts" => "export { getAvailableFonts } from \"ngm:runtime\";".to_string(),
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
const REMOTION_PACKAGES: &[&str] = &["@remotion/fonts", "@remotion/google-fonts"];

/// The names a builtin can be imported by.
fn builtin_name(name: &str) -> Option<String> {
    if REMOTION_PACKAGES.contains(&name) {
        return Some(name.to_string());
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
fn resolve_name(base: &str, name: &str, kind: npm::Kind) -> Result<String, String> {
    if let Some(b) = builtin_name(name) {
        return Ok(b);
    }
    if is_remotion(name) {
        return Err(format!(
            "{name} is a Remotion package that ngm has no version of yet. ngm doesn't run Remotion's own code (it is under the Remotion License); \
             it has its own \"remotion\", {}",
            REMOTION_PACKAGES.join(", ")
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
    let from = Path::new(base).parent().unwrap_or(Path::new("/"));
    npm::resolve(from, name, kind).map(|f| f.to_string_lossy().into_owned())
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
    commonjs: Arc<Mutex<HashMap<PathBuf, bool>>>,
    styles: Arc<Mutex<HashMap<(Vec<PathBuf>, u32, u32), crate::dom::sheet::Styles>>>,
}

impl Script {
    pub fn load(path: &Path) -> Result<Script, String> {
        let entry = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = entry.parent().unwrap_or(Path::new("/")).to_path_buf();
        let project = dir.ancestors().find(|d| d.join("package.json").is_file()).unwrap_or(&dir).to_path_buf();
        let script = Script { entry: entry.clone(), public: project.join("public"), project, compiled: Arc::default(), commonjs: Arc::default(), styles: Arc::default() };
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
    fn own_files(&self) -> Vec<PathBuf> {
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
                // Packages ship plain JavaScript already.
                source
            } else {
                compile(path, &source)?
            }
        };
        self.compiled.lock().unwrap().insert(path.to_path_buf(), js.clone());
        Ok(js)
    }
}

/// TypeScript and JSX to plain JavaScript; nothing else is lowered.
fn compile(path: &Path, source: &str) -> Result<String, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    if !matches!(ext, "ts" | "mts" | "tsx" | "jsx" | "js" | "mjs") {
        return Err(format!("{}: can't import a .{ext} file (yet)", path.display()));
    }
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).map_err(|e| format!("{}: {e}", path.display()))?.with_jsx(true);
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
    Ok(Codegen::new().build(&program).code)
}

struct Modules {
    script: Script,
}

impl Resolver for Modules {
    fn resolve<'js>(&mut self, _ctx: &Ctx<'js>, base: &str, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<String> {
        resolve_name(base, name, npm::Kind::Import).map_err(|e| rquickjs::Error::new_resolving_message(base, name, e))
    }
}

impl Loader for Modules {
    fn load<'js>(&mut self, ctx: &Ctx<'js>, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<Module<'js, Declared>> {
        let source = match builtin(name) {
            Some(s) => s,
            None => {
                let path = Path::new(name);
                let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
                if matches!(ext, "js" | "cjs") && self.script.is_commonjs(path) {
                    commonjs_wrapper(ctx, name)?
                } else {
                    self.script.source(path).map_err(|e| rquickjs::Error::new_loading_message(name, e))?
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
    let names: Vec<&String> = keys
        .iter()
        .filter(|k| {
            k.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$')
                && k.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
                && !RESERVED.contains(&k.as_str())
                && *k != "__esModule"
        })
        .collect();
    let mut out = format!("const m = __ngm_require({path_js});\nexport default m && m.__esModule && \"default\" in m ? m.default : m;\n");
    if !names.is_empty() {
        out += &format!("export const {{ {} }} = m;\n", names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", "));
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
        if in_node_modules(p) { text } else { compile(p, &text)? }
    };
    Ok(format!("(function (exports, require, module, __filename, __dirname) {{\n{body}\n}})"))
}

/// Sets up what packages expect of their surroundings (`process.env`,
/// `global`, require()) and of the page (style sheets imported).
/// Timers, text encoding, base64 and fetch(), as a page has them.
const WEB: &str = include_str!("web.js");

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
}

fn js_error(ctx: &rquickjs::Ctx, e: rquickjs::Error) -> String {
    let caught = Err::<(), _>(e).catch(ctx).unwrap_err();
    caught.to_string()
}

impl Instance {
    pub fn new(script: &Script) -> Result<Instance, String> {
        let runtime = Runtime::new().map_err(|e| e.to_string())?;
        runtime.set_max_stack_size(4 << 20);
        runtime.set_loader(Modules { script: script.clone() }, Modules { script: script.clone() });
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        let entry = script.entry.to_string_lossy().into_owned();
        let source = script.source(&script.entry)?;
        let font_bytes: Arc<Mutex<Vec<Arc<Vec<u8>>>>> = Arc::default();
        let bytes = font_bytes.clone();
        let stylesheets = context.with(|ctx| -> Result<Vec<PathBuf>, String> {
            let globals = ctx.globals();
            let resolve = Function::new(ctx.clone(), |ctx: Ctx<'_>, spec: String, from: String| -> rquickjs::Result<String> {
                match resolve_name(&from, &spec, npm::Kind::Require) {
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
                    Ok(serde_json::json!({ "duration": i.duration, "width": i.width, "height": i.height, "fps": i.fps }).to_string())
                };
                run().map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
            })
            .map_err(|e| e.to_string())?;
            globals.set("__ngm_media_info", media_info).map_err(|e| e.to_string())?;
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
            ctx.eval::<(), _>(PRELUDE).map_err(|e| js_error(&ctx, e))?;
            ctx.eval::<(), _>(WEB).map_err(|e| js_error(&ctx, e))?;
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
        Ok(Instance { _runtime: runtime, context, stylesheets, font_bytes })
    }

    /// Picks the composition (by id, or the first), gives it `props` (a
    /// JSON object) over its defaults, and returns it. Call it before
    /// `frame`.
    pub fn meta(&self, id: Option<&str>, props: Option<&str>) -> Result<Meta, String> {
        let json: String = self.context.with(|ctx| {
            let f: Function = ctx.globals().get("__ngm_meta").map_err(|e| js_error(&ctx, e))?;
            let first: String = f.call((id, props)).map_err(|e| js_error(&ctx, e))?;
            settle(&ctx, first, "__ngm_meta_result", "calculateMetadata()")
        })?;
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
            .map_err(|e| format!("frame {index}: {e}"))?;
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
        let mut faces: Vec<crate::fonts::Face> = serde_json::from_str(&json).map_err(|e| format!("fonts: {e}"))?;
        let bytes = self.font_bytes.lock().unwrap();
        for f in &mut faces {
            if let Some(n) = f.src.split("ngm-bytes:").nth(1).and_then(|r| r.trim_end_matches(['"', ')', '\'']).parse::<usize>().ok()) {
                f.data = bytes.get(n).cloned();
            }
        }
        Ok(faces)
    }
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
}
