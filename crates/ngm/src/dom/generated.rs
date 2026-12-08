//! Generated content: the boxes `::before` and `::after` add to an
//! element when they are given `content`, the quotation marks in them
//! (`<q>`'s too), and the elements `::first-line` and `::first-letter`
//! rules style (which ngm can't draw yet).
//!
//! Before the page is laid out, each element's pseudo-elements are
//! cascaded and those with `content` made into elements of their own
//! (tag `::before` or `::after`, see `Pseudo`), which the builder puts
//! first and last among the element's children. Whether one is a box is
//! known only from its computed style (`content: none`, `display:
//! none`), so that is left to the builder.

use std::collections::HashMap;

use serde_json::{Map, Value};

use super::select::{self, PseudoElement, Tree};
use super::sheet::Styles;
use super::{DomNode, Element};

/// What a `::before` or `::after` element is made of.
#[derive(Debug, Clone)]
pub struct Pseudo {
    /// Its declarations, cascaded (weakest first).
    pub decls: Vec<(String, String)>,
    /// The element it belongs to, in the selector tree (for `attr()`).
    pub origin: usize,
    /// That element, as errors name it.
    pub of: String,
    /// The nesting depth of each quotation mark its `content` gives, in
    /// order (None: one that draws nothing, such as a `close-quote` with
    /// none open); None if they couldn't be counted beforehand.
    pub quotes: Option<Vec<Option<usize>>>,
}

#[derive(Default)]
pub struct Generated {
    /// For each element with one, its `::before` and `::after`.
    pub boxes: HashMap<*const Element, [Option<Element>; 2]>,
    /// The page's body's.
    pub body: [Option<Element>; 2],
    /// Elements a `::first-line` or `::first-letter` rule styles, and which.
    pub firsts: HashMap<*const Element, &'static str>,
}

/// Elements Chromium gives no `::before` or `::after` box: pictures,
/// other pages, form controls, line breaks.
const NO_BOXES: &[&str] = &["img", "svg", "video", "canvas", "iframe", "br", "wbr", "input", "select", "textarea", "audio", "embed", "object"];

/// The pseudo-elements of the page's elements, cascaded, in document order.
pub fn generate(dom: &[DomNode], tree: &Tree, styles: &Styles, describe: fn(&Element) -> String) -> Result<Generated, String> {
    use PseudoElement::*;
    let mut w = Walk {
        tree,
        styles,
        want: [styles.styles_pseudo(Before), styles.styles_pseudo(After)],
        firsts: [styles.styles_pseudo(FirstLine), styles.styles_pseudo(FirstLetter)],
        depth: 0,
        describe,
        out: Generated::default(),
    };
    for pe in [Before, After] {
        if w.want[pe as usize] && content(&styles.cascade_pseudo(tree, select::HTML, pe)).is_some() {
            return Err(format!("ngm can't draw `::{}` on <html> yet", name(pe)));
        }
    }
    w.out.body[0] = w.make(select::BODY, "<body>", Before, false, None)?;
    w.walk(dom, None)?;
    w.out.body[1] = w.make(select::BODY, "<body>", After, false, None)?;
    Ok(w.out)
}

fn name(pe: PseudoElement) -> &'static str {
    match pe {
        PseudoElement::Before => "before",
        PseudoElement::After => "after",
        PseudoElement::FirstLine => "first-line",
        PseudoElement::FirstLetter => "first-letter",
        PseudoElement::Marker => "marker",
    }
}

/// The `content` the declarations give (the last one Chromium takes).
fn content(decls: &[(String, String)]) -> Option<&str> {
    decls.iter().rev().find(|(k, v)| k == "content" && super::support::valid(k, v) != Some(false)).map(|(_, v)| v.as_str())
}

struct Walk<'t, 'd> {
    tree: &'t Tree<'d>,
    styles: &'t Styles,
    /// Whether any rule gives `::before` / `::after` content.
    want: [bool; 2],
    firsts: [bool; 2],
    /// How many quotations are open.
    depth: usize,
    describe: fn(&Element) -> String,
    out: Generated,
}

