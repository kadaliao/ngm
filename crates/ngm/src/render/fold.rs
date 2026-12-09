//! Color filters folded into one matrix on their group.
//!
//! Chromium draws an element with a filter into a layer of its own (8-bit,
//! premultiplied), filters the layer, and puts the result down. A group
//! with only color filters is drawn that way here too, as a Vello layer
//! that carries the matrix (`Scene::push_raster_layer`, `Group::colors`):
//! no cell and no effects pass, and the same two roundings as Chromium's,
//! the layer's and the filtered layer's. Folded into the colors drawn
//! instead, a filter over a gradient came out with Chromium's dither
//! rounded once, a level off on half the pixels.
//!
//! That is in display values, which Vello mixes. A group whose effects
//! work in linear light (an SVG filter's) isn't folded: the effects pass
//! does those. Nor is a canvas or a group in perspective, drawn flat into
//! a cell: those can't have effects of their own yet.

use crate::display::{self, Effect, Node};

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
    !g.effects.is_empty() && !g.linear && !g.flat() && g.effects.iter().all(|e| matches!(e, Effect::Color { .. }))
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
        let mut m = [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0];
        let mut alpha = 1.0;
        for e in g.effects.drain(..) {
            if let Effect::Color { matrix, opacity } = e {
                m = compose(m, matrix);
                alpha *= opacity;
            }
        }
        let mut colors = [0.0; 13];
        colors[..12].copy_from_slice(&m);
        colors[12] = alpha;
        g.colors = Some(colors);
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
        assert_eq!(g.colors, Some([0.5, 0.0, 0.0, 0.25, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 0.5, 0.0, 0.5]));
        assert!(g.isolates());
    }

    #[test]
    fn linear_light_stays_an_effect() {
        let json = r##"[{"k":"group","linear":true,"effects":[{"k":"color","matrix":[0.5,0,0,0, 0,0.5,0,0, 0,0,0.5,0]}],
            "children":[]}]"##;
        let nodes: Vec<Node> = serde_json::from_str(json).unwrap();
        assert!(fold(&nodes).is_none());
    }
}
