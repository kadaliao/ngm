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

use crate::display::{self, ColorStep, Effect, Node};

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
    !g.effects.is_empty() && !g.linear && !g.flat() && g.effects.iter().all(|e| matches!(e, Effect::Color { .. } | Effect::Table { .. }))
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
/// none.
pub fn fold(nodes: &[Node]) -> Option<Vec<Node>> {
    any_foldable(nodes).then(|| nodes.iter().map(fold_node).collect())
}

fn fold_node(n: &Node) -> Node {
    let Node::Group(g) = n else { return n.clone() };
    let mut g = g.clone();
    g.children = g.children.iter().map(fold_node).collect();
    if foldable(&g) {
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
                Effect::Table { rgb, alpha } => {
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
        g.colors = steps;
    }
    Node::Group(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_into_one_matrix() {
        let json = r##"[{"k":"group","effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0],"opacity":0.5},
                                              {"k":"color","matrix":[1,0,0,0.25, 0,1,0,0, 0,0,1,0]}],
            "children":[{"k":"image","src":"a.png","x":0,"y":0,"width":1,"height":1}]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        let folded = fold(&nodes).unwrap();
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
        let Node::Group(g) = &fold(&nodes).unwrap()[0] else { panic!() };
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
        let Node::Group(g) = &fold(&nodes).unwrap()[0] else { panic!() };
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
        assert!(fold(&nodes).is_none());
    }
}