impl Walk<'_, '_> {
    fn walk(&mut self, nodes: &[DomNode], lang: Option<&str>) -> Result<(), String> {
        for n in nodes {
            let DomNode::Element(el) = n else { continue };
            let Some(node) = self.tree.of(el) else { continue };
            let tag = el.t.to_ascii_lowercase();
            // What is inside an <svg> is SVG's.
            if tag == "svg" {
                continue;
            }
            let lang = match el.a.get("lang") {
                Some(Value::String(l)) => Some(l.as_str()),
                _ => lang,
            };
            for (k, pe) in [PseudoElement::FirstLine, PseudoElement::FirstLetter].into_iter().enumerate() {
                if self.firsts[k] && !self.styles.cascade_pseudo(self.tree, node, pe).is_empty() {
                    self.out.firsts.insert(el as *const Element, ["::first-line", "::first-letter"][k]);
                }
            }
            let boxes = !NO_BOXES.contains(&tag.as_str());
            let q = tag == "q";
            let of = (self.describe)(el);
            let before = if boxes { self.make(node, &of, PseudoElement::Before, q, lang)? } else { None };
            self.walk(&el.c, lang)?;
            let after = if boxes { self.make(node, &of, PseudoElement::After, q, lang)? } else { None };
            if before.is_some() || after.is_some() {
                self.out.boxes.insert(el as *const Element, [before, after]);
            }
        }
        Ok(())
    }

    /// Pseudo-element `pe` of `node`, if it is given content; `q`: of a
    /// `<q>`, which the browser's sheet quotes.
    fn make(&mut self, node: usize, of: &str, pe: PseudoElement, q: bool, lang: Option<&str>) -> Result<Option<Element>, String> {
        let mut decls = Vec::new();
        if q {
            decls.push(("content".to_string(), if pe == PseudoElement::Before { "open-quote" } else { "close-quote" }.to_string()));
        }
        if self.want[pe as usize] {
            decls.extend(self.styles.cascade_pseudo(self.tree, node, pe));
        }
        let Some(value) = content(&decls) else { return Ok(None) };
        // Its quotation marks, counted in document order; through var(),
        // only once the style is computed, too late to count.
        let quotes = if value.contains("var(") {
            None
        } else {
            let mut list = Vec::new();
            for part in parts(value) {
                let Part::Quote(open, drawn) = part else { continue };
                match (open, drawn) {
                    (true, true) => {
                        list.push(Some(self.depth));
                        self.depth += 1;
                    }
                    (false, true) if self.depth > 0 => {
                        self.depth -= 1;
                        list.push(Some(self.depth));
                    }
                    (false, true) => list.push(None),
                    (true, false) => {
                        self.depth += 1;
                        list.push(None);
                    }
                    (false, false) => {
                        self.depth = self.depth.saturating_sub(1);
                        list.push(None);
                    }
                }
            }
            if let Some(l) = lang.filter(|l| !list.is_empty() && !l.to_ascii_lowercase().starts_with("en")) {
                return Err(format!("ngm can't do quotation marks for lang=\"{l}\" yet; give `quotes`, on {of}"));
            }
            Some(list)
        };
        let pseudo = Pseudo { decls, origin: node, of: of.to_string(), quotes };
        Ok(Some(Element { t: format!("::{}", name(pe)), s: Map::new(), a: Map::new(), c: Vec::new(), v: None, pseudo: Some(Box::new(pseudo)) }))
    }
}

/// A piece of a `content` value.
#[derive(Debug, PartialEq)]
enum Part {
    Text(String),
    /// `attr(name)`, with what stands in when there is no such attribute.
    Attr(String, Option<String>),
    /// open-quote (true) or close-quote; whether it draws a mark (`no-`
    /// ones don't).
    Quote(bool, bool),
    /// Anything else, as written.
    Other(String),
}

