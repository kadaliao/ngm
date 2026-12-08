//! Color filters folded into the colors they would change.
//!
//! A color matrix is affine, and drawing one thing over another mixes
//! their colors with weights that add up to one, so a matrix applied to the
//! finished group equals the matrix applied to every color drawn in it.
//! That holds for fills, strokes, gradients (their stops mix the same
//! way), text and shadow tints; not for pictures, whose pixels aren't
//! colors in the list. A group with only color filters and no pictures
//! inside is drawn as a plain group with its colors changed, which spares
//! a layer, and for a filter over the whole frame, a pass over all of it.
//!
//! The one difference: values are clamped per color rather than once at
//! the end, which shows only where a filter pushes a color past white or
//! black and something translucent is drawn over it.
//!
//! That is in display values, which Vello mixes. A group whose effects
//! work in linear light (an SVG filter's) isn't folded, nor one with such
//! a group inside: there the mixing isn't in the values the matrix is.

use crate::display::{self, Effect, Node, Paint, Style};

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

fn foldable(g: &display::Group) -> bool {
    !g.effects.is_empty() && !g.linear && g.effects.iter().all(|e| matches!(e, Effect::Color { .. })) && !unfoldable(&g.children)
}

/// Pictures, and groups whose effects work in linear light.
fn unfoldable(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Image { .. } => true,
        // A canvas is drawn, then read as a picture.
        Node::Group(g) => g.bitmap.is_some() || g.linear || unfoldable(&g.children),
        _ => false,
    })
}

fn any_foldable(nodes: &[Node]) -> bool {
    nodes.iter().any(|n| match n {
        Node::Group(g) => foldable(g) || any_foldable(&g.children),
        _ => false,
    })
}

/// The frame with its foldable color filters folded, or None if it has
/// none.
pub fn fold(nodes: &[Node]) -> Option<Vec<Node>> {
    any_foldable(nodes).then(|| nodes.iter().map(fold_node).collect())
}

fn fold_node(n: &Node) -> Node {
    let Node::Group(g) = n else { return n.clone() };
    let mut g = g.clone();
    g.children = g.children.iter().map(fold_node).collect();
    if foldable(&g) {
        let mut m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        for e in g.effects.drain(..) {
            if let Effect::Color { matrix, opacity } = e {
                m = compose(m, matrix);
                g.opacity *= opacity;
            }
        }
        recolor(&mut g.children, &m);
    }
    Node::Group(g)
}

fn map(c: &str, m: &[f64; 12]) -> String {
    let Ok(color) = display::color(c) else { return c.to_string() };
    let [r, g, b, a] = color.to_rgba8().to_u8_array().map(|v| v as f64 / 255.0);
    let row = |i: usize| (m[i * 4] * r + m[i * 4 + 1] * g + m[i * 4 + 2] * b + m[i * 4 + 3]).clamp(0.0, 1.0);
    let byte = |v: f64| (v * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}{:02x}", byte(row(0)), byte(row(1)), byte(row(2)), byte(a))
}

fn paint(p: &mut Paint, m: &[f64; 12]) {
    match p {
        Paint::Color(c) => *c = map(c, m),
        Paint::Linear { stops, .. } | Paint::Radial { stops, .. } | Paint::Sweep { stops, .. } | Paint::Conical { stops, .. } => {
            for (_, c) in stops {
                *c = map(c, m);
            }
        }
    }
}

fn style(s: &mut Style, m: &[f64; 12]) {
    if let Some(p) = &mut s.fill {
        paint(p, m);
    }
    if let Some(p) = &mut s.stroke {
        paint(p, m);
    }
}

fn recolor(nodes: &mut [Node], m: &[f64; 12]) {
    for n in nodes {
        match n {
            Node::Rect { style: s, .. } | Node::Circle { style: s, .. } | Node::Path { style: s, .. } => style(s, m),
            Node::Text(t) => {
                // What the painter would draw it in, changed.
                let base = t.color.clone().unwrap_or_else(|| "white".into());
                t.color = Some(map(&base, m));
                for span in &mut t.spans {
                    if let Some(c) = &mut span.color {
                        *c = map(c, m);
                    }
                    if let Some(st) = &mut span.stroke {
                        st.color = map(&st.color, m);
                    }
                    for d in &mut span.decorations {
                        d.color = map(&d.color, m);
                    }
                }
            }
            Node::Image { .. } => {}
            Node::Group(g) => {
                for e in &mut g.effects {
                    match e {
                        Effect::Shadow { color, .. } => *color = map(color, m),
                        Effect::Glow { color: Some(c), .. } => *c = map(c, m),
                        Effect::Color { matrix, .. } => *matrix = compose(*matrix, *m),
                        _ => {}
                    }
                }
                recolor(&mut g.children, m);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_into_colors() {
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0],"opacity":0.5}],
            "children":[{"k":"rect","x":0,"y":0,"width":1,"height":1,"fill":"#ffffff"},
                        {"k":"group","effects":[{"k":"shadow","blur":4,"color":"#ff0000"}],"children":[]}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let folded = fold(&nodes).unwrap();
        let Node::Group(g) = &folded[0] else { panic!() };
        assert!(g.effects.is_empty());
        assert_eq!(g.opacity, 0.5);
        let Node::Rect { style, .. } = &g.children[0] else { panic!() };
        assert!(matches!(&style.fill, Some(Paint::Color(c)) if c == "#808080ff"));
        let Node::Group(inner) = &g.children[1] else { panic!() };
        assert!(matches!(&inner.effects[0], Effect::Shadow { color, .. } if color == "#800000ff"));
    }

    #[test]
    fn pictures_stay_layers() {
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0]}],
            "children":[{"k":"image","src":"a.png","x":0,"y":0,"width":1,"height":1}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        assert!(fold(&nodes).is_none());
    }
}
