//! CSS animations (`@keyframes`, `animation`), run on the video's clock.
//!
//! An element's clock is the time of the innermost `<Sequence>` it is in,
//! or the composition's outside any (the runtime stamps it on elements:
//! `Element::k`, in seconds; `Tree::clock`). An animation starts with its
//! sequence, so a frame is the same whichever frame is drawn before it.
//! What the element's animations set at that time goes into the cascade
//! between the author's declarations and the important ones, as CSS has
//! it (`Builder::animate`). The timing is Web Animations' (phases, fill,
//! iterations, direction); `animation-timing-function` eases each
//! interval between keyframes, as CSS Animations has it; values are
//! interpolated as CSS Values, Transforms and Color have them, and those
//! that can't be are discrete (they change halfway). `paused` holds the
//! time at 0, so a negative delay shows a moment, as in a browser.

use std::sync::Arc;

use super::css;
use super::style::Computed;

/// A `@keyframes` rule's keyframes, in the order written.
#[derive(Debug, Default)]
pub struct Keyframes {
    pub frames: Vec<Keyframe>,
}

/// One keyframe at one offset (0 to 1): its declarations and its easing.
#[derive(Debug, Clone)]
pub struct Keyframe {
    pub offset: f64,
    pub decls: Vec<(String, String)>,
    pub easing: Option<String>,
}

/// The declarations `style`'s animations set at `time` (seconds on its
/// clock), later ones over earlier ones for a property. `style` is the
/// element's style without them; `parent` its parent's.
pub fn animated(style: &Computed, parent: &Computed, time: f64, keyframes: &dyn Fn(&str) -> Option<Arc<Keyframes>>, viewport: (f32, f32)) -> Result<Vec<(String, String)>, String> {
    let Some(names) = style.get("animationName") else { return Ok(Vec::new()) };
    let list = |key: &str, default: &str| -> Vec<String> {
        let v = style.get(key).unwrap_or(default);
        css::split(v, ',').into_iter().map(|s| s.trim().to_string()).collect()
    };
    let names: Vec<String> = css::split(names, ',').into_iter().map(|s| s.trim().trim_matches(|c| c == '"' || c == '\'').to_string()).collect();
    let durations = list("animationDuration", "0s");
    let easings = list("animationTimingFunction", "ease");
    let delays = list("animationDelay", "0s");
    let counts = list("animationIterationCount", "1");
    let directions = list("animationDirection", "normal");
    let fills = list("animationFillMode", "none");
    let states = list("animationPlayState", "running");
    let timelines = list("animationTimeline", "auto");
    let compositions = list("animationComposition", "replace");
    let at = |v: &Vec<String>, i: usize| v[i % v.len().max(1)].clone();
    let mut out: Vec<(String, String)> = Vec::new();
    for (i, name) in names.iter().enumerate() {
        if name == "none" {
            continue;
        }
        let Some(frames) = keyframes(name) else { continue };
        let timeline = at(&timelines, i);
        match timeline.as_str() {
            "auto" => {}
            "none" => continue,
            t => return Err(format!("ngm can't do `animation-timeline: {t}` yet (scroll and view timelines need a page that scrolls)")),
        }
        let composition = at(&compositions, i);
        if composition != "replace" {
            return Err(format!("ngm can't do `animation-composition: {composition}` yet, in animation {name}"));
        }
        let what = |key: &str, v: &str| format!("ngm can't read `{key}: {v}`, in animation {name}");
        let duration = match at(&durations, i).as_str() {
            "auto" => 0.0,
            d => seconds(d).ok_or_else(|| what("animation-duration", d))?,
        };
        let delay = { let d = at(&delays, i); seconds(&d).ok_or_else(|| what("animation-delay", &d))? };
        let count = match at(&counts, i).as_str() {
            "infinite" => f64::INFINITY,
            c => c.parse::<f64>().ok().filter(|c| *c >= 0.0).ok_or_else(|| what("animation-iteration-count", c))?,
        };
        let easing_text = at(&easings, i);
        let easing = Easing::parse(&easing_text).ok_or_else(|| what("animation-timing-function", &easing_text))?;
        let paused = at(&states, i) == "paused";
        let Some(p) = progress(duration, delay, count, &at(&directions, i), &at(&fills, i), if paused { 0.0 } else { time }) else { continue };
        for (property, value) in effect(&frames, p, &easing, style, parent, viewport).map_err(|e| format!("{e}, in animation {name}"))? {
            out.retain(|(k, _)| *k != property);
            out.push((property, value));
        }
    }
    Ok(out)
}

/// A time in seconds: `1.5s`, `300ms`.
fn seconds(v: &str) -> Option<f64> {
    let v = v.trim();
    if let Some(ms) = v.strip_suffix("ms") {
        return ms.parse::<f64>().ok().map(|m| m / 1000.0);
    }
    v.strip_suffix('s').or_else(|| v.strip_suffix('S'))?.parse().ok()
}

/// Where in its iteration an animation is at `local` seconds (0 to 1,
/// direction applied), as Web Animations works it out; None where it has
/// no effect (before its delay without a backwards fill, after its end
/// without a forwards one).
fn progress(duration: f64, delay: f64, count: f64, direction: &str, fill: &str, local: f64) -> Option<f64> {
    let active = if duration > 0.0 && count > 0.0 { duration * count } else { 0.0 };
    let end = (delay + active).max(0.0);
    let before = delay.min(end).max(0.0);
    let after = (delay + active).min(end).max(0.0);
    let backwards = matches!(fill, "backwards" | "both");
    let forwards = matches!(fill, "forwards" | "both");
    #[derive(PartialEq)]
    enum Phase {
        Before,
        Active,
        After,
    }
    let (phase, active_time) = if local < before {
        if !backwards {
            return None;
        }
        (Phase::Before, (local - delay).max(0.0))
    } else if local >= after {
        if !forwards {
            return None;
        }
        (Phase::After, (local - delay).min(active).max(0.0))
    } else {
        (Phase::Active, local - delay)
    };
    let overall = if duration == 0.0 {
        if phase == Phase::Before { 0.0 } else { count }
    } else {
        active_time / duration
    };
    let mut simple = if overall.is_infinite() { 0.0 } else { overall.fract() };
    if simple == 0.0 && phase != Phase::Before && active_time == active && count != 0.0 && overall != 0.0 {
        simple = 1.0;
    }
    let iteration = if phase == Phase::After && count.is_infinite() {
        0.0
    } else if simple == 1.0 {
        overall.floor() - 1.0
    } else {
        overall.floor()
    };
    let odd = iteration.rem_euclid(2.0) == 1.0;
    let forward = match direction {
        "reverse" => false,
        "alternate" => !odd,
        "alternate-reverse" => odd,
        _ => true,
    };
    Some(if forward { simple } else { 1.0 - simple })
}

