//! Style sheets: read (nesting, @media, @supports, @layer, @property,
//! @import), and cascaded onto a frame's elements the way Chromium does:
//! origin and importance, layers, specificity, then order.

use std::collections::HashMap;
use std::sync::Arc;

use super::css::{self, Units};
use super::select::{self, Complex, Key, PseudoElement, Tree};

/// One declaration, with the property named as React's style objects name
/// it (`backgroundColor`, `--custom`).
#[derive(Clone, Debug)]
pub struct Decl {
    pub name: String,
    pub value: String,
    pub important: bool,
}

/// A selector of a rule, with the rule's declarations.
struct Rule {
    selector: Complex,
    /// The pseudo-element it styles, if any.
    pseudo: Option<PseudoElement>,
    specificity: u32,
    /// Index into the sheet's layer names; None outside any layer.
    layer: Option<u32>,
    order: u32,
    decls: Arc<[Decl]>,
}

/// What `@property` says about a custom property.
#[derive(Clone, Debug, PartialEq)]
pub struct Registered {
    pub inherits: bool,
    pub initial: Option<String>,
}

/// What a sheet is read against: the viewport, for @media.
#[derive(Clone, Copy)]
pub struct Env {
    pub viewport: (f32, f32),
}

#[derive(Default)]
pub struct Sheet {
    rules: Vec<Rule>,
    layers: Vec<String>,
    by_id: HashMap<String, Vec<u32>>,
    by_class: HashMap<String, Vec<u32>>,
    by_tag: HashMap<String, Vec<u32>>,
    others: Vec<u32>,
    pub properties: Vec<(String, Registered)>,
    /// The declarations of each @font-face.
    pub font_faces: Vec<Vec<Decl>>,
    /// The @keyframes rules, by name, in order: the last of a name is
    /// the one that counts.
    pub keyframes: Vec<(String, Arc<super::animate::Keyframes>)>,
    /// The names `@counter-style` rules define.
    pub counter_styles: Vec<String>,
    /// Which pseudo-elements its rules style (for `::before` and
    /// `::after`, only those giving `content`: without it there is no box).
    pseudo: [bool; 5],
    /// Whether a declaration of its names counters (`counter-reset`,
    /// `counter()` in `content` or a variable): only then are they
    /// counted (`generated`).
    counters: bool,
}

/// Where `@import`ed sheets come from: their text, by the name written.
pub type Import<'a> = &'a dyn Fn(&str) -> Option<String>;

impl Sheet {
    pub fn parse(text: &str, env: Env, import: Import) -> Sheet {
        let mut sheet = Sheet::default();
        let mut reader = Reader { sheet: &mut sheet, env, import, order: 0, depth: 0, anonymous: 0 };
        reader.rules(&strip_comments(text), None, None);
        sheet.index();
        sheet
    }

    fn index(&mut self) {
        for (i, r) in self.rules.iter().enumerate() {
            let i = i as u32;
            match r.selector.key() {
                Some(Key::Id(id)) => self.by_id.entry(id).or_default().push(i),
                Some(Key::Class(c)) => self.by_class.entry(c).or_default().push(i),
                Some(Key::Tag(t)) => self.by_tag.entry(t).or_default().push(i),
                None => self.others.push(i),
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.rules.is_empty() && self.properties.is_empty() && self.keyframes.is_empty()
    }
}

fn strip_comments(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars().peekable();
    let mut quote: Option<char> = None;
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                out.push(c);
                if c == '\\' {
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                } else if c == q {
                    quote = None;
                }
            }
            None => {
                if c == '/' && chars.peek() == Some(&'*') {
                    chars.next();
                    let mut last = ' ';
                    for n in chars.by_ref() {
                        if last == '*' && n == '/' {
                            break;
                        }
                        last = n;
                    }
                    out.push(' ');
                    continue;
                }
                if c == '"' || c == '\'' {
                    quote = Some(c);
                } else if c == '\\' {
                    out.push(c);
                    if let Some(n) = chars.next() {
                        out.push(n);
                    }
                    continue;
                }
                out.push(c);
            }
        }
    }
    out
}

/// A piece of a block: a declaration (or at-rule statement) ended by `;`,
/// or something with a block of its own.
enum Piece<'a> {
    Statement(&'a str),
    Block(&'a str, &'a str),
}

