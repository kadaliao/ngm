//! Color filters folded into steps on their group.
//!
//! Chromium draws an element with a filter into a layer of its own (8-bit,
//! premultiplied), filters the layer, and puts the result down. A group
//! with only color filters is drawn that way here too, as a Vello layer
//! that carries them (`Scene::push_raster_layer`, `Group::colors`), each
//! applied to what the one before made and clamped, as Skia does:
//! no cell and no effects pass, and the same two roundings as Chromium's,
//! the layer's and the filtered layer's. Folded into the colors drawn
//! instead, a filter over a gradient came out with Chromium's dither
//! rounded once, a level off on half the pixels.
//!
//! That is in display values, which Vello mixes. A group whose effects
//! work in linear light (an SVG filter's) isn't folded: the effects pass
//! does those. Nor is a canvas or a group in perspective, drawn flat into
//! a cell: those can't have effects of their own yet.
//!
//! Unless the render is exact (`--exact`), color matrices go further:
//! into the colors drawn (`recolor`), with no layer. A matrix is affine,
//! and drawing one thing over another mixes their colors with weights
//! that add up to one, so a matrix on the finished group is the matrix on
//! every color drawn in it: fills, strokes, gradient stops, text, shadow
//! tints. Not pictures, whose pixels aren't in the list, nor what blends
//! (a multiply of two filtered colors isn't the filtered multiply). Where
//! a matrix takes a color out of range, Chromium clamps the mix and this
//! the color: a gradient gets stops where its channels leave the range,
//! which makes it the same (`brightness(1.3)` on a blue gradient was 32
//! levels off where it went past white until December 2026), and other
//! colors keep their layer unless they go only a little out of it
//! (`fits`). Then a filtered gradient's dither is rounded once where
//! Chromium rounds twice. A layer over the whole frame cost more GPU time
//! than everything else in it: Cards took two and a half times as long.

use crate::display::{self, ColorStep, Effect, Node, Paint, Style};

/// `b` after `a`, as 3x4 matrices (rows r, g, b of [r, g, b, offset]).
pub fn compose(a: [f64; 12], b: [f64; 12]) -> [f64; 12] {
    let mut out = [0.0; 12];
    for row in 0..3 {
        for col in 0..4 {
            let mut v = if col == 3 { b[row * 4 + 3] } else { 0.0 };
            for k in 0..3 {
                v += b[row * 4 + k] * a[k * 4 + col];
            }
            out[row * 4 + col] = v;
        }
    }
    out
}

/// Tables of a channel each (an SVG feComponentTransfer's) go through
/// the effects pass: a layer's steps have one table for the three.
fn foldable(g: &display::Group) -> bool {
    !g.effects.is_empty()
        && !g.linear
        && !g.flat()
        && g.effects.iter().all(|e| matches!(e, Effect::Color { .. } | Effect::Table { red: None, green: None, blue: None, .. }))
}

/// Whether a matrix keeps every color in range, so that clamping after it
/// changes nothing and what follows can be composed with it.
fn keeps_range(m: &[f64; 13]) -> bool {
    (0..3).all(|r| {
        let row = &m[r * 4..r * 4 + 4];
        let (lo, hi) = row[..3].iter().fold((row[3], row[3]), |(lo, hi), &v| (lo + v.min(0.0), hi + v.max(0.0)));
        lo >= -1e-9 && hi <= 1.0 + 1e-9
    }) && m[12] <= 1.0
}

fn any_foldable(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Group(g) => foldable(g) || any_foldable(&g.children),
        _ => false,
    })
}

/// The frame with its groups' color filters folded, or None if it has
/// none. Unless `exact`, into the colors drawn where they can be.
pub fn fold(nodes: &mut [Node], exact: bool) {
    if any_foldable(nodes) {
        for n in nodes {
            fold_node(n, exact);
        }
    }
}