/// The value of each property the keyframes give, at `p`: between the
/// keyframes around it, eased by the first's easing (the animation's
/// unless it has its own). Where no keyframe is at 0 or 1, the
/// element's own value is.
fn effect(frames: &Keyframes, p: f64, easing: &Easing, style: &Computed, parent: &Computed, viewport: (f32, f32)) -> Result<Vec<(String, String)>, String> {
    // Each property's keyframes, by offset (a later one at the same
    // offset takes the place of an earlier).
    let mut sorted: Vec<&Keyframe> = frames.frames.iter().collect();
    sorted.sort_by(|a, b| a.offset.total_cmp(&b.offset));
    let mut props: Vec<(String, Vec<(f64, String, Option<&str>)>)> = Vec::new();
    for f in sorted {
        for (k, v) in &f.decls {
            let Some(v) = style.substituted(v) else { continue };
            let entry = match props.iter_mut().position(|(name, _)| name == k) {
                Some(i) => &mut props[i].1,
                None => {
                    props.push((k.clone(), Vec::new()));
                    &mut props.last_mut().unwrap().1
                }
            };
            match entry.last_mut() {
                Some(last) if last.0 == f.offset => *last = (f.offset, v, f.easing.as_deref()),
                _ => entry.push((f.offset, v, f.easing.as_deref())),
            }
        }
    }
    let mix = Mix { style, parent, viewport };
    let mut out = Vec::new();
    for (property, mut list) in props {
        if list.first().is_none_or(|f| f.0 > 0.0) || list.last().is_none_or(|f| f.0 < 1.0) {
            let own = underlying(&property, style).ok_or_else(|| {
                format!("ngm can't tell what `{}` is animated from (give it in the animation's 0% and 100% keyframes, or on the element)", super::support::kebab(&property))
            })?;
            if list[0].0 > 0.0 {
                list.insert(0, (0.0, own.clone(), None));
            }
            if list.last().unwrap().0 < 1.0 {
                list.push((1.0, own, None));
            }
        }
        // The interval p is in: from the last keyframe at or before it.
        let value = if p >= 1.0 {
            list.last().unwrap().1.clone()
        } else {
            let start = list.iter().rposition(|f| f.0 <= p).unwrap_or(0);
            let end = (start + 1).min(list.len() - 1);
            let (a, b) = (&list[start], &list[end]);
            if end == start || b.0 <= a.0 {
                a.1.clone()
            } else {
                let local = (p - a.0) / (b.0 - a.0);
                let eased = match a.2 {
                    Some(e) => Easing::parse(e).ok_or_else(|| format!("ngm can't read `animation-timing-function: {e}`"))?.at(local),
                    None => easing.at(local),
                };
                mix.blend(&property, &a.1, &b.1, eased)?
            }
        };
        out.push((property, value));
    }
    Ok(out)
}

/// The value an element has for `property` without its animations, for
/// keyframes that don't give one at 0 or 1: as declared, as inherited
/// (color and the text's sizes), or the property's initial value.
fn underlying(property: &str, style: &Computed) -> Option<String> {
    if let Some(v) = style.get(property).filter(|v| !matches!(*v, "inherit" | "unset" | "initial" | "revert" | "revert-layer")) {
        return Some(v.to_string());
    }
    Some(
        match property {
            "color" => rgba(style.color),
            "fontSize" => format!("{}px", number(style.font_size as f64)),
            "letterSpacing" => format!("{}px", number(style.letter_spacing as f64)),
            "wordSpacing" => format!("{}px", number(style.word_spacing as f64)),
            "fontWeight" => number(style.font_weight as f64),
            "opacity" | "fillOpacity" | "strokeOpacity" | "floodOpacity" | "stopOpacity" | "flexShrink" => "1".into(),
            "transform" | "translate" | "rotate" | "scale" | "filter" | "backdropFilter" | "boxShadow" | "textShadow" | "clipPath" | "maskImage" | "backgroundImage" | "perspective" => "none".into(),
            "backgroundColor" => "transparent".into(),
            "borderColor" | "borderTopColor" | "borderRightColor" | "borderBottomColor" | "borderLeftColor" | "outlineColor" | "textDecorationColor" | "caretColor" | "columnRuleColor" => rgba(style.color),
            "top" | "right" | "bottom" | "left" | "inset" | "width" | "height" | "zIndex" | "flexBasis" | "marginLeft" | "marginRight" => {
                if property.starts_with("margin") { "0px".into() } else { "auto".into() }
            }
            "margin" | "marginTop" | "marginBottom" | "padding" | "paddingTop" | "paddingRight" | "paddingBottom" | "paddingLeft" | "borderRadius" | "borderTopLeftRadius" | "borderTopRightRadius" | "borderBottomRightRadius" | "borderBottomLeftRadius" | "outlineOffset" | "strokeDashoffset" | "gap" | "rowGap" | "columnGap" | "textIndent" => "0px".into(),
            "flexGrow" | "order" => "0".into(),
            "visibility" => "visible".into(),
            "backgroundPosition" | "objectPosition" => "0% 0%".into(),
            "backgroundSize" | "maskSize" => "auto".into(),
            "transformOrigin" | "perspectiveOrigin" => "50% 50%".into(),
            "strokeWidth" => "1px".into(),
            "fill" => "black".into(),
            "stroke" => "none".into(),
            "minWidth" | "minHeight" => "auto".into(),
            "maxWidth" | "maxHeight" => "none".into(),
            "lineHeight" => "normal".into(),
            _ => return None,
        }
        .to_string(),
    )
}

// ---------------------------------------------------------------- easing

/// A timing function (CSS Easing): linear, a cubic Bézier, steps, or
/// `linear()`'s points.
#[derive(Debug, Clone, PartialEq)]
pub enum Easing {
    Linear,
    Bezier(f64, f64, f64, f64),
    /// The number of steps and how many jumps: (start, end).
    Steps(u32, bool, bool),
    /// `linear()`: (input, output) points, inputs filled in.
    Points(Vec<(f64, f64)>),
}

