//! Reading a box out of rtex's memory into a [`MathBox`]: the positions
//! that `hlist_out` (§619–§628) and `vlist_out` (§629–§637) would give
//! the nodes, without writing DVI. TeX--XeT reversal (§1445–§1453) is not
//! applied: LaTeX leaves `\TeXXeTstate` at 0.

use std::collections::HashMap;

use rtex::globals::Globals;
use rtex::prelude::*;

use crate::mathbox::{
    Font, LeaderContent, LeaderKind, Leaders, MathBox, Node, NodeKind, OtherKind,
};

/// Converts box `p` (an `hlist_node` or `vlist_node`, or `null` for a
/// void box) into a [`MathBox`] with its reference point at `(0, 0)`.
/// The tree is read first; then the texts of its specials are printed as
/// §1368 `special_out` prints them, which borrows the string pool.
/// Example: `extract(g, g.box_(0))` after `\setbox0\hbox{$x$}` -> an
/// `HBox` holding the math list's `HBox`es and `Glyph`s.
pub(crate) fn extract(g: &mut Globals, p: i32) -> MathBox {
    let mut tables = Tables::default();
    let root = if p == NULL {
        Node {
            kind: NodeKind::HBox,
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            depth: 0,
            children: Vec::new(),
        }
    } else {
        box_node(g, p, 0, 0, &mut tables)
    };
    let specials = tables
        .specials
        .iter()
        .map(|&s| special_text(g, s))
        .collect();
    MathBox {
        root,
        fonts: tables.fonts,
        specials,
    }
}

/// §1368 `special_out` without the DVI: the text of special node `p`,
/// printed into the string pool (`selector:=new_string`,
/// `show_token_list` up to the pool's free space) and erased again.
/// Example: the node of `\special{pdf:code 0 g}` -> `"pdf:code 0 g"`.
fn special_text(g: &mut Globals, p: i32) -> String {
    let old_setting = g.selector;
    g.selector = NEW_STRING;
    g.show_token_list(g.link(g.write_tokens(p)), NULL, POOL_SIZE - g.pool_ptr);
    g.selector = old_setting;
    let text: Vec<u8> = (g.str_start[g.str_ptr]..g.pool_ptr)
        .map(|k| g.str_pool[k])
        .collect();
    g.pool_ptr = g.str_start[g.str_ptr]; // erase the string
    String::from_utf8_lossy(&text).into_owned()
}

/// The fonts and specials met so far, in order of first use.
#[derive(Default)]
struct Tables {
    /// rtex's internal font number -> index into `fonts`.
    index: HashMap<i32, usize>,
    /// The fonts.
    fonts: Vec<Font>,
    /// The special nodes (pointers into `mem`) in list order; their
    /// texts become [`MathBox::specials`].
    specials: Vec<i32>,
}

impl Tables {
    /// The index in [`MathBox::specials`] of special node `p`.
    /// Example: the first special of a box -> `0`.
    fn special(&mut self, p: i32) -> usize {
        self.specials.push(p);
        self.specials.len() - 1
    }

    /// The index of internal font `f`, adding it on first use (§549:
    /// `font_name`, `font_dsize`, `font_size`).
    /// Example: first `cmr10` -> `0`.
    fn get(&mut self, g: &Globals, f: i32) -> usize {
        if let Some(&i) = self.index.get(&f) {
            return i;
        }
        let s = g.font_name[f];
        let name: Vec<u8> = (g.str_start[s]..g.str_start[s + 1])
            .map(|k| g.str_pool[k])
            .collect();
        self.fonts.push(Font {
            name: String::from_utf8_lossy(&name).into_owned(),
            design_size: g.font_dsize[f],
            size: g.font_size[f],
        });
        self.index.insert(f, self.fonts.len() - 1);
        self.fonts.len() - 1
    }
}

/// The node for box `p` at `(x, y)` with its contents.
/// Example: an empty `\hbox{}` -> `HBox` without children.
fn box_node(g: &Globals, p: i32, x: i32, y: i32, tables: &mut Tables) -> Node {
    let (kind, children) = if g.type_(p) == VLIST_NODE {
        (NodeKind::VBox, vlist(g, p, tables))
    } else {
        (NodeKind::HBox, hlist(g, p, tables))
    };
    Node {
        kind,
        x,
        y,
        width: g.width(p),
        height: g.height(p),
        depth: g.depth(p),
        children,
    }
}

/// A node without contents. Example: `leaf(NodeKind::Kern, 5, 0, 3, 0, 0)`.
fn leaf(kind: NodeKind, x: i32, y: i32, width: i32, height: i32, depth: i32) -> Node {
    Node {
        kind,
        x,
        y,
        width,
        height,
        depth,
        children: Vec::new(),
    }
}

