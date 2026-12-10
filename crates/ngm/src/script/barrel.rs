//! Named imports from a package's index of re-exports load only the
//! modules they name, as bundlers do for a package that says it has no
//! side effects. `import { Check } from "lucide-react"` loaded all of
//! lucide's 3,700 modules, in every instance (the metadata's and each
//! drawing thread's): 0.6 s before the first frame. Now it is a module
//! that re-exports `Check` from the file the index has it from.
//!
//! Only a package whose package.json says `"sideEffects": false`, an ES
//! module, imported by name from the project's own code (what oxc
//! compiles), every name found in the index as a re-export: `export {
//! default as Check } from "./icons/check.js"`, `export * as icons from`,
//! or an import it exports again. Anything else imports the index as
//! written.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

use oxc::allocator::Allocator;
use oxc::ast::ast::{ImportDeclarationSpecifier, ModuleExportName, Program, Statement};
use oxc::parser::Parser;
use oxc::span::SourceType;

use super::npm;

/// What an import from "ngm-barrel:<index>?<name>,<name>" gets.
pub const PREFIX: &str = "ngm-barrel:";

/// Where an index's export comes from: a module's export, or the whole
/// module as a namespace.
#[derive(Clone)]
enum Source {
    Name(String),
    Namespace,
}

/// An index's re-exports: each name it exports, from which module (as
/// the index names it: resolved only for the names imported, as lucide's
/// names 3,700 files, and finding each took 0.1 s).
type Index = HashMap<String, (String, Source)>;

fn is_identifier(name: &str) -> bool {
    name.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '$') && name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '$')
}

/// The re-exports of the module `file`, if it is an index: an ES module
/// in a package without side effects. Read once a file.
fn index(file: &Path) -> Option<Arc<Index>> {
    static READ: OnceLock<Mutex<HashMap<PathBuf, Option<Arc<Index>>>>> = OnceLock::new();
    let read = READ.get_or_init(Default::default);
    if let Some(i) = read.lock().unwrap().get(file) {
        return i.clone();
    }
    let i = read_index(file).map(Arc::new);
    read.lock().unwrap().insert(file.to_path_buf(), i.clone());
    i
}