impl Easing {
    pub fn parse(s: &str) -> Option<Easing> {
        let s = s.trim().to_ascii_lowercase();
        Some(match s.as_str() {
            "linear" => Easing::Linear,
            "ease" => Easing::Bezier(0.25, 0.1, 0.25, 1.0),
            "ease-in" => Easing::Bezier(0.42, 0.0, 1.0, 1.0),
            "ease-out" => Easing::Bezier(0.0, 0.0, 0.58, 1.0),
            "ease-in-out" => Easing::Bezier(0.42, 0.0, 0.58, 1.0),
            "step-start" => Easing::Steps(1, true, false),
            "step-end" => Easing::Steps(1, false, true),
            _ => {
                let (name, args) = css::function(&s)?;
                let a: Vec<&str> = css::split(args, ',').into_iter().map(str::trim).collect();
                match name {
                    "cubic-bezier" if a.len() == 4 => {
                        let n: Vec<f64> = a.iter().map(|v| v.parse::<f64>().ok()).collect::<Option<_>>()?;
                        if !(0.0..=1.0).contains(&n[0]) || !(0.0..=1.0).contains(&n[2]) {
                            return None;
                        }
                        Easing::Bezier(n[0], n[1], n[2], n[3])
                    }
                    "steps" if !a.is_empty() && a.len() <= 2 => {
                        let n: u32 = a[0].parse().ok()?;
                        let (start, end) = match a.get(1).copied().unwrap_or("end") {
                            "end" | "jump-end" => (false, true),
                            "start" | "jump-start" => (true, false),
                            "jump-none" => (false, false),
                            "jump-both" => (true, true),
                            _ => return None,
                        };
                        if n == 0 || (n == 1 && !start && !end) {
                            return None;
                        }
                        Easing::Steps(n, start, end)
                    }
                    "linear" if !a.is_empty() => Easing::Points(points(&a)?),
                    _ => return None,
                }
            }
        })
    }

    /// The output at input `x` (0 to 1).
    pub fn at(&self, x: f64) -> f64 {
        match self {
            Easing::Linear => x,
            Easing::Bezier(x1, y1, x2, y2) => bezier(*x1, *y1, *x2, *y2, x),
            Easing::Steps(n, start, end) => {
                let n = *n as f64;
                let mut step = (x * n).floor();
                if *start {
                    step += 1.0;
                }
                if x >= 0.0 && step < 0.0 {
                    step = 0.0;
                }
                let jumps = n - 1.0 + *start as u8 as f64 + *end as u8 as f64;
                if x <= 1.0 && step > jumps {
                    step = jumps;
                }
                step / jumps
            }
            Easing::Points(p) => {
                let i = p.iter().rposition(|q| q.0 <= x).unwrap_or(0).min(p.len().saturating_sub(2));
                let (a, b) = (p[i], p[(i + 1).min(p.len() - 1)]);
                if b.0 == a.0 { b.1 } else { a.1 + (b.1 - a.1) * (x - a.0) / (b.0 - a.0) }
            }
        }
    }
}

/// `linear()`'s stops as points: an output, then up to two input
/// percentages; inputs not given spread evenly between those around them.
fn points(stops: &[&str]) -> Option<Vec<(f64, f64)>> {
    let mut pts: Vec<(Option<f64>, f64)> = Vec::new();
    for s in stops {
        let parts: Vec<&str> = s.split_whitespace().collect();
        let out: f64 = parts.first()?.parse().ok()?;
        let input = |p: &str| p.strip_suffix('%').and_then(|v| v.parse::<f64>().ok()).map(|v| v / 100.0);
        match parts.len() {
            1 => pts.push((None, out)),
            2 => pts.push((Some(input(parts[1])?), out)),
            3 => {
                pts.push((Some(input(parts[1])?), out));
                pts.push((Some(input(parts[2])?), out));
            }
            _ => return None,
        }
    }
    if pts.len() < 2 {
        return None;
    }
    let last = pts.len() - 1;
    pts[0].0.get_or_insert(0.0);
    if pts[last].0.is_none() {
        pts[last].0 = Some(pts[..last].iter().filter_map(|p| p.0).fold(1.0, f64::max));
    }
    // Each input at least the largest before it.
    let mut largest = f64::MIN;
    for p in pts.iter_mut() {
        if let Some(x) = &mut p.0 {
            *x = x.max(largest);
            largest = *x;
        }
    }
    // Runs without inputs, spread between the inputs around them.
    let mut i = 0;
    while i < pts.len() {
        if pts[i].0.is_none() {
            let from = i - 1;
            let to = (i..pts.len()).find(|&j| pts[j].0.is_some()).unwrap();
            let (a, b) = (pts[from].0.unwrap(), pts[to].0.unwrap());
            for (k, j) in (from + 1..to).enumerate() {
                pts[j].0 = Some(a + (b - a) * (k + 1) as f64 / (to - from) as f64);
            }
            i = to;
        }
        i += 1;
    }
    Some(pts.into_iter().map(|(x, y)| (x.unwrap(), y)).collect())
}

/// A cubic Bézier from (0, 0) to (1, 1) at `x`: its t found by Newton's
/// method, then by halving where that doesn't settle.
fn bezier(x1: f64, y1: f64, x2: f64, y2: f64, x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    if x >= 1.0 {
        return 1.0;
    }
    let (cx, bx, ax) = { let c = 3.0 * x1; let b = 3.0 * (x2 - x1) - c; (c, b, 1.0 - c - b) };
    let (cy, by, ay) = { let c = 3.0 * y1; let b = 3.0 * (y2 - y1) - c; (c, b, 1.0 - c - b) };
    let fx = |t: f64| ((ax * t + bx) * t + cx) * t;
    let dx = |t: f64| (3.0 * ax * t + 2.0 * bx) * t + cx;
    let fy = |t: f64| ((ay * t + by) * t + cy) * t;
    let mut t = x;
    for _ in 0..8 {
        let err = fx(t) - x;
        if err.abs() < 1e-9 {
            return fy(t);
        }
        let d = dx(t);
        if d.abs() < 1e-9 {
            break;
        }
        t -= err / d;
    }
    let (mut lo, mut hi) = (0.0, 1.0);
    t = x;
    for _ in 0..64 {
        let v = fx(t);
        if (v - x).abs() < 1e-9 {
            break;
        }
        if v < x { lo = t } else { hi = t }
        t = (lo + hi) / 2.0;
    }
    fy(t)
}

// ---------------------------------------------------------------- values

/// A number as CSS writes it: at most four decimals, no trailing zeros.
fn number(x: f64) -> String {
    let s = format!("{:.4}", x);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn rgba(c: css::Rgba) -> String {
    format!("rgba({}, {}, {}, {})", number(c[0] as f64 * 255.0), number(c[1] as f64 * 255.0), number(c[2] as f64 * 255.0), number(c[3] as f64))
}

/// What interpolating a value needs from the element.
struct Mix<'a> {
    style: &'a Computed,
    #[allow(dead_code)]
    parent: &'a Computed,
    viewport: (f32, f32),
}

