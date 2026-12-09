//! The page's style sheets: the CSS files a composition imports, in the
//! order it imports them, with Tailwind run over those that use it.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::{npm, tailwind, Script};
use crate::dom::sheet::{Env, Sheet, Styles};

thread_local! {
    /// A sheet on the network that couldn't be downloaded: the styles fail
    /// rather than leave it out.
    static FAILED: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The file a CSS `@import` names, from a sheet in `dir`: a sheet on the
/// network (Google Fonts' CSS) is downloaded.
fn css_import(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.starts_with("http://") || name.starts_with("https://") || name.starts_with("//") {
        let url = if let Some(r) = name.strip_prefix("//") { format!("https://{r}") } else { name.to_string() };
        return match crate::fetch::get(&url) {
            Ok(p) => Some(p),
            Err(e) => {
                FAILED.with(|f| f.borrow_mut().get_or_insert(format!("@import {url}: {e}")).clone());
                None
            }
        };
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

/// `css` with each relative `url()` made absolute from `dir`, as a bundler
/// resolves them from the sheet's own folder.
pub(crate) fn absolute_urls(css: &str, dir: &Path) -> String {
    let mut out = String::with_capacity(css.len());
    let mut rest = css;
    while let Some(i) = rest.find("url(") {
        out.push_str(&rest[..i + 4]);
        rest = &rest[i + 4..];
        let close = rest.find(')').unwrap_or(rest.len());
        let raw = rest[..close].trim();
        let quote = raw.chars().next().filter(|c| *c == '"' || *c == '\'');
        let url = raw.trim_matches(|c| c == '"' || c == '\'');
        let relative = !url.is_empty()
            && !url.starts_with('/')
            && !url.starts_with('#')
            && !url.contains(':')
            && !url.starts_with("//");
        if relative {
            let path = dir.join(url.split(['?', '#']).next().unwrap_or(url));
            let q = quote.map(String::from).unwrap_or_else(|| "\"".into());
            out.push_str(&format!("{q}{}{q}", path.to_string_lossy()));
        } else {
            out.push_str(&rest[..close]);
        }
        rest = &rest[close..];
    }
    out.push_str(rest);
    out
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
            let import = |name: &str| {
                let path = css_import(&dir, name)?;
                let text = std::fs::read_to_string(&path).ok()?;
                // A downloaded sheet's URLs are its server's; a file's are
                // next to it.
                let remote = name.starts_with("http") || name.starts_with("//");
                Some(if remote { text } else { absolute_urls(&text, path.parent().unwrap_or(Path::new("/"))) })
            };
            FAILED.with(|f| f.borrow_mut().take());
            let sheet = Sheet::parse(&absolute_urls(&css, &dir), env, &import);
            if let Some(e) = FAILED.with(|f| f.borrow_mut().take()) {
                return Err(format!("{}: {e}", file.display()));
            }
            sheets.push(Arc::new(sheet));
        }
        let styles = Styles::new(sheets);
        self.styles.lock().unwrap().insert(key, styles.clone());
        Ok(styles)
    }
}
