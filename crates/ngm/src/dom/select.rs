//! CSS selectors: parsed, weighed (specificity) and matched against a
//! frame's elements the way Chromium would match them in a page that is
//! never hovered, focused or scrolled.

use std::collections::HashMap;

use super::{DomNode, Element};

/// The elements of a frame, in document order, with what matching needs:
/// parents, siblings, tag, id and classes. The page's `html` and `body`
/// come first, so selectors for them (and `:root`) apply.
pub struct Tree<'d> {
    pub nodes: Vec<TreeNode<'d>>,
    /// Where each element is in `nodes`, by address.
    index: HashMap<*const Element, usize>,
}

pub struct TreeNode<'d> {
    pub el: Option<&'d Element>,
    pub tag: String,
    pub id: Option<&'d str>,
    pub classes: Vec<&'d str>,
    pub parent: Option<usize>,
    prev: Option<usize>,
    next: Option<usize>,
    first_child: Option<usize>,
    /// Whether it holds text (for :empty).
    has_text: bool,
}

pub const HTML: usize = 0;
pub const BODY: usize = 1;

impl<'d> Tree<'d> {
    pub fn new(dom: &'d [DomNode]) -> Tree<'d> {
        let mut t = Tree { nodes: Vec::new(), index: HashMap::new() };
        let virt = |tag: &str, parent| TreeNode {
            el: None,
            tag: tag.into(),
            id: None,
            classes: Vec::new(),
            parent,
            prev: None,
            next: None,
            first_child: None,
            has_text: false,
        };
        t.nodes.push(virt("html", None));
        t.nodes.push(virt("body", Some(HTML)));
        t.nodes[HTML].first_child = Some(BODY);
        t.add_children(dom, BODY);
        t
    }

    /// The seconds CSS animations on `node` are at: its innermost
    /// sequence's, stamped on it or on what it is in (`Element::k`).
    pub fn clock(&self, node: usize) -> f64 {
        let mut at = Some(node);
        while let Some(n) = at {
            if let Some(k) = self.nodes[n].el.and_then(|e| e.k) {
                return k;
            }
            at = self.nodes[n].parent;
        }
        0.0
    }

    fn add_children(&mut self, dom: &'d [DomNode], parent: usize) {
        let mut prev: Option<usize> = None;
        for n in dom {
            match n {
                DomNode::Text(s) => {
                    if !s.is_empty() {
                        self.nodes[parent].has_text = true;
                    }
                }
                DomNode::Element(el) => {
                    let i = self.nodes.len();
                    let id = match el.a.get("id") {
                        Some(serde_json::Value::String(s)) => Some(s.as_str()),
                        _ => None,
                    };
                    let classes = match el.a.get("className").or_else(|| el.a.get("class")) {
                        Some(serde_json::Value::String(s)) => s.split_ascii_whitespace().collect(),
                        _ => Vec::new(),
                    };
                    self.nodes.push(TreeNode {
                        el: Some(el),
                        tag: el.t.to_ascii_lowercase(),
                        id,
                        classes,
                        parent: Some(parent),
                        prev,
                        next: None,
                        first_child: None,
                        has_text: false,
                    });
                    self.index.insert(el as *const Element, i);
                    match prev {
                        Some(p) => self.nodes[p].next = Some(i),
                        None => self.nodes[parent].first_child = Some(i),
                    }
                    prev = Some(i);
                    self.add_children(&el.c, i);
                }
            }
        }
    }

    pub fn of(&self, el: &Element) -> Option<usize> {
        self.index.get(&(el as *const Element)).copied()
    }

    pub fn attr(&self, node: usize, name: &str) -> Option<String> {
        let el = self.nodes[node].el?;
        let key = match name {
            "class" => {
                return el.a.get("className").or_else(|| el.a.get("class")).and_then(value_text);
            }
            "for" => "htmlFor",
            "tabindex" => "tabIndex",
            other => other,
        };
        el.a.get(key).and_then(value_text)
    }
}

fn value_text(v: &serde_json::Value) -> Option<String> {
    match v {
        serde_json::Value::String(s) => Some(s.clone()),
        serde_json::Value::Number(n) => Some(n.to_string()),
        serde_json::Value::Bool(true) => Some(String::new()),
        _ => None,
    }
}

// ---------------------------------------------------------------- selectors

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Combinator {
    Descendant,
    Child,
    Next,
    Later,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum AttrOp {
    Exists,
    Equals,
    Includes,
    Dash,
    Prefix,
    Suffix,
    Contains,
}

/// The pseudo-elements a frame can show: generated boxes (`::before`,
/// `::after`) and the first line or letter of a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PseudoElement {
    Before,
    After,
    FirstLine,
    FirstLetter,
    Marker,
}

#[derive(Clone, Debug)]
enum Simple {
    /// A pseudo-element (None: one a frame never shows: `::selection`,
    /// `::placeholder`…). It ends a selector.
    Element(Option<PseudoElement>),
    Type(String),
    Universal,
    Id(String),
    Class(String),
    Attr { name: String, op: AttrOp, value: String, fold: bool },
    /// :is() and :where() (weighed: :is; not: :where).
    Is(Vec<Complex>, bool),
    Not(Vec<Complex>),
    /// :has(): relative selectors, each starting at the element.
    Has(Vec<Complex>),
    Nth { a: i32, b: i32, last: bool, of_type: bool, of: Option<Vec<Complex>> },
    Root,
    Empty,
    /// The element :has() starts from.
    Scope,
    /// What never matches in a rendered frame: :hover, :focus, a
    /// pseudo-element… with the weight it adds.
    Never(u32),
    Always(u32),
}

/// A complex selector, left to right: `combinators[i]` joins
/// `compounds[i]` to `compounds[i + 1]`.
#[derive(Clone, Debug)]
pub struct Complex {
    compounds: Vec<Vec<Simple>>,
    combinators: Vec<Combinator>,
}

const ID: u32 = 1 << 20;
const CLASS: u32 = 1 << 10;
const TYPE: u32 = 1;

impl Complex {
    pub fn specificity(&self) -> u32 {
        self.compounds.iter().flatten().map(Simple::specificity).sum()
    }