/// A piece of a value: a number with its unit, a color (and whether it
/// was written in a legacy form, which interpolates in sRGB), or text
/// that has to match.
#[derive(Debug, Clone)]
enum Tok {
    Num(f64, String),
    Color(css::Rgba, bool),
    Lit(String),
}

const LENGTHS: &[&str] = &["px", "em", "rem", "%", "vw", "vh", "vmin", "vmax", "ch", "ex", "cm", "mm", "in", "pt", "pc", "q", "svw", "svh", "lvw", "lvh", "dvw", "dvh", "cqw", "cqh", "lh"];

impl Mix<'_> {
    /// `a` the way to `b` by `t` (eased; may leave 0 to 1), as `property`
    /// interpolates.
    fn blend(&self, property: &str, a: &str, b: &str, t: f64) -> Result<String, String> {
        if a == b {
            return Ok(a.to_string());
        }
        let discrete = || if t < 0.5 { a.to_string() } else { b.to_string() };
        Ok(match property {
            "transform" => self.transform(a, b, t)?.unwrap_or_else(discrete),
            "translate" | "scale" | "rotate" => self.individual(property, a, b, t)?.unwrap_or_else(discrete),
            "filter" | "backdropFilter" => self.filters(a, b, t).unwrap_or_else(discrete),
            "boxShadow" | "textShadow" => self.shadows(a, b, t, property == "boxShadow").unwrap_or_else(discrete),
            "visibility" => {
                if t <= 0.0 {
                    a.to_string()
                } else if t >= 1.0 {
                    b.to_string()
                } else if a == "visible" || b == "visible" {
                    "visible".to_string()
                } else {
                    discrete()
                }
            }
            "zIndex" | "order" => match (a.trim().parse::<f64>(), b.trim().parse::<f64>()) {
                (Ok(x), Ok(y)) => number((x + (y - x) * t).round()),
                _ => discrete(),
            },
            _ => self.tokens(property, a, b, t).unwrap_or_else(discrete),
        })
    }

    /// The pieces of `v` (`currentcolor` made the element's color).
    fn tokenize(&self, v: &str) -> Vec<Tok> {
        let mut out = Vec::new();
        let b = v.as_bytes();
        let mut i = 0;
        let mut lit = String::new();
        let flush = |lit: &mut String, out: &mut Vec<Tok>| {
            if !lit.is_empty() {
                out.push(Tok::Lit(std::mem::take(lit)));
            }
        };
        while i < b.len() {
            let c = b[i] as char;
            let prev_sep = i == 0 || matches!(b[i - 1], b' ' | b'(' | b',' | b'/');
            let starts_number = c.is_ascii_digit()
                || (c == '.' && b.get(i + 1).is_some_and(u8::is_ascii_digit))
                || (matches!(c, '-' | '+') && prev_sep && b.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == b'.'));
            if starts_number && (prev_sep || !lit.chars().last().is_some_and(|l| l.is_ascii_alphanumeric() || l == '-' || l == '_')) {
                let start = i;
                i += 1;
                while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.' || ((b[i] == b'e' || b[i] == b'E') && b.get(i + 1).is_some_and(|d| d.is_ascii_digit() || *d == b'-' || *d == b'+'))) {
                    if b[i] == b'e' || b[i] == b'E' {
                        i += 1;
                    }
                    i += 1;
                }
                let n: f64 = match v[start..i].parse() {
                    Ok(n) => n,
                    Err(_) => {
                        lit.push_str(&v[start..i]);
                        continue;
                    }
                };
                let ustart = i;
                while i < b.len() && (b[i].is_ascii_alphabetic() || b[i] == b'%') {
                    i += 1;
                }
                flush(&mut lit, &mut out);
                out.push(Tok::Num(n, v[ustart..i].to_ascii_lowercase()));
                continue;
            }
            if c == '#' {
                let start = i;
                i += 1;
                while i < b.len() && b[i].is_ascii_hexdigit() {
                    i += 1;
                }
                match css::color(&v[start..i]) {
                    Some(col) => {
                        flush(&mut lit, &mut out);
                        out.push(Tok::Color(col, true));
                    }
                    None => lit.push_str(&v[start..i]),
                }
                continue;
            }
            if c.is_ascii_alphabetic() && !lit.chars().last().is_some_and(|l| l.is_ascii_alphanumeric() || l == '-' || l == '_') {
                let start = i;
                while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'-' || b[i] == b'_') {
                    i += 1;
                }
                let word = &v[start..i];
                let lower = word.to_ascii_lowercase();
                if b.get(i) == Some(&b'(') {
                    if matches!(lower.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb" | "oklch" | "oklab" | "lab" | "lch" | "color" | "color-mix") {
                        let close = i + matching(&v[i..]);
                        let legacy = matches!(lower.as_str(), "rgb" | "rgba" | "hsl" | "hsla" | "hwb");
                        if let Some(col) = if legacy { css::color(&v[start..close]) } else { css::color_unclipped(&v[start..close]) } {
                            flush(&mut lit, &mut out);
                            out.push(Tok::Color(col, legacy));
                            i = close;
                            continue;
                        }
                    }
                    lit.push_str(word);
                    continue;
                }
                if lower == "currentcolor" {
                    flush(&mut lit, &mut out);
                    out.push(Tok::Color(self.style.color, true));
                    continue;
                }
                if let Some(col) = css::color(&lower) {
                    flush(&mut lit, &mut out);
                    out.push(Tok::Color(col, true));
                    continue;
                }
                lit.push_str(word);
                continue;
            }
            if c == '"' || c == '\'' {
                let start = i;
                i += 1;
                while i < b.len() && b[i] as char != c {
                    i += if b[i] == b'\\' { 2 } else { 1 };
                }
                i = (i + 1).min(b.len());
                lit.push_str(&v[start..i]);
                continue;
            }
            let ch = v[i..].chars().next().unwrap();
            lit.push(ch);
            i += ch.len_utf8();
        }
        flush(&mut lit, &mut out);
        out
    }

    /// Values of the same shape, their numbers and colors interpolated;
    /// None where they don't match.
    fn tokens(&self, property: &str, a: &str, b: &str, t: f64) -> Option<String> {
        let (x, y) = (self.tokenize(a), self.tokenize(b));
        if x.len() != y.len() {
            return None;
        }
        let mut out = String::new();
        for (p, q) in x.iter().zip(&y) {
            match (p, q) {
                (Tok::Lit(l), Tok::Lit(m)) if l.split_whitespace().eq(m.split_whitespace()) => out.push_str(l),
                (Tok::Num(m, u), Tok::Num(n, w)) => out.push_str(&self.quantity(property, *m, u, *n, w, t)?),
                (Tok::Color(c, l1), Tok::Color(d, l2)) => out.push_str(&rgba(css::mix_colors(*c, *d, t as f32, if *l1 && *l2 { "srgb" } else { "oklab" }))),
                _ => return None,
            }
        }
        Some(out)
    }

    /// Two numbers with their units, `t` of the way: a calc() where the
    /// units are lengths that can't be added up here.
    fn quantity(&self, property: &str, m: f64, u: &str, n: f64, w: &str, t: f64) -> Option<String> {
        let lerp = |m: f64, n: f64| m + (n - m) * t;
        if u == w {
            return Some(format!("{}{u}", number(lerp(m, n))));
        }
        // No length (an unitless 0 too) is one of the other's unit.
        if m == 0.0 && (u.is_empty() || LENGTHS.contains(&u)) && LENGTHS.contains(&w) {
            return Some(format!("{}{w}", number(lerp(0.0, n))));
        }
        if n == 0.0 && (w.is_empty() || LENGTHS.contains(&w)) && LENGTHS.contains(&u) {
            return Some(format!("{}{u}", number(lerp(m, 0.0))));
        }
        // Opacities and filters as numbers or percentages.
        if (u == "%" && w.is_empty()) || (u.is_empty() && w == "%") {
            let ratio = |x: f64, unit: &str| if unit == "%" { x / 100.0 } else { x };
            if matches!(property, "opacity" | "fillOpacity" | "strokeOpacity" | "floodOpacity" | "stopOpacity" | "filter" | "backdropFilter" | "scale") {
                return Some(number(lerp(ratio(m, u), ratio(n, w))));
            }
        }
        let angle = |x: f64, unit: &str| -> Option<f64> {
            Some(match unit {
                "deg" => x,
                "rad" => x.to_degrees(),
                "grad" => x * 0.9,
                "turn" => x * 360.0,
                _ => return None,
            })
        };
        if let (Some(p), Some(q)) = (angle(m, u), angle(n, w)) {
            return Some(format!("{}deg", number(lerp(p, q))));
        }
        let time = |x: f64, unit: &str| match unit {
            "s" => Some(x),
            "ms" => Some(x / 1000.0),
            _ => None,
        };
        if let (Some(p), Some(q)) = (time(m, u), time(n, w)) {
            return Some(format!("{}s", number(lerp(p, q))));
        }
        if LENGTHS.contains(&u) && LENGTHS.contains(&w) {
            let units = css::Units { font_size: self.style.font_size, root_font_size: self.style.root_font_size, viewport: self.viewport };
            // Absolute units and the element's own font's add up as px.
            let px = |x: f64, unit: &str| (unit != "%").then(|| css::length(&format!("{x}{unit}")).and_then(|l| l.px(&units, 0.0))).flatten().map(f64::from);
            if let (Some(p), Some(q)) = (px(m, u), px(n, w)) {
                return Some(format!("{}px", number(lerp(p, q))));
            }
            return Some(format!("calc({}{u} + {}{w})", number(m * (1.0 - t)), number(n * t)));
        }
        None
    }

    /// Transform lists: function by function where they match (a missing
    /// one, or `none`, the identity of the other's), then what is left of
    /// both as matrices, decomposed and interpolated (2D).
    fn transform(&self, a: &str, b: &str, t: f64) -> Result<Option<String>, String> {
        let (Some(x), Some(y)) = (functions(a), functions(b)) else { return Ok(None) };
        let (x, y) = match (x.is_empty(), y.is_empty()) {
            (true, false) => (y.iter().map(identity).collect(), y),
            (false, true) => (x.clone(), x.iter().map(identity).collect()),
            _ => (x, y),
        };
        let mut out = Vec::new();
        let mut i = 0;
        while i < x.len().min(y.len()) {
            let (Some(p), Some(q)) = (primitive(&x[i]), primitive(&y[i])) else { break };
            if p.0 != q.0 || p.0 == "matrix" || p.0 == "matrix3d" {
                break;
            }
            if p.0 == "rotate3d" && (p.1[..3] != q.1[..3]) {
                break;
            }
            let mut args = Vec::new();
            for (k, (m, n)) in p.1.iter().zip(&q.1).enumerate() {
                if p.0 == "rotate3d" && k < 3 {
                    args.push(m.clone());
                    continue;
                }
                if p.0 == "perspective" {
                    args.push(perspective(m, n, t).ok_or_else(|| format!("ngm can't interpolate `perspective({m})` and `perspective({n})`"))?);
                    continue;
                }
                let property = if p.0.starts_with("scale") { "scale" } else { "transform" };
                args.push(self.tokens(property, m, n, t).ok_or_else(|| format!("ngm can't interpolate `{m}` and `{n}` in a transform"))?);
            }
            out.push(format!("{}({})", p.0, args.join(", ")));
            i += 1;
        }
        if i < x.len() || i < y.len() {
            let rest = |l: &[(String, Vec<String>)]| l[i..].iter().map(|(n, a)| format!("{n}({})", a.join(", "))).collect::<Vec<_>>().join(" ");
            let (ra, rb) = (rest(&x), rest(&y));
            match (self.matrix(&ra), self.matrix(&rb)) {
                (Some(m), Some(n)) => out.push(matrix_string(&interpolate_2d(&decompose_2d(m), &decompose_2d(n), t))),
                _ => return Err(format!("ngm can't interpolate the transforms `{ra}` and `{rb}` yet (3D, or percentages, that don't match function by function); give both keyframes the same functions")),
            }
        }
        Ok(Some(out.join(" ")))
    }

    /// A transform list as a 2D matrix [a, b, c, d, e, f], if it is one
    /// and needs no box (no percentages).
    fn matrix(&self, list: &str) -> Option<[f64; 6]> {
        if list.contains('%') {
            return None;
        }
        let parsed = css::transforms(if list.trim().is_empty() { "none" } else { list })?;
        let units = css::Units { font_size: self.style.font_size, root_font_size: self.style.root_font_size, viewport: self.viewport };
        let m = css::matrix4(&parsed, &units, 0.0, 0.0);
        let flat = m[2][0].abs() < 1e-9 && m[2][1].abs() < 1e-9 && m[0][2].abs() < 1e-9 && m[1][2].abs() < 1e-9 && (m[2][2] - 1.0).abs() < 1e-9 && m[3][0].abs() < 1e-9 && m[3][1].abs() < 1e-9 && m[3][2].abs() < 1e-9 && m[2][3].abs() < 1e-9 && (m[3][3] - 1.0).abs() < 1e-9;
        flat.then_some([m[0][0], m[1][0], m[0][1], m[1][1], m[0][3], m[1][3]])
    }

    /// `translate`, `scale` and `rotate` as properties: `none` the
    /// identity, missing parts filled in as CSS has them.
    fn individual(&self, property: &str, a: &str, b: &str, t: f64) -> Result<Option<String>, String> {
        let parts = |v: &str| -> Vec<String> { if v.trim() == "none" { Vec::new() } else { css::split(v.trim(), ' ').into_iter().map(String::from).collect() } };
        let (mut x, mut y) = (parts(a), parts(b));
        match property {
            "rotate" => {
                // An axis, then an angle.
                let split = |p: &Vec<String>| -> (String, String) {
                    match p.len() {
                        0 => ("z".into(), "0deg".into()),
                        1 => ("z".into(), p[0].clone()),
                        _ => (p[..p.len() - 1].join(" "), p[p.len() - 1].clone()),
                    }
                };
                let (ax, aa) = split(&x);
                let (bx, ba) = split(&y);
                // `none` turns about the other's axis.
                let ax = if x.is_empty() { bx.clone() } else { ax };
                let bx = if y.is_empty() { ax.clone() } else { bx };
                if ax != bx {
                    return Err(format!("ngm can't interpolate `rotate: {a}` and `rotate: {b}` yet (rotations about different axes)"));
                }
                let angle = self.tokens("transform", &aa, &ba, t).ok_or_else(|| format!("ngm can't interpolate `rotate: {a}` and `rotate: {b}`"))?;
                Ok(Some(if ax == "z" { angle } else { format!("{ax} {angle}") }))
            }
            _ => {
                let fill = if property == "scale" { "1" } else { "0px" };
                let n = x.len().max(y.len()).max(1);
                for p in [&mut x, &mut y] {
                    if p.is_empty() {
                        p.push(fill.into());
                    }
                    while p.len() < n {
                        // A scale's missing y is its x; z is 1, a translation's 0.
                        let next = if property == "scale" && p.len() == 1 { p[0].clone() } else { fill.to_string() };
                        p.push(next);
                    }
                }
                let mut out = Vec::new();
                for (m, k) in x.iter().zip(&y) {
                    out.push(self.tokens(property, m, k, t).ok_or_else(|| format!("ngm can't interpolate `{property}: {a}` and `{property}: {b}`"))?);
                }
                Ok(Some(out.join(" ")))
            }
        }
    }

    /// Filter lists of the same functions in order, the shorter filled in
    /// with identities; None where they don't match.
    fn filters(&self, a: &str, b: &str, t: f64) -> Option<String> {
        let (x, y) = (functions(a)?, functions(b)?);
        let n = x.len().max(y.len());
        let mut out = Vec::new();
        for i in 0..n {
            let p = x.get(i).cloned().or_else(|| y.get(i).map(filter_identity))?;
            let q = y.get(i).cloned().or_else(|| x.get(i).map(filter_identity))?;
            if p.0 != q.0 || p.0 == "url" {
                return None;
            }
            let (m, k) = (p.1.join(" "), q.1.join(" "));
            let args = if p.0 == "drop-shadow" { self.shadows(&m, &k, t, false)? } else { self.tokens("filter", &m, &k, t)? };
            out.push(format!("{}({args})", p.0));
        }
        Some(out.join(" "))
    }

    /// Shadow lists, layer by layer, the shorter filled in with
    /// transparent ones; None where one is inset and the other not.
    fn shadows(&self, a: &str, b: &str, t: f64, spread: bool) -> Option<String> {
        let parse = |v: &str| -> Option<Vec<(bool, Vec<String>, String)>> {
            if v.trim() == "none" {
                return Some(Vec::new());
            }
            css::split(v, ',')
                .into_iter()
                .map(|layer| {
                    let mut inset = false;
                    let mut lengths = Vec::new();
                    let mut color = "currentcolor".to_string();
                    for w in css::split(layer.trim(), ' ') {
                        if w == "inset" {
                            inset = true;
                        } else if w.eq_ignore_ascii_case("currentcolor") || css::color(w).is_some() {
                            color = w.to_string();
                        } else {
                            lengths.push(w.to_string());
                        }
                    }
                    if lengths.len() < 2 || lengths.len() > 4 {
                        return None;
                    }
                    lengths.resize(if spread { 4 } else { 3 }.max(lengths.len()), "0px".into());
                    Some((inset, lengths, color))
                })
                .collect()
        };
        let (x, y) = (parse(a)?, parse(b)?);
        let blank = |s: &(bool, Vec<String>, String)| (s.0, vec!["0px".to_string(); s.1.len()], "transparent".to_string());
        let mut out = Vec::new();
        for i in 0..x.len().max(y.len()) {
            let p = x.get(i).cloned().unwrap_or_else(|| blank(&y[i]));
            let q = y.get(i).cloned().unwrap_or_else(|| blank(&x[i]));
            if p.0 != q.0 || p.1.len() != q.1.len() {
                return None;
            }
            let mut parts = Vec::new();
            if p.0 {
                parts.push("inset".to_string());
            }
            for (m, k) in p.1.iter().zip(&q.1) {
                parts.push(self.tokens("boxShadow", m, k, t)?);
            }
            parts.push(self.tokens("color", &p.2, &q.2, t)?);
            out.push(parts.join(" "));
        }
        Some(if out.is_empty() { "none".into() } else { out.join(", ") })
    }
}

