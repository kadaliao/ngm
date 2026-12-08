//! Compositions are TypeScript or JavaScript modules. TypeScript is stripped
//! to JavaScript once (oxc); each drawing thread then runs the module in a
//! QuickJS instance of its own and asks it for frames by number.

use std::path::Path;

use oxc::allocator::Allocator;
use oxc::codegen::Codegen;
use oxc::parser::Parser;
use oxc::semantic::SemanticBuilder;
use oxc::span::SourceType;
use oxc::transformer::{TransformOptions, Transformer};
use rquickjs::loader::{BuiltinLoader, BuiltinResolver};
use rquickjs::{CatchResultExt, Context, Function, Module, Runtime};

use crate::display::{Meta, Node};

const LIBRARY: &str = include_str!("ngm.js");

/// A composition's source, as JavaScript.
#[derive(Clone)]
pub struct Script {
    pub name: String,
    pub js: String,
}

impl Script {
    pub fn load(path: &Path) -> Result<Script, String> {
        let source = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "main.js".into());
        let is_ts = matches!(path.extension().and_then(|e| e.to_str()), Some("ts" | "mts" | "tsx"));
        let js = if is_ts { strip_types(path, &source)? } else { source };
        Ok(Script { name, js })
    }
}

/// TypeScript to JavaScript: types removed, nothing else lowered.
fn strip_types(path: &Path, source: &str) -> Result<String, String> {
    let allocator = Allocator::default();
    let source_type = SourceType::from_path(path).map_err(|e| format!("{}: {e}", path.display()))?;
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
        runtime.set_loader(BuiltinResolver::default().with_module("ngm"), BuiltinLoader::default().with_module("ngm", LIBRARY));
        let context = Context::full(&runtime).map_err(|e| e.to_string())?;
        context.with(|ctx| -> Result<(), String> {
            let promise = Module::evaluate(ctx.clone(), script.name.clone(), script.js.clone()).map_err(|e| js_error(&ctx, e))?;
            promise.finish::<()>().map_err(|e| js_error(&ctx, e))
        })?;
        Ok(Instance { _runtime: runtime, context })
    }

    fn call(&self, name: &str, arg: Option<u64>) -> Result<String, String> {
        self.context.with(|ctx| {
            let f: Function = ctx.globals().get(name).map_err(|e| js_error(&ctx, e))?;
            let result = match arg {
                Some(i) => f.call((i as f64,)),
                None => f.call(()),
            };
            result.map_err(|e| js_error(&ctx, e))
        })
    }

    pub fn meta(&self) -> Result<Meta, String> {
        let json = self.call("__ngm_meta", None)?;
        serde_json::from_str(&json).map_err(|e| format!("composition: {e}"))
    }

    pub fn frame(&self, index: u64) -> Result<Vec<Node>, String> {
        let json = self.call("__ngm_frame", Some(index)).map_err(|e| format!("frame {index}: {e}"))?;
        serde_json::from_str(&json).map_err(|e| format!("frame {index}: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typescript_runs() {
        let dir = std::env::temp_dir().join(format!("ngm-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.ts");
        std::fs::write(
            &path,
            r##"import { composition, rect, group, shadow } from "ngm";
            const size: number = 10;
            export default composition({ width: 64, height: 32, fps: 30, duration: 1,
              render: (t: number) => [rect({ x: t, y: 0, width: size, height: size, fill: "#fff" }),
                group({ effects: [shadow({ y: 2, blur: 4 })] }, [false, rect({ x: 1, y: 1, width: 2, height: 2 })])] });"##,
        )
        .unwrap();
        let script = Script::load(&path).unwrap();
        let instance = Instance::new(&script).unwrap();
        let meta = instance.meta().unwrap();
        assert_eq!((meta.width, meta.frames), (64, 30));
        let nodes = instance.frame(15).unwrap();
        assert_eq!(nodes.len(), 2);
        let Node::Rect { x, .. } = nodes[0] else { panic!() };
        assert_eq!(x, 0.5);
    }
}
