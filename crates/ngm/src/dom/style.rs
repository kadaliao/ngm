//! From an element's declarations to its computed style: the browser's
//! defaults for the tag, then the element's own declarations (shorthands
//! expanded, `var()` substituted), then inheritance from the parent.

use std::collections::HashSet;

/// Style maps are read and built for every element every frame: hashed
/// with FxHash, not SipHash (nothing here comes from an attacker).
pub type HashMap<K, V> = std::collections::HashMap<K, V, rustc_hash::FxBuildHasher>;
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::css::{self, Length, Rgba, Shadow, Units};
use crate::display::{Breaks, Indent, Leading, LineBreak, LineStyle, OverflowWrap, Thickness, WordBreak, WrapStyle};
use super::sheet::Registered;

/// Whether `clip: rect(top, right, bottom, left)` leaves nothing: its
/// bottom at or above its top, or its right at or left of its left.
fn clipped_away(clip: &str, u: &Units) -> bool {
    let Some(inside) = clip.trim().strip_prefix("rect(").and_then(|r| r.strip_suffix(')')) else { return false };
    let parts: Vec<&str> = if inside.contains(',') { css::split(inside, ',') } else { css::split(inside, ' ') };
    let px: Vec<Option<f32>> = parts.iter().map(|p| css::length(p.trim()).filter(|l| !matches!(l, Length::Auto | Length::Percent(_))).and_then(|l| l.px(u, 0.0))).collect();
    match px.as_slice() {
        [Some(t), Some(r), Some(b), Some(l)] => b <= t || r <= l,
        _ => false,
    }
}

/// Whether `clip-path: inset()` in percentages leaves nothing: its top
/// and bottom, or its left and right, adding up to 100% or more.
fn inset_away(clip: &str) -> bool {
    let Some(inside) = clip.trim().strip_prefix("inset(").and_then(|r| r.strip_suffix(')')) else { return false };
    let lengths: Vec<&str> = css::split(inside.split(" round ").next().unwrap_or(""), ' ');
    let pct: Vec<Option<f32>> = lengths.iter().map(|p| p.trim().strip_suffix('%').and_then(|n| n.parse().ok())).collect();
    let [t, r, b, l] = match pct.as_slice() {
        [Some(a)] => [*a; 4],
        [Some(a), Some(b)] => [*a, *b, *a, *b],
        [Some(a), Some(b), Some(c)] => [*a, *b, *c, *b],
        [Some(a), Some(b), Some(c), Some(d)] => [*a, *b, *c, *d],
        _ => return false,
    };
    t + b >= 100.0 || l + r >= 100.0
}

/// Properties React writes as bare numbers, without "px".
const UNITLESS: &[&str] = &[
    "animationIterationCount", "aspectRatio", "borderImageOutset", "borderImageSlice", "borderImageWidth", "boxFlex",
    "boxFlexGroup", "boxOrdinalGroup", "columnCount", "columns", "flex", "flexGrow", "flexPositive", "flexShrink",
    "flexNegative", "flexOrder", "gridArea", "gridRow", "gridRowEnd", "gridRowSpan", "gridRowStart", "gridColumn",
    "gridColumnEnd", "gridColumnSpan", "gridColumnStart", "fontWeight", "lineClamp", "lineHeight", "opacity", "order",
    "orphans", "scale", "tabSize", "widows", "zIndex", "zoom", "fillOpacity", "floodOpacity", "stopOpacity",
    "strokeDasharray", "strokeDashoffset", "strokeMiterlimit", "strokeOpacity", "strokeWidth",
];

/// A React style object as CSS declarations, in order: numbers get "px"
/// where React would add it; null, booleans and "" are dropped.
pub fn declarations(style: &Map<String, Value>) -> Vec<(String, String)> {
    style
        .iter()
        .filter_map(|(k, v)| {
            let value = match v {
                Value::Number(n) => {
                    let f = n.as_f64()?;
                    // React's list holds the vendor-prefixed names too.
                    let bare = ["Webkit", "Moz", "ms", "O"].iter().find_map(|p| k.strip_prefix(p).filter(|r| r.starts_with(char::is_uppercase))).map(|r| r[..1].to_lowercase() + &r[1..]);
                    let unitless = UNITLESS.contains(&bare.as_deref().unwrap_or(k));
                    if k.starts_with("--") || unitless || f == 0.0 { format!("{f}") } else { format!("{f}px") }
                }
                Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
                _ => return None,
            };
            // React accepts vendor prefixes in both cases; CSS names them in camelCase here.
            let key = k.strip_prefix("Webkit").or_else(|| k.strip_prefix("webkit")).map_or_else(|| k.clone(), |rest| format!("webkit{rest}"));
            Some((key, value))
        })
        .collect()
}

/// `var(--name, fallback)` replaced by what `lookup` gives, at any depth;
/// None if a variable is missing and has no fallback.
fn substitute(value: &str, lookup: &dyn Fn(&str) -> Option<String>, depth: u32) -> Option<String> {
    if !value.contains("var(") {
        return Some(value.to_string());
    }
    if depth > 32 {
        return None;
    }
    let start = value.find("var(")?;
    let mut level = 0;
    let mut end = None;
    for (i, c) in value[start + 3..].char_indices() {
        match c {
            '(' => level += 1,
            ')' => {
                level -= 1;
                if level == 0 {
                    end = Some(start + 3 + i);
                    break;
                }
            }
            _ => {}
        }
    }
    let end = end?;
    let inner = &value[start + 4..end];
    let (name, fallback) = match inner.find(',') {
        Some(i) => (inner[..i].trim(), Some(inner[i + 1..].trim())),
        None => (inner.trim(), None),
    };
    let replacement = match lookup(name) {
        Some(v) => v,
        None => substitute(fallback?, lookup, depth + 1)?,
    };
    let replaced = format!("{}{}{}", &value[..start], replacement, &value[end + 1..]);
    substitute(&replaced, lookup, depth + 1)
}

/// Custom properties as an element ends up with them: its own (resolved
/// against each other), what it inherits, and registered initial values.
struct Vars<'a> {
    own: HashMap<&'a str, &'a str>,
    inherited: &'a HashMap<String, String>,
    registry: &'a std::collections::HashMap<String, Registered>,
    resolved: std::cell::RefCell<HashMap<String, Option<String>>>,
    busy: std::cell::RefCell<HashSet<String>>,
}

impl Vars<'_> {
    fn get(&self, name: &str) -> Option<String> {
        if let Some(raw) = self.own.get(name) {
            if let Some(done) = self.resolved.borrow().get(name) {
                return done.clone();
            }
            // A cycle makes every property in it invalid.
            if !self.busy.borrow_mut().insert(name.to_string()) {
                return None;
            }
            let v = substitute(raw, &|n| self.get(n), 0);
            self.busy.borrow_mut().remove(name);
            // An invalid value is the property's initial one.
            let v = v.or_else(|| self.registry.get(name).and_then(|r| r.initial.clone()));
            self.resolved.borrow_mut().insert(name.to_string(), v.clone());
            return v;
        }
        match self.registry.get(name) {
            Some(r) if !r.inherits => r.initial.clone(),
            Some(r) => self.inherited.get(name).cloned().or_else(|| r.initial.clone()),
            None => self.inherited.get(name).cloned(),
        }
    }
}

/// Sides in CSS order: top, right, bottom, left.
const SIDES: [&str; 4] = ["Top", "Right", "Bottom", "Left"];
const CORNERS: [&str; 4] = ["TopLeft", "TopRight", "BottomRight", "BottomLeft"];

/// One to four values for the four sides, CSS's way.
fn four(value: &str) -> Option<[String; 4]> {
    let v: Vec<&str> = css::split(value, ' ');
    let (t, r, b, l) = match v.as_slice() {
        [a] => (a, a, a, a),
        [a, b] => (a, b, a, b),
        [a, b, c] => (a, b, c, b),
        [a, b, c, d] => (a, b, c, d),
        _ => return None,
    };
    Some([t.to_string(), r.to_string(), b.to_string(), l.to_string()])
}

const BORDER_STYLES: &[&str] = &["none", "hidden", "dotted", "dashed", "solid", "double", "groove", "ridge", "inset", "outset"];

/// `2px solid red` as (width, style, color), each if given.
fn border_parts(value: &str) -> (Option<String>, Option<String>, Option<String>) {
    let (mut w, mut s, mut c) = (None, None, None);
    for part in css::split(value, ' ') {
        if BORDER_STYLES.contains(&part) {
            s = Some(part.to_string());
        } else if matches!(part, "thin" | "medium" | "thick") || css::length(part).is_some() {
            w = Some(part.to_string());
        } else {
            c = Some(part.to_string());
        }
    }
    (w, s, c)
}