/// Where the parenthesis `s` starts with closes (just past it).
fn matching(s: &str) -> usize {
    let mut depth = 0;
    for (i, c) in s.char_indices() {
        match c {
            '(' => depth += 1,
            ')' => {
                depth -= 1;
                if depth == 0 {
                    return i + 1;
                }
            }
            _ => {}
        }
    }
    s.len()
}

/// A list of functions, `none` as none: (name, arguments).
fn functions(v: &str) -> Option<Vec<(String, Vec<String>)>> {
    let v = v.trim();
    if v == "none" {
        return Some(Vec::new());
    }
    let spaced = v.replace(')', ") ");
    let mut out = Vec::new();
    for f in css::split(&spaced, ' ') {
        let (name, args) = css::function(f)?;
        let parts: Vec<String> = if name.eq_ignore_ascii_case("drop-shadow") {
            css::split(args, ' ').into_iter().map(String::from).collect()
        } else {
            css::split(args, ',').into_iter().map(|s| s.trim().to_string()).collect()
        };
        out.push((name.to_ascii_lowercase(), parts));
    }
    Some(out)
}

/// A transform function as its primitive (CSS Transforms 2): translate,
/// translate3d, scale, scale3d, rotate, rotate3d, skew, perspective,
/// matrix, matrix3d, with every argument.
fn primitive(f: &(String, Vec<String>)) -> Option<(&'static str, Vec<String>)> {
    let a = &f.1;
    let arg = |i: usize, d: &str| a.get(i).cloned().unwrap_or_else(|| d.to_string());
    Some(match f.0.as_str() {
        "translate" => ("translate", vec![arg(0, "0px"), arg(1, "0px")]),
        "translatex" => ("translate", vec![arg(0, "0px"), "0px".into()]),
        "translatey" => ("translate", vec!["0px".into(), arg(0, "0px")]),
        "translatez" => ("translate3d", vec!["0px".into(), "0px".into(), arg(0, "0px")]),
        "translate3d" => ("translate3d", vec![arg(0, "0px"), arg(1, "0px"), arg(2, "0px")]),
        "scale" => ("scale", vec![arg(0, "1"), a.get(1).cloned().unwrap_or_else(|| arg(0, "1"))]),
        "scalex" => ("scale", vec![arg(0, "1"), "1".into()]),
        "scaley" => ("scale", vec!["1".into(), arg(0, "1")]),
        "scalez" => ("scale3d", vec!["1".into(), "1".into(), arg(0, "1")]),
        "scale3d" => ("scale3d", vec![arg(0, "1"), arg(1, "1"), arg(2, "1")]),
        "rotate" | "rotatez" => ("rotate", vec![arg(0, "0deg")]),
        "rotatex" => ("rotate3d", vec!["1".into(), "0".into(), "0".into(), arg(0, "0deg")]),
        "rotatey" => ("rotate3d", vec!["0".into(), "1".into(), "0".into(), arg(0, "0deg")]),
        "rotate3d" => ("rotate3d", vec![arg(0, "0"), arg(1, "0"), arg(2, "1"), arg(3, "0deg")]),
        "skew" => ("skew", vec![arg(0, "0deg"), arg(1, "0deg")]),
        "skewx" => ("skew", vec![arg(0, "0deg"), "0deg".into()]),
        "skewy" => ("skew", vec!["0deg".into(), arg(0, "0deg")]),
        "perspective" => ("perspective", vec![arg(0, "none")]),
        "matrix" => ("matrix", a.clone()),
        "matrix3d" => ("matrix3d", a.clone()),
        _ => return None,
    })
}

