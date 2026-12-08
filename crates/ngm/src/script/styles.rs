//! The page's style sheets: the CSS files a composition imports, in the
//! order it imports them, with Tailwind run over those that use it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{npm, tailwind, Script};
use crate::dom::sheet::{Env, Sheet, Styles};

/// The file a CSS `@import` names, from a sheet in `dir`.
fn css_import(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.starts_with("http://") || name.starts_with("https://") || name.starts_with("//") {
        return None;
    }
    let local = dir.join(name);
    if local.is_file() {
        return Some(local);
    }
    if name.starts_with('.') || name.starts_with('/') {
        return None;
    }
    npm::resolve(dir, name, npm::Kind::Style).ok().filter(|p| p.extension().is_some_and(|e| e == "css"))
}

impl Script {
    /// The style sheets of `files` for a video of `viewport`'s size.
    pub fn styles(&self, files: &[PathBuf], viewport: (f32, f32)) -> Result<Styles, String> {
        let key = (files.to_vec(), viewport.0 as u32, viewport.1 as u32);
        if let Some(s) = self.styles.lock().unwrap().get(&key) {
            return Ok(s.clone());
        }
        let env = Env { viewport };
        let mut sheets = Vec::new();
        for file in files {
            let text = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
            let css = match tailwind::version(file, &text) {
                Some(4) => tailwind::v4(file, &text, &tailwind::candidates(&self.own_files()))?,
                Some(_) => tailwind::v3(&self.project, file)?,
                None => text,
            };
            let dir = file.parent().unwrap_or(Path::new("/")).to_path_buf();
            let import = |name: &str| css_import(&dir, name).and_then(|p| std::fs::read_to_string(p).ok());
            sheets.push(Arc::new(Sheet::parse(&css, env, &import)));
        }
        let styles = Styles::new(sheets);
        self.styles.lock().unwrap().insert(key, styles.clone());
        Ok(styles)
    }
}
