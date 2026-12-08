//! CSS values: lengths, colors, gradients, shadows, transforms, filters.
//! Only the parsing; what they mean for a box is in `style` and `paint`.

use vello::kurbo::Affine;

/// A color as straight-alpha sRGB, each channel 0 to 1.
pub type Rgba = [f32; 4];

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Length {
    Px(f32),
    Percent(f32),
    Em(f32),
    Rem(f32),
    Vw(f32),
    Vh(f32),
    Auto,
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
    pub fn px(self, u: &Units, basis: f32) -> Option<f32> {
        Some(match self {
            Length::Px(v) => v,
            Length::Percent(p) => p / 100.0 * basis,
            Length::Em(v) => v * u.font_size,
            Length::Rem(v) => v * u.root_font_size,
            Length::Vw(v) => v / 100.0 * u.viewport.0,
            Length::Vh(v) => v / 100.0 * u.viewport.1,
            Length::Auto => return None,
        })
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

fn number(s: &str) -> Option<f32> {
    s.trim().parse::<f32>().ok().filter(|v| v.is_finite())
}

pub fn length(s: &str) -> Option<Length> {
    let s = s.trim();
    if s == "auto" {
        return Some(Length::Auto);
    }
    if let Some(v) = s.strip_suffix("px") {
        return number(v).map(Length::Px);
    }
    if let Some(v) = s.strip_suffix('%') {
        return number(v).map(Length::Percent);
    }
    if let Some(v) = s.strip_suffix("rem") {
        return number(v).map(Length::Rem);
    }
    if let Some(v) = s.strip_suffix("em") {
        return number(v).map(Length::Em);
    }
    if let Some(v) = s.strip_suffix("vw") {
        return number(v).map(Length::Vw);
    }
    if let Some(v) = s.strip_suffix("vh") {
        return number(v).map(Length::Vh);
    }
    if let Some(v) = s.strip_suffix("pt") {
        return number(v).map(|v| Length::Px(v * 4.0 / 3.0));
    }
    number(s).filter(|v| *v == 0.0 || !s.is_empty()).map(Length::Px)
}

/// An angle in radians: deg, rad, turn, grad (a bare 0 too).
pub fn angle(s: &str) -> Option<f64> {
    let s = s.trim();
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

fn oklab_to_rgb(l: f32, a: f32, b: f32) -> [f32; 3] {
    let l_ = l + 0.396_337_78 * a + 0.215_803_76 * b;
    let m_ = l - 0.105_561_346 * a - 0.063_854_17 * b;
    let s_ = l - 0.089_484_18 * a - 1.291_485_5 * b;
    let (l3, m3, s3) = (l_ * l_ * l_, m_ * m_ * m_, s_ * s_ * s_);
    let r = 4.076_741_7 * l3 - 3.307_711_6 * m3 + 0.230_969_94 * s3;
    let g = -1.268_438 * l3 + 2.609_757_4 * m3 - 0.341_319_38 * s3;
    let bl = -0.004_196_086_3 * l3 - 0.703_418_6 * m3 + 1.707_614_7 * s3;
    [linear_to_srgb(r).clamp(0.0, 1.0), linear_to_srgb(g).clamp(0.0, 1.0), linear_to_srgb(bl).clamp(0.0, 1.0)]
}

/// Function arguments: comma or space separated, alpha after `/` or as the
/// fourth.
fn color_args(args: &str) -> Vec<&str> {
    args.split(|c: char| c == ',' || c == '/' || c.is_whitespace()).filter(|p| !p.is_empty()).collect()
}

/// A CSS color: hex, rgb(), rgba(), hsl(), hsla(), oklch(), oklab(), a
/// name, or transparent. `currentcolor` is the caller's to resolve.
pub fn color(s: &str) -> Option<Rgba> {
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
                let [r, g, b] = oklab_to_rgb(l, c * h.cos(), c * h.sin());
                Some([r, g, b, alpha(3)?])
            }
            "oklab" if a.len() >= 3 => {
                let [r, g, b] = oklab_to_rgb(channel(a[0], 1.0)?, channel(a[1], 0.4)?, channel(a[2], 0.4)?);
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
    /// Where along the gradient, if given.
    pub at: Option<Length>,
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
    Radius(Length),
}

#[derive(Clone, Debug)]
pub enum Image {
    Linear { direction: Direction, stops: Vec<Stop> },
    Radial { circle: bool, size: RadialSize, at: (Length, Length), stops: Vec<Stop> },
    Url(String),
}

fn stops(parts: &[&str]) -> Option<Vec<Stop>> {
    let mut out = Vec::new();
    for p in parts {
        let words = split(p, ' ');
        let c = color(words.first()?)?;
        out.push(Stop { color: c, at: words.get(1).and_then(|w| length(w)) });
        // `color a b` is two stops.
        if let Some(b) = words.get(2).and_then(|w| length(w)) {
            out.push(Stop { color: c, at: Some(b) });
        }
    }
    (out.len() >= 2).then_some(out)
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
    match name {
        "url" => Some(Image::Url(args.trim().trim_matches(|c| c == '"' || c == '\'').to_string())),
        "linear-gradient" => {
            let first = *parts.first()?;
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
            Some(Image::Linear { direction, stops: stops(rest)? })
        }
        "radial-gradient" => {
            let first = *parts.first()?;
            // The first part is a shape/size/position if it isn't a color stop.
            let is_stop = color(split(first, ' ').first()?).is_some();
            let (mut circle, mut size, mut at) = (false, RadialSize::FarthestCorner, (Length::Percent(50.0), Length::Percent(50.0)));
            let rest = if is_stop {
                &parts[..]
            } else {
                let words = split(first, ' ');
                let at_index = words.iter().position(|w| *w == "at").unwrap_or(words.len());
                for w in &words[..at_index] {
                    match *w {
                        "circle" => circle = true,
                        "ellipse" => circle = false,
                        "closest-side" => size = RadialSize::ClosestSide,
                        "farthest-side" => size = RadialSize::FarthestSide,
                        "closest-corner" => size = RadialSize::ClosestCorner,
                        "farthest-corner" => size = RadialSize::FarthestCorner,
                        other => {
                            if let Some(l) = length(other) {
                                size = RadialSize::Radius(l);
                                circle = true;
                            }
                        }
                    }
                }
                if at_index < words.len() {
                    at = position(&words[at_index + 1..]);
                }
                &parts[1..]
            };
            Some(Image::Radial { circle, size, at, stops: stops(rest)? })
        }
        _ => None,
    }
}

// ---------------------------------------------------------------- shadows

#[derive(Clone, Debug)]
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
            let at = |i: usize| lengths.get(i).copied().unwrap_or(Length::Px(0.0));
            Some(Shadow { x: at(0), y: at(1), blur: at(2), spread: at(3), color: c, inset })
        })
        .collect()
}

