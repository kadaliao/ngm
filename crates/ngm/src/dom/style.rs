//! From an element's declarations to its computed style: the browser's
//! defaults for the tag, then the element's own declarations (shorthands
//! expanded, `var()` substituted), then inheritance from the parent.

use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;

use serde_json::{Map, Value};

use super::css::{self, Length, Rgba, Shadow, Units};
use super::sheet::Registered;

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
    registry: &'a HashMap<String, Registered>,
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
            let (start, end) = match value.split_once('/') {
                Some((a, b)) => (a.trim(), b.trim()),
                None => (value, if value.starts_with("span") || value.parse::<i32>().is_err() { "auto" } else { "auto" }),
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
        "textDecoration" => {
            let lines: Vec<&str> = css::split(value, ' ').into_iter().filter(|p| matches!(*p, "underline" | "line-through" | "overline" | "none")).collect();
            set("textDecorationLine", &if lines.is_empty() { "none".to_string() } else { lines.join(" ") });
        }
        "webkitTextFillColor" => set("textFillColor", value),
        "webkitFontFeatureSettings" => set("fontFeatureSettings", value),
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
        _ if name.starts_with("webkitMask") => set(&format!("mask{}", &name["webkitMask".len()..]), value),
        _ => set(name, value),
    }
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
            } else if let Some((p, sz)) = part.split_once('/') {
                // `center/contain`
                position.push(p);
                size.push(sz);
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
            } else if after_slash {
                size_parts.push(part);
            } else if matches!(part, "left" | "right" | "top" | "bottom" | "center") || css::length(part).is_some() {
                position.push(part);
            } else if let Some(p) = part.find('/') {
                // `center/cover`
                position.push(&part[..p]);
                size_parts.push(&part[p + 1..]);
                after_slash = true;
            } else if css::color(part).is_some() || part == "currentcolor" {
                color = part.to_string();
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
        | "address" | "details" | "summary" | "fieldset" | "dl" | "dt" | "html" | "body" | "center" | "table" | "tbody"
        | "thead" | "tfoot" | "tr" | "td" | "th" | "caption" | "li" => &[("display", "block")],
        "p" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em")],
        "h1" => &[("display", "block"), ("fontSize", "2em"), ("fontWeight", "bold"), ("marginTop", "0.67em"), ("marginBottom", "0.67em")],
        "h2" => &[("display", "block"), ("fontSize", "1.5em"), ("fontWeight", "bold"), ("marginTop", "0.83em"), ("marginBottom", "0.83em")],
        "h3" => &[("display", "block"), ("fontSize", "1.17em"), ("fontWeight", "bold"), ("marginTop", "1em"), ("marginBottom", "1em")],
        "h4" => &[("display", "block"), ("fontWeight", "bold"), ("marginTop", "1.33em"), ("marginBottom", "1.33em")],
        "h5" => &[("display", "block"), ("fontSize", "0.83em"), ("fontWeight", "bold"), ("marginTop", "1.67em"), ("marginBottom", "1.67em")],
        "h6" => &[("display", "block"), ("fontSize", "0.67em"), ("fontWeight", "bold"), ("marginTop", "2.33em"), ("marginBottom", "2.33em")],
        "ul" | "ol" | "menu" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em"), ("paddingLeft", "40px")],
        "dd" => &[("display", "block"), ("marginLeft", "40px")],
        "blockquote" => &[("display", "block"), ("marginTop", "1em"), ("marginBottom", "1em"), ("marginLeft", "40px"), ("marginRight", "40px")],
        "pre" => &[("display", "block"), ("fontFamily", "monospace"), ("whiteSpace", "pre"), ("marginTop", "1em"), ("marginBottom", "1em")],
        "hr" => &[("display", "block"), ("marginTop", "0.5em"), ("marginBottom", "0.5em"), ("borderWidth", "1px"), ("borderStyle", "inset"), ("borderColor", "gray")],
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
        "img" | "svg" | "canvas" | "video" | "iframe" => &[("display", "inline-block")],
        "button" => &[("display", "inline-block")],
        _ => &[("display", "inline")],
    }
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

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum WhiteSpace {
    Normal,
    NoWrap,
    Pre,
    PreWrap,
    PreLine,
}