/// Splits a block's text into its pieces, minding strings, escapes and
/// brackets.
fn pieces(s: &str) -> Vec<Piece<'_>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let (mut i, mut start, mut parens) = (0, 0, 0i32);
    while i < b.len() {
        match b[i] {
            b'\\' => i += 1,
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    if b[i] == b'\\' {
                        i += 1;
                    }
                    i += 1;
                }
            }
            b'(' | b'[' => parens += 1,
            b')' | b']' => parens -= 1,
            b';' if parens <= 0 => {
                if !s[start..i].trim().is_empty() {
                    out.push(Piece::Statement(s[start..i].trim()));
                }
                start = i + 1;
            }
            b'{' if parens <= 0 => {
                // The matching brace.
                let open = i;
                let mut depth = 1;
                i += 1;
                while i < b.len() && depth > 0 {
                    match b[i] {
                        b'\\' => i += 1,
                        q @ (b'"' | b'\'') => {
                            i += 1;
                            while i < b.len() && b[i] != q {
                                if b[i] == b'\\' {
                                    i += 1;
                                }
                                i += 1;
                            }
                        }
                        b'{' => depth += 1,
                        b'}' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
                let close = if depth == 0 { i - 1 } else { b.len() };
                out.push(Piece::Block(s[start..open].trim(), &s[open + 1..close.max(open + 1)]));
                start = i;
                continue;
            }
            b'}' => {
                // A stray brace: what came before it ends.
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < s.len() && !s[start..].trim().is_empty() {
        out.push(Piece::Statement(s[start..].trim()));
    }
    out
}

/// `background-color` as `backgroundColor`; custom properties as they are.
pub fn property_name(name: &str) -> String {
    let name = name.trim();
    if name.starts_with("--") {
        return name.to_string();
    }
    let lower = name.to_ascii_lowercase();
    let mut out = String::with_capacity(lower.len());
    let mut upper = false;
    for (i, c) in lower.chars().enumerate() {
        if c == '-' {
            // A vendor prefix's leading dash starts nothing.
            upper = i > 0;
            continue;
        }
        if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

fn declaration(s: &str) -> Option<Decl> {
    let colon = s.find(':')?;
    let name = s[..colon].trim();
    if name.is_empty() || name.contains(|c: char| c.is_whitespace()) {
        return None;
    }
    let mut value = s[colon + 1..].trim();
    let mut important = false;
    if let Some(i) = value.rfind('!') {
        if value[i + 1..].trim().eq_ignore_ascii_case("important") {
            important = true;
            value = value[..i].trim_end();
        }
    }
    let custom = name.starts_with("--");
    Some(Decl { name: property_name(name), value: if custom { value.to_string() } else { collapse(value) }, important })
}

/// The body of a `@keyframes` rule: each keyframe at each of its
/// offsets, with its declarations (not important ones, which a keyframe
/// ignores) and its `animation-timing-function`. A keyframe whose
/// selector isn't read is dropped, as CSS has it.
fn keyframes(body: &str) -> super::animate::Keyframes {
    let mut frames = Vec::new();
    for piece in pieces(body) {
        let Piece::Block(selector, inside) = piece else { continue };
        let offsets: Option<Vec<f64>> = selector
            .split(',')
            .map(|s| match s.trim().to_ascii_lowercase().as_str() {
                "from" => Some(0.0),
                "to" => Some(1.0),
                s => s.strip_suffix('%').and_then(|n| n.trim().parse::<f64>().ok()).filter(|p| (0.0..=100.0).contains(p)).map(|p| p / 100.0),
            })
            .collect();
        let Some(offsets) = offsets else { continue };
        let mut decls = Vec::new();
        let mut easing = None;
        for p in pieces(inside) {
            let Piece::Statement(st) = p else { continue };
            let Some(d) = declaration(st) else { continue };
            if d.important {
                continue;
            }
            match d.name.as_str() {
                "animationTimingFunction" | "webkitAnimationTimingFunction" => easing = Some(d.value),
                n if n.starts_with("animation") || n.starts_with("webkitAnimation") || n.starts_with("transition") => {}
                _ => decls.push((d.name, d.value)),
            }
        }
        for offset in offsets {
            frames.push(super::animate::Keyframe { offset, decls: decls.clone(), easing: easing.clone() });
        }
    }
    super::animate::Keyframes { frames }
}

/// Runs of white space as one space, except inside strings.
fn collapse(v: &str) -> String {
    let mut out = String::with_capacity(v.len());
    let mut quote: Option<char> = None;
    let mut escaped = false;
    let mut space = false;
    for c in v.chars() {
        if quote.is_none() && c.is_whitespace() {
            space = true;
            continue;
        }
        if space {
            out.push(' ');
            space = false;
        }
        out.push(c);
        match quote {
            _ if escaped => escaped = false,
            _ if c == '\\' => escaped = true,
            Some(q) if c == q => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ => {}
        }
    }
    out
}

struct Reader<'s, 'i> {
    sheet: &'s mut Sheet,
    env: Env,
    import: Import<'i>,
    order: u32,
    depth: u32,
    anonymous: u32,
}

impl Reader<'_, '_> {
    fn layer_id(&mut self, name: &str) -> u32 {
        match self.sheet.layers.iter().position(|l| l == name) {
            Some(i) => i as u32,
            None => {
                self.sheet.layers.push(name.to_string());
                (self.sheet.layers.len() - 1) as u32
            }
        }
    }

    fn add(&mut self, selectors: &str, decls: Vec<Decl>, layer: Option<&str>) {
        if decls.is_empty() {
            return;
        }
        let Some(list) = select::parse_list(selectors) else { return };
        let layer = layer.map(|l| self.layer_id(l));
        let decls: Arc<[Decl]> = decls.into();
        if !self.sheet.counters {
            self.sheet.counters = decls.iter().any(|d| d.name.starts_with("counter") || d.value.to_ascii_lowercase().contains("counter"));
        }
        let order = self.order;
        self.order += 1;
        for selector in list {
            let specificity = selector.specificity();
            let pseudo = selector.pseudo_element();
            if let Some(pe) = pseudo
                && (!matches!(pe, PseudoElement::Before | PseudoElement::After) || decls.iter().any(|d| d.name == "content"))
            {
                self.sheet.pseudo[pe as usize] = true;
            }
            self.sheet.rules.push(Rule { selector, pseudo, specificity, layer, order, decls: decls.clone() });
        }
    }

    /// The pieces of a block: rules at the top level (`parent` None), or a
    /// style rule's declarations and nested rules.
    fn rules(&mut self, text: &str, parent: Option<&str>, layer: Option<&str>) {
        let mut decls = Vec::new();
        for piece in pieces(text) {
            match piece {
                Piece::Statement(s) if s.starts_with('@') => {
                    self.flush(parent, &mut decls, layer);
                    self.at_rule(s, None, parent, layer);
                }
                Piece::Statement(s) => {
                    if parent.is_some() {
                        decls.extend(declaration(s));
                    }
                }
                Piece::Block(prelude, body) if prelude.starts_with('@') => {
                    self.flush(parent, &mut decls, layer);
                    self.at_rule(prelude, Some(body), parent, layer);
                }
                Piece::Block(prelude, body) => {
                    self.flush(parent, &mut decls, layer);
                    let selectors = match parent {
                        Some(p) => nest(prelude, p),
                        None => prelude.to_string(),
                    };
                    self.rules(body, Some(&selectors), layer);
                }
            }
        }
        self.flush(parent, &mut decls, layer);
    }

    fn flush(&mut self, parent: Option<&str>, decls: &mut Vec<Decl>, layer: Option<&str>) {
        if let Some(p) = parent {
            self.add(p, std::mem::take(decls), layer);
        }
    }

    fn at_rule(&mut self, prelude: &str, body: Option<&str>, parent: Option<&str>, layer: Option<&str>) {
        let name_end = prelude[1..].find(|c: char| c.is_whitespace() || c == '(' || c == '"' || c == '\'').map_or(prelude.len(), |i| i + 1);
        let name = prelude[1..name_end].to_ascii_lowercase();
        let rest = prelude[name_end..].trim();
        let within = |l: &str| match layer {
            Some(outer) => format!("{outer}.{l}"),
            None => l.to_string(),
        };
        match (name.as_str(), body) {
            ("media", Some(body)) => {
                if media(rest, self.env) {
                    self.rules(body, parent, layer);
                }
            }
            ("supports", Some(body)) => {
                if supports(rest) {
                    self.rules(body, parent, layer);
                }
            }
            ("layer", Some(body)) => {
                let name = if rest.is_empty() {
                    self.anonymous += 1;
                    format!("\u{0}anonymous{}", self.anonymous)
                } else {
                    rest.to_string()
                };
                let full = within(&name);
                self.layer_id(&full);
                self.rules(body, parent, Some(&full));
            }
            ("layer", None) => {
                for l in css::split(rest, ',') {
                    let full = within(l.trim());
                    self.layer_id(&full);
                }
            }
            ("property", Some(body)) => {
                let mut inherits = true;
                let mut initial = None;
                for p in pieces(body) {
                    if let Piece::Statement(s) = p {
                        if let Some(d) = declaration(s) {
                            match d.name.as_str() {
                                "inherits" => inherits = d.value.trim() != "false",
                                "initialValue" => initial = Some(d.value.clone()),
                                _ => {}
                            }
                        }
                    }
                }
                self.sheet.properties.push((rest.to_string(), Registered { inherits, initial }));
            }
            ("font-face", Some(body)) => {
                let decls = pieces(body).into_iter().filter_map(|p| if let Piece::Statement(s) = p { declaration(s) } else { None }).collect();
                self.sheet.font_faces.push(decls);
            }
            ("import", None) => self.import(rest, layer),
            ("counter-style", Some(_)) => self.sheet.counter_styles.push(rest.to_string()),
            ("keyframes" | "-webkit-keyframes", Some(body)) => {
                let name = rest.trim_matches(|c| c == '"' || c == '\'').to_string();
                self.sheet.keyframes.push((name, Arc::new(keyframes(body))));
            }
            // Bodies that apply to no element of a frame: containers
            // aren't queried.
            _ => {}
        }
    }

    fn import(&mut self, rest: &str, layer: Option<&str>) {
        if self.depth > 16 {
            return;
        }
        // url("x") or "x", then layer, supports() and media.
        let (target, after) = if let Some(r) = rest.strip_prefix("url(") {
            let close = r.find(')').unwrap_or(r.len());
            (r[..close].trim().trim_matches(|c| c == '"' || c == '\''), &r[(close + 1).min(r.len())..])
        } else {
            let q = rest.chars().next().unwrap_or('"');
            let r = &rest[1..];
            let close = r.find(q).unwrap_or(r.len());
            (&r[..close], &r[(close + 1).min(r.len())..])
        };
        let mut after = after.trim();
        let mut imported_layer: Option<String> = None;
        if after.starts_with("layer") {
            if let Some(r) = after.strip_prefix("layer(") {
                let close = r.find(')').unwrap_or(r.len());
                imported_layer = Some(r[..close].trim().to_string());
                after = r[(close + 1).min(r.len())..].trim();
            } else if after == "layer" || after.starts_with("layer ") {
                self.anonymous += 1;
                imported_layer = Some(format!("\u{0}anonymous{}", self.anonymous));
                after = after[5..].trim();
            }
        }
        if let Some(r) = after.strip_prefix("supports(") {
            let close = matching_paren(r);
            if !supports(&format!("({})", &r[..close])) {
                return;
            }
            after = r[(close + 1).min(r.len())..].trim();
        }
        if !after.is_empty() && !media(after, self.env) {
            return;
        }
        let Some(text) = (self.import)(target) else { return };
        let layer = match (layer, imported_layer) {
            (Some(outer), Some(l)) => Some(format!("{outer}.{l}")),
            (None, Some(l)) => Some(l),
            (outer, None) => outer.map(str::to_string),
        };
        if let Some(l) = &layer {
            self.layer_id(l);
        }
        self.depth += 1;
        self.rules(&strip_comments(&text), None, layer.as_deref());
        self.depth -= 1;
    }
}

/// Where the parenthesis that `s` is inside of closes.
fn matching_paren(s: &str) -> usize {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' if depth == 0 => return i,
            ')' => depth -= 1,
            _ => {}
        }
    }
    s.len()
}

/// A nested rule's selectors, with `&` (or an implied ancestor) made the
/// parent's.
fn nest(selectors: &str, parent: &str) -> String {
    let wrapped = format!(":is({parent})");
    css::split(selectors, ',')
        .into_iter()
        .map(|s| {
            let s = s.trim();
            if s.contains('&') {
                s.replace('&', &wrapped)
            } else {
                format!("{wrapped} {s}")
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------- conditions

/// Whether a media query list holds for a frame: a screen the size of the
/// video, in light mode, as headless Chromium reports it.
pub fn media(query: &str, env: Env) -> bool {
    let query = query.trim();
    if query.is_empty() {
        return true;
    }
    css::split(query, ',').into_iter().any(|q| media_query(q.trim(), env))
}

fn media_query(q: &str, env: Env) -> bool {
    let lower = q.to_ascii_lowercase();
    let mut words = lower.as_str();
    let mut negate = false;
    if let Some(r) = words.strip_prefix("not ") {
        negate = true;
        words = r.trim_start();
    } else if let Some(r) = words.strip_prefix("only ") {
        words = r.trim_start();
    }
    let result = if words.starts_with('(') {
        condition(words, &|f| media_feature(f, env))
    } else {
        let (kind, rest) = match words.find(char::is_whitespace) {
            Some(i) => (&words[..i], words[i..].trim()),
            None => (words, ""),
        };
        let kind_ok = matches!(kind, "all" | "screen");
        let rest_ok = match rest.strip_prefix("and") {
            Some(c) => condition(c.trim(), &|f| media_feature(f, env)),
            None => rest.is_empty(),
        };
        kind_ok && rest_ok
    };
    result != negate
}

/// A condition of @media or @supports: `not`, `and`, `or` and
/// parenthesized tests, each test judged by `test`.
fn condition(s: &str, test: &dyn Fn(&str) -> bool) -> bool {
    let s = s.trim();
    if let Some(r) = s.strip_prefix("not ").or_else(|| s.strip_prefix("not(").map(|_| &s[3..])) {
        return !condition(r, test);
    }
    // Top-level `and` / `or` between parenthesized parts.
    let mut parts = Vec::new();
    let mut ops = Vec::new();
    let mut depth = 0;
    let mut start = 0;
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'(' => depth += 1,
            b')' => depth -= 1,
            _ if depth == 0 => {
                let rest = &s[i..];
                for op in ["and", "or"] {
                    if rest.len() > op.len() && rest[..op.len()].eq_ignore_ascii_case(op) && (i == 0 || b[i - 1].is_ascii_whitespace() || b[i - 1] == b')') {
                        let after = rest.as_bytes()[op.len()];
                        if after.is_ascii_whitespace() || after == b'(' {
                            parts.push(&s[start..i]);
                            ops.push(op);
                            start = i + op.len();
                            i = start;
                            break;
                        }
                    }
                }
            }
            _ => {}
        }
        i += 1;
    }
    parts.push(&s[start..]);
    let single = |p: &str| -> bool {
        let p = p.trim();
        if let Some(inner) = p.strip_prefix('(').and_then(|r| r.strip_suffix(')')) {
            let inner = inner.trim();
            // A nested condition, or a test.
            if inner.starts_with('(') || inner.starts_with("not ") {
                return condition(inner, test);
            }
            return test(inner);
        }
        // Functions: selector(), font-tech(), font-format().
        test(p)
    };
    if parts.len() == 1 {
        return single(parts[0]);
    }
    if ops.iter().all(|o| *o == "and") {
        parts.iter().all(|p| single(p))
    } else {
        parts.iter().any(|p| single(p))
    }
}

fn media_feature(f: &str, env: Env) -> bool {
    let (w, h) = env.viewport;
    let units = Units { font_size: 16.0, root_font_size: 16.0, viewport: env.viewport };
    let value = |v: &str, name: &str| -> Option<f64> {
        let v = v.trim();
        match name {
            "aspect-ratio" => {
                let mut it = v.split('/');
                let a: f64 = it.next()?.trim().parse().ok()?;
                let b: f64 = it.next().map_or(Some(1.0), |b| b.trim().parse().ok())?;
                Some(a / b)
            }
            "resolution" => {
                let (n, unit) = v.split_at(v.find(|c: char| c.is_alphabetic()).unwrap_or(v.len()));
                let n: f64 = n.parse().ok()?;
                Some(match unit {
                    "dppx" | "x" => n,
                    "dpi" => n / 96.0,
                    "dpcm" => n * 2.54 / 96.0,
                    _ => return None,
                })
            }
            _ => css::length(v).and_then(|l| l.px(&units, 0.0)).map(f64::from).or_else(|| v.parse().ok()),
        }
    };
    let actual = |name: &str| -> Option<f64> {
        Some(match name {
            "width" | "device-width" => w as f64,
            "height" | "device-height" => h as f64,
            "aspect-ratio" | "device-aspect-ratio" => w as f64 / h as f64,
            "resolution" => 1.0,
            "color" => 8.0,
            "monochrome" | "grid" | "color-index" => 0.0,
            _ => return None,
        })
    };
    // Range syntax: `width >= 48rem`, `400px < width <= 700px`.
    if f.contains(['<', '>']) {
        let tokens: Vec<&str> = f.split(|c| c == '<' || c == '>' || c == '=').map(str::trim).filter(|t| !t.is_empty()).collect();
        let ops: Vec<&str> = {
            let mut out = Vec::new();
            let b = f.as_bytes();
            let mut i = 0;
            while i < b.len() {
                if b[i] == b'<' || b[i] == b'>' {
                    if i + 1 < b.len() && b[i + 1] == b'=' {
                        out.push(&f[i..i + 2]);
                        i += 1;
                    } else {
                        out.push(&f[i..i + 1]);
                    }
                }
                i += 1;
            }
            out
        };
        let cmp = |a: f64, op: &str, b: f64| match op {
            "<" => a < b,
            "<=" => a <= b,
            ">" => a > b,
            ">=" => a >= b,
            _ => false,
        };
        return match (tokens.as_slice(), ops.as_slice()) {
            ([a, b], [op]) => {
                if let Some(x) = actual(a) {
                    value(b, a).is_some_and(|v| cmp(x, op, v))
                } else if let Some(x) = actual(b) {
                    value(a, b).is_some_and(|v| cmp(v, op, x))
                } else {
                    false
                }
            }
            ([lo, name, hi], [op1, op2]) => actual(name).is_some_and(|x| {
                value(lo, name).is_some_and(|v| cmp(v, op1, x)) && value(hi, name).is_some_and(|v| cmp(x, op2, v))
            }),
            _ => false,
        };
    }
    let (name, v) = match f.find(':') {
        Some(i) => (f[..i].trim(), Some(f[i + 1..].trim())),
        None => (f.trim(), None),
    };
    let (prefix, base) = if let Some(b) = name.strip_prefix("min-") {
        ("min", b)
    } else if let Some(b) = name.strip_prefix("max-") {
        ("max", b)
    } else {
        ("", name)
    };
    if let Some(x) = actual(base) {
        let Some(v) = v else { return x != 0.0 };
        let Some(v) = value(v, base) else { return false };
        return match prefix {
            "min" => x >= v,
            "max" => x <= v,
            _ => (x - v).abs() < 1e-6,
        };
    }
    let is = |expected: &[&str]| v.is_none_or(|v| expected.contains(&v));
    match name {
        "orientation" => v == Some(if h >= w { "portrait" } else { "landscape" }),
        "hover" | "any-hover" => is(&["hover"]),
        "pointer" | "any-pointer" => is(&["fine"]),
        "prefers-color-scheme" => v == Some("light"),
        "prefers-reduced-motion" | "prefers-reduced-transparency" | "prefers-reduced-data" => v == Some("no-preference"),
        "prefers-contrast" => v == Some("no-preference"),
        "forced-colors" | "inverted-colors" => v == Some("none"),
        "color-gamut" => v == Some("srgb"),
        "dynamic-range" | "video-dynamic-range" => v == Some("standard"),
        "display-mode" => v == Some("browser"),
        "scripting" => is(&["enabled"]),
        "update" => is(&["fast"]),
        "overflow-block" => v == Some("scroll"),
        "overflow-inline" => v == Some("scroll"),
        _ => false,
    }
}

/// Whether Chromium would take an @supports condition: everything ngm
/// reads is supported, but not other browsers' properties.
pub fn supports(cond: &str) -> bool {
    condition(cond, &|test| {
        let t = test.trim();
        if let Some(r) = t.strip_prefix("selector(") {
            return select::parse_list(&r[..matching_paren(r)]).is_some();
        }
        if t.starts_with("font-tech(") || t.starts_with("font-format(") {
            return true;
        }
        let Some(i) = t.find(':') else { return false };
        let prop = t[..i].trim().to_ascii_lowercase();
        !(prop.starts_with("-moz-") || prop.starts_with("-ms-") || prop.starts_with("-o-") || matches!(prop.as_str(), "margin-trim" | "-webkit-hyphens"))
    })
}

// ---------------------------------------------------------------- cascade

/// The sheets of a page, in document order, ready to cascade.
#[derive(Clone, Default)]
pub struct Styles {
    sheets: Vec<Arc<Sheet>>,
    /// For each sheet, each of its layers' place in the page's order.
    ranks: Vec<Vec<u32>>,
    pub registered: Arc<HashMap<String, Registered>>,
}

impl Styles {
    /// The names the sheets' `@counter-style` rules define.
    pub fn counter_styles(&self) -> Vec<String> {
        self.sheets.iter().flat_map(|sheet| sheet.counter_styles.iter().cloned()).collect()
    }

    /// The `@font-face` rules of every sheet, in order.
    pub fn font_faces(&self) -> Vec<crate::fonts::Face> {
        self.sheets
            .iter()
            .flat_map(|sheet| sheet.font_faces.iter())
            .filter_map(|decls| crate::fonts::Face::from_decls(decls.iter().map(|d| (d.name.as_str(), d.value.as_str())), None))
            .collect()
    }
}

impl Styles {
    pub fn new(sheets: Vec<Arc<Sheet>>) -> Styles {
        let mut names: Vec<String> = Vec::new();
        let mut rank = |n: &String| -> u32 {
            match names.iter().position(|x| x == n) {
                Some(i) => i as u32,
                None => {
                    names.push(n.clone());
                    (names.len() - 1) as u32
                }
            }
        };
        let ranks = sheets.iter().map(|s| s.layers.iter().map(&mut rank).collect()).collect();
        // A layer's place: sublayers sort with their parent, in their own order.
        let mut registered = HashMap::new();
        for s in &sheets {
            for (name, r) in &s.properties {
                registered.insert(name.clone(), r.clone());
            }
        }
        let mut styles = Styles { sheets, ranks, registered: Arc::new(registered) };
        styles.order_layers(&names);
        styles
    }

    /// Ranks as CSS orders layers: a parent's sublayers come before the
    /// parent's own rules, and all of them together where the parent first
    /// appeared.
    fn order_layers(&mut self, names: &[String]) {
        // The order of first appearance, as paths.
        let mut sorted: Vec<(Vec<usize>, usize)> = Vec::new();
        let mut seen: Vec<Vec<&str>> = Vec::new();
        for (i, n) in names.iter().enumerate() {
            let parts: Vec<&str> = n.split('.').collect();
            // Each prefix's first appearance gives its place.
            let mut path = Vec::new();
            for depth in 1..=parts.len() {
                let prefix = &parts[..depth];
                let pos = match seen.iter().position(|s| s.as_slice() == prefix) {
                    Some(p) => p,
                    None => {
                        seen.push(prefix.to_vec());
                        seen.len() - 1
                    }
                };
                path.push(pos);
            }
            sorted.push((path, i));
        }
        // A layer's own rules come after its sublayers: sort with a final
        // "after everything" step.
        sorted.sort_by(|a, b| {
            let (pa, pb) = (&a.0, &b.0);
            for k in 0..pa.len().max(pb.len()) {
                match (pa.get(k), pb.get(k)) {
                    (Some(x), Some(y)) if x != y => return x.cmp(y),
                    (Some(_), Some(_)) => continue,
                    // The shorter path is the parent: after its sublayers.
                    (None, Some(_)) => return std::cmp::Ordering::Greater,
                    (Some(_), None) => return std::cmp::Ordering::Less,
                    (None, None) => break,
                }
            }
            std::cmp::Ordering::Equal
        });
        let mut final_rank = vec![0u32; names.len()];
        for (r, (_, i)) in sorted.iter().enumerate() {
            final_rank[*i] = r as u32;
        }
        for ranks in &mut self.ranks {
            for r in ranks.iter_mut() {
                *r = final_rank[*r as usize];
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.sheets.iter().all(|s| s.is_empty())
    }

    /// Whether a @keyframes rule gives this name.
    pub fn has_keyframes(&self, name: &str) -> bool {
        self.sheets.iter().any(|s| s.keyframes.iter().any(|(k, _)| k == name))
    }

    /// Whether any sheet has a @keyframes rule.
    pub fn animates(&self) -> bool {
        self.sheets.iter().any(|s| !s.keyframes.is_empty())
    }

    /// The @keyframes rule of this name that counts: the last.
    pub fn keyframes(&self, name: &str) -> Option<Arc<super::animate::Keyframes>> {
        self.sheets.iter().flat_map(|s| s.keyframes.iter()).filter(|(k, _)| k == name).last().map(|(_, f)| f.clone())
    }

    /// These sheets and then `more`.
    pub fn with(&self, more: Vec<Arc<Sheet>>) -> Styles {
        let mut sheets = self.sheets.clone();
        sheets.extend(more);
        Styles::new(sheets)
    }

    /// Whether any rule styles `pe` (for `::before` and `::after`, gives
    /// it `content`).
    pub fn styles_pseudo(&self, pe: PseudoElement) -> bool {
        self.sheets.iter().any(|s| s.pseudo[pe as usize])
    }

    /// Whether a sheet names counters.
    pub fn counts(&self) -> bool {
        self.sheets.iter().any(|s| s.counters)
    }

    /// The declarations that apply to `node`, weakest first; `inline` (the
    /// style attribute) goes between the normal and the important ones.
    pub fn cascade(&self, tree: &Tree, node: usize, inline: Vec<(String, String)>) -> Vec<(String, String)> {
        self.cascade_of(tree, node, None, inline).0
    }

    /// `cascade`, and where its important declarations start (animations
    /// go between the others and those).
    pub fn cascade_split(&self, tree: &Tree, node: usize, inline: Vec<(String, String)>) -> (Vec<(String, String)>, usize) {
        self.cascade_of(tree, node, None, inline)
    }

    /// The declarations that apply to pseudo-element `pe` of `node`.
    pub fn cascade_pseudo(&self, tree: &Tree, node: usize, pe: PseudoElement) -> Vec<(String, String)> {
        self.cascade_of(tree, node, Some(pe), Vec::new()).0
    }

    fn cascade_of(&self, tree: &Tree, node: usize, pe: Option<PseudoElement>, inline: Vec<(String, String)>) -> (Vec<(String, String)>, usize) {
        if self.sheets.is_empty() {
            let n = inline.len();
            return (inline, n);
        }
        let n = &tree.nodes[node];
        // (important, layer, specificity, order), declarations.
        let mut matched: Vec<((u32, u32, u64), &Arc<[Decl]>, Option<u32>)> = Vec::new();
        for (si, sheet) in self.sheets.iter().enumerate() {
            let mut consider = |list: Option<&Vec<u32>>| {
                for &ri in list.into_iter().flatten() {
                    let r = &sheet.rules[ri as usize];
                    let hit = match pe {
                        None => r.pseudo.is_none() && r.selector.matches(tree, node),
                        Some(pe) => r.pseudo == Some(pe) && r.selector.matches_pseudo(tree, node, pe),
                    };
                    if hit {
                        let rank = r.layer.map(|l| self.ranks[si][l as usize]);
                        matched.push(((r.specificity, 0, ((si as u64) << 32) | r.order as u64), &r.decls, rank));
                    }
                }
            };
            if let Some(id) = n.id {
                consider(sheet.by_id.get(id));
            }
            for c in &n.classes {
                consider(sheet.by_class.get(*c));
            }
            consider(sheet.by_tag.get(&n.tag));
            consider(Some(&sheet.others));
        }
        if matched.is_empty() {
            let n = inline.len();
            return (inline, n);
        }
        // Normal declarations: layers in order, then unlayered.
        let layer_normal = |rank: Option<u32>| rank.map_or(u32::MAX, |r| r);
        // Important ones: unlayered first, then layers in reverse.
        let layer_important = |rank: Option<u32>| rank.map_or(0, |r| u32::MAX - 1 - r);
        let mut normal: Vec<(u32, u32, u64, &Decl)> = Vec::new();
        let mut important: Vec<(u32, u32, u64, &Decl)> = Vec::new();
        for ((spec, _, order), decls, rank) in &matched {
            for d in decls.iter() {
                if d.important {
                    important.push((layer_important(*rank), *spec, *order, d));
                } else {
                    normal.push((layer_normal(*rank), *spec, *order, d));
                }
            }
        }
        normal.sort_by_key(|(l, s, o, _)| (*l, *s, *o));
        important.sort_by_key(|(l, s, o, _)| (*l, *s, *o));
        let mut out: Vec<(String, String)> = normal.iter().map(|(_, _, _, d)| (d.name.clone(), d.value.clone())).collect();
        out.extend(inline);
        let split = out.len();
        out.extend(important.iter().map(|(_, _, _, d)| (d.name.clone(), d.value.clone())));
        (out, split)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dom::DomNode;

    fn env() -> Env {
        Env { viewport: (1280.0, 720.0) }
    }

    fn sheet(s: &str) -> Arc<Sheet> {
        Arc::new(Sheet::parse(s, env(), &|_| None))
    }

    #[test]
    fn cascade_order() {
        let dom: Vec<DomNode> = serde_json::from_str(r##"[{"t":"div","a":{"className":"a b","id":"x"}}]"##).unwrap();
        let tree = Tree::new(&dom);
        let styles = Styles::new(vec![sheet(
            r#"
            @layer theme, base, utilities;
            /* unlayered beats layered */
            div { color: green; }
            @layer utilities { .a { color: red; padding: 1px !important; } .b { margin: 0 } }
            @layer base { #x { color: blue; padding: 2px !important; } }
            .a { background: white; @media (width >= 48rem) { background: black; } &.b { opacity: 0.5 } }
            @media (max-width: 100px) { .a { opacity: 0 } }
            @supports ((-webkit-hyphens: none) and (not (margin-trim: inline))) { * { --never: 1 } }
            @supports (color: color-mix(in lab, red, red)) { .a { --mixed: 1 } }
            "#,
        )]);
        let out = styles.cascade(&tree, 2, vec![("padding".into(), "9px".into())]);
        let last = |k: &str| out.iter().rev().find(|(n, _)| n == k).map(|(_, v)| v.as_str());
        assert_eq!(last("color"), Some("green"));
        // Important: earlier layers win.
        assert_eq!(last("padding"), Some("2px"));
        assert_eq!(last("background"), Some("black"));
        assert_eq!(last("opacity"), Some("0.5"));
        assert_eq!(last("--never"), None);
        assert_eq!(last("--mixed"), Some("1"));
    }

    #[test]
    fn names() {
        assert_eq!(property_name("background-color"), "backgroundColor");
        assert_eq!(property_name("-webkit-text-fill-color"), "webkitTextFillColor");
        assert_eq!(property_name("--tw-shadow"), "--tw-shadow");
    }

    #[test]
    fn registered_properties() {
        let s = sheet(r#"@property --tw-x { syntax: "*"; inherits: false; initial-value: 0; } @font-face { font-family: X; src: url(x.woff2); }"#);
        assert_eq!(s.properties[0].0, "--tw-x");
        assert!(!s.properties[0].1.inherits);
        assert_eq!(s.properties[0].1.initial.as_deref(), Some("0"));
        assert_eq!(s.font_faces.len(), 1);
    }
}