    /// What the element it matches must have, if anything: `#id`,
    /// `.class` or a tag, so rules can be looked up by it.
    pub fn key(&self) -> Option<Key> {
        key_of(self.compounds.last()?)
    }

    pub fn matches(&self, tree: &Tree, node: usize) -> bool {
        self.match_at(tree, self.compounds.len() - 1, node, None)
    }

    /// The pseudo-element it selects, if it is one a frame can show.
    pub fn pseudo_element(&self) -> Option<PseudoElement> {
        self.compounds.last()?.iter().find_map(|s| match s {
            Simple::Element(pe) => *pe,
            _ => None,
        })
    }

    fn has_pseudo_element(&self) -> bool {
        self.compounds.iter().flatten().any(|s| matches!(s, Simple::Element(_)))
    }

    /// Whether it selects pseudo-element `pe` of `node`.
    pub fn matches_pseudo(&self, tree: &Tree, node: usize, pe: PseudoElement) -> bool {
        let last = self.compounds.len() - 1;
        self.pseudo_element() == Some(pe)
            && self.compounds[last].iter().all(|s| matches!(s, Simple::Element(_)) || s.matches(tree, node, None))
            && self.match_before(tree, last, node, None)
    }

    fn match_at(&self, tree: &Tree, at: usize, node: usize, scope: Option<usize>) -> bool {
        self.compounds[at].iter().all(|s| s.matches(tree, node, scope)) && self.match_before(tree, at, node, scope)
    }