/// The longhands a declaration sets.
/// A grid value's parts: strings, `[names]`, functions and `/` whole.
fn grid_tokens(v: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut depth, mut quote) = (0i32, None);
    for c in v.chars() {
        match (quote, c) {
            (Some(q), _) => {
                cur.push(c);
                if c == q {
                    quote = None;
                }
            }
            (None, '"' | '\'') => {
                quote = Some(c);
                cur.push(c);
            }
            (None, '(' | '[') => {
                depth += 1;
                cur.push(c);
            }
            (None, ')' | ']') => {
                depth -= 1;
                cur.push(c);
            }
            (None, '/') if depth == 0 => {
                if !cur.trim().is_empty() {
                    out.push(std::mem::take(&mut cur).trim().to_string());
                }
                cur.clear();
                out.push("/".into());
            }
            (None, _) if depth == 0 && c.is_whitespace() => {
                if !cur.trim().is_empty() {
                    out.push(std::mem::take(&mut cur).trim().to_string());
                }
                cur.clear();
            }
            _ => cur.push(c),
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out
}

/// `grid-template` as rows, columns and areas. With strings, each is a
/// row of areas, with its size after it (auto if none) and line names
/// around it; the names after one row and before the next name the same
/// line. None for what isn't that.
fn grid_template(t: &[String]) -> Option<[String; 3]> {
    if t.len() == 1 && t[0] == "none" {
        return Some(["none".into(), "none".into(), "none".into()]);
    }
    let slash = t.iter().position(|x| x == "/");
    let (left, right) = match slash {
        Some(i) => (&t[..i], Some(&t[i + 1..])),
        None => (t, None),
    };
    let string = |x: &str| x.starts_with('"') || x.starts_with('\'');
    if !left.iter().any(|x| string(x)) {
        let right = right.filter(|r| !r.is_empty() && !r.contains(&"/".to_string()))?;
        return (!left.is_empty()).then(|| [left.join(" "), right.join(" "), "none".into()]);
    }
    let mut lines: Vec<Vec<&str>> = vec![Vec::new()];
    let (mut sizes, mut rows) = (Vec::new(), Vec::new());
    let mut i = 0;
    while i < left.len() {
        let x = &left[i];
        if let Some(names) = x.strip_prefix('[').and_then(|x| x.strip_suffix(']')) {
            lines.last_mut()?.extend(names.split_whitespace());
        } else if string(x) {
            rows.push(x.clone());
            let size = left.get(i + 1).filter(|y| !string(y) && !y.starts_with('['));
            sizes.push(size.map_or("auto", |s| s.as_str()));
            if size.is_some() {
                i += 1;
            }
            lines.push(Vec::new());
        } else {
            return None;
        }
        i += 1;
    }
    // In this form no track repeats.
    let columns = match right {
        Some(r) if !r.is_empty() && !r.iter().any(|x| x == "/" || x.starts_with("repeat(")) => r.join(" "),
        Some(_) => return None,
        None => "none".into(),
    };
    if sizes.iter().any(|s| s.starts_with("repeat(")) || !super::support::areas_valid_value(&rows.join(" ")) {
        return None;
    }
    let names = |k: usize| if lines[k].is_empty() { String::new() } else { format!("[{}] ", lines[k].join(" ")) };
    let tracks: String = (0..sizes.len()).map(|k| format!("{}{} ", names(k), sizes[k])).collect::<String>() + &names(sizes.len());
    Some([tracks.trim().to_string(), columns, rows.join(" ")])
}

/// The `grid` shorthand's longhands: a grid-template, or rows and
/// columns with one side `auto-flow` (and `dense`), its size the
/// implicit tracks'.
fn grid_shorthand(v: &str) -> Option<Vec<(&'static str, String)>> {
    let t = grid_tokens(v);
    let flow = |side: &[String]| side.iter().any(|x| x == "auto-flow");
    let rest = |side: &[String]| {
        let r: Vec<&str> = side.iter().map(String::as_str).filter(|x| !matches!(*x, "auto-flow" | "dense")).collect();
        if r.is_empty() { "auto".to_string() } else { r.join(" ") }
    };
    let dense = |side: &[String]| if side.iter().any(|x| x == "dense") { " dense" } else { "" };
    let none = || "none".to_string();
    let auto = || "auto".to_string();
    let out = match t.iter().position(|x| x == "/") {
        Some(i) if flow(&t[i + 1..]) && !flow(&t[..i]) => {
            let (l, r) = (&t[..i], &t[i + 1..]);
            vec![("gridTemplateRows", l.join(" ")), ("gridTemplateColumns", none()), ("gridTemplateAreas", none()), ("gridAutoFlow", format!("column{}", dense(r))), ("gridAutoRows", auto()), ("gridAutoColumns", rest(r))]
        }
        Some(i) if flow(&t[..i]) && !flow(&t[i + 1..]) => {
            let (l, r) = (&t[..i], &t[i + 1..]);
            vec![("gridTemplateRows", none()), ("gridTemplateColumns", r.join(" ")), ("gridTemplateAreas", none()), ("gridAutoFlow", format!("row{}", dense(l))), ("gridAutoRows", rest(l)), ("gridAutoColumns", auto())]
        }
        _ if t.iter().any(|x| x == "auto-flow" || x == "dense") => return None,
        _ => {
            let [rows, columns, areas] = grid_template(&t)?;
            vec![("gridTemplateRows", rows), ("gridTemplateColumns", columns), ("gridTemplateAreas", areas), ("gridAutoFlow", "row".into()), ("gridAutoRows", auto()), ("gridAutoColumns", auto())]
        }
    };
    Some(out)
}

fn expand(name: &str, value: &str, out: &mut HashMap<String, String>) {
    let mut set = |k: &str, v: &str| {
        out.insert(k.to_string(), v.to_string());
    };
    match name {
        "margin" | "padding" => {
            if let Some(v) = four(value) {
                for (side, v) in SIDES.iter().zip(&v) {
                    set(&format!("{name}{side}"), v);
                }
            }
        }
        "inset" => {
            if let Some(v) = four(value) {
                for (side, v) in SIDES.iter().zip(&v) {
                    set(&side.to_lowercase(), v);
                }
            }
        }
        "marginInline" | "paddingInline" | "marginBlock" | "paddingBlock" | "insetInline" | "insetBlock" => {
            let v = css::split(value, ' ');
            let (a, b) = (v.first().copied().unwrap_or("0"), v.get(1).or(v.first()).copied().unwrap_or("0"));
            let base = name.trim_end_matches("Inline").trim_end_matches("Block");
            let (s, e) = if name.ends_with("Inline") { ("Left", "Right") } else { ("Top", "Bottom") };
            if base == "inset" {
                set(&s.to_lowercase(), a);
                set(&e.to_lowercase(), b);
            } else {
                set(&format!("{base}{s}"), a);
                set(&format!("{base}{e}"), b);
            }
        }
        "marginInlineStart" => set("marginLeft", value),
        "marginInlineEnd" => set("marginRight", value),
        "marginBlockStart" => set("marginTop", value),
        "marginBlockEnd" => set("marginBottom", value),
        "paddingInlineStart" => set("paddingLeft", value),
        "paddingInlineEnd" => set("paddingRight", value),
        "paddingBlockStart" => set("paddingTop", value),
        "paddingBlockEnd" => set("paddingBottom", value),
        "insetInlineStart" => set("left", value),
        "insetInlineEnd" => set("right", value),
        "border" | "borderTop" | "borderRight" | "borderBottom" | "borderLeft" => {
            let (w, s, c) = border_parts(value);
            let sides: Vec<&str> = if name == "border" { SIDES.to_vec() } else { vec![&name[6..]] };
            for side in sides {
                set(&format!("border{side}Width"), w.as_deref().unwrap_or("medium"));
                set(&format!("border{side}Style"), s.as_deref().unwrap_or("none"));
                set(&format!("border{side}Color"), c.as_deref().unwrap_or("currentcolor"));
            }
        }
        "borderWidth" | "borderStyle" | "borderColor" => {
            if let Some(v) = four(value) {
                for (side, v) in SIDES.iter().zip(&v) {
                    set(&format!("border{side}{}", &name[6..]), v);
                }
            }
        }
        "borderRadius" => {
            let (h, v) = match value.split_once('/') {
                Some((h, v)) => (h.trim(), Some(v.trim())),
                None => (value, None),
            };
            let (Some(h), v) = (four(h), v.and_then(four)) else { return };
            for (i, corner) in CORNERS.iter().enumerate() {
                let r = match &v {
                    Some(v) => format!("{} {}", h[i], v[i]),
                    None => h[i].clone(),
                };
                set(&format!("border{corner}Radius"), &r);
            }
        }
        "flex" => {
            let parts = css::split(value, ' ');
            let (grow, shrink, basis) = match parts.as_slice() {
                ["none"] => ("0", "1", "auto"),
                ["auto"] => ("1", "1", "auto"),
                ["initial"] => ("0", "1", "auto"),
                [one] if one.parse::<f32>().is_ok() => (*one, "1", "0%"),
                [one] => ("1", "1", *one),
                [g, s] if s.parse::<f32>().is_ok() => (*g, *s, "0%"),
                [g, b] => (*g, "1", *b),
                [g, s, b, ..] => (*g, *s, *b),
                [] => return,
            };
            set("flexGrow", grow);
            set("flexShrink", shrink);
            set("flexBasis", basis);
        }
        "flexFlow" => {
            for part in css::split(value, ' ') {
                if part.starts_with("row") || part.starts_with("column") {
                    set("flexDirection", part);
                } else {
                    set("flexWrap", part);
                }
            }
        }
        "gap" | "gridGap" => {
            let v = css::split(value, ' ');
            let row = v.first().copied().unwrap_or("0");
            set("rowGap", row);
            set("columnGap", v.get(1).copied().unwrap_or(row));
        }
        "gridRowGap" => set("rowGap", value),
        "gridColumnGap" => set("columnGap", value),
        "gridColumn" | "gridRow" => {
            // A name alone is the line at both ends (the area's edges).
            let named = |s: &str| s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '-') && s != "auto" && !s.contains(char::is_whitespace);
            let (start, end) = match value.split_once('/') {
                Some((a, b)) => (a.trim(), b.trim()),
                None => (value, if named(value) { value } else { "auto" }),
            };
            set(&format!("{name}Start"), start);
            set(&format!("{name}End"), end);
        }
        "placeItems" | "placeContent" | "placeSelf" => {
            let v = css::split(value, ' ');
            let a = v.first().copied().unwrap_or("normal");
            let what = &name[5..];
            set(&format!("align{what}"), a);
            set(&format!("justify{what}"), v.get(1).copied().unwrap_or(a));
        }
        "overflow" => {
            let v = css::split(value, ' ');
            let x = v.first().copied().unwrap_or("visible");
            set("overflowX", x);
            set("overflowY", v.get(1).copied().unwrap_or(x));
        }
        "background" => background(value, out),
        // Lines, style, color and thickness; what isn't given is reset.
        "textDecoration" => {
            if WIDE.contains(&value) {
                for k in ["textDecorationLine", "textDecorationStyle", "textDecorationColor", "textDecorationThickness"] {
                    set(k, value);
                }
                return;
            }
            let (mut lines, mut style, mut color, mut thickness) = (Vec::new(), "solid", "currentcolor", "auto");
            for p in css::split(value, ' ') {
                match p {
                    "underline" | "line-through" | "overline" | "blink" | "none" | "spelling-error" | "grammar-error" => lines.push(p),
                    "solid" | "double" | "dotted" | "dashed" | "wavy" => style = p,
                    "from-font" => thickness = p,
                    _ if css::length(p).is_some() => thickness = p,
                    _ => color = p,
                }
            }
            set("textDecorationLine", &if lines.is_empty() { "none".to_string() } else { lines.join(" ") });
            set("textDecorationStyle", style);
            set("textDecorationColor", color);
            set("textDecorationThickness", thickness);
        }
        "font" => font(value, out),
        "listStyle" => {
            let (mut ty, mut position, mut image) = (None, "outside", "none");
            for p in css::split(value, ' ') {
                match p {
                    "inside" | "outside" => position = p,
                    _ if p.contains('(') => image = p,
                    _ => ty = Some(p),
                }
            }
            // `none` alone is the type's.
            set("listStyleType", ty.unwrap_or("disc"));
            set("listStylePosition", position);
            set("listStyleImage", image);
        }
        // white-space is its two longhands; text-wrap is the mode and
        // the style.
        "whiteSpace" => {
            let (collapse, mode) = match value {
                "normal" => ("collapse", "wrap"),
                "nowrap" => ("collapse", "nowrap"),
                "pre" => ("preserve", "nowrap"),
                "pre-wrap" => ("preserve", "wrap"),
                "pre-line" => ("preserve-breaks", "wrap"),
                "break-spaces" => ("break-spaces", "wrap"),
                v => (v, v),
            };
            set("whiteSpaceCollapse", collapse);
            set("textWrapMode", mode);
        }
        "textWrap" => {
            let (mut mode, mut style) = ("wrap", "auto");
            for p in css::split(value, ' ') {
                match p {
                    "wrap" | "nowrap" => mode = p,
                    _ if WIDE.contains(&p) => (mode, style) = (p, p),
                    _ => style = p,
                }
            }
            set("textWrapMode", mode);
            set("textWrapStyle", style);
        }
        "display" => set(
            name,
            match css::split(value, ' ').as_slice() {
                ["block", "flow"] | ["flow"] => "block",
                ["block", "flow-root"] => "flow-root",
                ["inline", "flow"] => "inline",
                ["inline", "flow-root"] => "inline-block",
                ["block", "flex"] | ["-webkit-flex"] => "flex",
                ["inline", "flex"] | ["-webkit-inline-flex"] | ["-webkit-inline-box"] => "inline-flex",
                ["block", "grid"] => "grid",
                ["inline", "grid"] => "inline-grid",
                ["list-item"] | ["list-item", "block" | "flow"] | ["block" | "flow", "list-item"] | ["block", "flow", "list-item"] => "list-item",
                _ => value,
            },
        ),
        // What ngm can't take apart stays under its own name, for the
        // check to stop on.
        "gridTemplate" => match grid_template(&grid_tokens(value)) {
            Some([rows, columns, areas]) => {
                set("gridTemplateRows", &rows);
                set("gridTemplateColumns", &columns);
                set("gridTemplateAreas", &areas);
            }
            None => set(name, value),
        },
        "grid" => match grid_shorthand(value) {
            Some(longhands) => {
                for (k, v) in longhands {
                    set(k, &v);
                }
            }
            None => set(name, value),
        },
        "gridArea" => {
            let v: Vec<&str> = value.split('/').map(str::trim).collect();
            // Names stand for the lines on both sides; what isn't given
            // is the name of the first, or auto.
            let named = |s: &str| s.chars().next().is_some_and(|c| c.is_alphabetic() || c == '_' || c == '-') && s != "auto" && !s.starts_with("span");
            let at = |i: usize, from: usize| v.get(i).copied().unwrap_or(if named(v[from]) { v[from] } else { "auto" });
            set("gridRowStart", v[0]);
            set("gridColumnStart", at(1, 0));
            set("gridRowEnd", at(2, 0));
            set("gridColumnEnd", at(3, if v.len() > 1 { 1 } else { 0 }));
        }
        // A count (an integer) and a width, in any order; auto for the
        // one left out.
        "columns" => {
            let (mut count, mut width) = ("auto", "auto");
            for part in value.split_whitespace() {
                if part.parse::<u32>().is_ok() {
                    count = part;
                } else if part != "auto" {
                    width = part;
                }
            }
            set("columnCount", count);
            set("columnWidth", width);
        }
        "columnRule" | "rowRule" | "rule" => {
            let (w, s, c) = border_parts(value);
            let targets: &[&str] = match name {
                "rule" => &["column", "row"],
                "columnRule" => &["column"],
                _ => &["row"],
            };
            for t in targets {
                set(&format!("{t}RuleWidth"), w.as_deref().unwrap_or("medium"));
                set(&format!("{t}RuleStyle"), s.as_deref().unwrap_or("none"));
                set(&format!("{t}RuleColor"), c.as_deref().unwrap_or("currentcolor"));
            }
        }
        // The flow-relative names, for horizontal left-to-right text
        // (anything else is checked).
        "blockSize" => set("height", value),
        "inlineSize" => set("width", value),
        "minBlockSize" => set("minHeight", value),
        "minInlineSize" => set("minWidth", value),
        "maxBlockSize" => set("maxHeight", value),
        "maxInlineSize" => set("maxWidth", value),
        "insetBlockStart" => set("top", value),
        "insetBlockEnd" => set("bottom", value),
        "overflowInline" => set("overflowX", value),
        "overflowBlock" => set("overflowY", value),
        "borderStartStartRadius" => set("borderTopLeftRadius", value),
        "borderStartEndRadius" => set("borderTopRightRadius", value),
        "borderEndStartRadius" => set("borderBottomLeftRadius", value),
        "borderEndEndRadius" => set("borderBottomRightRadius", value),
        "borderBlock" => {
            expand("borderTop", value, out);
            expand("borderBottom", value, out);
        }
        "borderInline" => {
            expand("borderLeft", value, out);
            expand("borderRight", value, out);
        }
        "borderBlockColor" | "borderBlockStyle" | "borderBlockWidth" | "borderInlineColor" | "borderInlineStyle" | "borderInlineWidth" => {
            let v = css::split(value, ' ');
            let (a, b) = (v.first().copied().unwrap_or(value), v.get(1).or(v.first()).copied().unwrap_or(value));
            let (what, sides) = match name.strip_prefix("borderBlock") {
                Some(w) => (w, ["Top", "Bottom"]),
                None => (&name["borderInline".len()..], ["Left", "Right"]),
            };
            set(&format!("border{}{what}", sides[0]), a);
            set(&format!("border{}{what}", sides[1]), b);
        }
        _ if name.starts_with("borderBlockStart") || name.starts_with("borderBlockEnd") || name.starts_with("borderInlineStart") || name.starts_with("borderInlineEnd") => {
            let (side, rest) = [("borderBlockStart", "Top"), ("borderBlockEnd", "Bottom"), ("borderInlineStart", "Left"), ("borderInlineEnd", "Right")]
                .iter()
                .find_map(|(p, side)| name.strip_prefix(p).map(|rest| (*side, rest)))
                .unwrap_or(("Top", ""));
            expand(&format!("border{side}{rest}"), value, out);
        }
        // WebKit's flow-relative names.
        "webkitLogicalWidth" => set("width", value),
        "webkitLogicalHeight" => set("height", value),
        "webkitMinLogicalWidth" => set("minWidth", value),
        "webkitMinLogicalHeight" => set("minHeight", value),
        "webkitMaxLogicalWidth" => set("maxWidth", value),
        "webkitMaxLogicalHeight" => set("maxHeight", value),
        _ if ["webkitMargin", "webkitPadding", "webkitBorder"].iter().any(|p| name.starts_with(p)) && ["Before", "After", "Start", "End"].iter().any(|w| name.contains(w)) => {
            let renamed = name.trim_start_matches("webkit").replace("Before", "BlockStart").replace("After", "BlockEnd").replace("Start", "InlineStart").replace("End", "InlineEnd").replace("BlockInlineStart", "BlockStart").replace("BlockInlineEnd", "BlockEnd");
            let renamed = format!("{}{}", renamed[..1].to_lowercase(), &renamed[1..]);
            expand(&renamed, value, out);
        }
        "webkitColumnBreakAfter" => set("breakAfter", value),
        "webkitColumnBreakBefore" => set("breakBefore", value),
        "webkitColumnBreakInside" => set("breakInside", value),
        "cssFloat" => set("float", value),
        "wordWrap" => set("overflowWrap", value),
        "webkitTextFillColor" => set("textFillColor", value),
        "webkitFontFeatureSettings" => set("fontFeatureSettings", value),
        "webkitWritingMode" => set("writingMode", value),
        "webkitTextOrientation" => set("textOrientation", value),
        // What isn't given is reset.
        "outline" => {
            let (mut width, mut style, mut color) = ("medium", "none", "currentcolor");
            for w in css::split(value, ' ') {
                if css::length(w).is_some() || matches!(w, "thin" | "medium" | "thick") {
                    width = w;
                } else if matches!(w, "none" | "hidden" | "dotted" | "dashed" | "solid" | "double" | "groove" | "ridge" | "inset" | "outset" | "auto") {
                    style = w;
                } else {
                    color = w;
                }
            }
            set("outlineWidth", width);
            set("outlineStyle", style);
            set("outlineColor", color);
        }
        "webkitTextStrokeWidth" => set("textStrokeWidth", value),
        "webkitTextStrokeColor" => set("textStrokeColor", value),
        "webkitTextStroke" => {
            let (mut width, mut color) = ("0", "currentcolor");
            for w in css::split(value, ' ') {
                if css::length(w).is_some() || matches!(w, "thin" | "medium" | "thick") {
                    width = w;
                } else {
                    color = w;
                }
            }
            set("textStrokeWidth", width);
            set("textStrokeColor", color);
        }
        // What it names is synthesized where the font has none; what it
        // doesn't, isn't.
        "fontSynthesis" => {
            let words: Vec<&str> = value.split_whitespace().collect();
            for (k, w) in [("fontSynthesisWeight", "weight"), ("fontSynthesisStyle", "style"), ("fontSynthesisSmallCaps", "small-caps")] {
                set(k, if WIDE.contains(&value) { value } else if words.contains(&w) { "auto" } else { "none" });
            }
        }
        // Each part to its own property; what isn't named is reset.
        "fontVariant" => {
            let mut parts: [Vec<&str>; 5] = Default::default();
            for w in value.split_whitespace() {
                let i = match w {
                    "normal" => continue,
                    "none" | "common-ligatures" | "no-common-ligatures" | "discretionary-ligatures" | "no-discretionary-ligatures" | "historical-ligatures" | "no-historical-ligatures" | "contextual" | "no-contextual" => 0,
                    "lining-nums" | "oldstyle-nums" | "proportional-nums" | "tabular-nums" | "diagonal-fractions" | "stacked-fractions" | "ordinal" | "slashed-zero" => 1,
                    "small-caps" | "all-small-caps" | "petite-caps" | "all-petite-caps" | "unicase" | "titling-caps" => 2,
                    "sub" | "super" => 3,
                    _ => 4,
                };
                parts[i].push(w);
            }
            for (k, words) in ["fontVariantLigatures", "fontVariantNumeric", "fontVariantCaps", "fontVariantPosition", "fontVariantEastAsian"].iter().zip(&parts) {
                set(k, &if words.is_empty() { "normal".to_string() } else { words.join(" ") });
            }
        }
        "webkitClipPath" => set("clipPath", value),
        "webkitBackgroundClip" => set("backgroundClip", value),
        "mask" | "webkitMask" => mask(value, out),
        // The older names of the compositing operators.
        "webkitMaskComposite" => {
            let ops: Vec<&str> = css::split(value, ',')
                .into_iter()
                .map(|op| match op {
                    "source-over" => "add",
                    "source-in" => "intersect",
                    "source-out" => "subtract",
                    "xor" => "exclude",
                    other => other,
                })
                .collect();
            set("maskComposite", &ops.join(", "));
        }
        _ if name.starts_with("webkitMask") && !name.starts_with("webkitMaskBox") && !name.starts_with("webkitMaskPosition") => {
            set(&format!("mask{}", &name["webkitMask".len()..]), value)
        }
        "animation" | "webkitAnimation" => {
            let wide = WIDE.contains(&value.trim());
            let layers: Vec<[String; 8]> = if wide { Vec::new() } else { css::split(value, ',').into_iter().map(animation_layer).collect() };
            for (i, key) in ANIMATION.iter().enumerate() {
                if wide {
                    set(key, value.trim());
                } else {
                    set(key, &layers.iter().map(|l| l[i].as_str()).collect::<Vec<_>>().join(", "));
                }
            }
        }
        _ if name.starts_with("webkitAnimation") => set(&format!("animation{}", &name["webkitAnimation".len()..]), value),
        // Prefixed names that are the same property.
        _ if WEBKIT_ALIASES.contains(&name) => expand(&format!("{}{}", name[6..7].to_lowercase(), &name[7..]), value, out),
        _ => set(name, value),
    }
}

/// The longhands of `animation`, in the order `animation_layer` gives them.
const ANIMATION: [&str; 8] = [
    "animationName", "animationDuration", "animationTimingFunction", "animationDelay", "animationIterationCount",
    "animationDirection", "animationFillMode", "animationPlayState",
];