fn fold_node(n: &mut Node, exact: bool) {
    let Node::Group(g) = n else { return };
    for n in &mut g.children {
        fold_node(n, exact);
    }
    if foldable(g) {
        // Chromium (Skia) clamps after each color filter: a step each,
        // but for matrices after one that keeps colors in range, and
        // tables after tables, which compose exactly.
        let mut steps: Vec<ColorStep> = Vec::new();
        for e in g.effects.drain(..) {
            match e {
                Effect::Color { matrix, opacity } => match steps.last_mut() {
                    Some(ColorStep::Matrix(m)) if keeps_range(m) => {
                        let mut first = [0.0; 12];
                        first.copy_from_slice(&m[..12]);
                        m[..12].copy_from_slice(&compose(first, matrix));
                        m[12] *= opacity;
                    }
                    _ => {
                        let mut m = [0.0; 13];
                        m[..12].copy_from_slice(&matrix);
                        m[12] = opacity;
                        steps.push(ColorStep::Matrix(m));
                    }
                },
                Effect::Table { rgb, alpha, .. } => {
                    let (rgb, alpha) = (rgb.map(|t| t.bytes()), alpha.map(|t| t.bytes()));
                    match steps.last_mut() {
                        Some(ColorStep::Table { rgb: r0, alpha: a0 }) => {
                            let then = |first: &mut Option<[u8; 256]>, next: Option<[u8; 256]>| {
                                if let Some(next) = next {
                                    *first = Some(first.map_or(next, |f| f.map(|v| next[v as usize])));
                                }
                            };
                            then(r0, rgb);
                            then(a0, alpha);
                        }
                        _ => steps.push(ColorStep::Table { rgb, alpha }),
                    }
                }
                _ => unreachable!("foldable"),
            }
        }
        let matrices: Option<Vec<[f64; 13]>> = steps.iter().map(|s| if let ColorStep::Matrix(m) = s { Some(*m) } else { None }).collect();
        match matrices {
            Some(ms) if !exact && recolorable(&g.children) && fits(&g.children, &ms, false) => {
                for m in &ms {
                    g.opacity *= m[12].clamp(0.0, 1.0);
                }
                recolor(&mut g.children, &ms);
            }
            _ => g.colors = steps,
        }
    }
}

/// Whether a matrix on these nodes, drawn, is the matrix on their colors:
/// no pictures (a canvas is read as one), nothing that blends, nothing
/// in linear light, no color steps of their own left.
fn recolorable(nodes: &[Node]) -> bool {
    nodes.iter().all(|n| match n {
        Node::Image { .. } => false,
        Node::Group(g) => {
            g.bitmap.is_none()
                && !g.linear
                && g.blend.is_none()
                && g.colors.is_empty()
                && !g.effects.iter().any(|e| matches!(e, Effect::Color { .. } | Effect::Table { .. }))
                && recolorable(&g.children)
        }
        _ => true,
    })
}

/// How far the matrices take color `c` out of range before they clamp
/// it, at most (0 for none, or for what isn't a color).
fn overshoot(c: &str, ms: &[[f64; 13]]) -> f64 {
    let Ok(color) = display::color(c) else { return 0.0 };
    let [r, g, b, _] = color.to_rgba8().to_u8_array().map(|v| v as f64 / 255.0);
    let mut v = [r, g, b];
    let mut most: f64 = 0.0;
    for m in ms {
        let row = |i: usize| m[i * 4] * v[0] + m[i * 4 + 1] * v[1] + m[i * 4 + 2] * v[2] + m[i * 4 + 3];
        v = [row(0), row(1), row(2)];
        for x in &mut v {
            most = most.max(-*x).max(*x - 1.0);
            *x = x.clamp(0.0, 1.0);
        }
    }
    most
}

