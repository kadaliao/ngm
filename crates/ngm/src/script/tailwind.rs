//! Tailwind, run on a composition's CSS the way its build would: version 4
//! with the project's own `tailwindcss` package inside QuickJS, version 3
//! through Node (it needs Node's file system and its PostCSS plugins).
//!
//! Version 4 scans a project's files for the class names it might use;
//! here they are the files the composition loaded.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;

use rquickjs::loader::{ImportAttributes, Loader, Resolver};
use rquickjs::module::Declared;
use rquickjs::{Context, Ctx, Function, Module, Promise, Runtime};

use super::{js_error, npm};

/// The Tailwind major version a sheet uses, if it does.
pub fn version(file: &Path, text: &str) -> Option<u32> {
    let uses = text.contains("@tailwind")
        || text.contains("\"tailwindcss")
        || text.contains("'tailwindcss")
        || text.contains("@theme")
        || text.contains("@apply");
    if !uses {
        return None;
    }
    let dir = file.parent()?;
    let v = npm::version(dir, "tailwindcss")?;
    v.split('.').next()?.parse().ok()
}

/// Everything in `files` that could be a class name: Tailwind ignores the
/// ones that aren't.
pub fn candidates(files: &[PathBuf]) -> Vec<String> {
    let mut out = BTreeSet::new();
    for f in files {
        let ext = f.extension().and_then(|e| e.to_str()).unwrap_or("");
        if !matches!(ext, "ts" | "tsx" | "js" | "jsx" | "mjs" | "cjs" | "mts" | "cts" | "json" | "html" | "md" | "mdx") {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(f) {
            extract(&text, &mut out);
        }
    }
    out.into_iter().collect()
}

fn extract(text: &str, out: &mut BTreeSet<String>) {
    let mut token = String::new();
    let mut brackets = 0i32;
    let flush = |token: &mut String, out: &mut BTreeSet<String>| {
        let t = token.trim_matches(|c: char| matches!(c, '(' | ')' | '{' | '}' | ',' | ';' | '.' | '!' | '?' | '=' | '<' | '>' | '$' | '\\'));
        if !t.is_empty() && t.len() < 200 && t.chars().any(|c| c.is_ascii_alphabetic()) {
            out.insert(t.to_string());
            // `!flex` and `flex!` are important variants; `className={x}`
            // and the like leave pieces worth trying on their own too.
            if let Some(i) = t.rfind(['{', '(', '=', '>']) {
                if i + 1 < t.len() && !t.contains('[') {
                    out.insert(t[i + 1..].to_string());
                }
            }
        }
        token.clear();
    };
    for c in text.chars() {
        if brackets > 0 {
            token.push(c);
            match c {
                '[' => brackets += 1,
                ']' => brackets -= 1,
                '\n' => {
                    brackets = 0;
                    flush(&mut token, out);
                }
                _ => {}
            }
            continue;
        }
        match c {
            '[' => {
                brackets = 1;
                token.push(c);
            }
            c if c.is_whitespace() || matches!(c, '"' | '\'' | '`') => flush(&mut token, out),
            _ => token.push(c),
        }
    }
    flush(&mut token, out);
}

/// Modules for running Tailwind's own files: relative imports, no JSX.
struct Files;

impl Resolver for Files {
    fn resolve<'js>(&mut self, _ctx: &Ctx<'js>, base: &str, name: &str, _a: Option<ImportAttributes<'js>>) -> rquickjs::Result<String> {
        let path = if name.starts_with('.') {
            npm::find_file(&Path::new(base).parent().unwrap_or(Path::new("/")).join(name))
        } else if name.starts_with('/') {
            Some(PathBuf::from(name))
        } else {
            npm::resolve(Path::new(base).parent().unwrap_or(Path::new("/")), name, npm::Kind::Import).ok()
        };
        path.map(|p| p.to_string_lossy().into_owned()).ok_or_else(|| rquickjs::Error::new_resolving(base, name))
    }
}

impl Loader for Files {
    fn load<'js>(&mut self, ctx: &Ctx<'js>, name: &str, _a: Option<ImportAttributes<'js>>) -> rquickjs::Result<Module<'js, Declared>> {
        let source = std::fs::read_to_string(name).map_err(|e| rquickjs::Error::new_loading_message(name, e.to_string()))?;
        Module::declare(ctx.clone(), name, source)
    }
}