/// The glyph node of character `c` (a quarterword) in font `f` at
/// `(x, y)`, sized by its `char_info` (§554).
/// Example: `x` of `cmmi10` -> `Glyph`, width `char_width`.
fn glyph(g: &Globals, f: i32, c: i32, x: i32, y: i32, tables: &mut Tables) -> Node {
    let ci = g.char_info(f, c);
    let hd = height_depth(ci);
    leaf(
        NodeKind::Glyph {
            font: tables.get(g, f),
            code: qo(c) as u8,
        },
        x,
        y,
        g.char_width(f, ci),
        g.char_height(f, hd),
        g.char_depth(f, hd),
    )
}

/// The rounded glue-set state of one box as `hlist_out`/`vlist_out`
/// keep it (§619 `cur_g`, `cur_glue`).
struct GlueSetter {
    /// `glue_order(this_box)`.
    order: i32,
    /// `glue_sign(this_box)`.
    sign: i32,
    /// `glue_set(this_box)`.
    set: f64,
    /// `cur_g`: rounded equivalent of `cur_glue` times the glue ratio.
    cur_g: i32,
    /// `cur_glue`: glue seen so far.
    cur_glue: f64,
}

impl GlueSetter {
    /// The setter of box `b` before its first glue. Example: natural box -> sign `normal`.
    fn new(g: &Globals, b: i32) -> GlueSetter {
        GlueSetter {
            order: g.glue_order(b),
            sign: g.glue_sign(b),
            set: g.glue_set(b),
            cur_g: 0,
            cur_glue: 0.0,
        }
    }

    /// §625/§634 the size of glue node `p` after setting, rounding the
    /// running total as TeX does so that the sizes add up exactly.
    /// Example: natural glue of 3pt -> `196608`.
    fn size(&mut self, g: &Globals, p: i32) -> i32 {
        let spec = g.glue_ptr(p);
        let mut size = g.width(spec) - self.cur_g;
        if self.sign != NORMAL {
            if self.sign == STRETCHING {
                if g.stretch_order(spec) == self.order {
                    self.cur_glue += g.stretch(spec) as f64;
                    self.cur_g = round(vet_glue(float(self.set) * self.cur_glue));
                }
            } else if g.shrink_order(spec) == self.order {
                self.cur_glue -= g.shrink(spec) as f64;
                self.cur_g = round(vet_glue(float(self.set) * self.cur_glue));
            }
        }
        size += self.cur_g;
        size
    }
}

/// The leaders of glue node `p`, if any (§149 `subtype>=a_leaders`).
/// Example: `\leaders\hrule\hfill` -> `Some(Leaders { kind: Aligned, content: Rule })`.
fn leaders_of(g: &Globals, p: i32) -> Option<Leaders> {
    let kind = match g.subtype(p) {
        A_LEADERS => LeaderKind::Aligned,
        C_LEADERS => LeaderKind::Centered,
        X_LEADERS => LeaderKind::Expanded,
        _ => return None,
    };
    let content = if g.type_(g.leader_ptr(p)) == RULE_NODE {
        LeaderContent::Rule
    } else {
        LeaderContent::Box
    };
    Some(Leaders { kind, content })
}

/// The kind of a node that draws nothing (§622, §631 `othercases`).
/// Example: `penalty_node` -> `Penalty`.
fn other_kind(t: i32) -> OtherKind {
    match t {
        MATH_NODE => OtherKind::Math,
        PENALTY_NODE => OtherKind::Penalty,
        WHATSIT_NODE => OtherKind::Whatsit,
        MARK_NODE => OtherKind::Mark,
        INS_NODE => OtherKind::Insert,
        ADJUST_NODE => OtherKind::Adjust,
        DISC_NODE => OtherKind::Discretionary,
        _ => OtherKind::Unset,
    }
}

