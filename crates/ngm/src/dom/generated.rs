//! Generated content: the boxes `::before` and `::after` add to an
//! element when they are given `content`, the quotation marks in them
//! (`<q>`'s too), the `::first-letter` of an element a rule styles, and
//! the elements `::first-line` rules style (which ngm can't draw yet).
//!
//! Before the page is laid out, each element's pseudo-elements are
//! cascaded and those with `content` made into elements of their own
//! (tag `::before` or `::after`, see `Pseudo`), which the builder puts
//! first and last among the element's children. Whether one is a box is
//! known only from its computed style (`content: none`, `display:
//! none`), so that is left to the builder.
//!
//! CSS counters are counted on the same walk, where the page's sheets
//! name any: each element's `counter-reset`, `counter-increment` and
//! `counter-set` (and the list-item counter's, which lists and list
//! items keep), then its pseudo-elements', and what a pseudo-element can
//! read is kept with it (`Pseudo::counters`) for `counter()` and
//! `counters()`.

use std::collections::HashMap;
use std::sync::Arc;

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
    /// The language its element is in (`lang`, inherited), whose
    /// quotation marks `quotes: auto` gives.
    pub lang: Option<String>,
    /// The counters in its scope; None where none were counted (the
    /// page's sheets name none, or it isn't shown).
    pub counters: Option<Scope>,
}

/// The counters a pseudo-element's `content` reads: each name's values,
/// outermost first.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    pub values: HashMap<String, Vec<i64>>,
    /// Why they can't be known, if they can't.
    pub unknown: Option<String>,
    /// The counter styles the page's `@counter-style` rules define.
    pub custom: Arc<[String]>,
}

#[derive(Default)]
pub struct Generated {
    /// For each element with one, its `::before` and `::after`.
    pub boxes: HashMap<*const Element, [Option<Element>; 2]>,
    /// The page's body's.
    pub body: [Option<Element>; 2],
    /// Elements a `::first-line` rule styles.
    pub firsts: HashMap<*const Element, &'static str>,
    /// For each element a `::first-letter` rule styles, the element its
    /// first letter goes in (tag `::first-letter`, no children: the
    /// builder finds the letter as the page is laid out).
    pub letters: HashMap<*const Element, Element>,
    /// For each list item, the counters its `::marker` reads (where they
    /// are counted).
    pub markers: HashMap<*const Element, Scope>,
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
        counters: styles.counts().then(|| Counters { custom: styles.counter_styles().into(), ..Counters::default() }),
    };
    for pe in [Before, After] {
        if w.want[pe as usize] && content(&styles.cascade_pseudo(tree, select::HTML, pe)).is_some() {
            return Err(format!("ngm can't draw `::{}` on <html> yet", name(pe)));
        }
    }
    // <html> and <body> count too: <html>'s counters reach everything,
    // <body>'s all it holds.
    if let Some(c) = &mut w.counters {
        c.apply(&styles.cascade(tree, select::HTML, Vec::new()), ROOT, "<html>")?;
        c.apply(&styles.cascade(tree, select::BODY, Vec::new()), HTML, "<body>")?;
    }
    w.out.body[0] = w.make(select::BODY, "<body>", Before, false, None, BODY, true)?;
    w.walk(dom, None, BODY, true)?;
    w.out.body[1] = w.make(select::BODY, "<body>", After, false, None, BODY, true)?;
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
    /// The counters, where the sheets name any.
    counters: Option<Counters>,
}

/// Where counters' scopes end: the walk's numbers for the elements that
/// hold the page.
const ROOT: usize = 0;
const HTML: usize = 1;
const BODY: usize = 2;

/// CSS counters as a walk in document order meets them (CSS Lists 3,
/// "Creating and Inheriting Counters", as Chromium has it, measured).
#[derive(Default)]
struct Counters {
    /// For each name, the instances in scope, innermost last: its value,
    /// the element (by the walk's number) whose end ends its scope (the
    /// parent of the one that made it: it reaches the element, what is in
    /// it and the siblings after it), and for list-item whether its list
    /// counts down (`reversed`).
    by: HashMap<String, Vec<Counter>>,
    /// The walk's next number for an element.
    next: usize,
    /// Why what is counted can't be known, if it can't.
    unknown: Option<String>,
    custom: Arc<[String]>,
}