/// The function that changes nothing, of `f`'s kind.
fn identity(f: &(String, Vec<String>)) -> (String, Vec<String>) {
    let (name, args): (&str, Vec<&str>) = match f.0.as_str() {
        "translate" | "translatex" | "translatey" | "translatez" | "translate3d" => (f.0.as_str(), f.1.iter().map(|_| "0px").collect()),
        "scale" | "scalex" | "scaley" | "scalez" | "scale3d" => (f.0.as_str(), f.1.iter().map(|_| "1").collect()),
        "rotate" | "rotatex" | "rotatey" | "rotatez" | "skew" | "skewx" | "skewy" => (f.0.as_str(), f.1.iter().map(|_| "0deg").collect()),
        "rotate3d" => return (f.0.clone(), vec![f.1.first().cloned().unwrap_or("0".into()), f.1.get(1).cloned().unwrap_or("0".into()), f.1.get(2).cloned().unwrap_or("1".into()), "0deg".into()]),
        "perspective" => ("perspective", vec!["none"]),
        "matrix3d" => ("matrix3d", vec!["1", "0", "0", "0", "0", "1", "0", "0", "0", "0", "1", "0", "0", "0", "0", "1"]),
        _ => ("matrix", vec!["1", "0", "0", "1", "0", "0"]),
    };
    (name.to_string(), args.into_iter().map(String::from).collect())
}