/// Whether the matrices can go into the colors drawn in `nodes` and come
/// out as Chromium's filtered layer, near enough. A color clamped before
/// it is mixed with another (on an edge, through a translucent color, a
/// faded group or a blur) differs from the mix clamped by at most how far
/// it went out of range, times its weight in the mix. Gradients are made
/// exact (`through`). `mixed`: what is here is mixed as a whole (faded,
/// or blurred).
fn fits(nodes: &[Node], ms: &[[f64; 13]], mixed: bool) -> bool {
    // Mixed over an area: a couple of levels; on an opaque color's edges
    // alone, a tenth (thin edge pixels; `brightness(1.3)` on white text
    // would be a quarter, and keeps its layer).
    let fine = |c: &str| {
        let alpha = display::color(c).map_or(1.0, |c| c.components[3] as f64);
        let over = overshoot(c, ms);
        over <= 1e-9 || if mixed || alpha < 1.0 { over <= 8.0 / 255.0 } else { over <= 0.1 }
    };
    let paint = |p: &Option<Paint>| match p {
        None => true,
        Some(Paint::Color(c)) => fine(c),
        Some(Paint::Linear { stops, straight, .. } | Paint::Radial { stops, straight, .. } | Paint::Sweep { stops, straight, .. } | Paint::Conical { stops, straight, .. }) => {
            through(stops, ms, *straight).is_some()
        }
    };
    nodes.iter().all(|n| match n {
        Node::Rect { style: s, .. } | Node::Circle { style: s, .. } | Node::Path { style: s, .. } => paint(&s.fill) && paint(&s.stroke),
        Node::Text(t) => {
            let fine_or = |c: &Option<String>| c.as_deref().is_none_or(fine);
            fine(t.color.as_deref().unwrap_or("white"))
                && t.spans.iter().all(|span| fine_or(&span.color) && span.stroke.as_ref().is_none_or(|st| fine(&st.color)) && span.decorations.iter().all(|d| fine(&d.color)))
        }
        Node::Group(g) => {
            let mixed = mixed || g.opacity < 1.0 || g.mask.is_some() || !g.effects.is_empty();
            g.effects.iter().all(|e| match e {
                // A shadow is its tint, blurred: mixed.
                Effect::Shadow { color, .. } | Effect::Glow { color: Some(color), .. } => overshoot(color, ms) <= 8.0 / 255.0,
                _ => true,
            }) && fits(&g.children, ms, mixed)
        }
        _ => true,
    })
}

/// A gradient's stops through the matrices, each clamped: as many more
/// as make it the gradient clamped where it is mixed, not at its stops.
/// Between two stops a channel goes along a line through a matrix; it
/// leaves the range at one place at most each way, and a stop there
/// keeps the clamped part flat and the rest as it was. Mixed
/// premultiplied (or `straight`), a stop's color goes along its line at
/// another pace than its place, which is worked out. None if that would
/// be more stops than a ramp holds.
fn through(stops: &[(f64, String)], ms: &[[f64; 13]], straight: bool) -> Option<Vec<(f64, String)>> {
    // Place, unpremultiplied color, alpha.
    let mut list: Vec<(f64, [f64; 3], f64)> = stops
        .iter()
        .map(|(t, c)| {
            let [r, g, b, a] = display::color(c).map(|c| c.to_rgba8().to_u8_array().map(|v| v as f64 / 255.0)).unwrap_or([0.0; 4]);
            (*t, [r, g, b], a)
        })
        .collect();
    for m in ms {
        let apply = |c: [f64; 3]| -> [f64; 3] { std::array::from_fn(|i| m[i * 4] * c[0] + m[i * 4 + 1] * c[1] + m[i * 4 + 2] * c[2] + m[i * 4 + 3]) };
        let mut next = Vec::with_capacity(list.len());
        for (k, &(t0, c0, a0)) in list.iter().enumerate() {
            next.push((t0, c0, a0));
            let Some(&(t1, c1, a1)) = list.get(k + 1) else { break };
            if t1 <= t0 {
                continue;
            }
            let (v0, v1) = (apply(c0), apply(c1));
            // Where along the colors' line (u) each channel crosses 0 or 1.
            let mut us: Vec<f64> = Vec::new();
            for i in 0..3 {
                for bound in [0.0, 1.0] {
                    if (v0[i] - bound) * (v1[i] - bound) < 0.0 {
                        us.push((bound - v0[i]) / (v1[i] - v0[i]));
                    }
                }
            }
            us.sort_by(f64::total_cmp);
            for u in us {
                // Its place: premultiplied, the color's share u is
                // a1·s / (a0·(1 − s) + a1·s) at s along.
                let s = if straight || (a0 - a1).abs() < 1e-12 || a0 + a1 <= 0.0 { u } else { a0 * u / (a1 * (1.0 - u) + a0 * u) };
                let c = std::array::from_fn(|i| c0[i] + u * (c1[i] - c0[i]));
                next.push((t0 + s * (t1 - t0), c, a0 + s * (a1 - a0)));
            }
        }
        list = next.into_iter().map(|(t, c, a)| (t, apply(c).map(|v| v.clamp(0.0, 1.0)), a)).collect();
    }
    // A ramp row holds 168 stops (`render::brush`), with room for the ends.
    if list.len() > 160 {
        return None;
    }
    let byte = |v: f64| (v * 255.0).round() as u8;
    Some(list.into_iter().map(|(t, [r, g, b], a)| (t, format!("#{:02x}{:02x}{:02x}{:02x}", byte(r), byte(g), byte(b), byte(a)))).collect())
}