    /// Whether what comes before compound `at` matches, from `node`.
    fn match_before(&self, tree: &Tree, at: usize, node: usize, scope: Option<usize>) -> bool {
        if at == 0 {
            return true;
        }
        let n = &tree.nodes[node];
        match self.combinators[at - 1] {
            Combinator::Child => n.parent.is_some_and(|p| self.match_at(tree, at - 1, p, scope)),
            Combinator::Descendant => {
                let mut p = n.parent;
                while let Some(x) = p {
                    if self.match_at(tree, at - 1, x, scope) {
                        return true;
                    }
                    p = tree.nodes[x].parent;
                }
                false
            }
            Combinator::Next => n.prev.is_some_and(|p| self.match_at(tree, at - 1, p, scope)),
            Combinator::Later => {
                let mut p = n.prev;
                while let Some(x) = p {
                    if self.match_at(tree, at - 1, x, scope) {
                        return true;
                    }
                    p = tree.nodes[x].prev;
                }
                false
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Key {
    Id(String),
    Class(String),
    Tag(String),
}

fn key_of(compound: &[Simple]) -> Option<Key> {
    let mut best = None;
    for s in compound {
        let k = match s {
            Simple::Id(id) => return Some(Key::Id(id.clone())),
            Simple::Class(c) => Some(Key::Class(c.clone())),
            Simple::Type(t) => Some(Key::Tag(t.clone())),
            Simple::Is(list, _) if list.len() == 1 => list[0].key(),
            _ => None,
        };
        best = match (best, k) {
            (None, k) => k,
            (Some(Key::Tag(_)), Some(k @ Key::Class(_))) => Some(k),
            (Some(Key::Tag(_)) | Some(Key::Class(_)), Some(k @ Key::Id(_))) => Some(k),
            (b, _) => b,
        };
    }
    best
}

fn max_specificity(list: &[Complex]) -> u32 {
    list.iter().map(Complex::specificity).max().unwrap_or(0)
}

impl Simple {
    fn specificity(&self) -> u32 {
        match self {
            Simple::Id(_) => ID,
            Simple::Class(_) | Simple::Attr { .. } | Simple::Root | Simple::Empty => CLASS,
            Simple::Type(_) | Simple::Element(_) => TYPE,
            Simple::Universal | Simple::Scope => 0,
            Simple::Is(list, weighed) => if *weighed { max_specificity(list) } else { 0 },
            Simple::Not(list) | Simple::Has(list) => max_specificity(list),
            Simple::Nth { of, .. } => CLASS + of.as_deref().map_or(0, max_specificity),
            Simple::Never(w) | Simple::Always(w) => *w,
        }
    }

    fn matches(&self, tree: &Tree, node: usize, scope: Option<usize>) -> bool {
        let n = &tree.nodes[node];
        match self {
            Simple::Type(t) => n.tag == *t,
            // Not the element itself (see `Complex::matches_pseudo`).
            Simple::Element(_) => false,
            Simple::Universal | Simple::Always(_) => true,
            Simple::Id(id) => n.id == Some(id.as_str()),
            Simple::Class(c) => n.classes.iter().any(|x| x == c),
            Simple::Attr { name, op, value, fold } => {
                let Some(have) = tree.attr(node, name) else { return false };
                let (have, value) = if *fold { (have.to_lowercase(), value.to_lowercase()) } else { (have, value.clone()) };
                match op {
                    AttrOp::Exists => true,
                    AttrOp::Equals => have == value,
                    AttrOp::Includes => have.split_ascii_whitespace().any(|w| w == value),
                    AttrOp::Dash => have == value || have.starts_with(&format!("{value}-")),
                    AttrOp::Prefix => !value.is_empty() && have.starts_with(&value),
                    AttrOp::Suffix => !value.is_empty() && have.ends_with(&value),
                    AttrOp::Contains => !value.is_empty() && have.contains(&value),
                }
            }
            Simple::Is(list, _) => list.iter().any(|c| c.match_at(tree, c.compounds.len() - 1, node, scope)),
            Simple::Not(list) => !list.iter().any(|c| c.match_at(tree, c.compounds.len() - 1, node, scope)),
            Simple::Has(list) => {
                // Whatever a relative selector reaches comes after the element
                // in document order: descendants and later siblings.
                let end = subtree_end(tree, n.parent.unwrap_or(node));
                (node + 1..end).any(|x| list.iter().any(|c| c.match_at(tree, c.compounds.len() - 1, x, Some(node))))
            }
            Simple::Nth { a, b, last, of_type, of } => {
                let counts = |x: usize| {
                    if *of_type && tree.nodes[x].tag != n.tag {
                        return false;
                    }
                    of.as_ref().is_none_or(|list| list.iter().any(|c| c.matches(tree, x)))
                };
                if !counts(node) {
                    return false;
                }
                let mut pos = 1;
                let mut s = if *last { n.next } else { n.prev };
                while let Some(x) = s {
                    if counts(x) {
                        pos += 1;
                    }
                    s = if *last { tree.nodes[x].next } else { tree.nodes[x].prev };
                }
                nth(*a, *b, pos)
            }
            Simple::Root => node == HTML,
            Simple::Empty => n.first_child.is_none() && !n.has_text,
            Simple::Scope => scope.map_or(node == HTML, |s| s == node),
            Simple::Never(_) => false,
        }
    }
}

/// One past the last node inside `node`.
fn subtree_end(tree: &Tree, node: usize) -> usize {
    let mut x = node;
    loop {
        if let Some(next) = tree.nodes[x].next {
            return next;
        }
        match tree.nodes[x].parent {
            Some(p) => x = p,
            None => return tree.nodes.len(),
        }
    }
}

fn nth(a: i32, b: i32, pos: i32) -> bool {
    if a == 0 {
        return pos == b;
    }
    let d = pos - b;
    d % a == 0 && d / a >= 0
}

// ---------------------------------------------------------------- parsing

struct Parser<'a> {
    s: Vec<char>,
    at: usize,
    _source: &'a str,
}

/// A selector list; None if any part of it is invalid (and the rule with
/// it dropped, as browsers do).
pub fn parse_list(s: &str) -> Option<Vec<Complex>> {
    let mut p = Parser { s: s.chars().collect(), at: 0, _source: s };
    let list = p.list(false, false)?;
    p.ws();
    (p.at == p.s.len()).then_some(list)
}

impl Parser<'_> {
    fn peek(&self) -> Option<char> {
        self.s.get(self.at).copied()
    }

    fn peek_at(&self, k: usize) -> Option<char> {
        self.s.get(self.at + k).copied()
    }

    fn ws(&mut self) -> bool {
        let start = self.at;
        while self.peek().is_some_and(char::is_whitespace) {
            self.at += 1;
        }
        self.at > start
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(c) {
            self.at += 1;
            true
        } else {
            false
        }
    }

    /// A comma-separated list, up to `)` or the end. Forgiving lists drop
    /// the selectors they can't read instead of failing.
    fn list(&mut self, forgiving: bool, relative: bool) -> Option<Vec<Complex>> {
        let mut out = Vec::new();
        loop {
            self.ws();
            let start = self.at;
            match self.complex(relative) {
                Some(c) => out.push(c),
                None if forgiving => {
                    // Skip to the next comma or the end of the list.
                    self.at = start;
                    self.skip_selector();
                }
                None => return None,
            }
            self.ws();
            match self.peek() {
                Some(',') => self.at += 1,
                _ => return Some(out),
            }
        }
    }

    fn skip_selector(&mut self) {
        let mut depth = 0;
        while let Some(c) = self.peek() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' if depth == 0 => return,
                ')' | ']' => depth -= 1,
                ',' if depth == 0 => return,
                '\\' => self.at += 1,
                _ => {}
            }
            self.at += 1;
        }
    }