/// §619–§628 the contents of hlist box `this_box`, positioned as
/// `hlist_out` moves `cur_h` along the baseline.
/// Example: `\hbox{ab}` -> two glyphs at `x=0` and `x=width(a)`.
fn hlist(g: &Globals, this_box: i32, tables: &mut Tables) -> Vec<Node> {
    let mut glue = GlueSetter::new(g, this_box);
    let mut out = Vec::new();
    let mut cur_h = 0;
    let mut p = g.list_ptr(this_box);
    while p != NULL {
        if g.is_char_node(p) {
            // §620
            let n = glyph(g, g.font(p), g.character(p), cur_h, 0, tables);
            cur_h += n.width;
            out.push(n);
            p = g.link(p);
            continue;
        }
        match g.type_(p) {
            HLIST_NODE | VLIST_NODE => {
                // §623: a void list moves right only; both keep the node
                let n = box_node(g, p, cur_h, g.shift_amount(p), tables);
                cur_h += n.width;
                out.push(n);
            }
            RULE_NODE => {
                // §624 running height and depth take the box's
                let mut ht = g.height(p);
                let mut dp = g.depth(p);
                if g.is_running(ht) {
                    ht = g.height(this_box);
                }
                if g.is_running(dp) {
                    dp = g.depth(this_box);
                }
                out.push(leaf(NodeKind::Rule, cur_h, 0, g.width(p), ht, dp));
                cur_h += g.width(p);
            }
            GLUE_NODE => {
                // §625, §626
                let wd = glue.size(g, p);
                let leaders = leaders_of(g, p);
                let mut n = leaf(NodeKind::Glue { leaders }, cur_h, 0, wd, 0, 0);
                if let Some(l) = leaders {
                    let lb = g.leader_ptr(p);
                    if l.content == LeaderContent::Rule {
                        n.height = g.height(lb);
                        n.depth = g.depth(lb);
                        if g.is_running(n.height) {
                            n.height = g.height(this_box);
                        }
                        if g.is_running(n.depth) {
                            n.depth = g.depth(this_box);
                        }
                    } else {
                        n.height = g.height(lb);
                        n.depth = g.depth(lb);
                        n.children
                            .push(box_node(g, lb, 0, g.shift_amount(lb), tables));
                    }
                }
                cur_h += wd;
                out.push(n);
            }
            KERN_NODE => {
                out.push(leaf(NodeKind::Kern, cur_h, 0, g.width(p), 0, 0));
                cur_h += g.width(p);
            }
            LIGATURE_NODE => {
                // §652 the ligature's character
                let l = g.lig_char(p);
                let n = glyph(g, g.font(l), g.character(l), cur_h, 0, tables);
                cur_h += n.width;
                out.push(n);
            }
            WHATSIT_NODE if g.subtype(p) == SPECIAL_NODE => {
                // §622, §1366 out_what, §1368 at the current point
                let s = tables.special(p);
                out.push(leaf(NodeKind::Special(s), cur_h, 0, 0, 0, 0));
            }
            t => {
                // math nodes move right by their width (§622, §1447)
                let wd = if t == MATH_NODE { g.width(p) } else { 0 };
                out.push(leaf(NodeKind::Other(other_kind(t)), cur_h, 0, wd, 0, 0));
                cur_h += wd;
            }
        }
        p = g.link(p);
    }
    out
}

/// §629–§637 the contents of vlist box `this_box`, positioned as
/// `vlist_out` moves `cur_v` down from the box's top.
/// Example: `\vbox{\hbox{a}\hbox{b}}` -> two boxes, the second below the first.
fn vlist(g: &Globals, this_box: i32, tables: &mut Tables) -> Vec<Node> {
    let mut glue = GlueSetter::new(g, this_box);
    let mut out = Vec::new();
    let mut cur_v = -g.height(this_box); // top_edge
    let mut p = g.list_ptr(this_box);
    while p != NULL {
        if g.is_char_node(p) {
            // §631 confusion("vlistout") in TeX; never in a built box
            p = g.link(p);
            continue;
        }
        match g.type_(p) {
            HLIST_NODE | VLIST_NODE => {
                // §632
                cur_v += g.height(p);
                out.push(box_node(g, p, g.shift_amount(p), cur_v, tables));
                cur_v += g.depth(p);
            }
            RULE_NODE => {
                // §633 running width takes the box's
                let mut wd = g.width(p);
                if g.is_running(wd) {
                    wd = g.width(this_box);
                }
                let (ht, dp) = (g.height(p), g.depth(p));
                out.push(leaf(NodeKind::Rule, 0, cur_v + ht, wd, ht, dp));
                cur_v += ht + dp;
            }
            GLUE_NODE => {
                // §634, §635
                let size = glue.size(g, p);
                let leaders = leaders_of(g, p);
                let mut n = leaf(NodeKind::Glue { leaders }, 0, cur_v, 0, 0, size);
                if let Some(l) = leaders {
                    let lb = g.leader_ptr(p);
                    n.width = g.width(lb);
                    if l.content == LeaderContent::Rule {
                        if g.is_running(n.width) {
                            n.width = g.width(this_box);
                        }
                    } else {
                        n.children
                            .push(box_node(g, lb, g.shift_amount(lb), g.height(lb), tables));
                    }
                }
                cur_v += size;
                out.push(n);
            }
            KERN_NODE => {
                out.push(leaf(NodeKind::Kern, 0, cur_v, 0, 0, g.width(p)));
                cur_v += g.width(p);
            }
            WHATSIT_NODE if g.subtype(p) == SPECIAL_NODE => {
                // §631, §1366 out_what, §1368 at (left_edge, cur_v)
                let s = tables.special(p);
                out.push(leaf(NodeKind::Special(s), 0, cur_v, 0, 0, 0));
            }
            t => out.push(leaf(NodeKind::Other(other_kind(t)), 0, cur_v, 0, 0, 0)),
        }
        p = g.link(p);
    }
    out
}
