//! CSS values: lengths, colors, gradients, shadows, transforms, filters.
//! Only the parsing; what they mean for a box is in `style` and `paint`.

use std::sync::Arc;

use vello::kurbo::Affine;

/// A color as straight-alpha sRGB, each channel 0 to 1.
pub type Rgba = [f32; 4];

#[derive(Clone, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    Percent(f32),
    Em(f32),
    Rem(f32),
    Vw(f32),
    Vh(f32),
    Auto,
    /// calc(), min(), max(), clamp(): worked out where the units are known.
    Calc(Arc<Expr>),
}

/// A math expression, as calc() and its kin hold one.
#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    /// A value with its unit (lowercase): px, em, rem, vw, %, deg…
    Dim(f64, String),
    Sum(Box<Expr>, Box<Expr>),
    Difference(Box<Expr>, Box<Expr>),
    Product(Box<Expr>, Box<Expr>),
    Quotient(Box<Expr>, Box<Expr>),
    Min(Vec<Expr>),
    Max(Vec<Expr>),
    Clamp(Box<Expr>, Box<Expr>, Box<Expr>),
}

/// A value worked out: a plain number, or a length (px) or angle (rad).
#[derive(Clone, Copy, Debug, PartialEq)]
enum Value {
    Number(f64),
    Size(f64),
}

/// CSS clamps infinity to the largest value it can hold; this is large
/// enough for anything drawn.
const INFINITY: f64 = 1e7;

impl Expr {
    fn eval(&self, u: &Units, basis: f64) -> Option<Value> {
        use Value::*;
        Some(match self {
            Expr::Number(n) => Number(*n),
            Expr::Dim(v, unit) => Size(match unit.as_str() {
                "%" => v / 100.0 * basis,
                "px" => *v,
                "em" => v * u.font_size as f64,
                "rem" => v * u.root_font_size as f64,
                // A video's viewport is one size: the small, large and
                // dynamic ones are it.
                "vw" | "svw" | "lvw" | "dvw" => v / 100.0 * u.viewport.0 as f64,
                "vh" | "svh" | "lvh" | "dvh" => v / 100.0 * u.viewport.1 as f64,
                "vmin" | "svmin" | "lvmin" | "dvmin" => v / 100.0 * u.viewport.0.min(u.viewport.1) as f64,
                "vmax" | "svmax" | "lvmax" | "dvmax" => v / 100.0 * u.viewport.0.max(u.viewport.1) as f64,
                // Where the font isn't known (a media query): CSS's
                // fallback. In a style they are px by now (`style.rs`,
                // `font_relative`).
                "ch" | "ex" => v * 0.5 * u.font_size as f64,
                "pt" => v * 4.0 / 3.0,
                "pc" => v * 16.0,
                "in" => v * 96.0,
                "cm" => v * 96.0 / 2.54,
                "mm" => v * 96.0 / 25.4,
                "q" => v * 96.0 / 101.6,
                "deg" => v.to_radians(),
                "rad" => *v,
                "grad" => v * std::f64::consts::PI / 200.0,
                "turn" => v * std::f64::consts::TAU,
                "s" => *v,
                "ms" => v / 1000.0,
                _ => return None,
            }),
            Expr::Sum(a, b) | Expr::Difference(a, b) => {
                let sign = if matches!(self, Expr::Sum(..)) { 1.0 } else { -1.0 };
                match (a.eval(u, basis)?, b.eval(u, basis)?) {
                    (Number(x), Number(y)) => Number(x + sign * y),
                    (Size(x), Size(y)) => Size(x + sign * y),
                    // calc(0 + 1px) is invalid, but a bare 0 is common enough.
                    (Number(x), Size(y)) if x == 0.0 => Size(sign * y),
                    (Size(x), Number(y)) if y == 0.0 => Size(x),
                    _ => return None,
                }
            }
            Expr::Product(a, b) => match (a.eval(u, basis)?, b.eval(u, basis)?) {
                (Number(x), Number(y)) => Number(x * y),
                (Size(x), Number(y)) | (Number(y), Size(x)) => Size(x * y),
                _ => return None,
            },
            Expr::Quotient(a, b) => match (a.eval(u, basis)?, b.eval(u, basis)?) {
                (Number(x), Number(y)) => Number(x / y),
                (Size(x), Number(y)) => Size(x / y),
                (Size(x), Size(y)) => Number(x / y),
                _ => return None,
            },
            Expr::Min(list) | Expr::Max(list) => {
                let mut out: Option<Value> = None;
                for e in list {
                    let v = e.eval(u, basis)?;
                    out = Some(match (out, v) {
                        (None, v) => v,
                        (Some(Number(a)), Number(b)) => Number(if matches!(self, Expr::Min(_)) { a.min(b) } else { a.max(b) }),
                        (Some(Size(a)), Size(b)) => Size(if matches!(self, Expr::Min(_)) { a.min(b) } else { a.max(b) }),
                        _ => return None,
                    });
                }
                out?
            }
            Expr::Clamp(lo, v, hi) => match (lo.eval(u, basis)?, v.eval(u, basis)?, hi.eval(u, basis)?) {
                (Number(a), Number(b), Number(c)) => Number(b.min(c).max(a)),
                (Size(a), Size(b), Size(c)) => Size(b.min(c).max(a)),
                _ => return None,
            },
        })
        .map(|v| match v {
            Number(n) => Number(n.clamp(-INFINITY, INFINITY)),
            Size(n) => Size(n.clamp(-INFINITY, INFINITY)),
        })
    }

    /// Whether it is a line in the percentage basis: no min(), max() or
    /// clamp() of a percentage in it.
    pub fn linear(&self) -> bool {
        match self {
            Expr::Dim(..) | Expr::Number(_) => true,
            Expr::Sum(a, b) | Expr::Difference(a, b) | Expr::Product(a, b) | Expr::Quotient(a, b) => a.linear() && b.linear(),
            Expr::Min(_) | Expr::Max(_) | Expr::Clamp(..) => !self.has_percent(),
        }
    }

    /// Whether any part is a percentage.
    pub fn has_percent(&self) -> bool {
        match self {
            Expr::Dim(_, unit) => unit == "%",
            Expr::Number(_) => false,
            Expr::Sum(a, b) | Expr::Difference(a, b) | Expr::Product(a, b) | Expr::Quotient(a, b) => a.has_percent() || b.has_percent(),
            Expr::Min(l) | Expr::Max(l) => l.iter().any(Expr::has_percent),
            Expr::Clamp(a, b, c) => a.has_percent() || b.has_percent() || c.has_percent(),
        }
    }
}

/// Parses the inside of calc() (or a whole `calc(...)`, `min(...)`…).
pub fn expr(s: &str) -> Option<Expr> {
    let tokens = tokenize(s)?;
    let mut p = ExprParser { tokens: &tokens, at: 0 };
    let e = p.sum()?;
    (p.at == tokens.len()).then_some(e)
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Num(f64, String),
    Op(char),
    Open(String),
    Close,
    Comma,
}