#[derive(Clone, Copy, Debug)]
struct Counter {
    value: i64,
    scope: usize,
    down: bool,
}

impl Counters {
    fn number(&mut self) -> usize {
        self.next = self.next.max(BODY + 1);
        self.next += 1;
        self.next - 1
    }

    /// A new instance of `name` made by an element in `parent`: it takes
    /// the place of one a sibling before it made.
    fn reset(&mut self, name: &str, value: i64, parent: usize, down: bool) {
        let list = self.by.entry(name.to_string()).or_default();
        if list.last().is_some_and(|c| c.scope == parent) {
            list.pop();
        }
        list.push(Counter { value, scope: parent, down });
    }

    /// The innermost instance of `name`, made at 0 by the element in
    /// `parent` if there is none.
    fn innermost(&mut self, name: &str, parent: usize) -> &mut Counter {
        let list = self.by.entry(name.to_string()).or_default();
        if list.is_empty() {
            list.push(Counter { value: 0, scope: parent, down: false });
        }
        list.last_mut().expect("one")
    }

    /// The end of element `id`: the instances its children made go.
    fn end(&mut self, id: usize) {
        for list in self.by.values_mut() {
            while list.last().is_some_and(|c| c.scope == id) {
                list.pop();
            }
        }
    }

    /// What an element in `parent` does with its declarations: resets,
    /// then increments, then sets.
    fn apply(&mut self, decls: &[(String, String)], parent: usize, of: &str) -> Result<(), String> {
        for (key, default) in [("counterReset", 0), ("counterIncrement", 1), ("counterSet", 0)] {
            let Some(v) = last(decls, key) else { continue };
            let Some(pairs) = counter_pairs(v, default) else {
                self.unknown.get_or_insert_with(|| format!("ngm can't count `{}: {v}` yet, on {of}", super::support::kebab(key)));
                continue;
            };
            for (name, n) in pairs {
                match key {
                    "counterReset" => self.reset(&name, n, parent, false),
                    "counterIncrement" => {
                        let c = self.innermost(&name, parent);
                        c.value = c.value.saturating_add(n);
                    }
                    _ => self.innermost(&name, parent).value = n,
                }
            }
        }
        Ok(())
    }

    /// What `content` can read now.
    fn scope(&self) -> Scope {
        let values = self.by.iter().filter(|(_, l)| !l.is_empty()).map(|(k, l)| (k.clone(), l.iter().map(|c| c.value).collect())).collect();
        Scope { values, unknown: self.unknown.clone(), custom: self.custom.clone() }
    }
}

/// The last declaration of `key` Chromium takes.
fn last<'a>(decls: &'a [(String, String)], key: &str) -> Option<&'a str> {
    decls.iter().rev().find(|(k, v)| k == key && super::support::valid(k, v) != Some(false)).map(|(_, v)| v.trim())
}

/// The names and numbers of a `counter-reset`, `-increment` or `-set`
/// (`none` is none of them); None where they can't be read yet (var(),
/// calc(), `inherit`).
fn counter_pairs(v: &str, default: i64) -> Option<Vec<(String, i64)>> {
    let lower = v.to_ascii_lowercase();
    if matches!(lower.as_str(), "none" | "initial" | "unset" | "revert" | "revert-layer") {
        return Some(Vec::new());
    }
    if lower == "inherit" || lower.contains('(') {
        return None;
    }
    let words: Vec<&str> = v.split_whitespace().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < words.len() {
        let name = words[i].to_string();
        i += 1;
        let n = match words.get(i).and_then(|w| w.parse::<i64>().ok()) {
            Some(n) => {
                i += 1;
                n
            }
            None => default,
        };
        out.push((name, n));
    }
    Some(out)
}