/// One layer of `animation` as its longhands' values: a keyword goes to
/// the first longhand it can be (`none` a fill mode before a name), the
/// first time to the duration and the second to the delay, what is left
/// to the name.
fn animation_layer(layer: &str) -> [String; 8] {
    let mut v: [Option<String>; 8] = Default::default();
    let time = |w: &str| w.strip_suffix("ms").or_else(|| w.strip_suffix('s')).is_some_and(|n| n.parse::<f64>().is_ok());
    for w in css::split(layer.trim(), ' ') {
        let lw = w.to_ascii_lowercase();
        let slot = match lw.as_str() {
            "linear" | "ease" | "ease-in" | "ease-out" | "ease-in-out" | "step-start" | "step-end" if v[2].is_none() => 2,
            _ if (lw.starts_with("cubic-bezier(") || lw.starts_with("steps(") || lw.starts_with("linear(")) && v[2].is_none() => 2,
            "infinite" if v[4].is_none() => 4,
            "normal" | "reverse" | "alternate" | "alternate-reverse" if v[5].is_none() => 5,
            "forwards" | "backwards" | "both" | "none" if v[6].is_none() => 6,
            "running" | "paused" if v[7].is_none() => 7,
            "auto" if v[1].is_none() => 1,
            _ if time(&lw) => if v[1].is_none() { 1 } else { 3 },
            _ if lw.parse::<f64>().is_ok() && v[4].is_none() => 4,
            _ => 0,
        };
        v[slot] = Some(w.to_string());
    }
    let defaults = ["none", "0s", "ease", "0s", "1", "normal", "none", "running"];
    std::array::from_fn(|i| v[i].clone().unwrap_or_else(|| defaults[i].to_string()))
}

/// The values every property takes.
const WIDE: &[&str] = &["inherit", "initial", "unset", "revert", "revert-layer"];

/// Whether a property is inherited (CSS's, and SVG's presentation
/// properties).
fn inherited(name: &str) -> bool {
    if name.starts_with("textDecoration") {
        return name == "textDecorationSkipInk";
    }
    if matches!(name, "textOverflow" | "textBox" | "textBoxTrim" | "textBoxEdge") {
        return false;
    }
    const PREFIXES: &[&str] = &[
        "font", "color", "letterSpacing", "wordSpacing", "lineHeight", "text", "whiteSpace", "visibility", "cursor",
        "direction", "writingMode", "listStyle", "quotes", "tabSize", "hyphen", "wordBreak", "overflowWrap", "wordWrap",
        "lineBreak", "webkitText", "webkitHyphenate", "webkitLocale", "webkitRtlOrdering", "webkitUserModify",
        "webkitTapHighlightColor", "webkitPrintColorAdjust", "paintOrder", "fill", "stroke", "marker", "imageRendering",
        "borderCollapse", "borderSpacing", "webkitBorderHorizontalSpacing", "webkitBorderVerticalSpacing", "captionSide",
        "emptyCells", "orphans", "widows", "accentColor", "caretColor", "pointerEvents", "colorInterpolation",
        "colorRendering", "shapeRendering", "clipRule", "dominantBaseline", "ruby", "math", "speak", "forcedColorAdjust",
        "printColorAdjust", "interpolateSize",
    ];
    PREFIXES.iter().any(|p| name.starts_with(p))
}

/// `v` with each length in `em` made px, at a font size of `size`.
fn ems_made_px(v: &str, size: f32) -> String {
    let b = v.as_bytes();
    let mut out = String::with_capacity(v.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let starts = (c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))) && (i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'-' && i >= 2 && b[i - 2].is_ascii_alphanumeric()));
        if !starts {
            out.push(c as char);
            i += 1;
            continue;
        }
        let mut j = i;
        while j < b.len() && (b[j].is_ascii_digit() || b[j] == b'.' || ((b[j] == b'e' || b[j] == b'E') && b.get(j + 1).is_some_and(|n| n.is_ascii_digit() || *n == b'-' || *n == b'+'))) {
            j += if b[j] == b'e' || b[j] == b'E' { 2 } else { 1 };
        }
        let em = v[j..].starts_with("em") && !b.get(j + 2).is_some_and(|n| n.is_ascii_alphanumeric());
        match v[i..j].parse::<f32>() {
            Ok(n) if em => {
                // A minus sign before it is already out.
                out.push_str(&format!("{}px", n * size));
                i = j + 2;
            }
            _ => {
                out.push_str(&v[i..j]);
                i = j;
            }
        }
    }
    // Non-ASCII text (a string in `content`) went out byte by byte.
    if v.is_ascii() { out } else { v.to_string() }
}

/// hyphens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Hyphens {
    None,
    Manual,
    Auto,
}

/// hyphenate-limit-chars: one to three of `auto` or a whole number from
/// 1; None for anything else.
fn hyphen_limits(v: &str) -> Option<crate::hyphen::Limits> {
    let words: Vec<&str> = v.split_whitespace().collect();
    if words.is_empty() || words.len() > 3 {
        return None;
    }
    let mut out = [0; 3];
    for (i, w) in words.iter().enumerate() {
        out[i] = if w.eq_ignore_ascii_case("auto") { 0 } else { w.parse::<u16>().ok().filter(|n| *n >= 1)? };
    }
    Some(out)
}

/// `-webkit-` names Chromium takes for the unprefixed property.
const WEBKIT_ALIASES: &[&str] = &[
    "webkitAlignContent", "webkitAlignItems", "webkitAlignSelf", "webkitAnimation", "webkitAnimationDelay",
    "webkitAnimationDirection", "webkitAnimationDuration", "webkitAnimationFillMode", "webkitAnimationIterationCount",
    "webkitAnimationName", "webkitAnimationPlayState", "webkitAnimationTimingFunction", "webkitAppRegion",
    "webkitAppearance", "webkitBackfaceVisibility", "webkitBackgroundOrigin", "webkitBackgroundSize",
    "webkitBorderBottomLeftRadius", "webkitBorderBottomRightRadius", "webkitBorderRadius", "webkitBorderTopLeftRadius",
    "webkitBorderTopRightRadius", "webkitBoxShadow", "webkitBoxSizing", "webkitColumnCount", "webkitColumnGap",
    "webkitColumnRule", "webkitColumnRuleColor", "webkitColumnRuleStyle", "webkitColumnRuleWidth", "webkitColumnSpan",
    "webkitColumnWidth", "webkitColumns", "webkitFilter", "webkitFlex", "webkitFlexBasis", "webkitFlexDirection",
    "webkitFlexFlow", "webkitFlexGrow", "webkitFlexShrink", "webkitFlexWrap", "webkitHyphenateCharacter",
    "webkitJustifyContent", "webkitOpacity", "webkitOrder", "webkitPerspective", "webkitPerspectiveOrigin",
    "webkitPrintColorAdjust", "webkitShapeImageThreshold", "webkitShapeMargin", "webkitShapeOutside",
    "webkitTextEmphasis", "webkitTextEmphasisColor", "webkitTextEmphasisPosition", "webkitTextEmphasisStyle",
    "webkitTextSizeAdjust", "webkitTransform", "webkitTransformOrigin", "webkitTransformStyle", "webkitTransition",
    "webkitTransitionDelay", "webkitTransitionDuration", "webkitTransitionProperty", "webkitTransitionTimingFunction",
    "webkitUserSelect", "webkitBorderImage",
];

/// The `font` shorthand: style, variant, weight and stretch in any order,
/// then size, line height and family. Everything else the font has is
/// reset.
fn font(value: &str, out: &mut HashMap<String, String>) {
    let mut set = |k: &str, v: &str| {
        out.insert(k.to_string(), v.to_string());
    };
    const RESET: &[(&str, &str)] = &[
        ("fontStyle", "normal"), ("fontVariantCaps", "normal"), ("fontVariantLigatures", "normal"),
        ("fontVariantNumeric", "normal"), ("fontVariantEastAsian", "normal"), ("fontVariantAlternates", "normal"),
        ("fontVariantPosition", "normal"), ("fontVariantEmoji", "normal"), ("fontSizeAdjust", "none"),
        ("fontLanguageOverride", "normal"), ("fontKerning", "auto"), ("fontOpticalSizing", "auto"),
        ("fontFeatureSettings", "normal"), ("fontVariationSettings", "normal"), ("fontWeight", "normal"),
        ("fontStretch", "normal"), ("lineHeight", "normal"),
    ];
    if WIDE.contains(&value) {
        for (k, _) in RESET {
            set(k, value);
        }
        set("fontSize", value);
        set("fontFamily", value);
        return;
    }
    match font_parts(value) {
        Some((before, size, lh, family)) => {
            for (k, v) in RESET {
                set(k, v);
            }
            for (k, v) in before {
                set(k, v);
            }
            set("fontSize", size);
            if let Some(l) = lh {
                set("lineHeight", l);
            }
            set("fontFamily", &family);
        }
        // A system font (caption, menu…), or nothing ngm can read: left
        // for the check to name.
        None => set("font", value),
    }
}

/// The `font` shorthand's parts: what comes before the size (as
/// longhands), the size, the line height and the family.
#[allow(clippy::type_complexity)]
pub(super) fn font_parts(value: &str) -> Option<(Vec<(&'static str, &str)>, &str, Option<&str>, String)> {
    let words = css::split(value, ' ');
    let is_size = |w: &str| {
        let size = w.split('/').next().unwrap_or(w);
        (css::length(size).is_some() && size.parse::<f64>().is_err())
            || matches!(size, "xx-small" | "x-small" | "small" | "medium" | "large" | "x-large" | "xx-large" | "xxx-large" | "larger" | "smaller")
    };
    let at = words.iter().position(|w| is_size(w))?;
    let mut before = Vec::new();
    for w in &words[..at] {
        match *w {
            "normal" => {}
            "italic" | "oblique" => before.push(("fontStyle", *w)),
            "small-caps" => before.push(("fontVariantCaps", *w)),
            "bold" | "bolder" | "lighter" => before.push(("fontWeight", *w)),
            "ultra-condensed" | "extra-condensed" | "condensed" | "semi-condensed" | "semi-expanded" | "expanded" | "extra-expanded" | "ultra-expanded" => {
                before.push(("fontStretch", *w))
            }
            _ if w.parse::<f64>().is_ok() => before.push(("fontWeight", *w)),
            _ => return None,
        }
    }
    // The line height after a slash: `20px/1.5`, `20px / 1.5`, `20px /1.5`.
    let mut rest = at + 1;
    let (size, mut lh) = match words[at].split_once('/') {
        Some((s, l)) => (s, (!l.is_empty()).then_some(l)),
        None => (words[at], None),
    };
    if lh.is_none() {
        if words.get(rest) == Some(&"/") {
            lh = Some(*words.get(rest + 1)?);
            rest += 2;
        } else if let Some(l) = words.get(rest).and_then(|w| w.strip_prefix('/')) {
            lh = Some(l);
            rest += 1;
        }
    }
    (rest < words.len()).then(|| (before, size, lh, words[rest..].join(" ")))
}

/// The `mask` shorthand: layers of image, position / size, repeat, the
/// boxes it starts from and is clipped to, how it composites and its mode.
fn mask(value: &str, out: &mut HashMap<String, String>) {
    let mut lists: [Vec<String>; 8] = Default::default();
    for layer in css::split(value, ',') {
        let (mut image, mut repeat, mut composite, mut mode) = ("none".to_string(), "repeat".to_string(), "add".to_string(), "match-source".to_string());
        let (mut position, mut size, mut boxes) = (Vec::new(), Vec::new(), Vec::new());
        let mut after_slash = false;
        for part in css::split(layer, ' ') {
            let part = match part.strip_prefix('/') {
                Some("") => {
                    after_slash = true;
                    continue;
                }
                Some(rest) => {
                    after_slash = true;
                    rest
                }
                None => part,
            };
            if css::function(part).is_some_and(|(n, _)| n.ends_with("gradient") || n == "url" || n == "image-set") || part == "none" {
                image = part.to_string();
            } else if matches!(part, "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round") {
                repeat = part.to_string();
            } else if matches!(part, "add" | "subtract" | "intersect" | "exclude") {
                composite = part.to_string();
            } else if matches!(part, "alpha" | "luminance" | "match-source") {
                mode = part.to_string();
            } else if matches!(part, "border-box" | "padding-box" | "content-box" | "fill-box" | "stroke-box" | "view-box" | "no-clip") {
                boxes.push(part);
            } else if after_slash {
                size.push(part);
            } else if let Some(at) = top_slash(part) {
                // `center/contain`
                position.push(&part[..at]);
                size.push(&part[at + 1..]);
                after_slash = true;
            } else {
                position.push(part);
            }
        }
        let origin = boxes.first().copied().filter(|b| *b != "no-clip").unwrap_or("border-box");
        let clip = boxes.get(1).or(boxes.first()).copied().unwrap_or("border-box");
        let layer = [
            image,
            if position.is_empty() { "0% 0%".to_string() } else { position.join(" ") },
            if size.is_empty() { "auto".to_string() } else { size.join(" ") },
            repeat,
            origin.to_string(),
            clip.to_string(),
            composite,
            mode,
        ];
        for (list, v) in lists.iter_mut().zip(layer) {
            list.push(v);
        }
    }
    let names = ["maskImage", "maskPosition", "maskSize", "maskRepeat", "maskOrigin", "maskClip", "maskComposite", "maskMode"];
    for (name, list) in names.iter().zip(lists) {
        out.insert(name.to_string(), list.join(", "));
    }
}

/// Where `part` has a slash outside parentheses.
fn top_slash(part: &str) -> Option<usize> {
    let mut depth = 0i32;
    for (i, c) in part.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            '/' if depth == 0 => return Some(i),
            _ => {}
        }
    }
    None
}

/// The `background` shorthand: layers of image, position / size, repeat,
/// and a color in the last.
fn background(value: &str, out: &mut HashMap<String, String>) {
    let (mut images, mut sizes, mut positions, mut repeats) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let mut color = "transparent".to_string();
    for layer in css::split(value, ',') {
        let (mut image, mut size, mut position, mut repeat) = ("none".to_string(), "auto".to_string(), Vec::new(), "repeat".to_string());
        let mut after_slash = false;
        let mut size_parts = Vec::new();
        for part in css::split(layer, ' ') {
            let part = if let Some(rest) = part.strip_prefix('/') {
                after_slash = true;
                if rest.is_empty() {
                    continue;
                }
                rest
            } else {
                part
            };
            if let Some((name, _)) = css::function(part).filter(|(n, _)| n.ends_with("gradient") || *n == "url") {
                let _ = name;
                image = part.to_string();
            } else if matches!(part, "repeat" | "no-repeat" | "repeat-x" | "repeat-y" | "space" | "round") {
                repeat = part.to_string();
            } else if css::color(part).is_some() || part == "currentcolor" {
                color = part.to_string();
            } else if after_slash {
                size_parts.push(part);
            } else if matches!(part, "left" | "right" | "top" | "bottom" | "center") || css::length(part).is_some() {
                position.push(part);
            } else if let Some(p) = top_slash(part) {
                // `center/cover` (not the slash of `rgb(0 0 0 / 50%)`)
                position.push(&part[..p]);
                size_parts.push(&part[p + 1..]);
                after_slash = true;
            }
        }
        if !size_parts.is_empty() {
            size = size_parts.join(" ");
        }
        images.push(image);
        sizes.push(size);
        positions.push(if position.is_empty() { "0% 0%".to_string() } else { position.join(" ") });
        repeats.push(repeat);
    }
    out.insert("backgroundImage".into(), images.join(", "));
    out.insert("backgroundSize".into(), sizes.join(", "));
    out.insert("backgroundPosition".into(), positions.join(", "));
    out.insert("backgroundRepeat".into(), repeats.join(", "));
    out.insert("backgroundColor".into(), color);
}