fn tokenize(s: &str) -> Option<Vec<Tok>> {
    let b = s.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i] as char;
        if c.is_whitespace() {
            i += 1;
            continue;
        }
        // A sign belongs to a number when no value comes before it.
        let value_before = matches!(out.last(), Some(Tok::Num(..)) | Some(Tok::Close));
        if c.is_ascii_digit() || c == '.' || ((c == '-' || c == '+') && !value_before && i + 1 < b.len() && ((b[i + 1] as char).is_ascii_digit() || b[i + 1] == b'.')) {
            let start = i;
            i += 1;
            while i < b.len() && ((b[i] as char).is_ascii_digit() || b[i] == b'.' || ((b[i] == b'e' || b[i] == b'E') && i + 1 < b.len() && ((b[i + 1] as char).is_ascii_digit() || b[i + 1] == b'-'))) {
                if b[i] == b'e' || b[i] == b'E' {
                    i += 1;
                }
                i += 1;
            }
            let n: f64 = s[start..i].parse().ok()?;
            let ustart = i;
            while i < b.len() && ((b[i] as char).is_ascii_alphabetic() || b[i] == b'%') {
                i += 1;
            }
            out.push(Tok::Num(n, s[ustart..i].to_ascii_lowercase()));
            continue;
        }
        match c {
            '+' | '-' | '*' | '/' => {
                out.push(Tok::Op(c));
                i += 1;
            }
            '(' => {
                out.push(Tok::Open(String::new()));
                i += 1;
            }
            ')' => {
                out.push(Tok::Close);
                i += 1;
            }
            ',' => {
                out.push(Tok::Comma);
                i += 1;
            }
            _ if c.is_ascii_alphabetic() => {
                let start = i;
                while i < b.len() && ((b[i] as char).is_ascii_alphanumeric() || b[i] == b'-') {
                    i += 1;
                }
                let word = s[start..i].to_ascii_lowercase();
                if i < b.len() && b[i] == b'(' {
                    out.push(Tok::Open(word));
                    i += 1;
                } else {
                    // Constants.
                    let v = match word.as_str() {
                        "infinity" => INFINITY,
                        "pi" => std::f64::consts::PI,
                        "e" => std::f64::consts::E,
                        _ => return None,
                    };
                    out.push(Tok::Num(v, String::new()));
                }
            }
            _ => return None,
        }
    }
    Some(out)
}

struct ExprParser<'a> {
    tokens: &'a [Tok],
    at: usize,
}

impl ExprParser<'_> {
    fn peek(&self) -> Option<&Tok> {
        self.tokens.get(self.at)
    }

    fn sum(&mut self) -> Option<Expr> {
        let mut left = self.product()?;
        while let Some(Tok::Op(op @ ('+' | '-'))) = self.peek().cloned() {
            self.at += 1;
            let right = self.product()?;
            left = if op == '+' { Expr::Sum(Box::new(left), Box::new(right)) } else { Expr::Difference(Box::new(left), Box::new(right)) };
        }
        Some(left)
    }

    fn product(&mut self) -> Option<Expr> {
        let mut left = self.unit()?;
        while let Some(Tok::Op(op @ ('*' | '/'))) = self.peek().cloned() {
            self.at += 1;
            let right = self.unit()?;
            left = if op == '*' { Expr::Product(Box::new(left), Box::new(right)) } else { Expr::Quotient(Box::new(left), Box::new(right)) };
        }
        Some(left)
    }

    fn args(&mut self) -> Option<Vec<Expr>> {
        let mut out = vec![self.sum()?];
        loop {
            match self.peek()? {
                Tok::Comma => {
                    self.at += 1;
                    out.push(self.sum()?);
                }
                Tok::Close => {
                    self.at += 1;
                    return Some(out);
                }
                _ => return None,
            }
        }
    }

    fn unit(&mut self) -> Option<Expr> {
        let t = self.peek()?.clone();
        self.at += 1;
        match t {
            Tok::Num(n, unit) if unit.is_empty() => Some(Expr::Number(n)),
            Tok::Num(n, unit) => Some(Expr::Dim(n, unit)),
            Tok::Op('-') => Some(Expr::Product(Box::new(Expr::Number(-1.0)), Box::new(self.unit()?))),
            Tok::Open(name) => {
                let mut args = self.args()?;
                match name.as_str() {
                    "" | "calc" if args.len() == 1 => args.pop(),
                    "min" => Some(Expr::Min(args)),
                    "max" => Some(Expr::Max(args)),
                    "clamp" if args.len() == 3 => {
                        let hi = args.pop()?;
                        let v = args.pop()?;
                        let lo = args.pop()?;
                        Some(Expr::Clamp(Box::new(lo), Box::new(v), Box::new(hi)))
                    }
                    _ => None,
                }
            }
            _ => None,
        }
    }
}

fn is_math(s: &str) -> bool {
    let s = s.trim_start();
    ["calc(", "min(", "max(", "clamp("].iter().any(|f| s.len() > f.len() && s[..f.len()].eq_ignore_ascii_case(f))
}

/// A unitless number, calc() included.
pub fn number(s: &str) -> Option<f32> {
    let s = s.trim();
    if is_math(s) {
        let u = Units { font_size: 16.0, root_font_size: 16.0, viewport: (0.0, 0.0) };
        return match expr(s)?.eval(&u, 0.0)? {
            Value::Number(n) => Some(n as f32),
            Value::Size(_) => None,
        };
    }
    s.parse::<f32>().ok().filter(|v| v.is_finite())
}

/// What lengths are relative to where they are used.
#[derive(Clone, Copy, Debug)]
pub struct Units {
    pub font_size: f32,
    pub root_font_size: f32,
    pub viewport: (f32, f32),
}

impl Length {
    /// In pixels, with percentages of `basis`; None for auto.
    pub fn px(&self, u: &Units, basis: f32) -> Option<f32> {
        Some(match self {
            Length::Px(v) => *v,
            Length::Percent(p) => p / 100.0 * basis,
            Length::Em(v) => v * u.font_size,
            Length::Rem(v) => v * u.root_font_size,
            Length::Vw(v) => v / 100.0 * u.viewport.0,
            Length::Vh(v) => v / 100.0 * u.viewport.1,
            Length::Auto => return None,
            Length::Calc(e) => match e.eval(u, basis as f64)? {
                Value::Size(v) => v as f32,
                // calc(0) and the like.
                Value::Number(n) if n == 0.0 => 0.0,
                Value::Number(_) => return None,
            },
        })
    }

    /// For layout, which resolves percentages itself: the length as pixels
    /// and a percentage (0-100) that add up to it.
    pub fn split(&self, u: &Units) -> Option<(f32, f32)> {
        match self {
            Length::Percent(p) => Some((0.0, *p)),
            Length::Auto => None,
            // min(), max() and clamp() of a percentage aren't a line:
            // `min(100%, 600px)` is 100% only up to 600px.
            Length::Calc(e) if e.has_percent() && !e.linear() => None,
            Length::Calc(e) if e.has_percent() => {
                let at0 = self.px(u, 0.0)?;
                let at100 = self.px(u, 100.0)?;
                Some((at0, at100 - at0))
            }
            other => Some((other.px(u, 0.0)?, 0.0)),
        }
    }
}

/// Splits at top-level occurrences of `sep` (not inside parentheses);
/// whitespace splitting treats runs of whitespace as one separator.
pub fn split(s: &str, sep: char) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut depth, mut start) = (0i32, 0usize);
    let bytes: Vec<(usize, char)> = s.char_indices().collect();
    for &(i, c) in &bytes {
        match c {
            '(' => depth += 1,
            ')' => depth -= 1,
            _ if depth == 0 && (c == sep || (sep == ' ' && c.is_whitespace())) => {
                let part = s[start..i].trim();
                if !part.is_empty() {
                    out.push(part);
                }
                start = i + c.len_utf8();
            }
            _ => {}
        }
    }
    let part = s[start..].trim();
    if !part.is_empty() {
        out.push(part);
    }
    out
}

/// `name(args)` as (name, args).
pub fn function(s: &str) -> Option<(&str, &str)> {
    let s = s.trim();
    let open = s.find('(')?;
    let inner = s.strip_suffix(')')?;
    Some((s[..open].trim(), &inner[open + 1..]))
}