/// Whether an element with these declarations is shown (has a box, or
/// its children may): `display` not `none` (the `hidden` attribute's, and
/// the elements Chromium shows nothing of, unless the sheets say
/// otherwise). None if it comes through var().
fn displayed(el: &Element, tag: &str, decls: &[(String, String)]) -> Option<(bool, bool)> {
    let display = match last(decls, "display") {
        Some(v) if v.contains("var(") => return None,
        Some(v) => v.to_ascii_lowercase(),
        None if el.a.contains_key("hidden") => "none".into(),
        None if matches!(tag, "head" | "script" | "style" | "template" | "title" | "meta" | "link" | "noscript") => "none".into(),
        None if tag == "li" => "list-item".into(),
        None => "inline".into(),
    };
    Some((display != "none", display.split_whitespace().any(|w| w == "list-item")))
}

impl Walk<'_, '_> {
    /// `parent`: the walk's number of the element `nodes` are in; `shown`:
    /// whether it is (what isn't counts nothing).
    fn walk(&mut self, nodes: &[DomNode], lang: Option<&str>, parent: usize, shown: bool) -> Result<(), String> {
        for n in nodes {
            let DomNode::Element(el) = n else { continue };
            let Some(node) = self.tree.of(el) else { continue };
            let tag = el.t.to_ascii_lowercase();
            // What is inside an <svg> is SVG's.
            if tag == "svg" {
                continue;
            }
            let (id, shown) = match self.count(el, node, &tag, parent, shown)? {
                Some(id) => (id, true),
                None => (usize::MAX, false),
            };
            let lang = match el.a.get("lang") {
                Some(Value::String(l)) => Some(l.as_str()),
                _ => lang,
            };
            if self.firsts[0] && !self.styles.cascade_pseudo(self.tree, node, PseudoElement::FirstLine).is_empty() {
                self.out.firsts.insert(el as *const Element, "::first-line");
            }
            let of = (self.describe)(el);
            if self.firsts[1] {
                // Only what Chromium applies to a first letter (its
                // `valid_for_first_letter` properties): `display`,
                // `position` and the like are passed over.
                let decls: Vec<(String, String)> = self.styles.cascade_pseudo(self.tree, node, PseudoElement::FirstLetter).into_iter().filter(|(k, _)| for_first_letter(k)).collect();
                if !decls.is_empty() {
                    let pseudo = Pseudo { decls, origin: node, of: of.clone(), quotes: None, lang: None, counters: None };
                    let letter = Element { t: "::first-letter".into(), s: Map::new(), a: Map::new(), c: Vec::new(), v: None, k: None, i: None, pseudo: Some(Box::new(pseudo)) };
                    self.out.letters.insert(el as *const Element, letter);
                }
            }
            let boxes = !NO_BOXES.contains(&tag.as_str());
            let q = tag == "q";
            let before = if boxes { self.make(node, &of, PseudoElement::Before, q, lang, id, shown)? } else { None };
            self.walk(&el.c, lang, id, shown)?;
            let after = if boxes { self.make(node, &of, PseudoElement::After, q, lang, id, shown)? } else { None };
            if before.is_some() || after.is_some() {
                self.out.boxes.insert(el as *const Element, [before, after]);
            }
            if let Some(c) = &mut self.counters {
                c.end(id);
            }
        }
        Ok(())
    }