    fn combinator(&mut self) -> Option<Combinator> {
        let c = match self.peek()? {
            '>' => Combinator::Child,
            '+' => Combinator::Next,
            '~' => Combinator::Later,
            _ => return None,
        };
        self.at += 1;
        Some(c)
    }

    fn complex(&mut self, relative: bool) -> Option<Complex> {
        let mut compounds = Vec::new();
        let mut combinators = Vec::new();
        if relative {
            compounds.push(vec![Simple::Scope]);
            self.ws();
            combinators.push(self.combinator().unwrap_or(Combinator::Descendant));
            self.ws();
        }
        loop {
            let compound = self.compound()?;
            if compound.is_empty() {
                return None;
            }
            let ends = compound.iter().any(|s| matches!(s, Simple::Element(_)));
            compounds.push(compound);
            let spaced = self.ws();
            match self.peek() {
                None | Some(',') | Some(')') => break,
                // A pseudo-element ends the selector.
                _ if ends => return None,
                _ => {}
            }
            match self.combinator() {
                Some(c) => {
                    combinators.push(c);
                    self.ws();
                }
                None if spaced => combinators.push(Combinator::Descendant),
                None => return None,
            }
        }
        Some(Complex { compounds, combinators })
    }

    fn ident(&mut self) -> Option<String> {
        let mut out = String::new();
        while let Some(c) = self.peek() {
            if c == '\\' {
                self.at += 1;
                let mut hex = String::new();
                while hex.len() < 6 && self.peek().is_some_and(|c| c.is_ascii_hexdigit()) {
                    hex.push(self.peek()?);
                    self.at += 1;
                }
                if hex.is_empty() {
                    out.push(self.peek()?);
                    self.at += 1;
                } else {
                    out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?).unwrap_or('\u{fffd}'));
                    // One white space ends the escape.
                    if self.peek().is_some_and(char::is_whitespace) {
                        self.at += 1;
                    }
                }
            } else if c.is_alphanumeric() || c == '-' || c == '_' || !c.is_ascii() {
                out.push(c);
                self.at += 1;
            } else {
                break;
            }
        }
        (!out.is_empty()).then_some(out)
    }

    fn compound(&mut self) -> Option<Vec<Simple>> {
        let mut out = Vec::new();
        // After a pseudo-element, whether pseudo-classes may follow it.
        let mut after: Option<bool> = None;
        loop {
            if let Some(classes) = after {
                match self.peek() {
                    Some(':') if classes && self.peek_at(1) != Some(':') => {}
                    None | Some(',' | ')') => return Some(out),
                    Some(c) if c.is_whitespace() => return Some(out),
                    _ => return None,
                }
            }
            match self.peek() {
                Some('*') => {
                    self.at += 1;
                    out.push(Simple::Universal);
                }
                Some('#') => {
                    self.at += 1;
                    out.push(Simple::Id(self.ident()?));
                }
                Some('.') => {
                    self.at += 1;
                    out.push(Simple::Class(self.ident()?));
                }
                Some('[') => {
                    self.at += 1;
                    out.push(self.attribute()?);
                }
                Some(':') => {
                    self.at += 1;
                    let (simple, classes) = self.pseudo()?;
                    if matches!(simple, Simple::Element(_)) {
                        after = Some(classes || after == Some(true));
                    }
                    out.push(simple);
                }
                Some('|') => return None,
                Some(c) if c.is_alphabetic() || c == '_' || c == '\\' || c == '-' || !c.is_ascii() => {
                    if !out.is_empty() {
                        return None;
                    }
                    out.push(Simple::Type(self.ident()?.to_ascii_lowercase()));
                }
                _ => return Some(out),
            }
        }
    }

    fn string_or_ident(&mut self) -> Option<String> {
        match self.peek()? {
            q @ ('"' | '\'') => {
                self.at += 1;
                let mut out = String::new();
                loop {
                    let c = self.peek()?;
                    self.at += 1;
                    if c == q {
                        return Some(out);
                    }
                    if c == '\\' {
                        out.push(self.peek()?);
                        self.at += 1;
                    } else {
                        out.push(c);
                    }
                }
            }
            _ => self.ident(),
        }
    }

    fn attribute(&mut self) -> Option<Simple> {
        self.ws();
        let name = self.ident()?.to_ascii_lowercase();
        self.ws();
        let op = match (self.peek()?, self.peek_at(1)) {
            (']', _) => {
                self.at += 1;
                return Some(Simple::Attr { name, op: AttrOp::Exists, value: String::new(), fold: false });
            }
            ('=', _) => AttrOp::Equals,
            ('~', Some('=')) => AttrOp::Includes,
            ('|', Some('=')) => AttrOp::Dash,
            ('^', Some('=')) => AttrOp::Prefix,
            ('$', Some('=')) => AttrOp::Suffix,
            ('*', Some('=')) => AttrOp::Contains,
            _ => return None,
        };
        self.at += if op == AttrOp::Equals { 1 } else { 2 };
        self.ws();
        let value = self.string_or_ident().or_else(|| {
            // Numbers and the like, unquoted.
            let mut v = String::new();
            while let Some(c) = self.peek().filter(|c| !c.is_whitespace() && *c != ']') {
                v.push(c);
                self.at += 1;
            }
            (!v.is_empty()).then_some(v)
        })?;
        self.ws();
        let mut fold = false;
        if let Some(c) = self.peek().filter(|c| matches!(c, 'i' | 'I' | 's' | 'S')) {
            fold = c.eq_ignore_ascii_case(&'i');
            self.at += 1;
            self.ws();
        }
        self.eat(']').then_some(Simple::Attr { name, op, value, fold })
    }

    /// The raw text up to the `)` that closes the current parenthesis.
    fn raw_argument(&mut self) -> Option<String> {
        let mut depth = 0;
        let mut out = String::new();
        loop {
            let c = self.peek()?;
            match c {
                '(' => depth += 1,
                ')' if depth == 0 => {
                    self.at += 1;
                    return Some(out);
                }
                ')' => depth -= 1,
                _ => {}
            }
            out.push(c);
            self.at += 1;
        }
    }

    /// A pseudo-class or pseudo-element, after its first `:`; and, for a
    /// pseudo-element, whether pseudo-classes may follow it (Chromium
    /// takes them only after `::selection` and the `-webkit-` ones).
    fn pseudo(&mut self) -> Option<(Simple, bool)> {
        let element = self.eat(':');
        let name = self.ident()?.to_ascii_lowercase();
        let functional = self.eat('(');
        if element || matches!(name.as_str(), "before" | "after" | "first-line" | "first-letter") {
            if functional {
                self.raw_argument()?;
            }
            const KNOWN: &[&str] = &[
                "before", "after", "first-line", "first-letter", "placeholder", "selection", "marker", "backdrop",
                "file-selector-button", "cue", "part", "slotted", "highlight", "target-text", "spelling-error",
                "grammar-error", "details-content", "view-transition", "view-transition-group", "view-transition-image-pair",
                "view-transition-old", "view-transition-new", "scroll-marker", "scroll-marker-group", "scroll-button",
                "column", "picker", "picker-icon", "checkmark",
            ];
            // Chromium accepts any -webkit- pseudo-element and no other prefix.
            if !KNOWN.contains(&name.as_str()) && !name.starts_with("-webkit-") {
                return None;
            }
            let pe = match name.as_str() {
                "before" => Some(PseudoElement::Before),
                "after" => Some(PseudoElement::After),
                "first-line" => Some(PseudoElement::FirstLine),
                "first-letter" => Some(PseudoElement::FirstLetter),
                "marker" => Some(PseudoElement::Marker),
                _ => None,
            };
            return Some((Simple::Element(pe), name == "selection" || name.starts_with("-webkit-")));
        }
        let simple = self.pseudo_class(&name, functional)?;
        Some((simple, false))
    }

    fn pseudo_class(&mut self, name: &str, functional: bool) -> Option<Simple> {
        if functional {
            return Some(match name {
                // Pseudo-elements aren't taken inside: forgiving lists drop
                // them, the others fail.
                "is" | "matches" | "-webkit-any" | "any" => {
                    let list = self.list(true, false)?;
                    self.eat(')').then_some(())?;
                    Simple::Is(list.into_iter().filter(|c| !c.has_pseudo_element()).collect(), true)
                }
                "where" => {
                    let list = self.list(true, false)?;
                    self.eat(')').then_some(())?;
                    Simple::Is(list.into_iter().filter(|c| !c.has_pseudo_element()).collect(), false)
                }
                "not" => {
                    let list = self.list(false, false)?;
                    self.eat(')').then_some(())?;
                    list.iter().all(|c| !c.has_pseudo_element()).then_some(())?;
                    Simple::Not(list)
                }
                "has" => {
                    let list = self.list(false, true)?;
                    self.eat(')').then_some(())?;
                    list.iter().all(|c| !c.has_pseudo_element()).then_some(())?;
                    Simple::Has(list)
                }
                "nth-child" | "nth-last-child" | "nth-of-type" | "nth-last-of-type" => {
                    let raw = self.raw_argument()?;
                    let (formula, of) = match raw.find(" of ") {
                        Some(i) if name.ends_with("child") => {
                            let of = parse_list(&raw[i + 4..])?;
                            of.iter().all(|c| !c.has_pseudo_element()).then_some(())?;
                            (raw[..i].to_string(), Some(of))
                        }
                        _ => (raw, None),
                    };
                    let (a, b) = an_b(&formula)?;
                    Simple::Nth { a, b, last: name.contains("last"), of_type: name.ends_with("of-type"), of }
                }
                "dir" => {
                    let arg = self.raw_argument()?;
                    if arg.trim() == "ltr" { Simple::Always(CLASS) } else { Simple::Never(CLASS) }
                }
                "lang" | "state" | "host" | "host-context" | "active-view-transition-type" => {
                    self.raw_argument()?;
                    Simple::Never(CLASS)
                }
                _ => return None,
            });
        }
        Some(match name {
            "first-child" => Simple::Nth { a: 0, b: 1, last: false, of_type: false, of: None },
            "last-child" => Simple::Nth { a: 0, b: 1, last: true, of_type: false, of: None },
            "only-child" => Simple::Is(
                vec![Complex {
                    compounds: vec![vec![
                        Simple::Nth { a: 0, b: 1, last: false, of_type: false, of: None },
                        Simple::Nth { a: 0, b: 1, last: true, of_type: false, of: None },
                    ]],
                    combinators: vec![],
                }],
                false,
            )
            .with_weight(CLASS),
            "first-of-type" => Simple::Nth { a: 0, b: 1, last: false, of_type: true, of: None },
            "last-of-type" => Simple::Nth { a: 0, b: 1, last: true, of_type: true, of: None },
            "only-of-type" => Simple::Is(
                vec![Complex {
                    compounds: vec![vec![
                        Simple::Nth { a: 0, b: 1, last: false, of_type: true, of: None },
                        Simple::Nth { a: 0, b: 1, last: true, of_type: true, of: None },
                    ]],
                    combinators: vec![],
                }],
                false,
            )
            .with_weight(CLASS),
            "root" => Simple::Root,
            "scope" => Simple::Scope,
            "empty" => Simple::Empty,
            "defined" => Simple::Always(CLASS),
            "hover" | "focus" | "focus-visible" | "focus-within" | "active" | "visited" | "link" | "any-link" | "target"
            | "checked" | "disabled" | "enabled" | "required" | "optional" | "invalid" | "valid" | "user-invalid"
            | "user-valid" | "placeholder-shown" | "read-only" | "read-write" | "default" | "indeterminate"
            | "autofill" | "-webkit-autofill" | "open" | "closed" | "popover-open" | "modal" | "fullscreen"
            | "in-range" | "out-of-range" | "playing" | "paused" | "seeking" | "buffering" | "stalled" | "muted"
            | "volume-locked" | "target-within" | "picture-in-picture" | "first" | "left" | "right" | "blank"
            | "local-link" | "current" | "past" | "future" | "has-slotted" | "xr-overlay" | "-webkit-any-link"
            | "-webkit-full-screen" | "host"
            // After ::selection and the scroll bar's pseudo-elements.
            | "window-inactive" | "horizontal" | "vertical" | "decrement" | "increment" | "start" | "end"
            | "double-button" | "single-button" | "no-button" | "corner-present" => Simple::Never(CLASS),
            _ => return None,
        })
    }
}