pub fn length(s: &str) -> Option<Length> {
    let s = s.trim();
    if s == "auto" {
        return Some(Length::Auto);
    }
    if is_math(s) {
        return expr(s).map(|e| Length::Calc(Arc::new(e)));
    }
    if let Some(v) = s.strip_suffix('%') {
        return number(v).map(Length::Percent);
    }
    // A number and its unit. `ch` and `ex` are px by the time a style is
    // read (`style.rs`, `font_relative`); a video's viewport is one
    // size, so its small, large and dynamic units are the plain ones.
    let i = s.len() - s.bytes().rev().take_while(u8::is_ascii_alphabetic).count();
    if i > 0 && i < s.len() {
        let (v, unit) = (number(&s[..i])?, s[i..].to_ascii_lowercase());
        return match unit.as_str() {
            "px" => Some(Length::Px(v)),
            "em" => Some(Length::Em(v)),
            "rem" => Some(Length::Rem(v)),
            "vw" | "svw" | "lvw" | "dvw" => Some(Length::Vw(v)),
            "vh" | "svh" | "lvh" | "dvh" => Some(Length::Vh(v)),
            "vmin" | "svmin" | "lvmin" | "dvmin" => Some(Length::Calc(Arc::new(Expr::Dim(v as f64, "vmin".into())))),
            "vmax" | "svmax" | "lvmax" | "dvmax" => Some(Length::Calc(Arc::new(Expr::Dim(v as f64, "vmax".into())))),
            "pt" => Some(Length::Px(v * 4.0 / 3.0)),
            "pc" => Some(Length::Px(v * 16.0)),
            "in" => Some(Length::Px(v * 96.0)),
            "cm" => Some(Length::Px(v * 96.0 / 2.54)),
            "mm" => Some(Length::Px(v * 96.0 / 25.4)),
            "q" => Some(Length::Px(v * 96.0 / 101.6)),
            _ => None,
        };
    }
    number(s).filter(|v| *v == 0.0 || !s.is_empty()).map(Length::Px)
}

/// An angle in radians: deg, rad, turn, grad (a bare 0 too).
pub fn angle(s: &str) -> Option<f64> {
    let s = s.trim();
    if is_math(s) {
        let u = Units { font_size: 16.0, root_font_size: 16.0, viewport: (0.0, 0.0) };
        return match expr(s)?.eval(&u, 0.0)? {
            Value::Size(v) => Some(v),
            Value::Number(n) if n == 0.0 => Some(0.0),
            Value::Number(_) => None,
        };
    }
    let n = |v: &str| v.trim().parse::<f64>().ok();
    if let Some(v) = s.strip_suffix("deg") {
        return n(v).map(f64::to_radians);
    }
    if let Some(v) = s.strip_suffix("grad") {
        return n(v).map(|g| g * std::f64::consts::PI / 200.0);
    }
    if let Some(v) = s.strip_suffix("rad") {
        return n(v);
    }
    if let Some(v) = s.strip_suffix("turn") {
        return n(v).map(|t| t * std::f64::consts::TAU);
    }
    n(s).filter(|v| *v == 0.0)
}

// ---------------------------------------------------------------- colors

fn channel(s: &str, scale: f32) -> Option<f32> {
    let s = s.trim();
    if let Some(p) = s.strip_suffix('%') {
        return number(p).map(|v| v / 100.0 * scale);
    }
    if s == "none" {
        return Some(0.0);
    }
    number(s)
}

fn hsl_to_rgb(h: f32, s: f32, l: f32) -> [f32; 3] {
    let k = |n: f32| (n + h / 30.0).rem_euclid(12.0);
    let a = s * l.min(1.0 - l);
    let f = |n: f32| l - a * (k(n) - 3.0).min(9.0 - k(n)).clamp(-1.0, 1.0);
    [f(0.0), f(8.0), f(4.0)]
}