/// The filter function that changes nothing, of `f`'s kind.
fn filter_identity(f: &(String, Vec<String>)) -> (String, Vec<String>) {
    let arg = match f.0.as_str() {
        "blur" => "0px",
        "brightness" | "contrast" | "opacity" | "saturate" => "1",
        "grayscale" | "invert" | "sepia" => "0",
        "hue-rotate" => "0deg",
        "drop-shadow" => return (f.0.clone(), vec!["0px".into(), "0px".into(), "0px".into(), "transparent".into()]),
        _ => "",
    };
    (f.0.clone(), vec![arg.to_string()])
}

/// perspective() between two depths: their inverses interpolated (none
/// is an inverse of 0), as Chromium does.
fn perspective(a: &str, b: &str, t: f64) -> Option<String> {
    let inverse = |v: &str| -> Option<f64> {
        if v.trim() == "none" {
            return Some(0.0);
        }
        let px = v.trim().strip_suffix("px")?.parse::<f64>().ok()?;
        Some(1.0 / px.max(1.0))
    };
    let (p, q) = (inverse(a)?, inverse(b)?);
    let i = p + (q - p) * t;
    Some(if i <= 0.0 { "none".into() } else { format!("{}px", number(1.0 / i)) })
}

/// A 2D matrix taken apart as CSS Transforms 1 has it: translation,
/// scale, angle (degrees) and what is left (m11, m12, m21, m22).
#[derive(Debug, Clone, Copy)]
struct Parts {
    translate: [f64; 2],
    scale: [f64; 2],
    angle: f64,
    m: [f64; 4],
}

fn decompose_2d([a, b, c, d, e, f]: [f64; 6]) -> Parts {
    let (mut r0x, mut r0y, mut r1x, mut r1y) = (a, b, c, d);
    let mut scale = [(r0x * r0x + r0y * r0y).sqrt(), (r1x * r1x + r1y * r1y).sqrt()];
    let det = r0x * r1y - r0y * r1x;
    if det < 0.0 {
        if r0x < r1y {
            scale[0] = -scale[0];
        } else {
            scale[1] = -scale[1];
        }
    }
    if scale[0] != 0.0 {
        r0x /= scale[0];
        r0y /= scale[0];
    }
    if scale[1] != 0.0 {
        r1x /= scale[1];
        r1y /= scale[1];
    }
    let angle = r0y.atan2(r0x);
    if angle != 0.0 {
        let (sn, cs) = (-r0y, r0x);
        let (m11, m12, m21, m22) = (r0x, r0y, r1x, r1y);
        r0x = cs * m11 + sn * m21;
        r0y = cs * m12 + sn * m22;
        r1x = -sn * m11 + cs * m21;
        r1y = -sn * m12 + cs * m22;
    }
    Parts { translate: [e, f], scale, angle: angle.to_degrees(), m: [r0x, r0y, r1x, r1y] }
}