/// Color `c` through the matrices in turn, each clamped, in 8 bits.
fn map(c: &str, ms: &[[f64; 13]]) -> String {
    let Ok(color) = display::color(c) else { return c.to_string() };
    let [r, g, b, a] = color.to_rgba8().to_u8_array().map(|v| v as f64 / 255.0);
    let mut v = [r, g, b];
    for m in ms {
        let row = |i: usize| (m[i * 4] * v[0] + m[i * 4 + 1] * v[1] + m[i * 4 + 2] * v[2] + m[i * 4 + 3]).clamp(0.0, 1.0);
        v = [row(0), row(1), row(2)];
    }
    let byte = |v: f64| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", byte(v[0]), byte(v[1]), byte(v[2]), byte(a))
}

fn paint(p: &mut Paint, ms: &[[f64; 13]]) {
    match p {
        Paint::Color(c) => *c = map(c, ms),
        Paint::Linear { stops, straight, .. } | Paint::Radial { stops, straight, .. } | Paint::Sweep { stops, straight, .. } | Paint::Conical { stops, straight, .. } => {
            *stops = through(stops, ms, *straight).expect("fits");
        }
    }
}

fn style(s: &mut Style, ms: &[[f64; 13]]) {
    if let Some(p) = &mut s.fill {
        paint(p, ms);
    }
    if let Some(p) = &mut s.stroke {
        paint(p, ms);
    }
}

