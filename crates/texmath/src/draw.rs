//! Flattening a [`MathBox`] into drawing instructions in absolute
//! coordinates: what `hlist_out`/`vlist_out` would send to a DVI file.

use crate::mathbox::{LeaderContent, LeaderKind, Leaders, MathBox, Node, NodeKind};

/// The box whose list a node is in: leaders align to its edges (§626,
/// §635: `left_edge`, `top_edge`).
#[derive(Clone, Copy)]
enum Frame {
    /// An hlist; the box's left edge (absolute x).
    Horizontal {
        /// `left_edge`.
        left: i32,
    },
    /// A vlist; the box's top edge (absolute y).
    Vertical {
        /// `top_edge`.
        top: i32,
    },
}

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
    /// leaders repeat their box over the glue as `hlist_out`/`vlist_out`
    /// do (§626–§628, §635–§637: aligned, centered, expanded).
    /// Example: `\hbox{$x$}` -> `[Glyph { x: 0, y: 0, font: 0, code: 120 }]`.
    pub fn draw_list(&self) -> Vec<DrawItem> {
        let mut out = Vec::new();
        node_items(&self.root, 0, 0, Frame::Horizontal { left: 0 }, &mut out);
        out
    }
}

/// Appends the items of `n` (whose parent's reference point is
/// `(px, py)`, in the list of the box `frame` describes) and of its
/// contents.
/// Example: a rule `w=4 h=1 d=0` at `(2, 0)` -> `Rule { x: 2, y: -1, width: 4, height: 1 }`.
fn node_items(n: &Node, px: i32, py: i32, frame: Frame, out: &mut Vec<DrawItem>) {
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
        } => match l.content {
            LeaderContent::Rule => push_rule(n, x, y, out),
            LeaderContent::Box => push_box_leaders(n, *l, x, y, frame, out),
        },
        NodeKind::HBox => {
            let inner = Frame::Horizontal { left: x };
            for c in &n.children {
                node_items(c, x, y, inner, out);
            }
        }
        NodeKind::VBox => {
            let inner = Frame::Vertical { top: y - n.height };
            for c in &n.children {
                node_items(c, x, y, inner, out);
            }
        }
        _ => {}
    }
}

/// The copies of a box-leaders glue node `n` at `(x, y)` (its position in
/// the list: left end on the baseline in an hlist, top in a vlist), placed
/// as `hlist_out` (§626–§628) or `vlist_out` (§635–§637) ship them: the
/// glue's size grows by 10sp against rounding, aligned leaders start at
/// a multiple of the box size from the enclosing box's edge, centered
/// ones split the rest at both ends, expanded ones spread it between
/// the copies.
/// Example: `\hbox to 10pt{\leaders\hbox to 3pt{x}\hfill}` -> `x` at 0, 3pt, 6pt.
fn push_box_leaders(n: &Node, l: Leaders, x: i32, y: i32, frame: Frame, out: &mut Vec<DrawItem>) {
    let Some(lb) = n.children.first() else {
        return;
    };
    let (start, size, edge_of_box, leader) = match frame {
        Frame::Horizontal { left } => (x, n.width, left, lb.width),
        Frame::Vertical { top } => (y, n.depth, top, lb.height + lb.depth),
    };
    if leader <= 0 || size <= 0 {
        return;
    }
    let size = size + 10;
    let edge = start + size;
    let mut cur = start;
    let mut lx = 0;
    match l.kind {
        LeaderKind::Aligned => {
            // §627, §636: Pascal's div truncates like Rust's `/`.
            cur = edge_of_box + leader * ((start - edge_of_box) / leader);
            if cur < start {
                cur += leader;
            }
        }
        LeaderKind::Centered => cur += (size % leader) / 2,
        LeaderKind::Expanded => {
            let (lq, lr) = (size / leader, size % leader);
            lx = lr / (lq + 1);
            cur += (lr - (lq - 1) * lx) / 2;
        }
    }
    while cur + leader <= edge {
        match frame {
            // §628: the box at `cur_h`, shifted down by its shift_amount
            // (the child's `y`); `lb.x` is 0 in an hlist.
            Frame::Horizontal { .. } => node_items(lb, cur - lb.x, y, frame, out),
            // §637: the box's top at `cur_v`, moved right by its
            // shift_amount (the child's `x`, relative to the box's left
            // edge, where the glue node sits); `lb.y` is its height.
            Frame::Vertical { .. } => node_items(lb, x, cur, frame, out),
        }
        cur += leader + lx;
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