fn linear_to_srgb(c: f32) -> f32 {
    if c <= 0.0031308 { 12.92 * c } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

fn srgb_to_linear(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn rgb_to_oklab(c: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = c.map(srgb_to_linear);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

/// The color `t` of the way from `a` to `b`, mixed in `space` with alpha
/// premultiplied, as color-mix() and gradients do.
pub fn mix_colors(a: Rgba, b: Rgba, t: f32, space: &str) -> Rgba {
    let alpha = a[3] + (b[3] - a[3]) * t;
    if alpha <= 0.0 {
        return [0.0, 0.0, 0.0, 0.0];
    }
    // Coordinates in the space, and which of them is a hue.
    let to = |c: Rgba| -> [f32; 3] {
        let rgb = [c[0], c[1], c[2]];
        match space {
            "srgb-linear" => rgb.map(srgb_to_linear),
            "oklab" | "lab" => rgb_to_oklab(rgb),
            "oklch" | "lch" => {
                let [l, a, b] = rgb_to_oklab(rgb);
                [l, a.hypot(b), b.atan2(a).to_degrees().rem_euclid(360.0)]
            }
            _ => rgb,
        }
    };
    let hue = matches!(space, "oklch" | "lch");
    let (mut ca, mut cb) = (to(a), to(b));
    if hue {
        // A color without chroma (or alpha) takes the other's hue.
        if ca[1] < 1e-4 || a[3] <= 0.0 {
            ca[2] = cb[2];
        }
        if cb[1] < 1e-4 || b[3] <= 0.0 {
            cb[2] = ca[2];
        }
        // The shorter way round.
        let d = cb[2] - ca[2];
        if d > 180.0 {
            ca[2] += 360.0;
        } else if d < -180.0 {
            cb[2] += 360.0;
        }
    }
    let mut out = [0.0; 3];
    for i in 0..3 {
        out[i] = if hue && i == 2 {
            (ca[2] + (cb[2] - ca[2]) * t).rem_euclid(360.0)
        } else {
            (ca[i] * a[3] + (cb[i] * b[3] - ca[i] * a[3]) * t) / alpha
        };
    }
    let rgb = match space {
        "srgb-linear" => out.map(|v| linear_to_srgb(v).clamp(0.0, 1.0)),
        "oklab" | "lab" => oklab_to_rgb(out[0], out[1], out[2]),
        "oklch" | "lch" => {
            let h = out[2].to_radians();
            oklab_to_rgb(out[0], out[1] * h.cos(), out[1] * h.sin())
        }
        _ => out.map(|v| v.clamp(0.0, 1.0)),
    };
    [rgb[0], rgb[1], rgb[2], alpha]
}

/// color-mix(in space, a p%, b q%).
fn color_mix(args: &str) -> Option<Rgba> {
    let parts = split(args, ',');
    let [space, first, second] = parts.as_slice() else { return None };
    let space = space.trim().strip_prefix("in")?.split_whitespace().next()?.to_string();
    let item = |p: &str| -> Option<(Rgba, Option<f32>)> {
        let words = split(p, ' ');
        let pct = |w: &str| w.strip_suffix('%').and_then(number).map(|v| v / 100.0);
        match words.as_slice() {
            [c] => Some((color(c)?, None)),
            [c, p] if p.ends_with('%') => Some((color(c)?, Some(pct(p)?))),
            [p, c] if p.ends_with('%') => Some((color(c)?, Some(pct(p)?))),
            _ => None,
        }
    };
    let ((a, pa), (b, pb)) = (item(first)?, item(second)?);
    let (pa, pb) = match (pa, pb) {
        (None, None) => (0.5, 0.5),
        (Some(x), None) => (x, 1.0 - x),
        (None, Some(y)) => (1.0 - y, y),
        (Some(x), Some(y)) => (x, y),
    };
    let sum = pa + pb;
    if sum <= 0.0 {
        return None;
    }
    let mut c = mix_colors(a, b, pb / sum, &space);
    c[3] *= sum.min(1.0);
    Some(c)
}

fn oklab_to_rgb(l: f32, a: f32, b: f32) -> [f32; 3] {
    oklab_to_extended(l, a, b).map(|v| v.clamp(0.0, 1.0))
}

/// Oklab to sRGB, channels outside sRGB's gamut left beyond 0 and 1 (the
/// curve carried on linearly below 0, as it goes back).
fn oklab_to_extended(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
    let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
    let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
    [linear_to_srgb(r), linear_to_srgb(g), linear_to_srgb(bl)]
}

/// Function arguments: comma or space separated, alpha after `/` or as the
/// fourth.
fn color_args(args: &str) -> Vec<&str> {
    args.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect()
}

/// A CSS color: hex, rgb(), rgba(), hsl(), hsla(), oklch(), oklab(), a
/// name, or transparent. `currentcolor` is the caller's to resolve.
pub fn color(s: &str) -> Option<Rgba> {
    color_in(s, true)
}

/// As `color`, but an `oklch()` or `oklab()` outside sRGB keeps channels
/// beyond 0 and 1, to be mixed before it is clipped as CSS mixes it.
pub fn color_unclipped(s: &str) -> Option<Rgba> {
    color_in(s, false)
}

fn color_in(s: &str, clip: bool) -> Option<Rgba> {
    let ok = |l, a, b| if clip { oklab_to_rgb(l, a, b) } else { oklab_to_extended(l, a, b) };
    let s = s.trim();
    let lower = s.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix('#') {
        let d = |c: u8| (c as char).to_digit(16).map(|v| v as f32);
        let b = hex.as_bytes();
        let pair = |i: usize| Some((d(b[i])? * 16.0 + d(b[i + 1])?) / 255.0);
        let single = |i: usize| Some(d(b[i])? * 17.0 / 255.0);
        return match b.len() {
            3 => Some([single(0)?, single(1)?, single(2)?, 1.0]),
            4 => Some([single(0)?, single(1)?, single(2)?, single(3)?]),
            6 => Some([pair(0)?, pair(2)?, pair(4)?, 1.0]),
            8 => Some([pair(0)?, pair(2)?, pair(4)?, pair(6)?]),
            _ => None,
        };
    }
    if let Some((name, args)) = function(&lower) {
        if name == "color-mix" {
            return color_mix(args);
        }
        let a = color_args(args);
        let alpha = |i: usize| a.get(i).map_or(Some(1.0), |v| channel(v, 1.0));
        return match name {
            "rgb" | "rgba" if a.len() >= 3 => {
                Some([channel(a[0], 255.0)? / 255.0, channel(a[1], 255.0)? / 255.0, channel(a[2], 255.0)? / 255.0, alpha(3)?])
            }
            "hsl" | "hsla" if a.len() >= 3 => {
                let h = angle(a[0]).map(|r| r.to_degrees() as f32).or_else(|| number(a[0]))?;
                let [r, g, b] = hsl_to_rgb(h, channel(a[1], 100.0)? / 100.0, channel(a[2], 100.0)? / 100.0);
                Some([r, g, b, alpha(3)?])
            }
            "oklch" if a.len() >= 3 => {
                let l = channel(a[0], 1.0)?;
                let c = channel(a[1], 0.4)?;
                let h = angle(a[2]).map(|r| r as f32).or_else(|| number(a[2]).map(f32::to_radians))?;
                let [r, g, b] = ok(l, c * h.cos(), c * h.sin());
                Some([r, g, b, alpha(3)?])
            }
            "oklab" if a.len() >= 3 => {
                let [r, g, b] = ok(channel(a[0], 1.0)?, channel(a[1], 0.4)?, channel(a[2], 0.4)?);
                Some([r, g, b, alpha(3)?])
            }
            _ => None,
        };
    }
    named(&lower).map(|[r, g, b]| [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, if lower == "transparent" { 0.0 } else { 1.0 }])
}

/// As `#rrggbbaa`, the form the drawing nodes take.
pub fn hex(c: Rgba) -> String {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", b(c[0]), b(c[1]), b(c[2]), b(c[3]))
}

fn named(name: &str) -> Option<[u8; 3]> {
    Some(match name {
        "transparent" => [0, 0, 0],
        "aliceblue" => [240, 248, 255], "antiquewhite" => [250, 235, 215], "aqua" => [0, 255, 255],
        "aquamarine" => [127, 255, 212], "azure" => [240, 255, 255], "beige" => [245, 245, 220],
        "bisque" => [255, 228, 196], "black" => [0, 0, 0], "blanchedalmond" => [255, 235, 205],
        "blue" => [0, 0, 255], "blueviolet" => [138, 43, 226], "brown" => [165, 42, 42],
        "burlywood" => [222, 184, 135], "cadetblue" => [95, 158, 160], "chartreuse" => [127, 255, 0],
        "chocolate" => [210, 105, 30], "coral" => [255, 127, 80], "cornflowerblue" => [100, 149, 237],
        "cornsilk" => [255, 248, 220], "crimson" => [220, 20, 60], "cyan" => [0, 255, 255],
        "darkblue" => [0, 0, 139], "darkcyan" => [0, 139, 139], "darkgoldenrod" => [184, 134, 11],
        "darkgray" | "darkgrey" => [169, 169, 169], "darkgreen" => [0, 100, 0], "darkkhaki" => [189, 183, 107],
        "darkmagenta" => [139, 0, 139], "darkolivegreen" => [85, 107, 47], "darkorange" => [255, 140, 0],
        "darkorchid" => [153, 50, 204], "darkred" => [139, 0, 0], "darksalmon" => [233, 150, 122],
        "darkseagreen" => [143, 188, 143], "darkslateblue" => [72, 61, 139],
        "darkslategray" | "darkslategrey" => [47, 79, 79], "darkturquoise" => [0, 206, 209],
        "darkviolet" => [148, 0, 211], "deeppink" => [255, 20, 147], "deepskyblue" => [0, 191, 255],
        "dimgray" | "dimgrey" => [105, 105, 105], "dodgerblue" => [30, 144, 255], "firebrick" => [178, 34, 34],
        "floralwhite" => [255, 250, 240], "forestgreen" => [34, 139, 34], "fuchsia" => [255, 0, 255],
        "gainsboro" => [220, 220, 220], "ghostwhite" => [248, 248, 255], "gold" => [255, 215, 0],
        "goldenrod" => [218, 165, 32], "gray" | "grey" => [128, 128, 128], "green" => [0, 128, 0],
        "greenyellow" => [173, 255, 47], "honeydew" => [240, 255, 240], "hotpink" => [255, 105, 180],
        "indianred" => [205, 92, 92], "indigo" => [75, 0, 130], "ivory" => [255, 255, 240],
        "khaki" => [240, 230, 140], "lavender" => [230, 230, 250], "lavenderblush" => [255, 240, 245],
        "lawngreen" => [124, 252, 0], "lemonchiffon" => [255, 250, 205], "lightblue" => [173, 216, 230],
        "lightcoral" => [240, 128, 128], "lightcyan" => [224, 255, 255], "lightgoldenrodyellow" => [250, 250, 210],
        "lightgray" | "lightgrey" => [211, 211, 211], "lightgreen" => [144, 238, 144], "lightpink" => [255, 182, 193],
        "lightsalmon" => [255, 160, 122], "lightseagreen" => [32, 178, 170], "lightskyblue" => [135, 206, 250],
        "lightslategray" | "lightslategrey" => [119, 136, 153], "lightsteelblue" => [176, 196, 222],
        "lightyellow" => [255, 255, 224], "lime" => [0, 255, 0], "limegreen" => [50, 205, 50],
        "linen" => [250, 240, 230], "magenta" => [255, 0, 255], "maroon" => [128, 0, 0],
        "mediumaquamarine" => [102, 205, 170], "mediumblue" => [0, 0, 205], "mediumorchid" => [186, 85, 211],
        "mediumpurple" => [147, 112, 219], "mediumseagreen" => [60, 179, 113], "mediumslateblue" => [123, 104, 238],
        "mediumspringgreen" => [0, 250, 154], "mediumturquoise" => [72, 209, 204], "mediumvioletred" => [199, 21, 133],
        "midnightblue" => [25, 25, 112], "mintcream" => [245, 255, 250], "mistyrose" => [255, 228, 225],
        "moccasin" => [255, 228, 181], "navajowhite" => [255, 222, 173], "navy" => [0, 0, 128],
        "oldlace" => [253, 245, 230], "olive" => [128, 128, 0], "olivedrab" => [107, 142, 35],
        "orange" => [255, 165, 0], "orangered" => [255, 69, 0], "orchid" => [218, 112, 214],
        "palegoldenrod" => [238, 232, 170], "palegreen" => [152, 251, 152], "paleturquoise" => [175, 238, 238],
        "palevioletred" => [219, 112, 147], "papayawhip" => [255, 239, 213], "peachpuff" => [255, 218, 185],
        "peru" => [205, 133, 63], "pink" => [255, 192, 203], "plum" => [221, 160, 221],
        "powderblue" => [176, 224, 230], "purple" => [128, 0, 128], "rebeccapurple" => [102, 51, 153],
        "red" => [255, 0, 0], "rosybrown" => [188, 143, 143], "royalblue" => [65, 105, 225],
        "saddlebrown" => [139, 69, 19], "salmon" => [250, 128, 114], "sandybrown" => [244, 164, 96],
        "seagreen" => [46, 139, 87], "seashell" => [255, 245, 238], "sienna" => [160, 82, 45],
        "silver" => [192, 192, 192], "skyblue" => [135, 206, 235], "slateblue" => [106, 90, 205],
        "slategray" | "slategrey" => [112, 128, 144], "snow" => [255, 250, 250], "springgreen" => [0, 255, 127],
        "steelblue" => [70, 130, 180], "tan" => [210, 180, 140], "teal" => [0, 128, 128],
        "thistle" => [216, 191, 216], "tomato" => [255, 99, 71], "turquoise" => [64, 224, 208],
        "violet" => [238, 130, 238], "wheat" => [245, 222, 179], "white" => [255, 255, 255],
        "whitesmoke" => [245, 245, 245], "yellow" => [255, 255, 0], "yellowgreen" => [154, 205, 50],
        _ => return None,
    })
}

// ---------------------------------------------------------------- gradients

#[derive(Clone, Debug)]
pub struct Stop {
    pub color: Rgba,
    /// Where along the gradient, if given (for a conic gradient, a share
    /// of the turn as a percentage).
    pub at: Option<Length>,
    /// A transition hint rather than a stop: where between its neighbors
    /// their colors mix half and half. Its color means nothing.
    pub hint: bool,
}

#[derive(Clone, Debug)]
pub enum Direction {
    Angle(f64),
    /// `to right`, `to bottom left`: x and y each -1, 0 or 1.
    To(f64, f64),
}

#[derive(Clone, Debug)]
pub enum RadialSize {
    ClosestSide,
    FarthestSide,
    ClosestCorner,
    FarthestCorner,
    /// A circle's radius.
    Radius(Length),
    /// An ellipse's radii: across (a percentage is of the width) and down
    /// (of the height).
    Radii(Length, Length),
}

#[derive(Clone, Debug)]
pub enum Image {
    /// `space`: the color space stops are mixed in (`in oklab`), if given.
    /// `repeating`: a `repeating-*-gradient`.
    Linear { direction: Direction, stops: Vec<Stop>, space: Option<String>, repeating: bool },
    Radial { circle: bool, size: RadialSize, at: (Length, Length), stops: Vec<Stop>, space: Option<String>, repeating: bool },
    /// `from`: radians clockwise from twelve o'clock.
    Conic { from: f64, at: (Length, Length), stops: Vec<Stop>, space: Option<String>, repeating: bool },
    Url(String),
}

/// A gradient's first part without its `in <space> [hue]`, and the space.
fn interpolation(first: &str) -> (String, Option<String>) {
    let words = split(first, ' ');
    match words.iter().position(|w| *w == "in") {
        Some(i) => {
            let space = words.get(i + 1).map(|s| s.to_string());
            let rest: Vec<&str> = words[..i].iter().chain(words[(i + 2).min(words.len())..].iter().filter(|w| !matches!(**w, "shorter" | "longer" | "increasing" | "decreasing" | "hue"))).copied().collect();
            (rest.join(" "), space)
        }
        None => (first.to_string(), None),
    }
}

/// Color stops and hints. In a conic gradient (`angles`), positions are
/// angles or percentages.
fn stops(parts: &[&str], angles: bool) -> Option<Vec<Stop>> {
    let place = |w: &str| -> Option<Length> {
        if angles {
            if let Some(a) = angle(w).filter(|_| !w.ends_with('%')) {
                return Some(Length::Percent((a / std::f64::consts::TAU * 100.0) as f32));
            }
        }
        length(w).filter(|l| *l != Length::Auto)
    };
    let mut out = Vec::new();
    for p in parts {
        let words = split(p, ' ');
        if let [one] = words.as_slice() {
            if let Some(at) = place(one) {
                // A hint: between two stops only.
                if out.last().is_none_or(|s: &Stop| s.hint) {
                    return None;
                }
                out.push(Stop { color: [0.0; 4], at: Some(at), hint: true });
                continue;
            }
        }
        let c = color(words.first()?)?;
        let at = match words.get(1) {
            Some(w) => Some(place(w)?),
            None => None,
        };
        out.push(Stop { color: c, at, hint: false });
        // `color a b` is two stops.
        if let Some(w) = words.get(2) {
            out.push(Stop { color: c, at: Some(place(w)?), hint: false });
        }
        if words.len() > 3 {
            return None;
        }
    }
    let real = out.iter().filter(|s| !s.hint).count();
    (real >= 2 && !out.last()?.hint).then_some(out)
}

fn position(words: &[&str]) -> (Length, Length) {
    let kw = |w: &str| match w {
        "left" | "top" => Some(Length::Percent(0.0)),
        "center" => Some(Length::Percent(50.0)),
        "right" | "bottom" => Some(Length::Percent(100.0)),
        other => length(other),
    };
    match words {
        [] => (Length::Percent(50.0), Length::Percent(50.0)),
        [one] => match *one {
            "top" | "bottom" => (Length::Percent(50.0), kw(one).unwrap()),
            other => (kw(other).unwrap_or(Length::Percent(50.0)), Length::Percent(50.0)),
        },
        [a, b, ..] => {
            // `top left` means x = left.
            if matches!(*a, "top" | "bottom") || matches!(*b, "left" | "right") {
                (kw(b).unwrap_or(Length::Percent(50.0)), kw(a).unwrap_or(Length::Percent(50.0)))
            } else {
                (kw(a).unwrap_or(Length::Percent(50.0)), kw(b).unwrap_or(Length::Percent(50.0)))
            }
        }
    }
}

/// One background image: a gradient or url().
pub fn image(s: &str) -> Option<Image> {
    let (name, args) = function(s)?;
    let parts = split(args, ',');
    let repeating = name.starts_with("repeating-") || name.starts_with("-webkit-repeating-");
    let name = name.trim_start_matches("-webkit-").trim_start_matches("repeating-");
    match name {
        "url" => Some(Image::Url(args.trim().trim_matches(|c| c == '"' || c == '\'').to_string())),
        "linear-gradient" => {
            let (first_text, space) = interpolation(parts.first()?);
            let mut parts = parts.clone();
            if first_text.is_empty() {
                parts.remove(0);
                parts.insert(0, "to bottom");
            }
            let first = if first_text.is_empty() { "to bottom" } else { first_text.as_str() };
            let (direction, rest) = if let Some(a) = angle(first) {
                (Direction::Angle(a), &parts[1..])
            } else if let Some(to) = first.strip_prefix("to ") {
                let (mut x, mut y) = (0.0, 0.0);
                for w in split(to, ' ') {
                    match w {
                        "left" => x = -1.0,
                        "right" => x = 1.0,
                        "top" => y = -1.0,
                        "bottom" => y = 1.0,
                        _ => return None,
                    }
                }
                (Direction::To(x, y), &parts[1..])
            } else {
                (Direction::Angle(std::f64::consts::PI), &parts[..])
            };
            Some(Image::Linear { direction, stops: stops(rest, false)?, space, repeating })
        }
        "radial-gradient" => {
            let (first_text, space) = interpolation(parts.first()?);
            let mut parts = parts.clone();
            if first_text.is_empty() {
                parts.remove(0);
                parts.insert(0, "ellipse");
            }
            let first = if first_text.is_empty() { "ellipse" } else { first_text.as_str() };
            // The first part is a shape/size/position if it isn't a color stop.
            let is_stop = color(split(first, ' ').first()?).is_some();
            let (mut circle, mut size, mut at) = (false, RadialSize::FarthestCorner, (Length::Percent(50.0), Length::Percent(50.0)));
            let rest = if is_stop {
                &parts[..]
            } else {
                let words = split(first, ' ');
                let at_index = words.iter().position(|w| *w == "at").unwrap_or(words.len());
                let mut shape = None;
                let mut radii = Vec::new();
                for w in &words[..at_index] {
                    match *w {
                        "circle" => shape = Some(true),
                        "ellipse" => shape = Some(false),
                        "closest-side" => size = RadialSize::ClosestSide,
                        "farthest-side" => size = RadialSize::FarthestSide,
                        "closest-corner" => size = RadialSize::ClosestCorner,
                        "farthest-corner" => size = RadialSize::FarthestCorner,
                        other => radii.push(length(other).filter(|l| !matches!(l, Length::Auto))?),
                    }
                }
                circle = shape.unwrap_or(false);
                // One length is a circle's radius, two an ellipse's (each
                // may be a percentage); anything else isn't a gradient.
                match (radii.as_slice(), shape) {
                    ([], _) => {}
                    ([r], None | Some(true)) if !matches!(r, Length::Percent(_)) => {
                        size = RadialSize::Radius(r.clone());
                        circle = true;
                    }
                    ([rx, ry], None | Some(false)) => size = RadialSize::Radii(rx.clone(), ry.clone()),
                    _ => return None,
                }
                if at_index < words.len() {
                    at = position(&words[at_index + 1..]);
                }
                &parts[1..]
            };
            Some(Image::Radial { circle, size, at, stops: stops(rest, false)?, space, repeating })
        }
        "conic-gradient" => {
            let (first_text, space) = interpolation(parts.first()?);
            let words = split(&first_text, ' ');
            let is_stop = words.first().is_some_and(|w| color(w).is_some());
            let (mut from, mut at) = (0.0, (Length::Percent(50.0), Length::Percent(50.0)));
            let rest = if is_stop {
                &parts[..]
            } else {
                let mut i = 0;
                while i < words.len() {
                    match words[i] {
                        "from" => {
                            from = angle(words.get(i + 1)?)?;
                            i += 2;
                        }
                        "at" => {
                            let end = words[i + 1..].iter().position(|w| *w == "from").map_or(words.len(), |p| i + 1 + p);
                            at = position(&words[i + 1..end]);
                            i = end;
                        }
                        _ => return None,
                    }
                }
                &parts[1..]
            };
            Some(Image::Conic { from, at, stops: stops(rest, true)?, space, repeating })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- shadows

#[derive(Clone, Debug, PartialEq)]
pub struct Shadow {
    pub x: Length,
    pub y: Length,
    pub blur: Length,
    pub spread: Length,
    /// None: the element's color.
    pub color: Option<Rgba>,
    pub inset: bool,
}

/// A box-shadow or text-shadow list.
pub fn shadows(s: &str) -> Vec<Shadow> {
    if s.trim() == "none" {
        return Vec::new();
    }
    split(s, ',')
        .into_iter()
        .filter_map(|one| {
            let mut lengths = Vec::new();
            let (mut c, mut inset) = (None, false);
            for w in split(one, ' ') {
                if w == "inset" {
                    inset = true;
                } else if let Some(l) = length(w).filter(|l| *l != Length::Auto) {
                    lengths.push(l);
                } else {
                    c = Some(color(w)?);
                }
            }
            if lengths.len() < 2 {
                return None;
            }
            let at = |i: usize| lengths.get(i).cloned().unwrap_or(Length::Px(0.0));
            Some(Shadow { x: at(0), y: at(1), blur: at(2), spread: at(3), color: c, inset })
        })
        .collect()
}

// ---------------------------------------------------------------- transforms

#[derive(Clone, Debug)]
pub enum Transform {
    /// x, y (percentages of the box) and z (a length).
    Translate(Length, Length, Length),
    Scale(f64, f64, f64),
    /// About the axis (x, y, z), by the angle.
    Rotate(f64, f64, f64, f64),
    Skew(f64, f64),
    Matrix([f64; 6]),
    /// matrix3d()'s sixteen numbers, a column at a time.
    Matrix3d([f64; 16]),
    /// perspective(d); None for `none`.
    Perspective(Option<Length>),
}

/// A 4×4 matrix acting on column vectors: `m[row][column]`.
pub type M4 = [[f64; 4]; 4];

pub const IDENTITY4: M4 = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]];

pub fn mul4(a: &M4, b: &M4) -> M4 {
    let mut m = [[0.0; 4]; 4];
    for (r, row) in m.iter_mut().enumerate() {
        for (c, v) in row.iter_mut().enumerate() {
            *v = (0..4).map(|k| a[r][k] * b[k][c]).sum();
        }
    }
    m
}

/// Whether `m` only moves across the page (Chromium's
/// IsIdentityOr2dTranslation).
pub fn is_translation4(m: &M4) -> bool {
    (0..4).all(|r| (0..4).all(|c| (r < 2 && c == 3) || m[r][c] == IDENTITY4[r][c]))
}

pub fn translate4(x: f64, y: f64, z: f64) -> M4 {
    let mut m = IDENTITY4;
    (m[0][3], m[1][3], m[2][3]) = (x, y, z);
    m
}

/// A turn of `a` radians about the axis (x, y, z): clockwise on the page
/// for the z axis, as CSS has it. No axis is no turn.
pub fn rotate4(x: f64, y: f64, z: f64, a: f64) -> M4 {
    let len = (x * x + y * y + z * z).sqrt();
    if len < 1e-12 {
        return IDENTITY4;
    }
    let (x, y, z) = (x / len, y / len, z / len);
    let (s, c) = a.sin_cos();
    let t = 1.0 - c;
    [
        [t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0.0],
        [t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0.0],
        [t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0.0],
        [0.0, 0.0, 0.0, 1.0],
    ]
}

/// The matrix as the page sees it, for a flat element: what lands on the
/// z = 0 plane. None if it puts the page in perspective (points further
/// away get smaller), which isn't an affine map.
pub fn project(m: &M4) -> Option<Affine> {
    let w = m[3][3];
    if m[3][0].abs() > 1e-9 || m[3][1].abs() > 1e-9 || w.abs() < 1e-12 {
        return None;
    }
    Some(Affine::new([m[0][0] / w, m[1][0] / w, m[0][1] / w, m[1][1] / w, m[0][3] / w, m[1][3] / w]))
}

/// Whether the element's back faces the viewer (rotateY(180deg) does,
/// scaleX(-1) doesn't), as Chromium works it out: the sign of the z
/// normal's cofactor against the determinant. A flat matrix faces front.
pub fn faces_back(m: &M4) -> bool {
    let det3 = |a: [[f64; 3]; 3]| a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0]) + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
    let minor = |r: usize, c: usize| {
        let mut a = [[0.0; 3]; 3];
        for (i, rr) in (0..4).filter(|x| *x != r).enumerate() {
            for (j, cc) in (0..4).filter(|x| *x != c).enumerate() {
                a[i][j] = m[rr][cc];
            }
        }
        det3(a)
    };
    let det: f64 = (0..4).map(|c| if c % 2 == 0 { 1.0 } else { -1.0 } * m[0][c] * minor(0, c)).sum();
    det.abs() > 1e-12 && minor(2, 2) * det < -1e-9
}

/// A transform list. None for what ngm can't read.
pub fn transforms(s: &str) -> Option<Vec<Transform>> {
    if s.trim() == "none" {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    // `rotate(1deg)scale(2)` is two functions too.
    let spaced = s.replace(')', ") ");
    for f in split(&spaced, ' ') {
        let (name, args) = function(f)?;
        let name = name.to_ascii_lowercase();
        let a: Vec<&str> = split(args, ',').into_iter().flat_map(|p| split(p, ' ')).collect();
        let n = |i: usize| a.get(i).and_then(|v| v.parse::<f64>().ok());
        // Scales take percentages too.
        let k = |i: usize| a.get(i).and_then(|v| v.strip_suffix('%').map_or_else(|| v.parse::<f64>().ok(), |p| p.parse::<f64>().ok().map(|p| p / 100.0)));
        let l = |i: usize| a.get(i).and_then(|v| length(v));
        let ang = |i: usize| a.get(i).and_then(|v| angle(v));
        let zero = || Length::Px(0.0);
        let count = |want: usize| (a.len() == want).then_some(());
        out.push(match name.as_str() {
            "translate" => Transform::Translate(l(0)?, if a.len() > 1 { l(1)? } else { zero() }, zero()),
            "translate3d" => {
                count(3)?;
                Transform::Translate(l(0)?, l(1)?, l(2)?)
            }
            "translatex" => Transform::Translate(l(0)?, zero(), zero()),
            "translatey" => Transform::Translate(zero(), l(0)?, zero()),
            "translatez" => Transform::Translate(zero(), zero(), l(0)?),
            "scale" => {
                let x = k(0)?;
                Transform::Scale(x, if a.len() > 1 { k(1)? } else { x }, 1.0)
            }
            "scale3d" => {
                count(3)?;
                Transform::Scale(k(0)?, k(1)?, k(2)?)
            }
            "scalex" => Transform::Scale(k(0)?, 1.0, 1.0),
            "scaley" => Transform::Scale(1.0, k(0)?, 1.0),
            "scalez" => Transform::Scale(1.0, 1.0, k(0)?),
            "rotate" | "rotatez" => Transform::Rotate(0.0, 0.0, 1.0, ang(0)?),
            "rotatex" => Transform::Rotate(1.0, 0.0, 0.0, ang(0)?),
            "rotatey" => Transform::Rotate(0.0, 1.0, 0.0, ang(0)?),
            "rotate3d" => {
                count(4)?;
                Transform::Rotate(n(0)?, n(1)?, n(2)?, ang(3)?)
            }
            "skew" => Transform::Skew(ang(0)?, if a.len() > 1 { ang(1)? } else { 0.0 }),
            "skewx" => Transform::Skew(ang(0)?, 0.0),
            "skewy" => Transform::Skew(0.0, ang(0)?),
            "matrix" => {
                count(6)?;
                Transform::Matrix([n(0)?, n(1)?, n(2)?, n(3)?, n(4)?, n(5)?])
            }
            "matrix3d" => {
                count(16)?;
                let mut v = [0.0; 16];
                for (i, x) in v.iter_mut().enumerate() {
                    *x = n(i)?;
                }
                Transform::Matrix3d(v)
            }
            "perspective" if a.first() == Some(&"none") => Transform::Perspective(None),
            "perspective" => Transform::Perspective(Some(l(0)?)),
            _ => return None,
        });
    }
    Some(out)
}

/// The list as one matrix, for a box `w` by `h` (percent translations are
/// of the box itself).
pub fn matrix4(list: &[Transform], u: &Units, w: f32, h: f32) -> M4 {
    let mut m = IDENTITY4;
    for t in list {
        let next = match t {
            Transform::Translate(x, y, z) => translate4(x.px(u, w).unwrap_or(0.0) as f64, y.px(u, h).unwrap_or(0.0) as f64, z.px(u, 0.0).unwrap_or(0.0) as f64),
            Transform::Scale(x, y, z) => [[*x, 0.0, 0.0, 0.0], [0.0, *y, 0.0, 0.0], [0.0, 0.0, *z, 0.0], [0.0, 0.0, 0.0, 1.0]],
            Transform::Rotate(x, y, z, a) => rotate4(*x, *y, *z, *a),
            Transform::Skew(x, y) => [[1.0, x.tan(), 0.0, 0.0], [y.tan(), 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
            Transform::Matrix([a, b, c, d, e, f]) => [[*a, *c, 0.0, *e], [*b, *d, 0.0, *f], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]],
            Transform::Matrix3d(v) => {
                let mut m = [[0.0; 4]; 4];
                for (c, col) in v.chunks(4).enumerate() {
                    for (r, x) in col.iter().enumerate() {
                        m[r][c] = *x;
                    }
                }
                m
            }
            Transform::Perspective(d) => match d.as_ref().and_then(|d| d.px(u, 0.0)) {
                // Closer than a pixel is a pixel away.
                Some(d) => {
                    let mut m = IDENTITY4;
                    m[3][2] = -1.0 / (d as f64).max(1.0);
                    m
                }
                None => IDENTITY4,
            },
        };
        m = mul4(&m, &next);
    }
    m
}

// ---------------------------------------------------------------- filters

#[derive(Clone, Debug)]
pub enum Filter {
    Blur(Length),
    DropShadow(Shadow),
    /// A filter ngm doesn't draw yet, by name.
    Unsupported(String),
}

pub fn filters(s: &str) -> Vec<Filter> {
    if s.trim() == "none" {
        return Vec::new();
    }
    split(s, ' ')
        .into_iter()
        .map(|f| match function(f) {
            Some(("blur", a)) => length(a).map_or(Filter::Unsupported(f.to_string()), Filter::Blur),
            Some(("drop-shadow", a)) => shadows(a).into_iter().next().map_or(Filter::Unsupported(f.to_string()), Filter::DropShadow),
            Some((name, _)) => Filter::Unsupported(name.to_string()),
            None => Filter::Unsupported(f.to_string()),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Rgba, b: Rgba) -> bool {
        a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01)
    }

    #[test]
    fn colors() {
        assert!(close(color("#0f8").unwrap(), [0.0, 1.0, 0.533, 1.0]));
        assert!(close(color("rgba(255, 0, 0, 0.5)").unwrap(), [1.0, 0.0, 0.0, 0.5]));
        assert!(close(color("rgb(255 0 0 / 50%)").unwrap(), [1.0, 0.0, 0.0, 0.5]));
        assert!(close(color("hsl(120, 100%, 50%)").unwrap(), [0.0, 1.0, 0.0, 1.0]));
        assert!(close(color("RebeccaPurple").unwrap(), [0.4, 0.2, 0.6, 1.0]));
        assert!(close(color("transparent").unwrap(), [0.0, 0.0, 0.0, 0.0]));
        // Tailwind v4's blue-500.
        assert!(close(color("oklch(62.3% 0.214 259.815)").unwrap(), [0.169, 0.498, 1.0, 1.0]), "{:?}", color("oklch(62.3% 0.214 259.815)"));
        assert_eq!(color("nonsense"), None);
    }

    #[test]
    fn length_units() {
        let u = Units { font_size: 20.0, root_font_size: 16.0, viewport: (1000.0, 500.0) };
        let px = |v: &str| length(v).and_then(|l| l.px(&u, 200.0));
        assert_eq!(px("10vmin"), Some(50.0));
        assert_eq!(px("10vmax"), Some(100.0));
        assert_eq!(px("10dvh"), Some(50.0));
        assert_eq!(px("10svw"), Some(100.0));
        assert_eq!(px("1in"), Some(96.0));
        assert_eq!(px("2pc"), Some(32.0));
        assert_eq!(px("2.54cm"), Some(96.0));
        assert_eq!(px("25.4MM"), Some(96.0));
        assert_eq!(px("-1in"), Some(-96.0));
        assert_eq!(px("1e1px"), Some(10.0));
        assert_eq!(px("10"), Some(10.0));
        assert_eq!(px("10furlongs"), None);
        assert_eq!(px("in"), None);
        assert_eq!(px("calc(10vmin + 1in)"), Some(146.0));
    }

    #[test]
    fn math() {
        let u = Units { font_size: 20.0, root_font_size: 16.0, viewport: (1000.0, 500.0) };
        let l = length("calc(100% - 2rem)").unwrap();
        assert_eq!(l.px(&u, 200.0), Some(168.0));
        assert_eq!(l.split(&u), Some((-32.0, 100.0)));
        // Not a line: worked out where the basis is known.
        let l = length("min(100%, 600px)").unwrap();
        assert_eq!(l.split(&u), None);
        assert_eq!((l.px(&u, 400.0), l.px(&u, 1000.0)), (Some(400.0), Some(600.0)));
        assert_eq!(length("calc(infinity * 1px)").unwrap().px(&u, 0.0), Some(1e7));
        assert_eq!(length("clamp(1rem, 5vw, 40px)").unwrap().px(&u, 0.0), Some(40.0));
        assert_eq!(length("max(10px, 2em)").unwrap().px(&u, 0.0), Some(40.0));
        assert_eq!(number("calc(1.25 / 0.875)").map(|v| (v * 1000.0).round()), Some(1429.0));
        assert_eq!(angle("calc(45deg * 2)").map(|a| a.to_degrees().round()), Some(90.0));
    }

    #[test]
    fn mixing() {
        let c = color("color-mix(in oklab, #ff0000 50%, transparent)").unwrap();
        assert!((c[0] - 1.0).abs() < 0.01 && c[1] < 0.01 && (c[3] - 0.5).abs() < 1e-3, "{c:?}");
        let c = color("color-mix(in srgb, white, black)").unwrap();
        assert!((c[0] - 0.5).abs() < 1e-3);
        let Some(Image::Linear { space, .. }) = image("linear-gradient(to right in oklab, red, blue)") else { panic!() };
        assert_eq!(space.as_deref(), Some("oklab"));
        let Some(Image::Linear { direction: Direction::To(x, y), space, .. }) = image("linear-gradient(in oklch, red, blue)") else { panic!() };
        assert_eq!((x, y, space.as_deref()), (0.0, 1.0, Some("oklch")));
    }

    #[test]
    fn values() {
        assert_eq!(length("12px"), Some(Length::Px(12.0)));
        assert_eq!(length("1.5em"), Some(Length::Em(1.5)));
        assert_eq!(split("0 12px 30px rgba(0, 0, 0, 0.6)", ' ').len(), 4);
        let s = shadows("0 12px 30px #000a, inset 1px 1px red");
        assert_eq!(s.len(), 2);
        assert!(s[1].inset);
        let Some(Image::Linear { direction: Direction::To(x, y), stops, .. }) = image("linear-gradient(to bottom right, #0b1023, #140a2a)") else { panic!() };
        assert_eq!((x, y, stops.len()), (1.0, 1.0, 2));
        let t = transforms("translate(-50%, 10px) scale(1.2) rotate(90deg)").unwrap();
        assert_eq!(t.len(), 3);
        assert!(transforms("rotate(1turn) wobble(2)").is_none());
        let Some(Image::Radial { circle, size: RadialSize::ClosestSide, .. }) = image("radial-gradient(circle closest-side, #1d4ed855, transparent)") else { panic!() };
        assert!(circle);
        // Two radii are an ellipse's, the second of the height; one is a circle's.
        let Some(Image::Radial { circle: false, size: RadialSize::Radii(Length::Percent(rx), Length::Percent(ry)), at, .. }) =
            image("radial-gradient(ellipse 70% 75% at 50% 46%, #141c48 0%, #0a0e2a 42%, #04050f 100%)")
        else {
            panic!()
        };
        assert_eq!((rx, ry, at), (70.0, 75.0, (Length::Percent(50.0), Length::Percent(46.0))));
        assert!(matches!(image("radial-gradient(300px 20% at center, red, blue)"), Some(Image::Radial { circle: false, size: RadialSize::Radii(Length::Px(_), Length::Percent(_)), .. })));
        assert!(matches!(image("radial-gradient(120px at 10px 10px, red, blue)"), Some(Image::Radial { circle: true, size: RadialSize::Radius(Length::Px(_)), .. })));
        assert!(matches!(image("radial-gradient(circle 120px, red, blue)"), Some(Image::Radial { circle: true, size: RadialSize::Radius(_), .. })));
        assert!(matches!(image("radial-gradient(ellipse at top, red, blue)"), Some(Image::Radial { circle: false, size: RadialSize::FarthestCorner, .. })));
        // What Chromium drops: a circle of two radii or a percentage, an ellipse of one.
        assert!(image("radial-gradient(circle 10px 20px, red, blue)").is_none());
        assert!(image("radial-gradient(circle 50%, red, blue)").is_none());
        assert!(image("radial-gradient(ellipse 10px, red, blue)").is_none());
        assert!(image("radial-gradient(50%, red, blue)").is_none());
    }

    #[test]
    fn transforms_compose_in_three_dimensions() {
        // Chromium's computed matrix3d() for each, column by column.
        let u = Units { font_size: 16.0, root_font_size: 16.0, viewport: (100.0, 100.0) };
        let cases: &[(&str, [f64; 16])] = &[
            ("rotateY(60deg) rotateX(60deg)", [0.5, 0.0, -0.866025, 0.0, 0.75, 0.5, 0.433013, 0.0, 0.433013, -0.866025, 0.25, 0.0, 0.0, 0.0, 0.0, 1.0]),
            ("rotate3d(1, 1, 0, 45deg)", [0.853553, 0.146447, -0.5, 0.0, 0.146447, 0.853553, 0.5, 0.0, 0.5, -0.5, 0.707107, 0.0, 0.0, 0.0, 0.0, 1.0]),
            ("translate3d(10px, 20%, 30px) rotateX(30deg)", [1.0, 0.0, 0.0, 0.0, 0.0, 0.866025, 0.5, 0.0, 0.0, -0.5, 0.866025, 0.0, 10.0, 20.0, 30.0, 1.0]),
            ("skew(10deg, 20deg) scale(150%, 0.5)", [1.5, 0.545955, 0.0, 0.0, 0.0881635, 0.5, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]),
            ("perspective(500px) rotateY(30deg)", [0.866025, 0.0, -0.5, 0.001, 0.0, 1.0, 0.0, 0.0, 0.5, 0.0, 0.866025, -0.00173205, 0.0, 0.0, 0.0, 1.0]),
            ("rotate(30deg) translate(10px, 0)", [0.866025, 0.5, 0.0, 0.0, -0.5, 0.866025, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 8.66025, 5.0, 0.0, 1.0]),
            ("rotateZ(90deg) rotateY(45deg) translateZ(40px)", [0.0, 0.707107, -0.707107, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.707107, 0.707107, 0.0, 0.0, 28.2843, 28.2843, 1.0]),
        ];
        for (list, want) in cases {
            let m = matrix4(&transforms(list).unwrap(), &u, 100.0, 100.0);
            for (i, w) in want.iter().enumerate() {
                assert!((m[i % 4][i / 4] - w).abs() < 1e-4, "{list}: [{}][{}] is {}, Chromium {w}", i % 4, i / 4, m[i % 4][i / 4]);
            }
        }
        // Flattened, the two rotations shear: not the product of two scales.
        let flat = project(&matrix4(&transforms("rotateY(60deg) rotateX(60deg)").unwrap(), &u, 0.0, 0.0)).unwrap().as_coeffs();
        assert!((flat[2] - 0.75).abs() < 1e-6, "{flat:?}");
        assert!(project(&matrix4(&transforms("perspective(500px) rotateY(30deg)").unwrap(), &u, 0.0, 0.0)).is_none());
        // A perspective with nothing turned toward it changes nothing.
        assert!(project(&matrix4(&transforms("perspective(500px) rotate(30deg)").unwrap(), &u, 0.0, 0.0)).is_some());
        // Its back shows when turned half round, not when mirrored.
        let back = |l: &str| faces_back(&matrix4(&transforms(l).unwrap(), &u, 0.0, 0.0));
        assert!(back("rotateY(180deg)") && back("rotateX(120deg)") && back("rotateY(170deg) scaleX(1)"));
        assert!(!back("scaleX(-1)") && !back("rotateY(60deg)") && !back("rotateY(90deg)") && !back("none"));
    }

    #[test]
    fn more_gradients() {
        let Some(Image::Linear { repeating: true, stops, .. }) = image("repeating-linear-gradient(45deg, red 0 10px, blue 10px 20px)") else { panic!() };
        assert_eq!(stops.len(), 4);
        let Some(Image::Conic { from, stops, .. }) = image("conic-gradient(from 90deg at 25% 50%, red, blue 0.5turn, green 75%)") else { panic!() };
        assert!((from - std::f64::consts::FRAC_PI_2).abs() < 1e-9);
        assert!(matches!(stops[1].at, Some(Length::Percent(p)) if (p - 50.0).abs() < 1e-3));
        assert!(matches!(stops[2].at, Some(Length::Percent(p)) if (p - 75.0).abs() < 1e-3));
        let Some(Image::Linear { stops, .. }) = image("linear-gradient(red, 30%, blue)") else { panic!() };
        assert!(stops[1].hint && !stops[0].hint && !stops[2].hint);
        // A hint must sit between two stops, and a gradient needs two.
        assert!(image("linear-gradient(red, 30%)").is_none());
        assert!(image("linear-gradient(red)").is_none());
        assert!(image("cross-fade(url(a.png), url(b.png))").is_none());
    }
}