fn interpolate_2d(a: &Parts, b: &Parts, t: f64) -> Parts {
    let (mut a, mut b) = (*a, *b);
    if (a.scale[0] < 0.0 && b.scale[1] < 0.0) || (a.scale[1] < 0.0 && b.scale[0] < 0.0) {
        a.scale = [-a.scale[0], -a.scale[1]];
        a.angle += if a.angle < 0.0 { 180.0 } else { -180.0 };
    }
    // Not the long way round.
    if a.angle == 0.0 {
        a.angle = 360.0;
    }
    if b.angle == 0.0 {
        b.angle = 360.0;
    }
    if (a.angle - b.angle).abs() > 180.0 {
        if a.angle > b.angle {
            a.angle -= 360.0;
        } else {
            b.angle -= 360.0;
        }
    }
    let l = |x: f64, y: f64| x + (y - x) * t;
    Parts {
        translate: [l(a.translate[0], b.translate[0]), l(a.translate[1], b.translate[1])],
        scale: [l(a.scale[0], b.scale[0]), l(a.scale[1], b.scale[1])],
        angle: l(a.angle, b.angle),
        m: [l(a.m[0], b.m[0]), l(a.m[1], b.m[1]), l(a.m[2], b.m[2]), l(a.m[3], b.m[3])],
    }
}

fn matrix_string(p: &Parts) -> String {
    let [mut r0x, mut r0y, mut r1x, mut r1y] = p.m;
    let (sn, cs) = p.angle.to_radians().sin_cos();
    (r0x, r0y, r1x, r1y) = (cs * r0x + sn * r1x, cs * r0y + sn * r1y, -sn * r0x + cs * r1x, -sn * r0y + cs * r1y);
    r0x *= p.scale[0];
    r0y *= p.scale[0];
    r1x *= p.scale[1];
    r1y *= p.scale[1];
    format!("matrix({}, {}, {}, {}, {}, {})", number(r0x), number(r0y), number(r1x), number(r1y), number(p.translate[0]), number(p.translate[1]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timing_follows_web_animations() {
        // 1s, 2 iterations, alternate.
        let p = |t: f64| progress(1.0, 0.0, 2.0, "alternate", "none", t);
        assert_eq!(p(0.25), Some(0.25));
        assert_eq!(p(1.25), Some(0.75));
        assert_eq!(p(2.5), None);
        assert_eq!(progress(1.0, 0.0, 2.0, "normal", "forwards", 5.0), Some(1.0));
        assert_eq!(progress(1.0, 0.0, 2.0, "alternate", "forwards", 5.0), Some(0.0));
        // A delay: nothing before it, unless filled backwards.
        assert_eq!(progress(1.0, 0.5, 1.0, "normal", "none", 0.2), None);
        assert_eq!(progress(1.0, 0.5, 1.0, "reverse", "backwards", 0.2), Some(1.0));
        // A negative delay starts partway.
        assert_eq!(progress(2.0, -0.5, 1.0, "normal", "none", 0.0), Some(0.25));
        assert_eq!(progress(1.0, 0.0, f64::INFINITY, "normal", "none", 7.25), Some(0.25));
        assert_eq!(progress(1.0, 0.0, 1.5, "normal", "forwards", 9.0), Some(0.5));
    }

    #[test]
    fn easings() {
        assert!((Easing::parse("ease").unwrap().at(0.5) - 0.8024).abs() < 1e-3);
        assert_eq!(Easing::parse("steps(4)").unwrap().at(0.3), 0.25);
        assert_eq!(Easing::parse("steps(4, jump-start)").unwrap().at(0.3), 0.5);
        assert_eq!(Easing::parse("steps(5, jump-none)").unwrap().at(0.5), 0.5);
        assert_eq!(Easing::parse("step-end").unwrap().at(0.99), 0.0);
        let l = Easing::parse("linear(0, 0.25 75%, 1)").unwrap();
        assert!((l.at(0.375) - 0.125).abs() < 1e-9);
        assert!((l.at(0.875) - 0.625).abs() < 1e-9);
        assert!(Easing::parse("cubic-bezier(2, 0, 0, 1)").is_none());
    }

    #[test]
    fn values_interpolate_as_css_has_them() {
        let style = Computed::root();
        let mix = Mix { style: &style, parent: &style, viewport: (1920.0, 1080.0) };
        let b = |p: &str, a: &str, c: &str, t: f64| mix.blend(p, a, c, t).unwrap();
        assert_eq!(b("opacity", "0", "1", 0.25), "0.25");
        assert_eq!(b("transform", "none", "rotate(360deg)", 0.25), "rotate(90deg)");
        assert_eq!(b("transform", "translateY(-25%)", "none", 0.5), "translate(0px, -12.5%)");
        assert_eq!(b("transform", "scale(1)", "scale(2)", 0.5), "scale(1.5, 1.5)");
        assert_eq!(b("transform", "translateX(-100%)", "translateX(20px)", 0.5), "translate(calc(-50% + 10px), 0px)");
        assert_eq!(b("transform", "rotate(45deg)", "scale(2)", 0.0), "matrix(0.7071, 0.7071, -0.7071, 0.7071, 0, 0)");
        assert_eq!(b("backgroundColor", "#ff0000", "#0000ff", 0.5), "rgba(127.5, 0, 127.5, 1)");
        assert_eq!(b("width", "10px", "2em", 0.5), "21px");
        assert_eq!(b("display", "none", "block", 0.4), "none");
        assert_eq!(b("visibility", "hidden", "visible", 0.1), "visible");
        assert_eq!(b("filter", "none", "blur(10px)", 0.5), "blur(5px)");
        assert_eq!(b("boxShadow", "none", "0 0 20px red", 0.5), "0px 0px 10px 0px rgba(255, 0, 0, 0.5)");
        assert_eq!(b("strokeDashoffset", "100", "0", 0.3), "70");
        assert_eq!(b("clipPath", "inset(0 100% 0 0)", "inset(0 0% 0 0)", 0.5), "inset(0 50% 0 0)");
        assert_eq!(b("rotate", "none", "90deg", 0.5), "45deg");
        assert_eq!(b("scale", "1", "1.5 2", 0.5), "1.25 1.5");
    }
}