/// The pieces of `content` (up to the alternative text after a `/`).
fn parts(v: &str) -> Vec<Part> {
    let s: Vec<char> = v.chars().collect();
    let mut at = 0;
    let mut out = Vec::new();
    while at < s.len() {
        let c = s[at];
        if c.is_whitespace() {
            at += 1;
        } else if c == '"' || c == '\'' {
            let (text, end) = string(&s, at);
            out.push(Part::Text(text));
            at = end;
        } else if c == '/' {
            break;
        } else {
            let start = at;
            while at < s.len() && !s[at].is_whitespace() && !matches!(s[at], '(' | '"' | '\'' | '/') {
                at += 1;
            }
            let word: String = s[start..at].iter().collect::<String>().to_ascii_lowercase();
            if at < s.len() && s[at] == '(' {
                // Its arguments, up to the matching `)` (or the end, which
                // closes it).
                let open = at;
                let mut close = s.len();
                let mut depth = 0;
                while at < s.len() {
                    match s[at] {
                        '(' => depth += 1,
                        ')' => {
                            depth -= 1;
                            if depth == 0 {
                                close = at;
                                at += 1;
                                break;
                            }
                        }
                        '"' | '\'' => {
                            at = string(&s, at).1;
                            continue;
                        }
                        _ => {}
                    }
                    at += 1;
                }
                let args: String = s[open + 1..close].iter().collect();
                out.push(match word.as_str() {
                    "attr" => attr(&args).unwrap_or_else(|| Part::Other(format!("attr({args})"))),
                    _ => Part::Other(format!("{word}({args})")),
                });
            } else {
                out.push(match word.as_str() {
                    "open-quote" => Part::Quote(true, true),
                    "close-quote" => Part::Quote(false, true),
                    "no-open-quote" => Part::Quote(true, false),
                    "no-close-quote" => Part::Quote(false, false),
                    _ => Part::Other(word),
                });
            }
        }
    }
    out
}

/// `attr(name)` or `attr(name, "fallback")`.
fn attr(args: &str) -> Option<Part> {
    let (name, rest) = match args.find(',') {
        Some(i) => (args[..i].trim(), Some(args[i + 1..].trim())),
        None => (args.trim(), None),
    };
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '-' || c == '_') {
        return None;
    }
    let fallback = match rest {
        None => None,
        Some(r) => match parts(r).as_slice() {
            [Part::Text(t)] => Some(t.clone()),
            _ => return None,
        },
    };
    Some(Part::Attr(name.to_ascii_lowercase(), fallback))
}

/// The text of a value that is only strings (`"→ "`); None otherwise.
pub fn only_strings(v: &str) -> Option<String> {
    let v = v.trim();
    if !v.starts_with(['"', '\'']) {
        return None;
    }
    let mut out = String::new();
    for part in parts(v) {
        match part {
            Part::Text(t) => out.push_str(&t),
            _ => return None,
        }
    }
    Some(out)
}

/// The CSS string starting at `s[at]` (a quote), escapes read; and where
/// it ends.
fn string(s: &[char], at: usize) -> (String, usize) {
    let q = s[at];
    let mut i = at + 1;
    let mut out = String::new();
    while i < s.len() {
        let c = s[i];
        if c == q {
            return (out, i + 1);
        }
        if c == '\\' {
            i += 1;
            let Some(&n) = s.get(i) else { break };
            if n == '\n' {
                i += 1;
                continue;
            }
            if n.is_ascii_hexdigit() {
                let mut hex = String::new();
                while hex.len() < 6 && s.get(i).is_some_and(char::is_ascii_hexdigit) {
                    hex.push(s[i]);
                    i += 1;
                }
                let code = u32::from_str_radix(&hex, 16).unwrap_or(0xfffd);
                out.push(if code == 0 { '\u{fffd}' } else { char::from_u32(code).unwrap_or('\u{fffd}') });
                // One white space ends the escape.
                if s.get(i).is_some_and(|c| c.is_whitespace()) {
                    i += 1;
                }
                continue;
            }
            out.push(n);
            i += 1;
            continue;
        }
        out.push(c);
        i += 1;
    }
    (out, i)
}