/// The browser's style sheet, for the tags a video uses.
fn defaults(tag: &str) -> &'static [(&'static str, &'static str)] {
    match tag {
        "div" | "section" | "article" | "header" | "footer" | "main" | "nav" | "aside" | "figure" | "figcaption" | "form"
        | "address" | "details" | "summary" | "fieldset" | "dl" | "dt" | "html" | "body" | "center" | "legend" | "search"
        | "hgroup" | "dialog" => &[("display", "block")],
        "li" => &[("display", "list-item")],
        // Chromium's sheet, and the padding of 1px a table gives its cells
        // (HTMLTableElement's).
        "table" => &[("display", "table"), ("borderSpacing", "2px"), ("borderCollapse", "separate"), ("textIndent", "0")],
        "caption" => &[("display", "table-caption"), ("textAlign", "center")],
        "thead" => &[("display", "table-header-group"), ("verticalAlign", "middle")],
        "tbody" => &[("display", "table-row-group"), ("verticalAlign", "middle")],
        "tfoot" => &[("display", "table-footer-group"), ("verticalAlign", "middle")],
        "tr" => &[("display", "table-row"), ("verticalAlign", "inherit")],
        "td" => &[("display", "table-cell"), ("verticalAlign", "inherit"), ("paddingTop", "1px"), ("paddingRight", "1px"), ("paddingBottom", "1px"), ("paddingLeft", "1px")],
        "th" => &[("display", "table-cell"), ("verticalAlign", "inherit"), ("paddingTop", "1px"), ("paddingRight", "1px"), ("paddingBottom", "1px"), ("paddingLeft", "1px"), ("fontWeight", "bold"), ("textAlign", "center")],
        "col" => &[("display", "table-column")],
        "colgroup" => &[("display", "table-column-group")],
        "ruby" => &[("display", "ruby")],
        "rt" => &[("display", "ruby-text")],
        "rp" | "area" | "datalist" | "param" | "track" | "source" => &[("display", "none")],
        "ol" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em"), ("paddingLeft", "40px"), ("listStyleType", "decimal")],
        "p" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em")],
        "h1" => &[("display", "block"), ("fontSize", "2em"), ("fontWeight", "bold"), ("marginTop", "0.67em"), ("marginBottom", "0.67em")],
        "h2" => &[("display", "block"), ("fontSize", "1.5em"), ("fontWeight", "bold"), ("marginTop", "0.83em"), ("marginBottom", "0.83em")],
        "h3" => &[("display", "block"), ("fontSize", "1.17em"), ("fontWeight", "bold"), ("marginTop", "1em"), ("marginBottom", "1em")],
        "h4" => &[("display", "block"), ("fontWeight", "bold"), ("marginTop", "1.33em"), ("marginBottom", "1.33em")],
        "h5" => &[("display", "block"), ("fontSize", "0.83em"), ("fontWeight", "bold"), ("marginTop", "1.67em"), ("marginBottom", "1.67em")],
        "h6" => &[("display", "block"), ("fontSize", "0.67em"), ("fontWeight", "bold"), ("marginTop", "2.33em"), ("marginBottom", "2.33em")],
        "ul" | "menu" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em"), ("paddingLeft", "40px")],
        "dd" => &[("display", "block"), ("marginLeft", "40px")],
        "blockquote" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em"), ("marginLeft", "40px"), ("marginRight", "40px")],
        "pre" => &[("display", "block"), ("fontFamily", "monospace"), ("whiteSpace", "pre"), ("marginTop", "1em"), ("marginBottom", "1em")],
        "hr" => &[
            ("display", "block"), ("marginTop", "0.5em"), ("marginBottom", "0.5em"), ("marginLeft", "auto"), ("marginRight", "auto"),
            ("borderWidth", "1px"), ("borderStyle", "inset"), ("color", "gray"), ("overflowX", "hidden"), ("overflowY", "hidden"),
        ],
        "b" | "strong" => &[("display", "inline"), ("fontWeight", "bold")],
        "i" | "em" | "cite" | "var" | "dfn" => &[("display", "inline"), ("fontStyle", "italic")],
        "u" | "ins" => &[("display", "inline"), ("textDecorationLine", "underline")],
        "s" | "del" | "strike" => &[("display", "inline"), ("textDecorationLine", "line-through")],
        "small" => &[("display", "inline"), ("fontSize", "0.83em")],
        "code" | "kbd" | "samp" | "tt" => &[("display", "inline"), ("fontFamily", "monospace")],
        "mark" => &[("display", "inline"), ("backgroundColor", "yellow"), ("color", "black")],
        "sub" => &[("display", "inline"), ("fontSize", "0.83em"), ("verticalAlign", "sub")],
        "sup" => &[("display", "inline"), ("fontSize", "0.83em"), ("verticalAlign", "super")],
        "a" => &[("display", "inline"), ("color", "#0000ee"), ("textDecorationLine", "underline")],
        "style" | "script" | "head" | "title" | "meta" | "link" | "template" | "noscript" | "base" | "audio" => &[("display", "none")],
        // Pictures stand in lines of text as boxes (`Computed::atomic`).
        "img" | "svg" | "canvas" | "iframe" => &[("display", "inline-block")],
        // A video is letterboxed in its box (Chromium's sheet; Remotion's
        // <OffthreadVideo> measures the same).
        "video" => &[("display", "inline-block"), ("objectFit", "contain")],
        // Chromium's own button: it takes nothing of the text around it.
        "button" => &[
            ("display", "inline-block"), ("fontSize", "13.3333px"), ("fontFamily", "Arial"), ("fontWeight", "normal"),
            ("fontStyle", "normal"), ("lineHeight", "normal"), ("letterSpacing", "normal"), ("wordSpacing", "normal"),
            ("textTransform", "none"), ("textIndent", "0"), ("textShadow", "none"), ("textAlign", "center"),
            ("color", "black"), ("backgroundColor", "#efefef"), ("paddingTop", "1px"), ("paddingBottom", "1px"),
            ("paddingLeft", "6px"), ("paddingRight", "6px"), ("borderWidth", "2px"), ("borderStyle", "outset"),
            ("borderColor", "black"), ("boxSizing", "border-box"), ("appearance", "auto"),
        ],
        _ => &[("display", "inline")],
    }
}

/// A side a box is floated to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Left,
    Right,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Display {
    Block,
    Inline,
    InlineBlock,
    Flex,
    Grid,
    None,
    Contents,
}

/// writing-mode: which way lines run and stack.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Writing {
    #[default]
    Horizontal,
    /// Lines down the page, stacked right to left.
    VerticalRl,
    /// Lines down the page, stacked left to right.
    VerticalLr,
    /// As vertical-rl, every character turned.
    SidewaysRl,
    /// Lines up the page, stacked left to right; characters turned
    /// counter-clockwise.
    SidewaysLr,
}

impl Writing {
    fn of(v: &str) -> Option<Writing> {
        Some(match v.trim() {
            // SVG 1.1's names too.
            "horizontal-tb" | "lr" | "lr-tb" | "rl" | "rl-tb" | "initial" => Writing::Horizontal,
            "vertical-rl" | "tb" | "tb-rl" => Writing::VerticalRl,
            "vertical-lr" => Writing::VerticalLr,
            "sideways-rl" => Writing::SidewaysRl,
            "sideways-lr" => Writing::SidewaysLr,
            _ => return None,
        })
    }

    pub fn vertical(self) -> bool {
        self != Writing::Horizontal
    }
}

/// text-orientation: how characters stand in vertical text.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Orientation {
    /// Those of scripts written across turned, those written down upright.
    #[default]
    Mixed,
    Upright,
    Sideways,
}

impl Orientation {
    fn of(v: &str) -> Option<Orientation> {
        Some(match v.trim() {
            // -webkit-text-orientation's names too.
            "mixed" | "vertical-right" | "initial" => Orientation::Mixed,
            "upright" => Orientation::Upright,
            "sideways" | "sideways-right" => Orientation::Sideways,
            _ => return None,
        })
    }
}

/// text-spacing-trim: whether fullwidth punctuation next to other
/// punctuation is trimmed to half its width (Chromium's values).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SpacingTrim {
    /// Adjacent punctuation trimmed, and a closing bracket or quote that
    /// fits a line's end only trimmed.
    #[default]
    Normal,
    SpaceAll,
    /// Also an opening one starting a line, but the first.
    SpaceFirst,
    /// Also an opening one starting any line.
    TrimStart,
}

impl SpacingTrim {
    fn of(v: &str) -> Option<SpacingTrim> {
        Some(match v.trim() {
            "normal" | "initial" => SpacingTrim::Normal,
            "space-all" => SpacingTrim::SpaceAll,
            "space-first" => SpacingTrim::SpaceFirst,
            "trim-start" => SpacingTrim::TrimStart,
            _ => return None,
        })
    }