impl WhiteSpace {
    pub fn wraps(self) -> bool {
        matches!(self, WhiteSpace::Normal | WhiteSpace::PreWrap | WhiteSpace::PreLine)
    }
}

/// An element's style, with lengths left for layout to resolve.
#[derive(Clone, Debug)]
pub struct Computed {
    /// Longhand declarations, `var()` substituted.
    pub decls: HashMap<String, String>,
    /// Custom properties children inherit.
    pub vars: Rc<HashMap<String, String>>,
    pub registry: Arc<HashMap<String, Registered>>,
    pub root_font_size: f32,
    pub display: Display,
    /// Laid out as a box of its own but standing in a line of text:
    /// inline-block, inline-flex, inline-grid, inline-table.
    pub atomic: bool,
    pub positioned: bool,
    pub z_index: Option<i32>,
    pub visible: bool,
    pub opacity: f32,
    // Inherited text properties.
    pub color: Rgba,
    pub font_family: Rc<str>,
    pub font_size: f32,
    pub font_weight: f32,
    pub italic: bool,
    /// A multiple of the font size; None is `normal`.
    pub line_height: Option<f32>,
    pub letter_spacing: f32,
    pub text_align: Rc<str>,
    pub text_transform: Rc<str>,
    pub white_space: WhiteSpace,
    pub text_shadows: Rc<Vec<Shadow>>,
    /// Not inherited in CSS, but drawn across the inline content inside.
    pub underline: bool,
    pub strike: bool,
    /// The fill of text when it differs from `color` (-webkit-text-fill-color).
    pub text_fill: Option<Rgba>,
    /// font-variant-numeric, -ligatures, -caps, -position, -east-asian,
    /// font-kerning and font-feature-settings, as written.
    pub font_variants: Rc<[Rc<str>; 7]>,
    /// -webkit-text-stroke: its width, and its color (None: currentcolor,
    /// the element's own `color`).
    pub stroke_width: f32,
    pub stroke_color: Option<Rgba>,
    /// paint-order puts the stroke under the fill.
    pub stroke_first: bool,
}

pub const ROOT_FONT_SIZE: f32 = 16.0;