/// The text a `::before` or `::after` holds, from its computed `content`
/// and `quotes`; None if it is no box (`none`, `normal`).
pub fn text(content: &str, quotes: Option<&str>, p: &Pseudo, tree: &Tree) -> Result<Option<String>, String> {
    let v = content.trim();
    if v.eq_ignore_ascii_case("none") || v.eq_ignore_ascii_case("normal") {
        return Ok(None);
    }
    let marks = quote_pairs(quotes.unwrap_or("auto"))?;
    let mut depths = p.quotes.as_ref().map(|q| q.iter());
    let mut out = String::new();
    for part in parts(v) {
        match part {
            Part::Text(t) => out.push_str(&t),
            Part::Attr(name, fallback) => {
                if let Some(t) = tree.attr(p.origin, &name).or(fallback) {
                    out.push_str(&t);
                }
            }
            Part::Quote(open, _) => {
                let Some(depth) = depths.as_mut().and_then(|d| d.next()) else {
                    return Err(format!("ngm can't count quotation marks given through var() yet (`content: {v}`)"));
                };
                if let (Some(d), Some(last)) = (depth, marks.last()) {
                    let pair = marks.get(*d).unwrap_or(last);
                    out.push_str(if open { &pair.0 } else { &pair.1 });
                }
            }
            Part::Other(x) => {
                let why = if x.starts_with("counter") {
                    "counters"
                } else if ["url(", "image", "gradient(", "cross-fade("].iter().any(|k| x.contains(k)) {
                    "pictures"
                } else {
                    "this"
                };
                return Err(format!("ngm can't draw {why} in `content` yet (`content: {v}`)"));
            }
        }
    }
    Ok(Some(out))
}

/// The pairs of quotation marks `quotes` gives, outermost first.
fn quote_pairs(v: &str) -> Result<Vec<(String, String)>, String> {
    let v = v.trim();
    match v.to_ascii_lowercase().as_str() {
        // English, as Chromium has it for a page with no language.
        "auto" | "initial" | "unset" | "inherit" | "revert" | "revert-layer" => {
            Ok(vec![("\u{201c}".into(), "\u{201d}".into()), ("\u{2018}".into(), "\u{2019}".into())])
        }
        "none" => Ok(Vec::new()),
        _ => {
            let s: Vec<char> = v.chars().collect();
            let mut list = Vec::new();
            let mut at = 0;
            while at < s.len() {
                if s[at].is_whitespace() {
                    at += 1;
                    continue;
                }
                if !matches!(s[at], '"' | '\'') {
                    return Err(format!("ngm can't do `quotes: {v}` yet"));
                }
                let (t, end) = string(&s, at);
                list.push(t);
                at = end;
            }
            if list.is_empty() || list.len() % 2 != 0 {
                return Err(format!("ngm can't do `quotes: {v}` yet"));
            }
            Ok(list.chunks(2).map(|p| (p[0].clone(), p[1].clone())).collect())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_parts() {
        assert_eq!(parts(r#""a" attr(data-x) "\201C x\"y""#), [Part::Text("a".into()), Part::Attr("data-x".into(), None), Part::Text("\u{201c}x\"y".into())]);
        assert_eq!(parts(r#"open-quote "x" no-close-quote / "alt""#), [Part::Quote(true, true), Part::Text("x".into()), Part::Quote(false, false)]);
        assert_eq!(parts(r#"attr(title, "none")"#), [Part::Attr("title".into(), Some("none".into()))]);
        assert_eq!(parts("counter(step) '.'"), [Part::Other("counter(step)".into()), Part::Text(".".into())]);
        assert_eq!(parts(r#""\A""#), [Part::Text("\n".into())]);
        assert_eq!(quote_pairs(r#""«" "»" '‹' '›'"#).unwrap()[1], ("‹".to_string(), "›".to_string()));
    }
}