/// A style sheet Tailwind asks for (`@import "tailwindcss"`,
/// `@import "./theme.css"`): its path and text.
fn stylesheet(id: &str, base: &str) -> Result<(String, String), String> {
    let base = Path::new(base);
    let path = if id.starts_with('.') || id.starts_with('/') {
        Some(base.join(id))
    } else {
        npm::resolve(base, id, npm::Kind::Style).ok()
    };
    let path = path.filter(|p| p.is_file()).ok_or_else(|| format!("can't find style sheet {id:?} from {}", base.display()))?;
    let text = std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok((path.to_string_lossy().into_owned(), text))
}

/// Tailwind 4's output for `css` (the file `file`) with these candidates.
pub fn v4(file: &Path, css: &str, candidates: &[String]) -> Result<String, String> {
    let dir = file.parent().unwrap_or(Path::new("/"));
    let lib = npm::resolve(dir, "tailwindcss", npm::Kind::Import).map_err(|e| format!("{}: {e}", file.display()))?;
    let runtime = Runtime::new().map_err(|e| e.to_string())?;
    runtime.set_max_stack_size(8 << 20);
    runtime.set_loader(Files, Files);
    let context = Context::full(&runtime).map_err(|e| e.to_string())?;
    let fail = |e: String| format!("{}: Tailwind: {e}", file.display());
    context.with(|ctx| -> Result<String, String> {
        let load = Function::new(ctx.clone(), |ctx: Ctx<'_>, id: String, base: String| -> rquickjs::Result<Vec<String>> {
            stylesheet(&id, &base).map(|(p, t)| vec![p, t]).map_err(|e| rquickjs::Exception::throw_message(&ctx, &e))
        })
        .map_err(|e| e.to_string())?;
        ctx.globals().set("__ngm_stylesheet", load).map_err(|e| e.to_string())?;
        ctx.eval::<(), _>("globalThis.process ??= { env: { NODE_ENV: 'production' } };").map_err(|e| js_error(&ctx, e))?;
        let lib_js = serde_json::to_string(&lib.to_string_lossy()).unwrap();
        let setup = format!(
            r#"import {{ compile }} from {lib_js};
globalThis.__ngm_tailwind = async (css, base, candidates) => {{
  const compiler = await compile(css, {{
    base,
    loadStylesheet: async (id, base) => {{
      const [path, content] = __ngm_stylesheet(id, base);
      return {{ path, base: path.slice(0, path.lastIndexOf("/")), content }};
    }},
    loadModule: async (id) => {{
      throw new Error(`plugins and JavaScript configs (${{id}}) aren't supported yet`);
    }},
  }});
  return compiler.build(candidates);
}};"#
        );
        Module::evaluate(ctx.clone(), "ngm:tailwind", setup).and_then(|p| p.finish::<()>()).map_err(|e| fail(js_error(&ctx, e)))?;
        let f: Function = ctx.globals().get("__ngm_tailwind").map_err(|e| e.to_string())?;
        let promise: Promise = f.call((css, dir.to_string_lossy().into_owned(), candidates.to_vec())).map_err(|e| fail(js_error(&ctx, e)))?;
        promise.finish::<String>().map_err(|e| fail(js_error(&ctx, e)))
    })
}

/// Tailwind 3's output for `file`, from the project's own Tailwind and
/// PostCSS run by Node, with the project's tailwind.config.
pub fn v3(project: &Path, file: &Path) -> Result<String, String> {
    const SCRIPT: &str = r#"
const { createRequire } = require("module");
const fs = require("fs");
const [file, project] = process.argv.slice(1);
const req = createRequire(project + "/package.json");
const postcss = req("postcss");
const tailwind = req("tailwindcss");
postcss([tailwind()]).process(fs.readFileSync(file, "utf8"), { from: file })
  .then((r) => process.stdout.write(r.css))
  .catch((e) => { process.stderr.write(String(e && e.message || e)); process.exit(1); });
"#;
    let out = Command::new("node")
        .arg("-e")
        .arg(SCRIPT)
        .arg(file)
        .arg(project)
        .current_dir(project)
        .output()
        .map_err(|e| format!("{}: Tailwind 3 runs on Node, which didn't start: {e}", file.display()))?;
    if !out.status.success() {
        return Err(format!("{}: Tailwind: {}", file.display(), String::from_utf8_lossy(&out.stderr).trim()));
    }
    String::from_utf8(out.stdout).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts() {
        let mut out = BTreeSet::new();
        extract(r#"<div className="flex items-center bg-[url('/a.png')] w-[calc(100%-2rem)]">{cn("p-4", ok && "md:p-8")}</div>"#, &mut out);
        for c in ["flex", "items-center", "bg-[url('/a.png')]", "w-[calc(100%-2rem)]", "p-4", "md:p-8"] {
            assert!(out.contains(c), "{c} in {out:?}");
        }
    }
}