/// The properties in `Computed::font_variants`, in order.
const FONT_VARIANTS: [&str; 7] = ["fontVariantNumeric", "fontVariantLigatures", "fontVariantCaps", "fontVariantPosition", "fontVariantEastAsian", "fontKerning", "fontFeatureSettings"];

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
    /// The style of the root, before any element: the browser's.
    pub fn root() -> Computed {
        Computed::root_with(Arc::default())
    }

    /// The same, for a page whose sheets register custom properties.
    pub fn root_with(registry: Arc<HashMap<String, Registered>>) -> Computed {
        Computed {
            decls: HashMap::new(),
            vars: Rc::new(HashMap::new()),
            registry,
            root_font_size: ROOT_FONT_SIZE,
            display: Display::Block,
            atomic: false,
            positioned: false,
            z_index: None,
            visible: true,
            opacity: 1.0,
            color: [0.0, 0.0, 0.0, 1.0],
            font_family: "Times New Roman, Times, serif".into(),
            font_size: ROOT_FONT_SIZE,
            font_weight: 400.0,
            italic: false,
            line_height: None,
            letter_spacing: 0.0,
            text_align: "start".into(),
            text_transform: "none".into(),
            white_space: WhiteSpace::Normal,
            text_shadows: Rc::new(Vec::new()),
            underline: false,
            strike: false,
            text_fill: None,
            font_variants: Rc::new(["normal", "normal", "normal", "normal", "normal", "auto", "normal"].map(Rc::from)),
            stroke_width: 0.0,
            stroke_color: None,
            stroke_first: false,
        }
    }

    /// An element's style, from its parent's, its tag and its declarations.
    pub fn of(parent: &Computed, tag: &str, own: &[(String, String)], viewport: (f32, f32)) -> Computed {
        // Custom properties first: other values refer to them.
        let registry = &parent.registry;
        let mut vars = parent.vars.clone();
        let mut local_vars = Rc::new(HashMap::new());
        if own.iter().any(|(k, _)| k.starts_with("--")) {
            let mut own_vars: HashMap<&str, &str> = HashMap::new();
            for (k, v) in own.iter().filter(|(k, _)| k.starts_with("--")) {
                own_vars.insert(k, v);
            }
            let resolver = Vars { own: own_vars, inherited: &parent.vars, registry, resolved: Default::default(), busy: Default::default() };
            let mut inherit = (*vars).clone();
            let mut local = HashMap::new();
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
        let mut decls = HashMap::new();
        for (k, v) in defaults(tag) {
            expand(k, v, &mut decls);
        }
        for (k, v) in own.iter().filter(|(k, _)| !k.starts_with("--")) {
            if let Some(v) = substitute(v, &lookup, 0) {
                expand(k, &v, &mut decls);
            }
        }

        let get = |k: &str| decls.get(k).map(String::as_str).filter(|v| *v != "inherit" && *v != "unset");
        // `initial` on an inherited property is the browser's own value.
        let initial = Computed::root();
        let parent = &if own.iter().any(|(_, v)| v == "initial") {
            let mut p = parent.clone();
            for (k, v) in own {
                if v != "initial" {
                    continue;
                }
                match k.as_str() {
                    "fontFamily" => p.font_family = initial.font_family.clone(),
                    "fontSize" => p.font_size = initial.font_size,
                    "fontWeight" => p.font_weight = initial.font_weight,
                    "fontStyle" => p.italic = false,
                    "color" => p.color = initial.color,
                    "lineHeight" => p.line_height = None,
                    "letterSpacing" => p.letter_spacing = 0.0,
                    "textAlign" => p.text_align = initial.text_align.clone(),
                    "textTransform" => p.text_transform = initial.text_transform.clone(),
                    "whiteSpace" => p.white_space = WhiteSpace::Normal,
                    "textShadow" => p.text_shadows = initial.text_shadows.clone(),
                    _ => {}
                }
            }
            p
        } else {
            parent.clone()
        };
        let get = |k: &str| get(k).filter(|v| *v != "initial");
        let font_size = match get("fontSize") {
            Some(v) => font_size(v, parent.font_size, parent.root_font_size, viewport).unwrap_or(parent.font_size),
            None => parent.font_size,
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
            Display::Inline | Display::InlineBlock if out_of_flow => Display::Block,
            d => d,
        };
        let atomic = !out_of_flow && matches!(get("display"), Some("inline-block" | "inline-flex" | "inline-grid" | "inline-table"));
        let line_height = match get("lineHeight") {
            None => parent.line_height,
            Some("normal") => None,
            Some(v) => match css::number(v) {
                Some(m) => Some(m),
                None => css::length(v).and_then(|l| l.px(&units, font_size)).map(|px| px / font_size.max(1e-3)),
            },
        };
        let letter_spacing = match get("letterSpacing") {
            None => parent.letter_spacing,
            Some("normal") => 0.0,
            Some(v) => css::length(v).and_then(|l| l.px(&units, font_size)).unwrap_or(0.0),
        };
        let font_weight = match get("fontWeight") {
            None => parent.font_weight,
            Some("normal") => 400.0,
            Some("bold") => 700.0,
            Some("bolder") => if parent.font_weight < 600.0 { 700.0 } else { 900.0 },
            Some("lighter") => if parent.font_weight > 500.0 { 400.0 } else { 100.0 },
            Some(v) => css::number(v).unwrap_or(parent.font_weight),
        };
        let lines = get("textDecorationLine");
        let white_space = match get("whiteSpace").or_else(|| get("textWrap").filter(|v| *v == "nowrap")) {
            None => parent.white_space,
            Some("nowrap") => WhiteSpace::NoWrap,
            Some("pre") => WhiteSpace::Pre,
            Some("pre-wrap" | "break-spaces") => WhiteSpace::PreWrap,
            Some("pre-line") => WhiteSpace::PreLine,
            Some(_) => WhiteSpace::Normal,
        };
        Computed {
            display,
            atomic,
            positioned: matches!(get("position"), Some("absolute" | "relative" | "fixed" | "sticky")),
            z_index: get("zIndex").and_then(css::number).map(|z| z as i32),
            visible: match get("visibility") {
                Some("hidden" | "collapse") => false,
                Some("visible") => true,
                _ => parent.visible,
            },
            opacity: get("opacity").and_then(|v| amount(v)).unwrap_or(1.0).clamp(0.0, 1.0),
            color,
            font_family: get("fontFamily").map_or_else(|| parent.font_family.clone(), |f| font_family(f).into()),
            font_size,
            font_weight,
            italic: match get("fontStyle") {
                Some("italic" | "oblique") => true,
                Some(_) => false,
                None => parent.italic,
            },
            line_height,
            letter_spacing,
            text_align: get("textAlign").map_or_else(|| parent.text_align.clone(), Rc::from),
            text_transform: get("textTransform").map_or_else(|| parent.text_transform.clone(), Rc::from),
            white_space,
            text_shadows: match get("textShadow") {
                Some(v) => Rc::new(css::shadows(v)),
                None => parent.text_shadows.clone(),
            },
            underline: parent.underline || lines.is_some_and(|l| l.contains("underline")),
            strike: parent.strike || lines.is_some_and(|l| l.contains("line-through")),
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
            vars,
            registry: parent.registry.clone(),
            root_font_size,
            decls,
        }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.decls.get(key).map(String::as_str)
    }

    /// The OpenType features the text is to be shaped with, in parley's
    /// form (`"tnum" 1, "liga" 0`): font-variant's, font-kerning's, then
    /// font-feature-settings' (which win). None for the font's own.
    pub fn features(&self) -> Result<Option<String>, String> {
        let [numeric, ligatures, caps, position, east_asian, kerning, settings] = &*self.font_variants;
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
        Ok((!out.is_empty()).then(|| out.iter().map(|(t, v)| format!("\"{t}\" {v}")).collect::<Vec<_>>().join(", ")))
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

fn font_size(v: &str, parent: f32, root: f32, viewport: (f32, f32)) -> Option<f32> {
    let named = match v {
        "xx-small" => Some(9.0),
        "x-small" => Some(10.0),
        "small" => Some(13.0),
        "medium" => Some(16.0),
        "large" => Some(18.0),
        "x-large" => Some(24.0),
        "xx-large" => Some(32.0),
        "xxx-large" => Some(48.0),
        "smaller" => Some(parent / 1.2),
        "larger" => Some(parent * 1.2),
        _ => None,
    };
    if named.is_some() {
        return named;
    }
    // em and % are of the parent's size.
    let units = Units { font_size: parent, root_font_size: root, viewport };
    css::length(v)?.px(&units, parent)
}

/// A font-family list as the fonts know it: quotes off, CSS's generic
/// names mapped to the system's.
fn font_family(v: &str) -> String {
    css::split(v, ',')
        .into_iter()
        // Chromium doesn't know the ui- families (only Safari does), so
        // it goes on to the next.
        .filter(|f| !f.trim().starts_with("ui-"))
        .map(|f| {
            let f = f.trim().trim_matches(|c| c == '"' || c == '\'');
            match f {
                "-apple-system" | "BlinkMacSystemFont" => "system-ui",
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
    fn generic_families_as_headless_chromium() {
        assert_eq!(font_family("'Inter', -apple-system, ui-sans-serif, sans-serif"), "Inter, system-ui, Arial");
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
        let mut out = HashMap::new();
        background("url(a.png) center / cover no-repeat, linear-gradient(red, blue) #000", &mut out);
        assert_eq!(out["backgroundImage"], "url(a.png), linear-gradient(red, blue)");
        assert_eq!(out["backgroundSize"], "cover, auto");
        assert_eq!(out["backgroundColor"], "#000");
    }

    #[test]
    fn mask_shorthand_and_prefixes() {
        let mut out = HashMap::new();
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
    }
}