fn read_index(file: &Path) -> Option<Index> {
    if !npm::side_effect_free(file) {
        return None;
    }
    let source = std::fs::read_to_string(file).ok()?;
    if npm::is_commonjs(file, &source) {
        return None;
    }
    let allocator = Allocator::default();
    let parsed = Parser::new(&allocator, &source, SourceType::mjs()).parse();
    if !parsed.diagnostics.errors().next().is_none() {
        return None;
    }
    let spec = |s: &oxc::str::JSStr| s.as_str().map(str::to_string);
    let mut out = Index::new();
    let mut imported: HashMap<String, (String, Source)> = HashMap::new();
    let mut local_exports: Vec<(String, String)> = Vec::new();
    for stmt in &parsed.program.body {
        match stmt {
            Statement::ExportFromDeclaration(d) if !d.export_kind.is_type() && d.with_clause.is_none() => {
                let Some(from) = spec(&d.source.value) else { continue };
                for s in &d.specifiers {
                    if !s.export_kind.is_type() {
                        out.insert(s.exported.name().to_string(), (from.clone(), Source::Name(s.local.name().to_string())));
                    }
                }
            }
            Statement::ExportAllDeclaration(d) if !d.export_kind.is_type() && d.with_clause.is_none() => {
                if let (Some(name), Some(from)) = (&d.exported, spec(&d.source.value)) {
                    out.insert(name.name().to_string(), (from, Source::Namespace));
                }
            }
            Statement::ImportDeclaration(d) if !d.import_kind.is_type() && d.with_clause.is_none() && d.phase.is_none() => {
                let Some(from) = spec(&d.source.value) else { continue };
                for s in d.specifiers.iter().flatten() {
                    match s {
                        ImportDeclarationSpecifier::ImportSpecifier(s) if !s.import_kind.is_type() => {
                            imported.insert(s.local.name.to_string(), (from.clone(), Source::Name(s.imported.name().to_string())));
                        }
                        ImportDeclarationSpecifier::ImportDefaultSpecifier(s) => {
                            imported.insert(s.local.name.to_string(), (from.clone(), Source::Name("default".to_string())));
                        }
                        ImportDeclarationSpecifier::ImportNamespaceSpecifier(s) => {
                            imported.insert(s.local.name.to_string(), (from.clone(), Source::Namespace));
                        }
                        _ => {}
                    }
                }
            }
            Statement::ExportNamedDeclaration(d) if !d.export_kind.is_type() => {
                for s in &d.specifiers {
                    if let ModuleExportName::IdentifierReference(local) = &s.local {
                        if !s.export_kind.is_type() {
                            local_exports.push((local.name.to_string(), s.exported.name().to_string()));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    // An import exported again is that import's module's export, unless
    // the index declares the name again itself (then it isn't kept).
    for (local, exported) in local_exports {
        if let Some(from) = imported.get(&local) {
            out.insert(exported, from.clone());
        }
    }
    out.retain(|name, (_, source)| {
        is_identifier(name)
            && match source {
                Source::Namespace => true,
                Source::Name(n) => is_identifier(n),
            }
    });
    (!out.is_empty()).then_some(out)
}

/// The file the index `file` names as `spec`, if it is one.
fn resolved(file: &str, spec: &str) -> Option<String> {
    super::resolve_name(file, spec, npm::Kind::Import).ok().filter(|f| f.starts_with('/'))
}

/// Points each import in `program` (the file `path`, compiled) of names
/// from an index at a module of only those names.
pub fn narrow<'a>(path: &Path, allocator: &'a Allocator, program: &mut Program<'a>) {
    let base = path.to_string_lossy();
    for stmt in program.body.iter_mut() {
        let Statement::ImportDeclaration(d) = stmt else { continue };
        let Some(spec) = d.source.value.as_str() else { continue };
        if d.import_kind.is_type() || d.with_clause.is_some() || d.phase.is_some() || spec.starts_with('.') || spec.starts_with('/') {
            continue;
        }
        let Some(specifiers) = &d.specifiers else { continue };
        let mut names: Vec<String> = Vec::new();
        let mut named = !specifiers.is_empty();
        for s in specifiers {
            match s {
                ImportDeclarationSpecifier::ImportSpecifier(s) if !s.import_kind.is_type() => names.push(s.imported.name().to_string()),
                _ => named = false,
            }
        }
        if !named {
            continue;
        }
        let Ok(file) = super::resolve_name(&base, spec, npm::Kind::Import) else { continue };
        if !file.starts_with('/') || !file.contains("/node_modules/") {
            continue;
        }
        let Some(index) = index(Path::new(&file)) else { continue };
        if !names.iter().all(|n| index.get(n).is_some_and(|(spec, _)| resolved(&file, spec).is_some())) {
            continue;
        }
        names.sort();
        names.dedup();
        let narrowed = format!("{PREFIX}{file}?{}", names.join(","));
        d.source.value = oxc::str::JSStr::from(allocator.alloc_str(&narrowed));
        d.source.raw = None;
    }
}

/// The module `name` ("ngm-barrel:<index>?<names>") stands for.
pub fn module(name: &str) -> Result<String, String> {
    let rest = name.strip_prefix(PREFIX).ok_or("not an index's names")?;
    let (file, names) = rest.rsplit_once('?').ok_or("not an index's names")?;
    let index = index(Path::new(file)).ok_or_else(|| format!("{file}: no longer an index of re-exports"))?;
    let mut out = String::new();
    for name in names.split(',') {
        let (spec, source) = index.get(name).ok_or_else(|| format!("{file}: exports no {name}"))?;
        let from = resolved(file, spec).ok_or_else(|| format!("{file}: {spec} is no longer there"))?;
        let from = serde_json::to_string(&from).unwrap();
        match source {
            Source::Name(n) => out += &format!("export {{ {n} as {name} }} from {from};\n"),
            Source::Namespace => out += &format!("export * as {name} from {from};\n"),
        }
    }
    Ok(out)
}