    /// Element `el`'s counting, in `parent`: its number in the walk, or
    /// None if it isn't shown (or nothing is counted).
    fn count(&mut self, el: &Element, node: usize, tag: &str, parent: usize, shown: bool) -> Result<Option<usize>, String> {
        let Some(c) = &mut self.counters else { return Ok(None) };
        if !shown {
            return Ok(None);
        }
        let id = c.number();
        let decls = self.styles.cascade(self.tree, node, super::style::declarations(&el.s));
        let (shown, item) = match displayed(el, tag, &decls) {
            Some(d) => d,
            None => {
                c.unknown.get_or_insert_with(|| format!("ngm can't count counters past a `display` given through var() yet, on {}", (self.describe)(el)));
                (true, false)
            }
        };
        if !shown {
            return Ok(None);
        }
        let of = (self.describe)(el);
        // A list resets the list-item counter (an <ol>'s to before its
        // `start`, or past its last item if `reversed`)…
        if super::is_list(tag) {
            let ol = tag == "ol";
            let down = ol && el.a.contains_key("reversed");
            let start = if ol { el.attr("start").and_then(|v| super::html_integer(&v)) } else { None };
            let value = match (down, start) {
                (false, s) => s.unwrap_or(1) - 1,
                (true, Some(s)) => s + 1,
                (true, None) => (0..self.tree.nodes.len()).filter(|&k| super::owned_item(self.tree, k, node)).count() as i64 + 1,
            };
            c.reset("list-item", value, parent, down);
        }
        if let Some(v) = last(&decls, "counterReset") {
            c.apply(&[("counterReset".into(), v.into())], parent, &of)?;
        }
        // …and a list item counts on it, one down in a reversed list. An
        // <li> with a `value` is that, in a counter of its own (what it
        // holds reads it; the items after it don't: measured).
        if item {
            match (tag == "li").then(|| el.attr("value").and_then(|v| super::html_integer(&v))).flatten() {
                Some(v) => c.by.entry("list-item".into()).or_default().push(Counter { value: v, scope: id, down: false }),
                None => {
                    let it = c.innermost("list-item", parent);
                    it.value = it.value.saturating_add(if it.down { -1 } else { 1 });
                }
            }
        }
        let rest: Vec<(String, String)> = ["counterIncrement", "counterSet"].iter().filter_map(|k| last(&decls, k).map(|v| (k.to_string(), v.to_string()))).collect();
        c.apply(&rest, parent, &of)?;
        if item {
            self.out.markers.insert(el as *const Element, c.scope());
        }
        Ok(Some(id))
    }

    /// Pseudo-element `pe` of `node`, if it is given content; `q`: of a
    /// `<q>`, which the browser's sheet quotes.
    /// `id`: the element's number in the walk; `shown`: whether it is.
    #[allow(clippy::too_many_arguments)]
    fn make(&mut self, node: usize, of: &str, pe: PseudoElement, q: bool, lang: Option<&str>, id: usize, shown: bool) -> Result<Option<Element>, String> {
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
            Some(list)
        };
        // Its counters, then what its content can read of them; a name
        // with none in scope is made at 0 by it.
        let counters = match &mut self.counters {
            Some(c) if shown && !matches!(value.trim().to_ascii_lowercase().as_str(), "none" | "normal") && last(&decls, "display").is_none_or(|d| !d.eq_ignore_ascii_case("none")) => {
                c.apply(&decls, id, of)?;
                for part in parts(value) {
                    if let Part::Counter(name, ..) = part {
                        c.innermost(&name, id);
                    }
                }
                Some(c.scope())
            }
            _ => None,
        };
        let pseudo = Pseudo { decls, origin: node, of: of.to_string(), quotes, lang: lang.map(str::to_string), counters };
        Ok(Some(Element { t: format!("::{}", name(pe)), s: Map::new(), a: Map::new(), c: Vec::new(), v: None, k: None, i: None, pseudo: Some(Box::new(pseudo)) }))
    }
}

/// How far a first letter has got through the punctuation before it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Punct {
    NotStarted,
    Started,
    Finished,
}

