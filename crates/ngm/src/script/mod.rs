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
//!   with their imports unchanged.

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
    "AbsoluteFill", "Audio", "Composition", "Easing", "Folder", "Freeze", "Img", "Loop", "OffthreadVideo", "Sequence",
    "Series", "Still", "Video", "cancelRender", "composition", "continueRender", "delayRender", "getInputProps",
    "interpolate", "interpolateColors", "measureSpring", "random", "registerRoot", "spring", "staticFile",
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
        _ => return None,
    })
}

/// The names a builtin can be imported by.
fn builtin_name(name: &str) -> Option<&'static str> {
    Some(match name {
        "ngm:runtime" => "ngm:runtime",
        "ngm" | "remotion" => "ngm",
        "ngm/draw" => "ngm/draw",
        "react" => "react",
        "react/jsx-runtime" => "react/jsx-runtime",
        "react/jsx-dev-runtime" => "react/jsx-dev-runtime",
        "ngm/jsx-runtime" => "ngm/jsx-runtime",
        _ => return None,
    })
}

const EXTENSIONS: &[&str] = &["tsx", "ts", "jsx", "js", "mts", "mjs"];
/// Files imported for their path, as a bundler would give their URL.
const ASSETS: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "svg", "mp3", "wav", "m4a", "aac", "mp4", "mov", "webm", "ttf", "otf", "woff", "woff2", "json"];

/// The file a relative import names: as written, with an extension added,
/// or as a folder's index.
fn find_file(base: &Path, name: &str) -> Option<PathBuf> {
    let dir = base.parent()?;
    let path = dir.join(name);
    if path.is_file() {
        return Some(path);
    }
    for ext in EXTENSIONS {
        let with = PathBuf::from(format!("{}.{ext}", path.display()));
        if with.is_file() {
            return Some(with);
        }
    }
    for ext in EXTENSIONS {
        let index = path.join(format!("index.{ext}"));
        if index.is_file() {
            return Some(index);
        }
    }
    None
}

/// A composition: its entry file and every file it imports, as JavaScript.
/// Cheap to clone; the drawing threads share the compiled files.
#[derive(Clone)]
pub struct Script {
    pub entry: PathBuf,
    /// The folder `staticFile()` names files in: `public/` next to the
    /// nearest package.json above the entry (or next to the entry).
    pub public: PathBuf,
    compiled: Arc<Mutex<HashMap<PathBuf, String>>>,
}

impl Script {
    pub fn load(path: &Path) -> Result<Script, String> {
        let entry = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
        let dir = entry.parent().unwrap_or(Path::new("/")).to_path_buf();
        let project = dir.ancestors().find(|d| d.join("package.json").is_file()).unwrap_or(&dir).to_path_buf();
        let script = Script { entry: entry.clone(), public: project.join("public"), compiled: Arc::default() };
        // Compile the entry now, so its errors show before anything starts.
        script.source(&entry)?;
        Ok(script)
    }

    /// A file's JavaScript, compiled the first time it is asked for.
    fn source(&self, path: &Path) -> Result<String, String> {
        if let Some(js) = self.compiled.lock().unwrap().get(path) {
            return Ok(js.clone());
        }
        let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        let js = if ext == "json" {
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
            compile(path, &source)?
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
        if let Some(b) = builtin_name(name) {
            return Ok(b.to_string());
        }
        if name.starts_with("./") || name.starts_with("../") || name.starts_with('/') {
            let file = find_file(Path::new(base), name)
                .ok_or_else(|| rquickjs::Error::new_resolving_message(base, name, "no such file"))?;
            return Ok(file.to_string_lossy().into_owned());
        }
        Err(rquickjs::Error::new_resolving_message(base, name, "npm packages can't be imported yet"))
    }
}

impl Loader for Modules {
    fn load<'js>(&mut self, ctx: &Ctx<'js>, name: &str, _attributes: Option<ImportAttributes<'js>>) -> rquickjs::Result<Module<'js, Declared>> {
        let source = match builtin(name) {
            Some(s) => s,
            None => self.script.source(Path::new(name)).map_err(|e| rquickjs::Error::new_loading_message(name, e))?,
        };
        Module::declare(ctx.clone(), name, source)
    }
}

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
        context.with(|ctx| -> Result<(), String> {
            // React's scheduler looks for timers when it loads; frames never wait on them.
            ctx.eval::<(), _>("globalThis.setTimeout = () => 0; globalThis.clearTimeout = () => {}; globalThis.queueMicrotask ??= (f) => Promise.resolve().then(f);")
                .map_err(|e| js_error(&ctx, e))?;
            let promise = Module::evaluate(ctx.clone(), entry, source).map_err(|e| js_error(&ctx, e))?;
            promise.finish::<()>().map_err(|e| js_error(&ctx, e))
        })?;
        Ok(Instance { _runtime: runtime, context })
    }

    /// Picks the composition (by id, or the first), gives it `props` (a
    /// JSON object) over its defaults, and returns it. Call it before
    /// `frame`.
    pub fn meta(&self, id: Option<&str>, props: Option<&str>) -> Result<Meta, String> {
        let json: String = self.context.with(|ctx| {
            let f: Function = ctx.globals().get("__ngm_meta").map_err(|e| js_error(&ctx, e))?;
            f.call((id, props)).map_err(|e| js_error(&ctx, e))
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
                f.call((index as f64,)).map_err(|e| js_error(&ctx, e))
            })
            .map_err(|e| format!("frame {index}: {e}"))?;
        serde_json::from_str(&json).map_err(|e| format!("frame {index}: {e}"))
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
