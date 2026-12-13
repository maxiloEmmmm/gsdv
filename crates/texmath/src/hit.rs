//! Finding what lies at a point of a [`MathBox`]: the innermost box,
//! glyph or rule whose outer rectangle contains it.

use crate::mathbox::{MathBox, Node, NodeKind};

/// The result of a hit test.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hit<'a> {
    /// The node that was hit.
    pub node: &'a Node,
    /// Its reference point in absolute coordinates (sp).
    pub x: i32,
    /// Its reference point in absolute coordinates (sp).
    pub y: i32,
    /// Its nesting depth (0 for the formula's own box).
    pub depth: usize,
}

impl MathBox {
    /// The innermost box, glyph or rule containing `(x, y)` (sp from the
    /// formula's reference point, `y` downwards), preferring the node
    /// drawn last where siblings overlap; `None` outside the formula's box
    /// and its contents. Rectangles are closed on the left and top, open
    /// on the right and bottom.
    /// Example: a point on the `x` of `$x$` -> the `Glyph` of `x`.
    pub fn hit(&self, x: i32, y: i32) -> Option<Hit<'_>> {
        hit_node(&self.root, 0, 0, x, y, 0)
    }
}

/// `true` for nodes a hit test may return. Example: `Kern` -> `false`.
fn hittable(n: &Node) -> bool {
    matches!(
        n.kind,
        NodeKind::HBox | NodeKind::VBox | NodeKind::Glyph { .. } | NodeKind::Rule
    )
}

/// The innermost hit in `n` (parent reference point `(px, py)`), or
/// `None`. Children are searched even outside `n`'s rectangle, since
/// TeX lets contents stick out of their box.
/// Example: a box holding one glyph at the point -> the glyph.
fn hit_node(n: &Node, px: i32, py: i32, x: i32, y: i32, depth: usize) -> Option<Hit<'_>> {
    let (nx, ny) = (px + n.x, py + n.y);
    if matches!(n.kind, NodeKind::HBox | NodeKind::VBox) {
        for c in n.children.iter().rev() {
            if let Some(h) = hit_node(c, nx, ny, x, y, depth + 1) {
                return Some(h);
            }
        }
    }
    let (l, t, r, b) = n.rect(px, py);
    (hittable(n) && l <= x && x < r && t <= y && y < b).then_some(Hit {
        node: n,
        x: nx,
        y: ny,
        depth,
    })
}