/// How many bytes of `text` its first letter takes, as Blink counts them
/// (`FirstLetterLength`): the spaces before it (which the line's start
/// collapses), punctuation before it with spaces between, a letter (a
/// character and what combines with it), and punctuation after it other
/// than opening brackets and dashes. 0 for none: only spaces, or a space
/// where the letter would be. `state` carries punctuation seen in text
/// before (a text that is only punctuation leaves it `Started`).
pub fn letter_length(text: &str, preserve_breaks: bool, state: &mut Punct) -> usize {
    use icu_properties::{CodePointMapData, props::GeneralCategory as G};
    let gc = |c: char| CodePointMapData::<G>::new().get(c);
    let chars: Vec<(usize, char)> = text.char_indices().collect();
    let at = |i: usize| chars.get(i).map_or(text.len(), |c| c.0);
    let space = |c: char| {
        let any = c.is_ascii_whitespace() || (!c.is_ascii() && c.is_whitespace());
        (if preserve_breaks { any && !matches!(c, '\n' | '\r') } else { any }) || c == '\u{a0}'
    };
    let preceding = |c: char| matches!(gc(c), G::ConnectorPunctuation | G::DashPunctuation | G::OpenPunctuation | G::ClosePunctuation | G::InitialPunctuation | G::FinalPunctuation | G::OtherPunctuation);
    let following = |c: char| matches!(gc(c), G::ConnectorPunctuation | G::ClosePunctuation | G::InitialPunctuation | G::FinalPunctuation | G::OtherPunctuation);
    let typographic_space = |c: char| gc(c) == G::SpaceSeparator && c != '\u{3000}';
    // A character and what goes with it: combining marks, a joiner and
    // what it joins, an emoji's skin tone.
    let cluster = |mut i: usize| {
        i += 1;
        while let Some(&(_, c)) = chars.get(i) {
            if matches!(gc(c), G::NonspacingMark | G::SpacingMark | G::EnclosingMark) || ('\u{1f3fb}'..='\u{1f3ff}').contains(&c) {
                i += 1;
            } else if c == '\u{200d}' {
                i += 2;
            } else {
                break;
            }
        }
        i.min(chars.len())
    };
    if chars.is_empty() {
        return 0;
    }
    let mut i = 0;
    if *state == Punct::NotStarted {
        while i < chars.len() && space(chars[i].1) {
            i += 1;
        }
        if i == chars.len() {
            return 0;
        }
    }
    while i < chars.len() && (preceding(chars[i].1) || (*state == Punct::Started && typographic_space(chars[i].1))) {
        i = cluster(i);
        *state = Punct::Started;
    }
    if i == chars.len() && *state == Punct::Started {
        return text.len();
    }
    *state = Punct::Finished;
    if space(chars[i].1) || matches!(chars[i].1, '\n' | '\r') {
        return 0;
    }
    i = cluster(i);
    let mut j = i;
    while j < chars.len() {
        let c = chars[j].1;
        if typographic_space(c) && !matches!(c, ' ' | '\u{a0}' | '\u{1361}' | '\u{10100}' | '\u{10101}' | '\u{1039f}' | '\u{1091f}') {
            j = cluster(j);
        } else if following(c) {
            j = cluster(j);
            i = j;
        } else {
            break;
        }
    }
    at(i)
}