    /// Stops the render where `text` could have a line start trimmed:
    /// ngm trims only where Chromium's `normal` does. An opening
    /// fullwidth bracket or quote (Blink's `MaybeHanKerningOpen`) is what
    /// these values trim at a line's start.
    pub fn check(self, text: &str) -> Result<(), String> {
        use icu_properties::{CodePointMapData, props::GeneralCategory};
        let value = match self {
            SpacingTrim::Normal | SpacingTrim::SpaceAll => return Ok(()),
            SpacingTrim::SpaceFirst => "space-first",
            SpacingTrim::TrimStart => "trim-start",
        };
        let opens = |c: char| {
            matches!(c, '\u{2018}' | '\u{201C}')
                || (matches!(u32::from(c), 0x3000..=0x301F | 0xFF08..=0xFF60)
                    && CodePointMapData::<GeneralCategory>::new().get(c) == GeneralCategory::OpenPunctuation)
        };
        match text.chars().find(|&c| opens(c)) {
            Some(c) => Err(format!(
                "ngm can't trim an opening bracket or quote at the start of a line yet (`text-spacing-trim: {value}`, with {c:?} in the text); use normal or space-all"
            )),
            None => Ok(()),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WhiteSpace {
    Normal,
    NoWrap,
    Pre,
    PreWrap,
    PreLine,
    /// Line breaks kept, spaces collapsed, no wrapping (only as
    /// longhands).
    PreLineNoWrap,
}

/// How white space is kept: white-space-collapse.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Collapse {
    Collapse,
    Preserve,
    /// Line breaks kept, other spaces collapsed.
    Breaks,
}

impl WhiteSpace {
    /// white-space-collapse and whether lines wrap (text-wrap-mode).
    fn parts(self) -> (Collapse, bool) {
        match self {
            WhiteSpace::Normal => (Collapse::Collapse, true),
            WhiteSpace::NoWrap => (Collapse::Collapse, false),
            WhiteSpace::Pre => (Collapse::Preserve, false),
            WhiteSpace::PreWrap => (Collapse::Preserve, true),
            WhiteSpace::PreLine => (Collapse::Breaks, true),
            WhiteSpace::PreLineNoWrap => (Collapse::Breaks, false),
        }
    }

    fn of(collapse: Collapse, wrap: bool) -> WhiteSpace {
        match (collapse, wrap) {
            (Collapse::Collapse, true) => WhiteSpace::Normal,
            (Collapse::Collapse, false) => WhiteSpace::NoWrap,
            (Collapse::Preserve, true) => WhiteSpace::PreWrap,
            (Collapse::Preserve, false) => WhiteSpace::Pre,
            (Collapse::Breaks, true) => WhiteSpace::PreLine,
            (Collapse::Breaks, false) => WhiteSpace::PreLineNoWrap,
        }
    }

    pub fn wraps(self) -> bool {
        matches!(self, WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine)
    }
}

/// One box's text-decoration, resolved at that box.
#[derive(Clone, Debug, PartialEq)]
pub struct Decoration {
    pub under: bool,
    pub over: bool,
    pub through: bool,
    pub style: LineStyle,
    pub color: Rgba,
    pub thickness: Thickness,
    /// text-underline-offset in pixels; None is `auto`.
    pub offset: Option<f32>,
    pub skip_ink: bool,
    /// The box's font.
    pub size: f32,
    pub weight: f32,
    pub font: Rc<str>,
    pub italic: bool,
    /// Tells the boxes apart.
    pub id: u32,
}

static NEXT_DECORATION: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(1);

/// An element's style, with lengths left for layout to resolve.
#[derive(Clone, Debug)]
pub struct Computed {
    /// Longhand declarations, `var()` substituted.
    pub decls: HashMap<String, String>,
    /// Custom properties children inherit.
    pub vars: Rc<HashMap<String, String>>,
    pub registry: Arc<std::collections::HashMap<String, Registered>>,
    pub root_font_size: f32,
    pub display: Display,
    /// Laid out as a box of its own but standing in a line of text:
    /// inline-block, inline-flex, inline-grid, inline-table.
    pub atomic: bool,
    /// Floated, to the left or the right (`float`, in a block: not out
    /// of the flow, not a flex or grid item).
    pub float: Option<Side>,
    pub positioned: bool,
    pub z_index: Option<i32>,
    pub visible: bool,
    /// `image-rendering: pixelated` or `crisp-edges` (inherited): pictures
    /// scaled with their pixels as squares.
    pub pixelated: bool,
    pub opacity: f32,
    // Inherited text properties.
    pub color: Rgba,
    pub font_family: Rc<str>,
    pub font_size: f32,
    /// The family is `monospace` and nothing else, which Chromium sizes
    /// from keywords smaller (`font_keyword`, `font_basis`).
    pub monospace: bool,
    /// A font size given as a keyword (an index into `KEYWORD_SIZES`),
    /// and inherited as one.
    pub font_keyword: Option<usize>,
    /// For a font size that comes from a keyword (that keyword, or a
    /// multiple of one by `em`, `%`, `smaller` or `larger`), its size in a
    /// family that isn't `monospace`; None for one given absolutely.
    pub font_basis: Option<f32>,
    pub font_weight: f32,
    pub italic: bool,
    /// A multiple of the font size; None is `normal`.
    pub line_height: Option<f32>,
    /// The line height as it is inherited.
    pub leading: Leading,
    pub letter_spacing: f32,
    /// word-spacing, in pixels.
    pub word_spacing: f32,
    /// word-break, overflow-wrap and line-break; `word-break:
    /// break-word` is overflow-wrap: anywhere whatever that says.
    pub breaks: Breaks,
    pub break_word: bool,
    /// text-indent; None is 0.
    pub indent: Option<Indent>,
    /// text-wrap-style.
    pub wrap_style: WrapStyle,
    /// hyphens: with `manual` or `auto` a soft hyphen is a place to
    /// break, shown as a hyphen when the line breaks there; with `auto`,
    /// so is where words hyphenate in the language (`crate::hyphen`).
    pub hyphens: Hyphens,
    /// The language the element is in (`lang`, inherited); "" unknown.
    pub lang: Option<Rc<str>>,
    /// hyphenate-limit-chars (inherited): the least characters in a word,
    /// before a break and after it; 0 is `auto`.
    pub hyphen_limits: crate::hyphen::Limits,
    /// `quotes`, inherited (None: `auto`).
    pub quotes: Option<Rc<str>>,
    pub text_align: Rc<str>,
    pub text_transform: Rc<str>,
    /// writing-mode and text-orientation (inherited).
    pub writing: Writing,
    pub orientation: Orientation,
    /// text-spacing-trim (inherited).
    pub spacing_trim: SpacingTrim,
    pub white_space: WhiteSpace,
    pub text_shadows: Rc<Vec<Shadow>>,
    /// list-style-type, list-style-image and list-style-position,
    /// inherited: what a list item's marker would be, and where.
    pub list_style: Rc<(String, String, String)>,
    /// The lines of this box's text-decoration and its ancestors', which
    /// are drawn across the in-flow content inside, the innermost last.
    pub decorations: Rc<Vec<Decoration>>,
    /// text-underline-offset: pixels and a fraction of the font size of
    /// the box drawing the line; None is `auto`. Inherited.
    pub underline_offset: Option<(f32, f32)>,
    /// text-decoration-skip-ink is `auto` (or `all`). Inherited.
    pub skip_ink: bool,
    /// The fill of text when it differs from `color` (-webkit-text-fill-color).
    pub text_fill: Option<Rgba>,
    /// font-variant-numeric, -ligatures, -caps, -position, -east-asian,
    /// font-kerning and font-feature-settings, as written.
    pub font_variants: Rc<[Rc<str>; 9]>,
    /// font-variation-settings, as written (inherited).
    pub font_variations: Rc<str>,
    /// font-stretch as a ratio of the normal width (inherited).
    pub font_stretch: f32,
    /// -webkit-text-stroke: its width, and its color (None: currentcolor,
    /// the element's own `color`).
    pub stroke_width: f32,
    pub stroke_color: Option<Rgba>,
    /// paint-order puts the stroke under the fill.
    pub stroke_first: bool,
    /// Which part of a table it is (`display: table-cell`…), if any.
    pub part: super::table::Part,
    /// border-collapse: collapse (inherited).
    pub collapse: bool,
    /// border-spacing, across and down (inherited).
    pub spacing: (f32, f32),
}

pub const ROOT_FONT_SIZE: f32 = 16.0;

/// The properties in `Computed::font_variants`, in order.
const FONT_VARIANTS: [&str; 9] = [
    "fontVariantNumeric", "fontVariantLigatures", "fontVariantCaps", "fontVariantPosition", "fontVariantEastAsian", "fontKerning", "fontFeatureSettings",
    "fontSynthesisWeight", "fontSynthesisStyle",
];

/// font-feature-settings: `"tnum"`, `"liga" off`, `'ss01' 2`, … (a list
/// that doesn't parse is ignored whole, as a browser drops it).
fn feature_settings(v: &str) -> Vec<(String, u32)> {
    let mut out = Vec::new();
    for item in css::split(v, ',') {
        let item = item.trim();
        let Some(q) = item.chars().next().filter(|c| *c == '"' || *c == '\'') else { return Vec::new() };
        let Some(end) = item[1..].find(q) else { return Vec::new() };
        let tag = &item[1..1 + end];
        if tag.len() != 4 || !tag.bytes().all(|b| (0x20..=0x7e).contains(&b)) {
            return Vec::new();
        }
        let value = match item[2 + end..].trim() {
            "" | "on" => 1,
            "off" => 0,
            n => match n.parse::<u32>() {
                Ok(n) => n,
                Err(_) => return Vec::new(),
            },
        };
        out.push((tag.to_string(), value));
    }
    out
}

impl Computed {
    /// Whether a child styled under `self` comes out the same under
    /// `other`: all a child reads of its parent's style is alike (what is
    /// inherited, and `display`, which the checks read). Its declarations,
    /// opacity, z-index and whether it is positioned or atomic are its own.
    /// A field added to `Computed` has to be placed here.
    pub fn inherits_alike(&self, other: &Computed) -> bool {
        let Computed {
            decls: _,
            atomic: _,
            float: _,
            positioned: _,
            z_index: _,
            opacity: _,
            vars,
            registry,
            root_font_size,
            display,
            visible,
            pixelated,
            color,
            font_family,
            font_size,
            monospace,
            font_keyword,
            font_basis,
            font_weight,
            italic,
            line_height,
            leading,
            letter_spacing,
            word_spacing,
            breaks,
            break_word,
            indent,
            wrap_style,
            hyphens,
            lang,
            hyphen_limits,
            quotes,
            text_align,
            text_transform,
            writing,
            orientation,
            spacing_trim,
            white_space,
            text_shadows,
            list_style,
            decorations,
            underline_offset,
            skip_ink,
            text_fill,
            font_variants,
            font_variations,
            font_stretch,
            stroke_width,
            stroke_color,
            stroke_first,
            part: _,
            collapse,
            spacing,
        } = self;
        let o = other;
        (Rc::ptr_eq(vars, &o.vars) || vars == &o.vars)
            && (Arc::ptr_eq(registry, &o.registry) || registry == &o.registry)
            && *root_font_size == o.root_font_size
            && *display == o.display
            && *visible == o.visible
            && *pixelated == o.pixelated
            && *color == o.color
            && *font_family == o.font_family
            && *font_size == o.font_size
            && *monospace == o.monospace
            && *font_keyword == o.font_keyword
            && *font_basis == o.font_basis
            && *font_weight == o.font_weight
            && *italic == o.italic
            && *line_height == o.line_height
            && *leading == o.leading
            && *letter_spacing == o.letter_spacing
            && *word_spacing == o.word_spacing
            && *breaks == o.breaks
            && *break_word == o.break_word
            && *indent == o.indent
            && *wrap_style == o.wrap_style
            && *hyphens == o.hyphens
            && *lang == o.lang
            && *hyphen_limits == o.hyphen_limits
            && *quotes == o.quotes
            && *text_align == o.text_align
            && *text_transform == o.text_transform
            && *writing == o.writing
            && *orientation == o.orientation
            && *spacing_trim == o.spacing_trim
            && *white_space == o.white_space
            && *text_shadows == o.text_shadows
            && *list_style == o.list_style
            && *decorations == o.decorations
            && *underline_offset == o.underline_offset
            && *skip_ink == o.skip_ink
            && *text_fill == o.text_fill
            && *font_variants == o.font_variants
            && *font_variations == o.font_variations
            && *font_stretch == o.font_stretch
            && *stroke_width == o.stroke_width
            && *stroke_color == o.stroke_color
            && *stroke_first == o.stroke_first
            && *collapse == o.collapse
            && *spacing == o.spacing
    }

    /// The style of the root, before any element: the browser's.
    pub fn root() -> Computed {
        Computed::root_with(Arc::default())
    }

    /// The same, for a page whose sheets register custom properties.
    pub fn root_with(registry: Arc<std::collections::HashMap<String, Registered>>) -> Computed {
        Computed {
            decls: HashMap::default(),
            vars: Rc::new(HashMap::default()),
            registry,
            root_font_size: ROOT_FONT_SIZE,
            display: Display::Block,
            atomic: false,
            float: None,
            positioned: false,
            z_index: None,
            visible: true,
            pixelated: false,
            opacity: 1.0,
            color: [0.0, 0.0, 0.0, 1.0],
            font_family: "Times New Roman, Times, serif".into(),
            font_size: ROOT_FONT_SIZE,
            monospace: false,
            font_keyword: Some(3),
            font_basis: Some(ROOT_FONT_SIZE),
            font_weight: 400.0,
            italic: false,
            line_height: None,
            leading: Leading::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            breaks: Breaks::default(),
            break_word: false,
            indent: None,
            wrap_style: WrapStyle::Auto,
            hyphens: Hyphens::Manual,
            lang: None,
            hyphen_limits: [0; 3],
            quotes: None,
            text_align: "start".into(),
            text_transform: "none".into(),
            writing: Writing::Horizontal,
            orientation: Orientation::Mixed,
            spacing_trim: SpacingTrim::Normal,
            white_space: WhiteSpace::Normal,
            text_shadows: Rc::new(Vec::new()),
            list_style: Rc::new(("disc".into(), "none".into(), "outside".into())),
            decorations: Rc::new(Vec::new()),
            underline_offset: None,
            skip_ink: true,
            text_fill: None,
            font_variants: Rc::new(["normal", "normal", "normal", "normal", "normal", "auto", "normal", "auto", "auto"].map(Rc::from)),
            font_variations: Rc::from("normal"),
            font_stretch: 1.0,
            stroke_width: 0.0,
            stroke_color: None,
            stroke_first: false,
            part: super::table::Part::None,
            collapse: false,
            spacing: (0.0, 0.0),
        }
    }

    /// An element's style, from its parent's, its tag and its declarations.
    pub fn of(parent: &Computed, tag: &str, own: &[(String, String)], viewport: (f32, f32)) -> Computed {
        Computed::made(parent, tag, own, viewport, false)
    }

    /// `of`; `font_only`: for the font alone, of its font properties.
    fn made(parent: &Computed, tag: &str, own: &[(String, String)], viewport: (f32, f32), font_only: bool) -> Computed {
        // Custom properties first: other values refer to them.
        let registry = &parent.registry;
        let mut vars = parent.vars.clone();
        let mut local_vars = Rc::new(HashMap::default());
        if own.iter().any(|(k, _)| k.starts_with("--")) {
            let mut own_vars: HashMap<&str, &str> = HashMap::default();
            for (k, v) in own.iter().filter(|(k, _)| k.starts_with("--")) {
                own_vars.insert(k, v);
            }
            let resolver = Vars { own: own_vars, inherited: &parent.vars, registry, resolved: Default::default(), busy: Default::default() };
            let mut inherit = (*vars).clone();
            let mut local = HashMap::default();
            for name in resolver.own.keys() {
                let keep_local = registry.get(*name).is_some_and(|r| !r.inherits);
                match (resolver.get(name), keep_local) {
                    (Some(v), true) => {
                        local.insert(name.to_string(), v);
                    }
                    (Some(v), false) => {
                        inherit.insert(name.to_string(), v);
                    }
                    (None, _) => {
                        inherit.remove(*name);
                    }
                }
            }
            vars = Rc::new(inherit);
            local_vars = Rc::new(local);
        }
        let lookup = |name: &str| -> Option<String> {
            match registry.get(name) {
                Some(r) if !r.inherits => local_vars.get(name).cloned().or_else(|| r.initial.clone()),
                Some(r) => vars.get(name).cloned().or_else(|| r.initial.clone()),
                None => vars.get(name).cloned(),
            }
        };
        let mut decls = HashMap::default();
        for (k, v) in defaults(tag) {
            expand(k, v, &mut decls);
        }
        for (k, v) in own.iter().filter(|(k, _)| !k.starts_with("--")) {
            if let Some(mut sub) = substitute(v, &lookup, 0) {
                // Parentheses left open are closed where the value ends.
                let open = sub.matches('(').count().saturating_sub(sub.matches(')').count());
                sub.push_str(&")".repeat(open));
                // A value Chromium drops is void: the cascade falls back
                // past it. One that is wrong only once var() is filled in
                // is `unset`, as CSS has it.
                match super::support::valid(k, &sub) {
                    Some(false) if v.contains("var(") => expand(k, "unset", &mut decls),
                    Some(false) => {}
                    _ => expand(k, &sub, &mut decls),
                }
            }
        }

        // `ch` and `ex` are of the element's font, made px here, where
        // the font is known: its font properties alone give it (the
        // font size's own are of its parent's font).
        if decls.values().any(|v| has_font_units(v)) {
            if let Some(v) = decls.get("fontSize").filter(|v| has_font_units(v)) {
                let (ch, ex) = font_units(parent);
                if let Some(px) = font_relative(v, ch, ex) {
                    decls.insert("fontSize".into(), px);
                }
            }
            if !font_only {
                let fonts: Vec<(String, String)> = own.iter().filter(|(k, _)| k.starts_with("--") || k.starts_with("font")).cloned().collect();
                let (ch, ex) = font_units(&Computed::made(parent, tag, &fonts, viewport, true));
                for v in decls.values_mut() {
                    if let Some(px) = Some(&*v).filter(|v| has_font_units(v)).and_then(|v| font_relative(v, ch, ex)) {
                        *v = px;
                    }
                }
            }
        }

        // `inherit` on a property that isn't inherited is the parent's
        // value as computed (its `em` made px); vertical-align is left for
        // a table's cells, which inherit it from their rows (`table.rs`).
        // On one that is, the fields below take the parent's.
        if decls.values().any(|v| v == "inherit") {
            let wanted: Vec<String> = decls.iter().filter(|(k, v)| *v == "inherit" && !inherited(k) && *k != "verticalAlign").map(|(k, _)| k.clone()).collect();
            for k in wanted {
                match parent.decls.get(&k) {
                    Some(v) => {
                        let v = ems_made_px(v, parent.font_size);
                        decls.insert(k, v);
                    }
                    None => {
                        decls.remove(&k);
                    }
                }
            }
        }
        let get = |k: &str| decls.get(k).map(String::as_str).filter(|v| *v != "inherit" && *v != "unset");
        // `initial` on an inherited property is the browser's own value.
        let initial = Computed::root();
        let parent_or_initial: std::borrow::Cow<Computed> = if own.iter().any(|(_, v)| v == "initial") {
            let mut p = parent.clone();
            for (k, v) in own {
                if v != "initial" {
                    continue;
                }
                match k.as_str() {
                    "fontFamily" => {
                        p.font_family = initial.font_family.clone();
                        p.monospace = false;
                    }
                    "fontSize" => {
                        p.font_size = initial.font_size;
                        p.font_keyword = initial.font_keyword;
                        p.font_basis = initial.font_basis;
                    }
                    "fontWeight" => p.font_weight = initial.font_weight,
                    "fontStyle" => p.italic = false,
                    "color" => p.color = initial.color,
                    "lineHeight" => (p.line_height, p.leading) = (None, Leading::Normal),
                    "letterSpacing" => p.letter_spacing = 0.0,
                    "wordSpacing" => p.word_spacing = 0.0,
                    "wordBreak" => (p.breaks.word, p.break_word) = (WordBreak::Normal, false),
                    "overflowWrap" => p.breaks.overflow = OverflowWrap::Normal,
                    "lineBreak" => p.breaks.line = LineBreak::Auto,
                    "textIndent" => p.indent = None,
                    "textWrapStyle" => p.wrap_style = WrapStyle::Auto,
                    "hyphens" => p.hyphens = Hyphens::Manual,
                    "hyphenateLimitChars" => p.hyphen_limits = [0; 3],
                    "quotes" => p.quotes = None,
                    "textAlign" => p.text_align = initial.text_align.clone(),
                    "textTransform" => p.text_transform = initial.text_transform.clone(),
                    "whiteSpace" => p.white_space = WhiteSpace::Normal,
                    "textShadow" => p.text_shadows = initial.text_shadows.clone(),
                    "textUnderlineOffset" => p.underline_offset = None,
                    "textDecorationSkipInk" => p.skip_ink = true,
                    _ => {}
                }
            }
            std::borrow::Cow::Owned(p)
        } else {
            std::borrow::Cow::Borrowed(parent)
        };
        let parent: &Computed = &parent_or_initial;
        let get = |k: &str| get(k).filter(|v| *v != "initial");
        let monospace = get("fontFamily").map_or(parent.monospace, |f| matches!(css::split(f, ',').as_slice(), [one] if one.trim().eq_ignore_ascii_case("monospace")));
        // Sizes from keywords are smaller in monospace (Chromium's
        // default fixed-width size is 13px to the 16px of the rest).
        let (font_keyword, font_basis, given) = match get("fontSize").map(str::trim) {
            None => (parent.font_keyword, parent.font_basis, None),
            Some(v) => match keyword_size(v) {
                Some(k) => (Some(k), Some(KEYWORD_SIZES[k].0), None),
                None => match (relative_size(v), parent.font_basis) {
                    (Some(f), Some(b)) => (None, Some(b * f), None),
                    (Some(f), None) => (None, None, Some(parent.font_size * f)),
                    (None, _) => (None, None, Some(font_size(v, parent.font_size, parent.root_font_size, viewport).unwrap_or(parent.font_size))),
                },
            },
        };
        let font_size = match (font_keyword, font_basis, given) {
            (Some(k), _, _) => if monospace { KEYWORD_SIZES[k].1 } else { KEYWORD_SIZES[k].0 },
            (None, Some(b), _) => if monospace { b * 13.0 / 16.0 } else { b },
            (_, _, given) => given.unwrap_or(parent.font_size),
        };
        let root_font_size = if tag == "html" { font_size } else { parent.root_font_size };
        let units = Units { font_size, root_font_size, viewport };
        let color = match get("color") {
            Some("currentcolor") | None => parent.color,
            Some(v) => css::color(v).unwrap_or(parent.color),
        };
        let display = match get("display") {
            Some("none") => Display::None,
            Some("flex" | "inline-flex" | "-webkit-box" | "-webkit-flex") => Display::Flex,
            Some("grid" | "inline-grid") => Display::Grid,
            Some("inline") => Display::Inline,
            Some("inline-block" | "inline-table") => Display::InlineBlock,
            Some("contents") => Display::Contents,
            _ => Display::Block,
        };
        // A box taken out of the flow is a block.
        let out_of_flow = matches!(get("position"), Some("absolute" | "fixed"));
        let display = match display {
            // Clipped to nothing (`clip: rect(0, 0, 0, 0)`, `clip-path:
            // inset(50%)`: how screen-reader-only text and KaTeX's MathML
            // are hidden): nothing of it is drawn, and out of the flow it
            // moves nothing else.
            _ if out_of_flow && (get("clip").is_some_and(|c| clipped_away(c, &units)) || get("clipPath").is_some_and(inset_away)) => Display::None,
            Display::Inline | Display::InlineBlock if out_of_flow => Display::Block,
            d => d,
        };
        // A filter on an inline element: Chromium filters it where it
        // stands in its line. It stands there as a box of its own (as an
        // inline-block, so it can't break across lines): as a block, a
        // word blurred in its sentence was on a line by itself.
        let filtered = display == Display::Inline && !out_of_flow && get("filter").is_some_and(|v| v != "none");
        let display = if filtered { Display::InlineBlock } else { display };
        // A float is a block (CSS's blockification) beside which the text
        // after it wraps; a flex or grid item, or a box out of the flow,
        // isn't floated.
        let float = match get("float") {
            _ if out_of_flow || matches!(parent.display, Display::Flex | Display::Grid) || display == Display::None => None,
            Some("left" | "inline-start") => Some(Side::Left),
            Some("right" | "inline-end") => Some(Side::Right),
            _ => None,
        };
        let display = match display {
            Display::Inline | Display::InlineBlock if float.is_some() => Display::Block,
            d => d,
        };
        let atomic = !out_of_flow && float.is_none() && (filtered || matches!(get("display"), Some("inline-block" | "inline-flex" | "inline-grid" | "inline-table")));
        // A table's parts are boxes of a table only where they are in the
        // flow and not flex or grid items, which are blocks (CSS's
        // blockification); a table stays a table.
        let part = match super::table::Part::of(get("display")) {
            super::table::Part::Table => super::table::Part::Table,
            _ if out_of_flow || matches!(parent.display, Display::Flex | Display::Grid) => super::table::Part::None,
            p => p,
        };
        // A length is inherited as the length, a number as the number. A
        // percentage is a whole one (Blink reads it as an integer: 107.5%
        // is 107%).
        let leading = match get("lineHeight") {
            None => parent.leading,
            Some("normal") => Leading::Normal,
            Some(v) => match css::number(v) {
                Some(m) => Leading::Times(m),
                None => css::length(v)
                    .map(|l| match l {
                        css::Length::Percent(p) => css::Length::Percent(p.trunc()),
                        l => l,
                    })
                    .and_then(|l| l.px(&units, font_size))
                    .map_or(parent.leading, Leading::Px),
            },
        };
        let line_height = match leading {
            Leading::Normal => None,
            Leading::Times(m) => Some(m),
            Leading::Px(px) => Some(px / font_size.max(1e-3)),
        };
        let letter_spacing = match get("letterSpacing") {
            None => parent.letter_spacing,
            Some("normal") => 0.0,
            Some(v) => css::length(v).and_then(|l| l.px(&units, font_size)).unwrap_or(0.0),
        };
        let word_spacing = match get("wordSpacing") {
            None => parent.word_spacing,
            Some("normal") => 0.0,
            Some(v) => css::length(v).and_then(|l| l.px(&units, 0.0)).unwrap_or(0.0),
        };
        let mut breaks = parent.breaks;
        let mut break_word = parent.break_word;
        match get("wordBreak") {
            Some("break-all") => (breaks.word, break_word) = (WordBreak::BreakAll, false),
            Some("keep-all") => (breaks.word, break_word) = (WordBreak::KeepAll, false),
            Some("break-word") => (breaks.word, break_word) = (WordBreak::Normal, true),
            Some(_) => (breaks.word, break_word) = (WordBreak::Normal, false),
            None => {}
        }
        match get("overflowWrap") {
            Some("anywhere") => breaks.overflow = OverflowWrap::Anywhere,
            Some("break-word") => breaks.overflow = OverflowWrap::BreakWord,
            Some(_) => breaks.overflow = OverflowWrap::Normal,
            None => {}
        }
        match get("lineBreak") {
            Some("loose") => breaks.line = LineBreak::Loose,
            Some("normal") => breaks.line = LineBreak::Normal,
            Some("strict") => breaks.line = LineBreak::Strict,
            Some("anywhere") => breaks.line = LineBreak::Anywhere,
            Some(_) => breaks.line = LineBreak::Auto,
            None => {}
        }
        // A length or percentage (of the width the text wraps in), with
        // each-line and hanging.
        let indent = match get("textIndent") {
            None => parent.indent,
            Some(v) => {
                let mut indent = Indent::default();
                for w in css::split(v, ' ') {
                    match w {
                        "each-line" => indent.each_line = true,
                        "hanging" => indent.hanging = true,
                        _ => {
                            if let Some(l) = css::length(w) {
                                let px = l.px(&units, 0.0).unwrap_or(0.0);
                                indent.px = px;
                                indent.fraction = (l.px(&units, 100.0).unwrap_or(px) - px) / 100.0;
                            }
                        }
                    }
                }
                (indent.px != 0.0 || indent.fraction != 0.0).then_some(indent)
            }
        };
        let wrap_style = match get("textWrapStyle") {
            None => parent.wrap_style,
            Some("balance") => WrapStyle::Balance,
            Some("pretty") => WrapStyle::Pretty,
            Some(_) => WrapStyle::Auto,
        };
        let hyphens = match get("hyphens").map(str::trim) {
            None => parent.hyphens,
            Some(v) if v.eq_ignore_ascii_case("none") => Hyphens::None,
            Some(v) if v.eq_ignore_ascii_case("auto") => Hyphens::Auto,
            Some(_) => Hyphens::Manual,
        };
        // The `lang` attribute, as a declaration of the browser's.
        let lang = get("ngmLang").map_or_else(|| parent.lang.clone(), |v| Some(v.trim().into()));
        let hyphen_limits = get("hyphenateLimitChars").and_then(hyphen_limits).unwrap_or(parent.hyphen_limits);
        let quotes = get("quotes").map_or(parent.quotes.clone(), |v| Some(v.into()));
        let font_weight = match get("fontWeight") {
            None => parent.font_weight,
            Some("normal") => 400.0,
            Some("bold") => 700.0,
            Some("bolder") => if parent.font_weight < 600.0 { 700.0 } else { 900.0 },
            Some("lighter") => if parent.font_weight > 500.0 { 400.0 } else { 100.0 },
            Some(v) => css::number(v).unwrap_or(parent.font_weight),
        };
        let underline_offset = match get("textUnderlineOffset") {
            None => parent.underline_offset,
            Some("auto") => None,
            Some(v) => css::length(v).and_then(|l| {
                let px = l.px(&units, 0.0)?;
                Some((px, l.px(&units, 1.0)? - px))
            }),
        };
        let skip_ink = get("textDecorationSkipInk").map_or(parent.skip_ink, |v| v != "none");
        // Decorations reach the in-flow content inside, but not a box
        // taken out of the flow or one standing in a line on its own.
        let decorations = {
            let inherited = if out_of_flow || atomic { Rc::new(Vec::new()) } else { parent.decorations.clone() };
            let lines = get("textDecorationLine").unwrap_or("none");
            let has = |l: &str| lines.split_whitespace().any(|w| w == l);
            if has("underline") || has("overline") || has("line-through") {
                let style = match get("textDecorationStyle") {
                    Some("double") => LineStyle::Double,
                    Some("dotted") => LineStyle::Dotted,
                    Some("dashed") => LineStyle::Dashed,
                    Some("wavy") => LineStyle::Wavy,
                    _ => LineStyle::Solid,
                };
                let color = match get("textDecorationColor") {
                    None | Some("currentcolor") => color,
                    Some(v) => css::color(v).unwrap_or(color),
                };
                let thickness = match get("textDecorationThickness") {
                    None | Some("auto") => Thickness::Auto,
                    Some("from-font") => Thickness::FromFont,
                    Some(v) => css::length(v).and_then(|l| l.px(&units, font_size)).map_or(Thickness::Auto, Thickness::Px),
                };
                let mut list = (*inherited).clone();
                list.push(Decoration {
                    under: has("underline"),
                    over: has("overline"),
                    through: has("line-through"),
                    style,
                    color,
                    thickness,
                    offset: underline_offset.map(|(px, em)| px + em * font_size),
                    skip_ink,
                    size: font_size,
                    weight: font_weight,
                    font: get("fontFamily").map_or_else(|| parent.font_family.clone(), |f| font_family(f).into()),
                    italic: match get("fontStyle") {
                        Some("italic" | "oblique") => true,
                        Some(_) => false,
                        None => parent.italic,
                    },
                    id: NEXT_DECORATION.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                });
                Rc::new(list)
            } else {
                inherited
            }
        };
        // white-space's longhands, each inherited on its own.
        let (collapse, wrap) = parent.white_space.parts();
        let collapse = match get("whiteSpaceCollapse") {
            None => collapse,
            Some("preserve" | "break-spaces") => Collapse::Preserve,
            Some("preserve-breaks") => Collapse::Breaks,
            Some(_) => Collapse::Collapse,
        };
        let wrap = get("textWrapMode").map_or(wrap, |v| v != "nowrap");
        let white_space = WhiteSpace::of(collapse, wrap);
        Computed {
            display,
            atomic,
            float,
            positioned: matches!(get("position"), Some("absolute" | "relative" | "fixed" | "sticky")),
            z_index: get("zIndex").and_then(css::number).map(|z| z as i32),
            visible: match get("visibility") {
                Some("hidden" | "collapse") => false,
                Some("visible") => true,
                _ => parent.visible,
            },
            pixelated: match get("imageRendering") {
                Some("pixelated" | "crisp-edges") => true,
                Some(_) => false,
                None => parent.pixelated,
            },
            opacity: get("opacity").and_then(|v| amount(v)).unwrap_or(1.0).clamp(0.0, 1.0),
            color,
            font_family: get("fontFamily").map_or_else(|| parent.font_family.clone(), |f| font_family(f).into()),
            font_size,
            monospace,
            font_keyword,
            font_basis,
            font_weight,
            italic: match get("fontStyle") {
                Some("italic" | "oblique") => true,
                Some(_) => false,
                None => parent.italic,
            },
            line_height,
            leading,
            letter_spacing,
            word_spacing,
            breaks,
            break_word,
            indent,
            wrap_style,
            hyphens,
            lang,
            hyphen_limits,
            quotes,
            text_align: get("textAlign").map_or_else(|| parent.text_align.clone(), Rc::from),
            text_transform: get("textTransform").map_or_else(|| parent.text_transform.clone(), Rc::from),
            writing: get("writingMode").and_then(Writing::of).unwrap_or(parent.writing),
            orientation: get("textOrientation").and_then(Orientation::of).unwrap_or(parent.orientation),
            spacing_trim: get("textSpacingTrim").and_then(SpacingTrim::of).unwrap_or(parent.spacing_trim),
            white_space,
            text_shadows: match get("textShadow") {
                Some(v) => Rc::new(css::shadows(v)),
                None => parent.text_shadows.clone(),
            },
            list_style: match (get("listStyleType"), get("listStyleImage"), get("listStylePosition")) {
                (None, None, None) => parent.list_style.clone(),
                (t, i, p) => Rc::new((t.unwrap_or(&parent.list_style.0).to_string(), i.unwrap_or(&parent.list_style.1).to_string(), p.unwrap_or(&parent.list_style.2).to_string())),
            },
            decorations,
            underline_offset,
            skip_ink,
            text_fill: match get("textFillColor") {
                Some("currentcolor") => None,
                Some(v) => css::color(v),
                None => parent.text_fill,
            },
            font_variants: if FONT_VARIANTS.iter().any(|k| get(k).is_some()) {
                let mut v = (*parent.font_variants).clone();
                for (slot, k) in v.iter_mut().zip(FONT_VARIANTS) {
                    if let Some(value) = get(k) {
                        *slot = value.into();
                    }
                }
                Rc::new(v)
            } else {
                parent.font_variants.clone()
            },
            font_variations: get("fontVariationSettings").map_or_else(|| parent.font_variations.clone(), Rc::from),
            font_stretch: get("fontStretch").and_then(crate::fonts::stretch).unwrap_or(parent.font_stretch),
            stroke_width: match get("textStrokeWidth") {
                None => parent.stroke_width,
                Some("thin") => 1.0,
                Some("medium") => 3.0,
                Some("thick") => 5.0,
                Some(v) => css::length(v).and_then(|l| l.px(&units, font_size)).unwrap_or(parent.stroke_width).max(0.0),
            },
            stroke_color: match get("textStrokeColor") {
                None => parent.stroke_color,
                Some("currentcolor") => None,
                Some(v) => css::color(v).or(parent.stroke_color),
            },
            stroke_first: match get("paintOrder") {
                None => parent.stroke_first,
                Some(v) => {
                    // What isn't listed follows, in the normal order.
                    let mut order: Vec<&str> = v.split_whitespace().filter(|w| *w != "normal").collect();
                    for w in ["fill", "stroke", "markers"] {
                        if !order.contains(&w) {
                            order.push(w);
                        }
                    }
                    order.iter().position(|w| *w == "stroke") < order.iter().position(|w| *w == "fill")
                }
            },
            part,
            collapse: match get("borderCollapse") {
                Some("collapse") => true,
                Some("separate") => false,
                _ => parent.collapse,
            },
            spacing: match (get("borderSpacing"), get("webkitBorderHorizontalSpacing"), get("webkitBorderVerticalSpacing")) {
                (None, None, None) => parent.spacing,
                (v, x, y) => {
                    let px = |v: &str| css::length(v).and_then(|l| l.px(&units, 0.0)).map(|v| v.max(0.0));
                    let both: Vec<f32> = v.map(|v| v.split_whitespace().filter_map(px).collect()).unwrap_or_default();
                    let (bx, by) = match both.as_slice() {
                        [a] => (*a, *a),
                        [a, b] => (*a, *b),
                        _ => parent.spacing,
                    };
                    (x.and_then(px).unwrap_or(bx), y.and_then(px).unwrap_or(by))
                }
            },
            vars,
            registry: parent.registry.clone(),
            root_font_size,
            decls,
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.decls.get(key).map(String::as_str)
    }

    /// `v` with its `var()`s filled in from the custom properties here;
    /// None where one is missing and has no fallback.
    pub fn substituted(&self, v: &str) -> Option<String> {
        let lookup = |name: &str| -> Option<String> { self.vars.get(name).cloned().or_else(|| self.registry.get(name).and_then(|r| r.initial.clone())) };
        substitute(v, &lookup, 0)
    }

    /// The OpenType features the text is to be shaped with, in parley's
    /// form (`"tnum" 1, "liga" 0`): font-variant's, font-kerning's, then
    /// font-feature-settings' (which win). None for the font's own.
    pub fn features(&self) -> Result<Option<String>, String> {
        let [numeric, ligatures, caps, position, east_asian, kerning, settings, synthesis_weight, synthesis_style] = &*self.font_variants;
        let mut out: Vec<(String, u32)> = Vec::new();
        for w in numeric.split_whitespace() {
            let tag = match w {
                "lining-nums" => "lnum",
                "oldstyle-nums" => "onum",
                "proportional-nums" => "pnum",
                "tabular-nums" => "tnum",
                "diagonal-fractions" => "frac",
                "stacked-fractions" => "afrc",
                "ordinal" => "ordn",
                "slashed-zero" => "zero",
                _ => continue,
            };
            out.push((tag.into(), 1));
        }
        for w in ligatures.split_whitespace() {
            let set: &[(&str, u32)] = match w {
                "none" => &[("liga", 0), ("clig", 0), ("dlig", 0), ("hlig", 0), ("calt", 0)],
                "common-ligatures" => &[("liga", 1), ("clig", 1)],
                "no-common-ligatures" => &[("liga", 0), ("clig", 0)],
                "discretionary-ligatures" => &[("dlig", 1)],
                "no-discretionary-ligatures" => &[("dlig", 0)],
                "historical-ligatures" => &[("hlig", 1)],
                "no-historical-ligatures" => &[("hlig", 0)],
                "contextual" => &[("calt", 1)],
                "no-contextual" => &[("calt", 0)],
                _ => &[],
            };
            out.extend(set.iter().map(|&(t, v)| (t.to_string(), v)));
        }
        match &**kerning {
            "none" => out.push(("kern".into(), 0)),
            "normal" => out.push(("kern".into(), 1)),
            _ => {}
        }
        // A browser makes small capitals, superscripts and the like up
        // when the font has none; ngm doesn't yet.
        for (name, v) in [("font-variant-caps", caps), ("font-variant-position", position), ("font-variant-east-asian", east_asian)] {
            if &**v != "normal" {
                return Err(format!("ngm can't do {name}: {v} yet"));
            }
        }
        if &**settings != "normal" {
            out.extend(feature_settings(settings));
        }
        // ngm's mark for parley: nothing trimmed.
        if self.spacing_trim == SpacingTrim::SpaceAll {
            out.push(("ngmS".into(), 1));
        }
        // ngm's marks for the fonts it picks: no bold or italic
        // synthesized (`coretext.rs`).
        if &**synthesis_weight == "none" {
            out.push(("ngmB".into(), 1));
        }
        if &**synthesis_style == "none" {
            out.push(("ngmI".into(), 1));
        }
        Ok((!out.is_empty()).then(|| out.iter().map(|(t, v)| format!("\"{t}\" {v}")).collect::<Vec<_>>().join(", ")))
    }

    /// The axes of a variable font set by font-variation-settings, in
    /// parley's form (`"wght" 650, "wdth" 80`), after those ngm sets
    /// itself (the weight, `opsz`), so they win; a font without an axis
    /// leaves it, as Chromium does. None for `normal`.
    pub fn variations(&self) -> Option<String> {
        let v = self.font_variations.trim();
        if v == "normal" {
            return None;
        }
        let pairs: Vec<String> = css::split(v, ',')
            .iter()
            .filter_map(|pair| match css::split(pair, ' ').as_slice() {
                [tag, num] => {
                    let tag = tag.trim_matches(|c| c == '"' || c == '\'');
                    Some(format!("\"{tag}\" {}", num.parse::<f64>().ok()?))
                }
                _ => None,
            })
            .collect();
        (!pairs.is_empty()).then(|| pairs.join(", "))
    }

    /// What getComputedStyle() reads of it, as Chromium writes values
    /// back: lengths in px, colors as rgb(), keywords and numbers as they
    /// are; its custom properties as given. What would need more to
    /// resolve (a percentage, a transform, a shadow) is left out, and
    /// asking for it stops the render.
    pub fn resolved(&self, viewport: (f32, f32)) -> Map<String, Value> {
        let u = self.units(viewport);
        let number = |v: f32| {
            let v = (v * 1000.0).round() / 1000.0;
            if v.fract() == 0.0 { format!("{}", v as i64) } else { format!("{v}") }
        };
        let rgb = |c: Rgba| {
            let [r, g, b, a] = c.map(|x| x.clamp(0.0, 1.0));
            let byte = |x: f32| (x * 255.0).round() as u8;
            if a >= 1.0 { format!("rgb({}, {}, {})", byte(r), byte(g), byte(b)) } else { format!("rgba({}, {}, {}, {})", byte(r), byte(g), byte(b), number(a)) }
        };
        let mut out = Map::new();
        for (k, v) in &self.decls {
            let v = v.trim();
            let value = if k.ends_with("olor") || k == "fill" || k == "stroke" {
                if v == "currentcolor" || v == "currentColor" { Some(rgb(self.color)) } else { css::color(v).map(rgb) }
            } else if !v.bytes().any(|b| b.is_ascii_digit()) {
                (!v.contains('(')).then(|| v.to_string())
            } else if v.parse::<f64>().is_ok() {
                Some(v.to_string())
            } else if !v.contains(' ') && !v.ends_with('%') {
                css::length(v).and_then(|l| l.px(&u, 0.0)).map(|px| format!("{}px", number(px)))
            } else {
                None
            };
            if let Some(value) = value {
                out.insert(k.clone(), Value::String(value));
            }
        }
        for (k, v) in self.vars.iter() {
            out.insert(k.clone(), Value::String(v.trim().to_string()));
        }
        let display = match self.display {
            Display::None => "none",
            Display::Contents => "contents",
            Display::Block => "block",
            Display::Inline => "inline",
            Display::InlineBlock => "inline-block",
            Display::Flex if self.atomic => "inline-flex",
            Display::Flex => "flex",
            Display::Grid if self.atomic => "inline-grid",
            Display::Grid => "grid",
        };
        let leading = match self.leading {
            Leading::Normal => "normal".to_string(),
            Leading::Times(t) => format!("{}px", number(t * self.font_size)),
            Leading::Px(px) => format!("{}px", number(px)),
        };
        for (k, v) in [
            ("display", display.to_string()),
            ("color", rgb(self.color)),
            ("fontSize", format!("{}px", number(self.font_size))),
            ("fontFamily", self.font_family.to_string()),
            ("fontWeight", number(self.font_weight)),
            ("fontStyle", (if self.italic { "italic" } else { "normal" }).to_string()),
            ("lineHeight", leading),
            ("letterSpacing", if self.letter_spacing == 0.0 { "normal".to_string() } else { format!("{}px", number(self.letter_spacing)) }),
            ("textAlign", self.text_align.to_string()),
            ("textTransform", self.text_transform.to_string()),
            ("visibility", (if self.visible { "visible" } else { "hidden" }).to_string()),
            ("opacity", number(self.opacity)),
        ] {
            out.insert(k.to_string(), Value::String(v));
        }
        out
    }

    pub fn units(&self, viewport: (f32, f32)) -> Units {
        Units { font_size: self.font_size, root_font_size: self.root_font_size, viewport }
    }

    /// A color property, with currentcolor resolved.
    pub fn color_of(&self, key: &str) -> Option<Rgba> {
        match self.get(key)? {
            "currentcolor" | "currentColor" => Some(self.color),
            v => css::color(v),
        }
    }

    /// Whether the element is drawn as a box of its own: something more
    /// than text styling, so it can't be folded into a run of text.
    pub fn has_box(&self) -> bool {
        self.positioned
            || ["backgroundColor", "backgroundImage", "boxShadow", "transform", "filter"].iter().any(|k| self.get(k).is_some_and(|v| v != "none" && v != "transparent"))
            || SIDES.iter().any(|s| self.get(&format!("border{s}Style")).is_some_and(|v| v != "none" && v != "hidden"))
            || SIDES.iter().any(|s| self.get(&format!("padding{s}")).is_some_and(|v| css::length(v).is_some_and(|l| l != Length::Px(0.0))))
    }
}

/// A number, or a percentage as a fraction.
pub fn amount(v: &str) -> Option<f32> {
    match v.trim().strip_suffix('%') {
        Some(p) => css::number(p).map(|p| p / 100.0),
        None => css::number(v),
    }
}

/// font-size's keywords, xx-small to xxx-large, in Chromium's sizes: in
/// most families, and in `monospace` alone.
pub const KEYWORD_SIZES: [(f32, f32); 8] = [(9.0, 9.0), (10.0, 10.0), (13.0, 12.0), (16.0, 13.0), (18.0, 16.0), (24.0, 20.0), (32.0, 26.0), (48.0, 39.0)];

fn keyword_size(v: &str) -> Option<usize> {
    ["xx-small", "x-small", "small", "medium", "large", "x-large", "xx-large", "xxx-large"]
        .iter()
        .position(|k| v.eq_ignore_ascii_case(k))
        .or_else(|| v.eq_ignore_ascii_case("-webkit-xxx-large").then_some(7))
        .or_else(|| v.eq_ignore_ascii_case("initial").then_some(3))
}

/// A font size that is a multiple of the parent's, and keeps its being
/// from a keyword: `em`, `%` (in calc() too, alone), `smaller`, `larger`.
/// calc() with anything else, rem, min() and the rest don't.
fn relative_size(v: &str) -> Option<f32> {
    let v = v.to_ascii_lowercase();
    match v.as_str() {
        "smaller" => return Some(1.0 / 1.2),
        "larger" => return Some(1.2),
        _ => {}
    }
    if let Some(n) = v.strip_suffix("em").filter(|n| !n.ends_with('r')) {
        return css::number(n);
    }
    let p = v.strip_prefix("calc(").and_then(|p| p.strip_suffix(')')).unwrap_or(&v);
    p.trim().strip_suffix('%').and_then(css::number).map(|n| n / 100.0)
}

/// A font at a size, as `ch` and `ex` depend on it.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct FontKey {
    pub family: Rc<str>,
    pub italic: bool,
    /// The weight, stretch and size, as bits.
    pub weight: u32,
    pub stretch: u32,
    pub size: u32,
}

thread_local! {
    /// What `ch` and `ex` are in the fonts met so far, in px, and the
    /// fonts they were wanted in and not known.
    static FONT_UNITS: std::cell::RefCell<(HashMap<FontKey, (f32, f32)>, Vec<FontKey>)> = Default::default();
}

/// `ch` and `ex` in a style's font, in px. The text engine has them, and
/// styles are made without it: a font not asked about before is noted
/// (`wanted_fonts`) and CSS's fallback given, half the size, for
/// `dom::lower` to measure it and lower the page again.
fn font_units(c: &Computed) -> (f32, f32) {
    let key = FontKey { family: c.font_family.clone(), italic: c.italic, weight: c.font_weight.to_bits(), stretch: c.font_stretch.to_bits(), size: c.font_size.to_bits() };
    FONT_UNITS.with(|f| {
        let (known, wanted) = &mut *f.borrow_mut();
        known.get(&key).copied().unwrap_or_else(|| {
            if !wanted.contains(&key) {
                wanted.push(key);
            }
            (c.font_size / 2.0, c.font_size / 2.0)
        })
    })
}

/// The fonts whose `ch` and `ex` styles wanted and didn't have.
pub fn wanted_fonts() -> Vec<FontKey> {
    FONT_UNITS.with(|f| std::mem::take(&mut f.borrow_mut().1))
}

/// A font's `ch` and `ex`, in px, for the styles made from here on.
pub fn learn_font(key: FontKey, units: (f32, f32)) {
    FONT_UNITS.with(|f| f.borrow_mut().0.insert(key, units));
}

/// Whether a value may hold a length in `ch` or `ex`: a quick look,
/// `font_relative` decides.
fn has_font_units(v: &str) -> bool {
    v.as_bytes().windows(3).any(|w| (w[0].is_ascii_digit() || w[0] == b'.') && matches!([w[1].to_ascii_lowercase(), w[2].to_ascii_lowercase()], [b'c', b'h'] | [b'e', b'x']))
}

/// A value with its `ch` and `ex` lengths in px; None if it has none.
/// Strings, url() and names are passed over (`col1ch` is a name).
fn font_relative(v: &str, ch: f32, ex: f32) -> Option<String> {
    let b = v.as_bytes();
    let name = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'-' || c >= 0x80;
    let digit = |i: usize| b.get(i).is_some_and(u8::is_ascii_digit);
    let (mut out, mut copied, mut i) = (String::new(), 0, 0);
    while i < b.len() {
        match b[i] {
            q @ (b'"' | b'\'') => {
                i += 1;
                while i < b.len() && b[i] != q {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i += 1;
            }
            c if c.is_ascii_alphabetic() || c == b'_' || c == b'#' || c >= 0x80 || (c == b'-' && b.get(i + 1).is_some_and(|n| n.is_ascii_alphabetic() || matches!(n, b'-' | b'_'))) => {
                let start = i;
                i += 1;
                while i < b.len() && name(b[i]) {
                    i += 1;
                }
                if v[start..i].eq_ignore_ascii_case("url") && b.get(i) == Some(&b'(') {
                    while i < b.len() && b[i] != b')' {
                        i += 1;
                    }
                }
            }
            c if c.is_ascii_digit() || (c == b'.' && digit(i + 1)) => {
                let start = i;
                while digit(i) {
                    i += 1;
                }
                if b.get(i) == Some(&b'.') && digit(i + 1) {
                    i += 1;
                    while digit(i) {
                        i += 1;
                    }
                }
                if matches!(b.get(i), Some(b'e' | b'E')) {
                    let signed = if matches!(b.get(i + 1), Some(b'+' | b'-')) { i + 2 } else { i + 1 };
                    if digit(signed) {
                        i = signed;
                        while digit(i) {
                            i += 1;
                        }
                    }
                }
                let number = i;
                while i < b.len() && name(b[i]) {
                    i += 1;
                }
                let unit = &v[number..i];
                let one = if unit.eq_ignore_ascii_case("ch") {
                    ch
                } else if unit.eq_ignore_ascii_case("ex") {
                    ex
                } else {
                    continue;
                };
                let Ok(n) = v[start..number].parse::<f64>() else { continue };
                out.push_str(&v[copied..start]);
                out.push_str(&format!("{}px", n * one as f64));
                copied = i;
            }
            _ => i += 1,
        }
    }
    (copied > 0).then(|| {
        out.push_str(&v[copied..]);
        out
    })
}

fn font_size(v: &str, parent: f32, root: f32, viewport: (f32, f32)) -> Option<f32> {
    match v {
        "smaller" => return Some(parent / 1.2),
        "larger" => return Some(parent * 1.2),
        _ => {}
    }
    if let Some(k) = keyword_size(v) {
        return Some(KEYWORD_SIZES[k].0);
    }
    // em and % are of the parent's size.
    let units = Units { font_size: parent, root_font_size: root, viewport };
    css::length(v)?.px(&units, parent)
}

/// A font-family list as the fonts know it: quotes off, CSS's generic
/// names mapped to the system's.
pub(crate) fn font_family(v: &str) -> String {
    css::split(v, ',')
        .into_iter()
        // Chromium doesn't know the ui- families (only Safari does), so
        // it goes on to the next. Nor does the headless one Remotion
        // renders with know -apple-system (measured: alone it is the
        // standard font, before Georgia it is Georgia); Chrome's own
        // name for the system font it does know.
        .filter(|f| !f.trim().starts_with("ui-") && f.trim() != "-apple-system")
        .map(|f| {
            let f = f.trim().trim_matches(|c| c == '"' || c == '\'');
            match f {
                "BlinkMacSystemFont" => "system-ui",
                // The generic families as the headless Chromium Remotion
                // renders with has them: Blink's own defaults (Chrome's
                // settings would say Times, Helvetica and Courier), and
                // Menlo for monospace. "Script" for cursive isn't a font,
                // so it is the standard one.
                "serif" | "cursive" => "Times New Roman",
                "sans-serif" => "Arial",
                "monospace" => "Menlo",
                "fantasy" => "Impact",
                other => other,
            }
            .to_string()
        })
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ch_and_ex_become_px() {
        let px = |v: &str| font_relative(v, 10.0, 5.0);
        assert_eq!(px("2ch").as_deref(), Some("20px"));
        assert_eq!(px("-1.5ex").as_deref(), Some("-7.5px"));
        assert_eq!(px(".5CH").as_deref(), Some("5px"));
        assert_eq!(px("calc(100% - 3ch)").as_deref(), Some("calc(100% - 30px)"));
        assert_eq!(px("1ch 2px 3ex").as_deref(), Some("10px 2px 15px"));
        assert_eq!(px("1e1ch").as_deref(), Some("100px"));
        // Names, strings, url() and other units are left alone.
        for v in ["col1ch", "\"2ch\"", "url(a/2ch)", "#1ec", "2chx", "10px", "ex-height 0.5", "--w2ch"] {
            assert!(!has_font_units(v) || px(v).is_none(), "{v}: {:?}", px(v));
        }
        assert_eq!(px("\"1ch\" 1ch").as_deref(), Some("\"1ch\" 10px"));
    }

    #[test]
    fn a_style_reads_ch_in_its_own_font() {
        let root = Computed::root();
        let own = |list: &[(&str, &str)]| list.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<Vec<_>>();
        let key = |family: &str, size: f32| FontKey { family: family.into(), italic: false, weight: 400f32.to_bits(), stretch: 1f32.to_bits(), size: size.to_bits() };
        wanted_fonts();
        // Not known yet: CSS's fallback, and the font is asked for.
        let first = Computed::of(&root, "div", &own(&[("fontFamily", "Test Mono"), ("fontSize", "20px"), ("width", "10ch")]), (100.0, 100.0));
        assert_eq!(first.get("width"), Some("100px"));
        assert_eq!(wanted_fonts(), vec![key("Test Mono", 20.0)]);
        // Once measured, it is the font's; the element's own font, at its size.
        learn_font(key("Test Mono", 20.0), (12.0, 9.0));
        let again = Computed::of(&root, "div", &own(&[("fontFamily", "Test Mono"), ("fontSize", "20px"), ("width", "10ch"), ("height", "calc(2ex + 1px)")]), (100.0, 100.0));
        assert_eq!((again.get("width"), again.get("height")), (Some("120px"), Some("calc(18px + 1px)")));
        assert!(wanted_fonts().is_empty());
        // A font size in ch is of the parent's font.
        let child = Computed::of(&again, "span", &own(&[("fontSize", "2ch")]), (100.0, 100.0));
        assert_eq!(child.font_size, 24.0);
    }

    #[test]
    fn spacing_trim_values() {
        assert_eq!(SpacingTrim::of("normal"), Some(SpacingTrim::Normal));
        assert_eq!(SpacingTrim::of("space-all"), Some(SpacingTrim::SpaceAll));
        assert_eq!(SpacingTrim::of("trim-both"), None);
        // An opening bracket or quote is what space-first and trim-start would trim.
        assert!(SpacingTrim::TrimStart.check("他说：「你好」").is_err());
        assert!(SpacingTrim::SpaceFirst.check("“你好”").is_err());
        assert!(SpacingTrim::TrimStart.check("你好。」").is_ok());
        assert!(SpacingTrim::Normal.check("「你好」").is_ok());
    }

    #[test]
    fn generic_families_as_headless_chromium() {
        assert_eq!(font_family("'Inter', -apple-system, ui-sans-serif, sans-serif"), "Inter, Arial");
        assert_eq!(font_family("-apple-system, BlinkMacSystemFont, 'PingFang SC'"), "system-ui, PingFang SC");
        assert_eq!(font_family("-apple-system, 'PingFang SC'"), "PingFang SC");
        assert_eq!(font_family("monospace"), "Menlo");
        assert_eq!(font_family("Georgia, serif"), "Georgia, Times New Roman");
    }

    fn decls(pairs: &[(&str, &str)]) -> Vec<(String, String)> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn shorthands_and_vars() {
        let root = Computed::root();
        let parent = Computed::of(&root, "div", &decls(&[("--gap", "12px"), ("color", "red")]), (100.0, 100.0));
        let c = Computed::of(
            &parent,
            "div",
            &decls(&[("margin", "1px 2px"), ("marginLeft", "5px"), ("border", "2px solid"), ("gap", "var(--gap)"), ("flex", "1")]),
            (100.0, 100.0),
        );
        assert_eq!(c.get("marginLeft"), Some("5px"));
        assert_eq!(c.get("marginRight"), Some("2px"));
        assert_eq!(c.get("borderTopColor"), Some("currentcolor"));
        assert_eq!(c.color_of("borderTopColor"), Some([1.0, 0.0, 0.0, 1.0]));
        assert_eq!(c.get("columnGap"), Some("12px"));
        assert_eq!(c.get("flexBasis"), Some("0%"));
        let h1 = Computed::of(&c, "h1", &[], (100.0, 100.0));
        assert_eq!((h1.font_size, h1.font_weight), (32.0, 700.0));
    }

    #[test]
    fn line_heights_inherit_as_css_has_them() {
        let root = Computed::root();
        let of = |parent: &Computed, pairs: &[(&str, &str)]| Computed::of(parent, "span", &decls(pairs), (100.0, 100.0));
        // A length (or a percentage, or em) is inherited as the length...
        for given in ["24px", "150%", "1.5em"] {
            let p = of(&root, &[("lineHeight", given)]);
            let child = of(&p, &[("fontSize", "32px")]);
            assert_eq!((child.leading, child.line_height), (Leading::Px(24.0), Some(0.75)), "{given}");
        }
        // ...a number as the number.
        let child = of(&of(&root, &[("lineHeight", "1.5")]), &[("fontSize", "32px")]);
        assert_eq!((child.leading, child.line_height), (Leading::Times(1.5), Some(1.5)));
        assert_eq!(of(&child, &[("lineHeight", "normal")]).line_height, None);
    }

    #[test]
    fn longhands_from_shorthands_and_other_names() {
        let root = Computed::root();
        let at = |pairs: &[(&str, &str)]| Computed::of(&root, "div", &decls(pairs), (100.0, 100.0));
        let f = at(&[("fontFeatureSettings", "\"tnum\""), ("font", "italic bold 20px/1.5 Georgia, \"Times New Roman\", serif")]);
        assert_eq!((f.font_size, f.font_weight, f.italic, f.line_height), (20.0, 700.0, true, Some(1.5)));
        assert!(f.font_family.starts_with("Georgia"), "{}", f.font_family);
        assert_eq!(f.get("fontFeatureSettings"), Some("normal"));
        assert_eq!(at(&[("font", "12px / 30px a")]).line_height, Some(2.5));
        // A system font is left for the check to name.
        assert_eq!(at(&[("font", "caption")]).get("font"), Some("caption"));
        // white-space is its longhands, in the order given.
        assert_eq!(at(&[("whiteSpace", "pre"), ("textWrapMode", "wrap")]).white_space, WhiteSpace::PreWrap);
        assert_eq!(at(&[("textWrap", "nowrap")]).white_space, WhiteSpace::NoWrap);
        let pre_line = at(&[("whiteSpace", "pre-line")]);
        assert_eq!(Computed::of(&pre_line, "span", &decls(&[("textWrapMode", "nowrap")]), (100.0, 100.0)).white_space, WhiteSpace::PreLineNoWrap);
        let l = at(&[("inlineSize", "50px"), ("maxBlockSize", "9px"), ("borderBlock", "1px solid red"), ("borderInlineStartColor", "blue"), ("webkitTransform", "scale(2)"), ("WebkitBoxShadow", "none"), ("webkitMarginStart", "3px"), ("display", "inline flex")]);
        assert_eq!((l.get("width"), l.get("maxHeight"), l.get("borderBottomStyle"), l.get("borderLeftColor"), l.get("transform")), (Some("50px"), Some("9px"), Some("solid"), Some("blue"), Some("scale(2)")));
        assert_eq!((l.get("marginLeft"), l.get("display")), (Some("3px"), Some("inline-flex")));
        let d = at(&[("textDecoration", "underline wavy #f00 2px")]);
        assert_eq!((d.get("textDecorationStyle"), d.get("textDecorationColor"), d.get("textDecorationThickness")), (Some("wavy"), Some("#f00"), Some("2px")));
    }

    #[test]
    fn monospace_sizes_from_keywords() {
        // Measured in Remotion's Chromium: each chain of declarations,
        // outermost first, and the innermost's font size.
        let root = Computed::root();
        let size = |chain: &[&[(&str, &str)]]| {
            let mut c = Computed::of(&root, "body", &decls(&[]), (100.0, 100.0));
            for pairs in chain {
                c = Computed::of(&c, "div", &decls(pairs), (100.0, 100.0));
            }
            c.font_size
        };
        let mono = ("fontFamily", "monospace");
        let cases: &[(&[&[(&str, &str)]], f32)] = &[
            (&[&[mono]], 13.0),
            (&[&[("fontSize", "40px")], &[mono]], 40.0),
            (&[&[("fontFamily", "monospace, monospace")]], 16.0),
            (&[&[("fontFamily", "Menlo, monospace")]], 16.0),
            (&[&[("fontFamily", "MONOSPACE")]], 13.0),
            (&[&[("fontFamily", "'monospace'")]], 16.0),
            (&[&[mono, ("fontSize", "2em")]], 26.0),
            (&[&[mono, ("fontSize", "150%")]], 19.5),
            (&[&[mono, ("fontSize", "calc(200%)")]], 26.0),
            (&[&[mono, ("fontSize", "calc(2em)")]], 32.0),
            (&[&[mono, ("fontSize", "clamp(10px, 2em, 100px)")]], 32.0),
            (&[&[mono, ("fontSize", "calc(10px + 1em)")]], 26.0),
            (&[&[("fontSize", "large")], &[mono]], 16.0),
            (&[&[mono, ("fontSize", "small")]], 12.0),
            (&[&[mono, ("fontSize", "xxx-large")]], 39.0),
            (&[&[mono], &[("fontFamily", "Arial")]], 16.0),
            (&[&[("fontSize", "40px")], &[mono], &[("fontFamily", "Arial")]], 40.0),
            (&[&[mono], &[("fontSize", "smaller"), ("fontFamily", "Arial")]], 16.0 / 1.2),
            (&[&[mono, ("fontSize", "larger")]], 15.6),
            (&[&[mono, ("fontSize", "1.5em")], &[("fontSize", "1.5em")]], 29.25),
            (&[&[mono, ("fontSize", "1.5em")], &[("fontSize", "1.5em")], &[("fontFamily", "Arial")]], 36.0),
            (&[&[("fontSize", "x-large")], &[("fontSize", "2em")], &[mono]], 39.0),
            (&[&[("fontSize", "2em")], &[mono]], 26.0),
            (&[&[("fontSize", "20px")], &[("fontSize", "medium")], &[mono]], 13.0),
            (&[&[("fontSize", "40px")], &[mono], &[("fontSize", "0.5em")]], 20.0),
            (&[&[("fontSize", "40px")], &[mono], &[("fontSize", "2rem")]], 32.0),
            (&[&[mono], &[("fontSize", "0.5em")]], 6.5),
        ];
        for (chain, want) in cases {
            assert!((size(chain) - want).abs() < 1e-3, "{chain:?}: {} not {want}", size(chain));
        }
        // The root's size is the rem.
        let html = Computed::of(&root, "html", &decls(&[mono]), (100.0, 100.0));
        assert_eq!((html.font_size, html.root_font_size), (13.0, 13.0));
    }

    #[test]
    fn grid_shorthands() {
        let root = Computed::root();
        let at = |pairs: &[(&str, &str)]| Computed::of(&root, "div", &decls(pairs), (100.0, 100.0));
        let grid = |c: &Computed| ["gridTemplateRows", "gridTemplateColumns", "gridTemplateAreas", "gridAutoFlow", "gridAutoRows", "gridAutoColumns"].map(|k| c.get(k).unwrap_or("-").to_string());
        // Strings are rows of areas, each with its size (auto if none);
        // names after one row and before the next name the same line.
        let t = at(&[("gridTemplate", "[t] \"p q\" 36px [m] [n] \"r r\" [b] / [l] 1fr [c] 2fr [r]")]);
        assert_eq!(grid(&t)[..3], ["[t] 36px [m n] auto [b]", "[l] 1fr [c] 2fr [r]", "\"p q\" \"r r\""]);
        assert_eq!(grid(&at(&[("gridTemplate", "30px 50px / 100px 1fr")]))[..3], ["30px 50px", "100px 1fr", "none"]);
        // Rows that aren't a grid of rectangles: Chromium drops it, ngm stops.
        assert_eq!(at(&[("gridTemplate", "\"a b\" \"b a\" / 1fr 1fr")]).get("gridTemplate"), Some("\"a b\" \"b a\" / 1fr 1fr"));
        assert_eq!(grid(&at(&[("grid", "auto-flow / 1fr 1fr")])), ["none", "1fr 1fr", "none", "row", "auto", "auto"]);
        assert_eq!(grid(&at(&[("grid", "30px / dense auto-flow 60px")])), ["30px", "none", "none", "column dense", "auto", "60px"]);
        assert_eq!(grid(&at(&[("grid", "\"m s\" 50px / 2fr 1fr")])), ["50px", "2fr 1fr", "\"m s\"", "row", "auto", "auto"]);
        // One name is the line at both ends.
        let p = at(&[("gridColumn", "content"), ("gridRow", "2")]);
        assert_eq!([p.get("gridColumnStart"), p.get("gridColumnEnd"), p.get("gridRowStart"), p.get("gridRowEnd")], [Some("content"), Some("content"), Some("2"), Some("auto")]);
    }

    #[test]
    fn font_variations() {
        let root = Computed::root();
        let at = |parent: &Computed, pairs: &[(&str, &str)]| Computed::of(parent, "span", &decls(pairs), (100.0, 100.0));
        assert_eq!(root.variations(), None);
        let a = at(&root, &[("fontVariationSettings", "'wght' 650, \"wdth\" 80.5")]);
        assert_eq!(a.variations().as_deref(), Some("\"wght\" 650, \"wdth\" 80.5"));
        // Inherited, as CSS has it; `normal` is the font's own.
        assert_eq!(at(&a, &[]).variations().as_deref(), Some("\"wght\" 650, \"wdth\" 80.5"));
        assert_eq!(at(&a, &[("fontVariationSettings", "normal")]).variations(), None);
        // font-stretch picks a width, inherited.
        let c = at(&root, &[("fontStretch", "condensed")]);
        assert_eq!((c.font_stretch, at(&c, &[]).font_stretch, at(&c, &[("fontStretch", "112.5%")]).font_stretch), (0.75, 0.75, 1.125));
    }

    #[test]
    fn font_features() {
        let at = |parent: &Computed, pairs: &[(&str, &str)]| Computed::of(parent, "span", &decls(pairs), (100.0, 100.0));
        let root = Computed::root();
        assert_eq!(root.features(), Ok(None));
        // Each property inherits on its own; font-feature-settings come
        // last, and win.
        let a = at(&root, &[("fontVariantNumeric", "tabular-nums slashed-zero"), ("fontKerning", "none")]);
        let b = at(&a, &[("fontFeatureSettings", "\"tnum\" 0, 'ss01'"), ("fontVariantLigatures", "no-common-ligatures")]);
        assert_eq!(b.features().unwrap().as_deref(), Some("\"tnum\" 1, \"zero\" 1, \"liga\" 0, \"clig\" 0, \"kern\" 0, \"tnum\" 0, \"ss01\" 1"));
        // A list that doesn't parse is dropped, as a browser drops it.
        assert_eq!(at(&root, &[("fontFeatureSettings", "tnum")]).features(), Ok(None));
        // The shorthand sets each part, and resets the rest.
        let c = at(&b, &[("fontVariant", "oldstyle-nums")]);
        assert_eq!(c.features().unwrap().as_deref(), Some("\"onum\" 1, \"kern\" 0, \"tnum\" 0, \"ss01\" 1"));
        // font-synthesis: what it doesn't name isn't synthesized (ngm's
        // marks), inherited.
        let none = at(&root, &[("fontSynthesis", "none")]);
        assert_eq!(at(&none, &[]).features().unwrap().as_deref(), Some("\"ngmB\" 1, \"ngmI\" 1"));
        assert_eq!(at(&root, &[("fontSynthesis", "style small-caps")]).features().unwrap().as_deref(), Some("\"ngmB\" 1"));
        assert_eq!(at(&none, &[("fontSynthesisWeight", "auto")]).features().unwrap().as_deref(), Some("\"ngmI\" 1"));
        assert_eq!(at(&root, &[("fontSynthesis", "weight style")]).features(), Ok(None));
        // What a browser would make up when the font lacks it is an error.
        let caps = at(&root, &[("fontVariant", "small-caps")]);
        assert!(caps.features().unwrap_err().contains("font-variant-caps: small-caps"));
    }

    #[test]
    fn text_strokes() {
        let at = |parent: &Computed, pairs: &[(&str, &str)]| Computed::of(parent, "span", &decls(pairs), (100.0, 100.0));
        let root = Computed::root();
        let a = at(&root, &[("color", "red"), ("webkitTextStroke", "#00f 3px")]);
        assert_eq!((a.stroke_width, a.stroke_color, a.stroke_first), (3.0, Some([0.0, 0.0, 1.0, 1.0]), false));
        // Inherited; currentcolor is the element's own color.
        let b = at(&a, &[("webkitTextStrokeColor", "currentcolor"), ("color", "lime"), ("paintOrder", "stroke")]);
        assert_eq!((b.stroke_width, b.stroke_color, b.stroke_first), (3.0, None, true));
        assert!(!at(&b, &[("paintOrder", "markers fill")]).stroke_first);
        assert!(at(&b, &[("paintOrder", "markers stroke fill")]).stroke_first);
        assert_eq!(at(&root, &[("webkitTextStrokeWidth", "thin")]).stroke_width, 1.0);
    }

    #[test]
    fn react_numbers() {
        let mut m = Map::new();
        m.insert("width".into(), Value::from(10));
        m.insert("opacity".into(), Value::from(0.5));
        m.insert("WebkitBackgroundClip".into(), Value::from("text"));
        let d = declarations(&m);
        assert_eq!(d[0], ("width".to_string(), "10px".to_string()));
        assert_eq!(d[1], ("opacity".to_string(), "0.5".to_string()));
        assert_eq!(d[2].0, "webkitBackgroundClip");
    }

    #[test]
    fn background_shorthand() {
        let mut out = HashMap::default();
        background("url(a.png) center / cover no-repeat, linear-gradient(red, blue) #000", &mut out);
        assert_eq!(out["backgroundImage"], "url(a.png), linear-gradient(red, blue)");
        assert_eq!(out["backgroundSize"], "cover, auto");
        assert_eq!(out["backgroundColor"], "#000");
        // The slash in a color is the color's.
        background("hsl(37 70% 50% / 0.5)", &mut out);
        assert_eq!((out["backgroundColor"].as_str(), out["backgroundSize"].as_str()), ("hsl(37 70% 50% / 0.5)", "auto"));
        background("url(a.png) center/contain rgb(0 0 0 / 50%)", &mut out);
        assert_eq!(out["backgroundSize"], "contain");
        assert_eq!(out["backgroundColor"], "rgb(0 0 0 / 50%)");
    }

    #[test]
    fn mask_shorthand_and_prefixes() {
        let mut out = HashMap::default();
        expand("webkitMask", "radial-gradient(black 45%, transparent 47%) 0 0 / 26px 26px no-repeat luminance, url(m.png) content-box exclude", &mut out);
        assert_eq!(out["maskImage"], "radial-gradient(black 45%, transparent 47%), url(m.png)");
        assert_eq!(out["maskPosition"], "0 0, 0% 0%");
        assert_eq!(out["maskSize"], "26px 26px, auto");
        assert_eq!(out["maskRepeat"], "no-repeat, repeat");
        assert_eq!(out["maskMode"], "luminance, match-source");
        assert_eq!(out["maskComposite"], "add, exclude");
        assert_eq!((out["maskOrigin"].as_str(), out["maskClip"].as_str()), ("border-box, content-box", "border-box, content-box"));
        expand("webkitMaskImage", "linear-gradient(red, blue)", &mut out);
        expand("webkitMaskComposite", "source-in, xor", &mut out);
        assert_eq!(out["maskImage"], "linear-gradient(red, blue)");
        assert_eq!(out["maskComposite"], "intersect, exclude");
        expand("mask", "url(m.svg) calc(100% / 3) 0/10px", &mut out);
        assert_eq!((out["maskPosition"].as_str(), out["maskSize"].as_str()), ("calc(100% / 3) 0", "10px"));
    }
}