// ---------------------------------------------------------------- transforms

#[derive(Clone, Debug)]
pub enum Transform {
    Translate(Length, Length),
    Scale(f64, f64),
    Rotate(f64),
    Skew(f64, f64),
    Matrix([f64; 6]),
}

/// A transform list; 3D functions are flattened (rotateX/Y become a scale
/// along the other axis), perspective is dropped.
pub fn transforms(s: &str) -> Option<Vec<Transform>> {
    if s.trim() == "none" {
        return Some(Vec::new());
    }
    let mut out = Vec::new();
    for f in split(s, ' ') {
        let (name, args) = function(f)?;
        let a: Vec<&str> = split(args, ',').into_iter().flat_map(|p| split(p, ' ')).collect();
        let n = |i: usize| a.get(i).and_then(|v| v.parse::<f64>().ok());
        let l = |i: usize| a.get(i).and_then(|v| length(v));
        let ang = |i: usize| a.get(i).and_then(|v| angle(v));
        let zero = Length::Px(0.0);
        out.push(match name {
            "translate" => Transform::Translate(l(0)?, l(1).unwrap_or(zero)),
            "translate3d" => Transform::Translate(l(0)?, l(1).unwrap_or(zero)),
            "translateX" => Transform::Translate(l(0)?, zero),
            "translateY" => Transform::Translate(zero, l(0)?),
            "translateZ" => continue,
            "scale" => {
                let x = n(0)?;
                Transform::Scale(x, n(1).unwrap_or(x))
            }
            "scale3d" => Transform::Scale(n(0)?, n(1)?),
            "scaleX" => Transform::Scale(n(0)?, 1.0),
            "scaleY" => Transform::Scale(1.0, n(0)?),
            "scaleZ" => continue,
            "rotate" | "rotateZ" => Transform::Rotate(ang(0)?),
            "rotateX" => Transform::Scale(1.0, ang(0)?.cos()),
            "rotateY" => Transform::Scale(ang(0)?.cos(), 1.0),
            "skew" => Transform::Skew(ang(0)?, ang(1).unwrap_or(0.0)),
            "skewX" => Transform::Skew(ang(0)?, 0.0),
            "skewY" => Transform::Skew(0.0, ang(0)?),
            "matrix" => Transform::Matrix([n(0)?, n(1)?, n(2)?, n(3)?, n(4)?, n(5)?]),
            "perspective" => continue,
            _ => return None,
        });
    }
    Some(out)
}

/// The list as one matrix, for a box `w` by `h` (percent translations are
/// of the box itself).
pub fn matrix(list: &[Transform], u: &Units, w: f32, h: f32) -> Affine {
    let mut m = Affine::IDENTITY;
    for t in list {
        m *= match *t {
            Transform::Translate(x, y) => Affine::translate((x.px(u, w).unwrap_or(0.0) as f64, y.px(u, h).unwrap_or(0.0) as f64)),
            Transform::Scale(x, y) => Affine::scale_non_uniform(x, y),
            Transform::Rotate(a) => Affine::rotate(a),
            Transform::Skew(x, y) => Affine::skew(x.tan(), y.tan()),
            Transform::Matrix(v) => Affine::new(v),
        };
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
    fn values() {
        assert_eq!(length("12px"), Some(Length::Px(12.0)));
        assert_eq!(length("1.5em"), Some(Length::Em(1.5)));
        assert_eq!(split("0 12px 30px rgba(0, 0, 0, 0.6)", ' ').len(), 4);
        let s = shadows("0 12px 30px #000a, inset 1px 1px red");
        assert_eq!(s.len(), 2);
        assert!(s[1].inset);
        let Some(Image::Linear { direction: Direction::To(x, y), stops }) = image("linear-gradient(to bottom right, #0b1023, #140a2a)") else { panic!() };
        assert_eq!((x, y, stops.len()), (1.0, 1.0, 2));
        let t = transforms("translate(-50%, 10px) scale(1.2) rotate(90deg)").unwrap();
        assert_eq!(t.len(), 3);
        let Some(Image::Radial { circle, size: RadialSize::ClosestSide, .. }) = image("radial-gradient(circle closest-side, #1d4ed855, transparent)") else { panic!() };
        assert!(circle);
    }
}
