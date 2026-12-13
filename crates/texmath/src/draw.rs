//! Flattening a [`MathBox`] into drawing instructions in absolute
//! coordinates: what `hlist_out`/`vlist_out` would send to a DVI file.

use crate::mathbox::{LeaderContent, MathBox, Node, NodeKind};

/// One thing to draw; coordinates are in sp from the formula's reference
/// point (left end of its baseline), `y` downwards.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DrawItem {
    /// A character with its reference point (baseline-left) at `(x, y)`.
    Glyph {
        /// Left end of the baseline.
        x: i32,
        /// The baseline.
        y: i32,
        /// Index into [`MathBox::fonts`].
        font: usize,
        /// Character code in the font.
        code: u8,
    },
    /// A filled rectangle with its top-left corner at `(x, y)`.
    Rule {
        /// Left edge.
        x: i32,
        /// Top edge.
        y: i32,
        /// Width (positive).
        width: i32,
        /// Height (positive).
        height: i32,
    },
    /// A `\special` at the current point `(x, y)` (§1368 `special_out`
    /// synchronizes `h` and `v` before it writes the text).
    Special {
        /// The current point's `h`.
        x: i32,
        /// The current point's `v`.
        y: i32,
        /// Index into [`MathBox::specials`].
        special: usize,
    },
}

impl MathBox {
    /// Every glyph, rule and special of the formula in drawing order
    /// (§620, §624, §633, §1366). Rules whose width or total height is not positive are left
    /// out, as TeX does; rule leaders are one rule over their glue; box
    /// leaders are not replicated (their glue node keeps the box).
    /// Example: `\hbox{$x$}` -> `[Glyph { x: 0, y: 0, font: 0, code: 120 }]`.
    pub fn draw_list(&self) -> Vec<DrawItem> {
        let mut out = Vec::new();
        node_items(&self.root, 0, 0, &mut out);
        out
    }
}

/// Appends the items of `n` (whose parent's reference point is
/// `(px, py)`) and of its contents.
/// Example: a rule `w=4 h=1 d=0` at `(2, 0)` -> `Rule { x: 2, y: -1, width: 4, height: 1 }`.
fn node_items(n: &Node, px: i32, py: i32, out: &mut Vec<DrawItem>) {
    let (x, y) = (px + n.x, py + n.y);
    match &n.kind {
        NodeKind::Glyph { font, code } => out.push(DrawItem::Glyph {
            x,
            y,
            font: *font,
            code: *code,
        }),
        NodeKind::Rule => push_rule(n, x, y, out),
        NodeKind::Special(special) => out.push(DrawItem::Special {
            x,
            y,
            special: *special,
        }),
        NodeKind::Glue {
            leaders: Some(l), ..
        } if l.content == LeaderContent::Rule => push_rule(n, x, y, out),
        NodeKind::HBox | NodeKind::VBox => {
            for c in &n.children {
                node_items(c, x, y, out);
            }
        }
        _ => {}
    }
}

/// A rule over `n`'s extent at reference point `(x, y)`, if TeX would
/// draw it (`rule_ht>0` and `rule_wd>0`, §624).
/// Example: `w=0` -> nothing.
fn push_rule(n: &Node, x: i32, y: i32, out: &mut Vec<DrawItem>) {
    let height = n.height + n.depth;
    if height > 0 && n.width > 0 {
        out.push(DrawItem::Rule {
            x,
            y: y - n.height,
            width: n.width,
            height,
        });
    }
}