impl Simple {
    /// An :is() that weighs a set amount, as :only-child does.
    fn with_weight(self, w: u32) -> Simple {
        match self {
            Simple::Is(list, _) => Simple::Is(
                vec![Complex {
                    compounds: vec![vec![Simple::Is(list, false), Simple::Always(w)]],
                    combinators: vec![],
                }],
                true,
            ),
            other => other,
        }
    }
}

/// `2n+1`, `odd`, `-n + 3`, `5`.
fn an_b(s: &str) -> Option<(i32, i32)> {
    let s: String = s.chars().filter(|c| !c.is_whitespace()).collect::<String>().to_ascii_lowercase();
    match s.as_str() {
        "odd" => return Some((2, 1)),
        "even" => return Some((2, 0)),
        _ => {}
    }
    match s.find('n') {
        None => Some((0, s.parse().ok()?)),
        Some(i) => {
            let a = match &s[..i] {
                "" | "+" => 1,
                "-" => -1,
                n => n.parse().ok()?,
            };
            let rest = &s[i + 1..];
            let b = if rest.is_empty() { 0 } else { rest.trim_start_matches('+').parse().ok()? };
            Some((a, b))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(json: &str) -> Vec<DomNode> {
        serde_json::from_str(json).unwrap()
    }

    #[test]
    fn matching() {
        let dom = tree(
            r##"[{"t":"div","a":{"className":"a b","id":"x"},"c":[
                {"t":"span","a":{"className":"c"}},
                {"t":"p","a":{"data-state":"open"},"c":["hi"]},
                {"t":"span","a":{"className":"w-[calc(100%-2rem)] sm:flex"}}]}]"##,
        );
        let t = Tree::new(&dom);
        let m = |sel: &str, node: usize| parse_list(sel).unwrap().iter().any(|c| c.matches(&t, node));
        // nodes: 0 html, 1 body, 2 div, 3 span, 4 p, 5 span
        assert!(m(".a.b", 2));
        assert!(m("#x > .c", 3));
        assert!(m("body div span", 3));
        assert!(!m("div > div span", 3));
        assert!(m(".c + p", 4));
        assert!(m(".c ~ span", 5));
        assert!(m("[data-state=open]", 4));
        assert!(m(":where(.a > :not(:last-child))", 3));
        assert!(!m(":where(.a > :not(:last-child))", 5));
        assert!(m(r".w-\[calc\(100\%-2rem\)\]", 5));
        assert!(m(r".sm\:flex", 5));
        assert!(m("span:nth-child(odd)", 5));
        assert!(m("span:nth-of-type(2)", 5));
        assert!(m(":root", 0));
        assert!(m("div:has(> p)", 2));
        assert!(!m("div:has(> div)", 2));
        assert!(m(".c:empty", 3));
        assert!(!m("p:empty", 4));
        assert!(!m(".a:hover", 2));
        assert!(parse_list("a::-moz-focus-inner").is_none());
        assert!(parse_list("a::-webkit-scrollbar").is_some());
        let s = |sel: &str| parse_list(sel).unwrap()[0].specificity();
        assert_eq!(s("#x .a:hover span"), ID + 2 * CLASS + TYPE);
        assert_eq!(s(":where(#x) .a"), CLASS);
        assert_eq!(s(":is(#x, .a) p"), ID + TYPE);
        assert_eq!(s("li:only-child"), CLASS + TYPE);
    }

    #[test]
    fn pseudo_elements() {
        let dom = tree(r##"[{"t":"div","a":{"className":"a"},"c":[{"t":"span"}]}]"##);
        let t = Tree::new(&dom);
        let one = |sel: &str| parse_list(sel).map(|l| l[0].clone());
        // nodes: 0 html, 1 body, 2 div, 3 span
        let before = one(".a::before").unwrap();
        assert!(!before.matches(&t, 2));
        assert!(before.matches_pseudo(&t, 2, PseudoElement::Before));
        assert!(!before.matches_pseudo(&t, 2, PseudoElement::After));
        assert!(one("div > span:after").unwrap().matches_pseudo(&t, 3, PseudoElement::After));
        assert!(one("::BEFORE").unwrap().matches_pseudo(&t, 3, PseudoElement::Before));
        assert_eq!(before.specificity(), CLASS + TYPE);
        // Nothing may follow a pseudo-element (Chromium drops the rule)...
        for bad in ["div::before:hover", "div::before.x", "div::before span", "div::before > span", "div::before::after", "a, div::before span", ":not(::before)", "::placeholder:hover"] {
            assert!(parse_list(bad).is_none(), "{bad}");
        }
        // ...except pseudo-classes after these.
        assert!(parse_list("div::-webkit-scrollbar:hover").is_some());
        assert!(parse_list("div::selection:window-inactive").is_some());
        // Inside :is(), it is dropped, and matches nothing.
        let is = one(":is(::before)").unwrap();
        assert!(!is.matches(&t, 2) && !is.matches_pseudo(&t, 2, PseudoElement::Before));
    }
}