/// Whether Chromium applies property `name` (camelCase) to a
/// `::first-letter`: fonts, colors, backgrounds, borders, margins,
/// padding, decorations, text spacing and shadows, `float`, `opacity`,
/// `vertical-align`, `initial-letter`; and custom properties.
fn for_first_letter(name: &str) -> bool {
    const PREFIXES: &[&str] = &["font", "background", "border", "margin", "padding", "textDecoration", "textUnderline", "webkitBorder", "--"];
    const OTHERS: &[&str] = &[
        "color", "webkitFontSmoothing", "boxShadow", "float", "cssFloat", "initialLetter", "letterSpacing", "lineHeight", "opacity",
        "textJustify", "textShadow", "textTransform", "verticalAlign", "visibility", "wordSpacing",
    ];
    // Of the paddings, Chromium has the physical ones only.
    if name.starts_with("padding") {
        return matches!(name, "padding" | "paddingTop" | "paddingRight" | "paddingBottom" | "paddingLeft");
    }
    PREFIXES.iter().any(|p| name.starts_with(p)) || OTHERS.contains(&name)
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
    /// `counter(name, style)`, or `counters(name, separator, style)`.
    Counter(String, Option<String>, String),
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
                    "counter" | "counters" => counter(&args, word == "counters").unwrap_or_else(|| Part::Other(format!("{word}({args})"))),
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

/// `counter()`'s arguments (name, style), or `counters()`'s (name,
/// separator, style).
fn counter(args: &str, nested: bool) -> Option<Part> {
    let s: Vec<char> = args.chars().collect();
    // Split at commas outside strings.
    let mut pieces = Vec::new();
    let (mut at, mut start) = (0, 0);
    while at < s.len() {
        match s[at] {
            '"' | '\'' => {
                at = string(&s, at).1;
                continue;
            }
            ',' => {
                pieces.push(s[start..at].iter().collect::<String>());
                start = at + 1;
            }
            _ => {}
        }
        at += 1;
    }
    pieces.push(s[start..].iter().collect::<String>());
    let name = pieces.first()?.trim().to_string();
    if name.is_empty() || name.contains(char::is_whitespace) {
        return None;
    }
    let (sep, style) = if nested {
        let sep = match parts(pieces.get(1)?.trim()).as_slice() {
            [Part::Text(t)] => t.clone(),
            _ => return None,
        };
        (Some(sep), pieces.get(2))
    } else {
        (None, pieces.get(1))
    };
    let style = style.map_or("decimal".to_string(), |s| s.trim().to_string());
    if pieces.len() > if nested { 3 } else { 2 } || style.is_empty() {
        return None;
    }
    Some(Part::Counter(name, sep, style))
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
    let marks = quote_pairs(quotes.unwrap_or("auto"), p.lang.as_deref())?;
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
            Part::Counter(name, sep, style) => {
                let Some(scope) = &p.counters else {
                    return Err(format!("ngm can't read counters here yet (`content: {v}`, on {})", p.of));
                };
                if let Some(why) = &scope.unknown {
                    return Err(why.clone());
                }
                let values = scope.values.get(&name).map_or(&[0][..], |v| v.as_slice());
                match sep {
                    None => out.push_str(&super::list::represent(&style, *values.last().unwrap_or(&0), &scope.custom)?),
                    Some(sep) => {
                        let each: Result<Vec<String>, String> = values.iter().map(|&n| super::list::represent(&style, n, &scope.custom)).collect();
                        out.push_str(&each?.join(&sep));
                    }
                }
            }
            Part::Other(x) => {
                let why = if x.starts_with("counter") {
                    "these counters"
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

/// The pairs of quotation marks `quotes` gives, outermost first; `auto`
/// gives those of the language `lang`.
fn quote_pairs(v: &str, lang: Option<&str>) -> Result<Vec<(String, String)>, String> {
    let v = v.trim();
    match v.to_ascii_lowercase().as_str() {
        "auto" | "initial" | "unset" | "inherit" | "revert" | "revert-layer" => {
            let q: Vec<char> = language_quotes(lang.unwrap_or("")).chars().collect();
            Ok(vec![(q[0].to_string(), q[1].to_string()), (q[2].to_string(), q[3].to_string())])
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

/// A language's quotation marks (open, close, then the inner pair), as
/// Chromium has them from its ICU's CLDR data: the tag as given, then
/// without its last subtag, and so on; English where none is found.
/// The table was read out of Remotion's Chromium (a `<q>` in each of
/// CLDR's 657 locales and some usual tags, its marks from the
/// accessibility tree), keeping the tags whose marks aren't what this
/// lookup would give without them.
fn language_quotes(lang: &str) -> &'static str {
    const TABLE: [(&str, &str); 49] = [
    ("am", "«»‹›"), ("ar", "”“’‘"), ("az-cyrl", "«»‹›"), ("bg", "„“„“"), ("bs-cyrl", "„“‚‘"),
    ("ca", "«»“”"), ("cs", "„“‚‘"), ("de", "„“‚‘"), ("el", "«»“”"), ("es-us", "«»“”"),
    ("et", "„“‚‘"), ("fa", "«»‹›"), ("fi", "””’’"), ("fr", "«»«»"), ("fr-ca", "«»”“"),
    ("fr-ch", "«»‹›"), ("he", "””’’"), ("hr", "„“‚‘"), ("hu", "„”»«"), ("it", "«»“”"),
    ("ja", "「」『』"), ("kk-arab", "»«›‹"), ("lt", "„“„“"), ("nb", "«»‘’"), ("nl", "‘’‘’"),
    ("nn", "«»‘’"), ("no", "«»‘’"), ("pl", "„”«»"), ("pt-ao", "«»“”"), ("pt-ch", "«»“”"),
    ("pt-cv", "«»“”"), ("pt-gq", "«»“”"), ("pt-gw", "«»“”"), ("pt-lu", "«»“”"), ("pt-mo", "«»“”"),
    ("pt-mz", "«»“”"), ("pt-pt", "«»“”"), ("pt-st", "«»“”"), ("pt-tl", "«»“”"), ("ro", "„”«»"),
    ("ru", "«»„“"), ("sk", "„“‚‘"), ("sl", "„“‚‘"), ("sr", "„”’’"), ("sv", "””’’"),
    ("ti-er", "‘’‘’"), ("uk", "«»„“"), ("ur", "”“’‘"), ("zh-hant", "「」『』"),
    ];
    let mut tag = lang.trim().to_ascii_lowercase().replace('_', "-");
    loop {
        if let Some((_, q)) = TABLE.iter().find(|(t, _)| *t == tag) {
            return q;
        }
        match tag.rfind('-') {
            Some(i) => tag.truncate(i),
            None => return "“”‘’",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_letters() {
        let len = |t: &str| letter_length(t, false, &mut Punct::NotStarted);
        assert_eq!(len("Hello"), 1);
        // Spaces before it, quotes and dots around it.
        assert_eq!(len("  “Hi"), "  “H".len());
        assert_eq!(len("\"A.\" said"), 4);
        // Not an opening bracket or a dash after it; a combining mark is part of it.
        assert_eq!(len("A(b)"), 1);
        assert_eq!(len("A-b"), 1);
        assert_eq!(len("e\u{301}x"), 3);
        // None: only spaces, a space after punctuation, nothing at all.
        assert_eq!(len("   "), 0);
        assert_eq!(len("( x"), 3);
        assert_eq!(len("(\tx"), 0);
        assert_eq!(len(""), 0);
        // Punctuation alone carries on into the next text.
        let mut state = Punct::NotStarted;
        assert_eq!(letter_length("“", false, &mut state), "“".len());
        assert_eq!(state, Punct::Started);
        assert_eq!(letter_length("Ab", false, &mut state), 1);
    }

    #[test]
    fn content_parts() {
        assert_eq!(parts(r#""a" attr(data-x) "\201C x\"y""#), [Part::Text("a".into()), Part::Attr("data-x".into(), None), Part::Text("\u{201c}x\"y".into())]);
        assert_eq!(parts(r#"open-quote "x" no-close-quote / "alt""#), [Part::Quote(true, true), Part::Text("x".into()), Part::Quote(false, false)]);
        assert_eq!(parts(r#"attr(title, "none")"#), [Part::Attr("title".into(), Some("none".into()))]);
        assert_eq!(parts("counter(step) '.'"), [Part::Counter("step".into(), None, "decimal".into()), Part::Text(".".into())]);
        assert_eq!(parts(r#"counters(item, ", ", upper-roman)"#), [Part::Counter("item".into(), Some(", ".into()), "upper-roman".into())]);
        assert_eq!(parts("counter(a b)"), [Part::Other("counter(a b)".into())]);
        assert_eq!(parts(r#""\A""#), [Part::Text("\n".into())]);
        assert_eq!(quote_pairs(r#""«" "»" '‹' '›'"#, None).unwrap()[1], ("‹".to_string(), "›".to_string()));
        // `auto` by language, as Remotion's Chromium has them.
        for (lang, q) in [("", "“”‘’"), ("en-US", "“”‘’"), ("zh-CN", "“”‘’"), ("zh-Hant-TW", "「」『』"), ("ja", "「」『』"), ("fr_CA", "«»”“"), ("de-AT", "„“‚‘"), ("pt-BR", "“”‘’"), ("pt-PT", "«»“”"), ("sr-Latn", "„”’’"), ("Zh-hant", "「」『』")] {
            assert_eq!(language_quotes(lang), q, "{lang}");
        }
    }
}