fn recolor(nodes: &mut [Node], ms: &[[f64; 13]]) {
    for n in nodes {
        match n {
            Node::Rect { style: s, .. } | Node::Circle { style: s, .. } | Node::Path { style: s, .. } => style(s, ms),
            Node::Text(t) => {
                // What the painter would draw it in, changed.
                let base = t.color.clone().unwrap_or_else(|| "white".into());
                t.color = Some(map(&base, ms));
                for span in &mut t.spans {
                    if let Some(c) = &mut span.color {
                        *c = map(c, ms);
                    }
                    if let Some(st) = &mut span.stroke {
                        st.color = map(&st.color, ms);
                    }
                    for d in &mut span.decorations {
                        d.color = map(&d.color, ms);
                    }
                }
            }
            Node::Image { .. } => unreachable!("recolorable"),
            Node::Group(g) => {
                for e in &mut g.effects {
                    match e {
                        Effect::Shadow { color, .. } => *color = map(color, ms),
                        Effect::Glow { color: Some(c), .. } => *c = map(c, ms),
                        _ => {}
                    }
                }
                recolor(&mut g.children, ms);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    /// `fold` on a copy, None where nothing folds.
    fn folded(nodes: &[Node], exact: bool) -> Option<Vec<Node>> {
        let mut nodes = nodes.to_vec();
        any_foldable(&nodes).then(|| {
            fold(&mut nodes, exact);
            nodes
        })
    }

    use super::*;

    #[test]
    fn folds_into_one_matrix() {
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0],"opacity":0.5},
                                              {"k":"color","matrix":[1,0,0,0.25, 0,1,0,0, 0,0,1,0]}],
            "children":[{"k":"image","src":"a.png","x":0,"y":0,"width":1,"height":1}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let folded = folded(&nodes, true).unwrap();
        let Node::Group(g) = &folded[0] else { panic!() };
        assert!(g.effects.is_empty());
        assert_eq!(g.opacity, 1.0);
        assert_eq!(g.colors, [ColorStep::Matrix([0.5, 0.0, 0.0, 0.25, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5])]);
        assert!(g.isolates());
    }

    #[test]
    fn clamps_between_matrices_that_leave_the_range() {
        // saturate(3) can make a color more than 1: what follows is a step
        // of its own, after the clamp.
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[2.574,-1.43,-0.144,0, -0.426,1.57,-0.144,0, -0.426,-1.43,2.856,0]},
                                              {"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0]},
                                              {"k":"color","matrix":[1,0,0,0.25, 0,1,0,0, 0,0,1,0]}],
            "children":[]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let Node::Group(g) = &folded(&nodes, true).unwrap()[0] else { panic!() };
        assert_eq!(g.colors.len(), 2);
        assert_eq!(g.colors[1], ColorStep::Matrix([0.5, 0.0, 0.0, 0.25, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 1.0]));
    }

    #[test]
    fn tables_compose() {
        // invert(0.3) then brightness(0.7), as Blink's tables.
        let json = r##"[{"k":"group","effects":[{"k":"table","rgb":{"type":"table","values":[0.3,0.7]}},
                                              {"k":"table","rgb":{"type":"linear","slope":0.7,"intercept":0}}],
            "children":[]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let Node::Group(g) = &folded(&nodes, true).unwrap()[0] else { panic!() };
        let [ColorStep::Table { rgb: Some(t), alpha: None }] = &g.colors[..] else { panic!("{:?}", g.colors) };
        // 0 → 76 (255 × 0.3, truncated) → 53 (0.7 × 76 = 53.2).
        assert_eq!((t[0], t[255]), (53, 124));
        // Worked out in single precision, as Blink does: 1.3 × 10 is 13
        // (in double, 1.3f is 1.29999995, and 10 times it truncates to 12).
        assert_eq!(display::Transfer::Linear { slope: 1.3, intercept: 0.0 }.bytes()[10], 13);
    }

    #[test]
    fn linear_light_stays_an_effect() {
        let json = r##"[{"k":"group","linear":true,"effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0]}],
            "children":[]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        assert!(folded(&nodes, true).is_none());
    }

    #[test]
    fn folds_into_colors_unless_exact() {
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0],"opacity":0.5}],
            "children":[{"k":"rect","x":0,"y":0,"width":1,"height":1,"fill":"#ffffff"},
                        {"k":"group","effects":[{"k":"shadow","blur":4,"color":"#ff0000"}],"children":[]}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let Node::Group(g) = &folded(&nodes, false).unwrap()[0] else { panic!() };
        assert!(g.effects.is_empty() && g.colors.is_empty());
        assert_eq!(g.opacity, 0.5);
        let Node::Rect { style, .. } = &g.children[0] else { panic!() };
        assert!(matches!(&style.fill, Some(Paint::Color(c)) if c == "#808080ff"));
        let Node::Group(inner) = &g.children[1] else { panic!() };
        assert!(matches!(&inner.effects[0], Effect::Shadow { color, .. } if color == "#800000ff"));
        let Node::Group(g) = &folded(&nodes, true).unwrap()[0] else { panic!() };
        assert_eq!(g.colors.len(), 1);
        // A matrix that takes a gradient past white: stops where blue
        // (a third along) and red (seven eighths) reach it, so it is the
        // gradient mixed and then clamped, as in Chromium.
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[1.3,0,0,0, 0,1.3,0,0, 0,0,1.3,0]}],
            "children":[{"k":"rect","x":0,"y":0,"width":1,"height":1,"fill":{"linear":[0,0,1,0],"stops":[[0,"#2563eb"],[1,"#db2777"]]}}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let Node::Group(g) = &folded(&nodes, false).unwrap()[0] else { panic!() };
        assert!(g.colors.is_empty());
        let Node::Rect { style, .. } = &g.children[0] else { panic!() };
        let Some(Paint::Linear { stops, .. }) = &style.fill else { panic!() };
        let at: Vec<f64> = stops.iter().map(|(t, _)| (t * 1000.0).round() / 1000.0).collect();
        assert_eq!(at, [0.0, 0.335, 0.874, 1.0], "{stops:?}");
        assert_eq!(stops[1].1, "#7f67ffff");
        // White text pushed a third past white would show on its edges: a layer.
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[1.3,0,0,0, 0,1.3,0,0, 0,0,1.3,0]}],
            "children":[{"k":"rect","x":0,"y":0,"width":1,"height":1,"fill":"#ffffff"}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let Node::Group(g) = &folded(&nodes, false).unwrap()[0] else { panic!() };
        assert_eq!(g.colors.len(), 1);
    }

    #[test]
    fn pictures_and_blends_keep_their_layer() {
        for child in [r##"{"k":"image","src":"a.png","x":0,"y":0,"width":1,"height":1}"##, r##"{"k":"group","blend":"multiply","children":[]}"##] {
            let json = format!(r##"[{{"k":"group","effects":[{{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0]}}],"children":[{child}]}}]"##);
            let nodes: Vec<Node> = serde_json::from_str(&json).unwrap();
            let Node::Group(g) = &folded(&nodes, false).unwrap()[0] else { panic!() };
            assert_eq!(g.colors.len(), 1, "{child}");
        }
    }
}
