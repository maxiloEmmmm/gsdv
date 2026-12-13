//! The typeset formula as plain data: a tree of TeX's nodes with sizes
//! and positions in scaled points (sp, 1pt = 65536sp).
//!
//! Coordinates follow TeX's DVI output (tex.web §619–§637): `x` grows to
//! the right, `y` grows downwards. Every node has a reference point
//! `(x, y)` relative to its parent box's reference point (for a box or a
//! glyph: the left end of its baseline) and occupies
//! `[x, x+width] × [y-height, y+depth]`. Vertical glue and kerns put
//! their reference point at their top and extend `depth` downwards.

/// A typeset formula: the box TeX built, and the fonts its glyphs use.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MathBox {
    /// The outer box (`\box0`), at `(0, 0)`.
    pub root: Node,
    /// The fonts that glyphs refer to by index.
    pub fonts: Vec<Font>,
    /// The texts of the `\special`s that [`NodeKind::Special`] nodes refer
    /// to by index, as §1368 `special_out` writes them to a DVI file.
    pub specials: Vec<String>,
}

/// A TFM font as TeX loaded it (§549).
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Font {
    /// The TFM name (`font_name`), e.g. `cmmi10`.
    pub name: String,
    /// The design size in sp (`font_dsize`).
    pub design_size: i32,
    /// The size it is used at in sp (`font_size`).
    pub size: i32,
}

/// One node of the box tree.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Node {
    /// What the node is.
    pub kind: NodeKind,
    /// Reference point, right of the parent's, in sp.
    pub x: i32,
    /// Reference point, below the parent's, in sp.
    pub y: i32,
    /// Width in sp (for glue and kerns in a horizontal list: the space
    /// they take after glue setting).
    pub width: i32,
    /// Height above the reference point in sp.
    pub height: i32,
    /// Depth below the reference point in sp (for glue and kerns in a
    /// vertical list: the space they take).
    pub depth: i32,
    /// Contents of a box; a box-leaders glue holds its leader box here.
    pub children: Vec<Node>,
}

/// The kinds of nodes (tex.web §133–§159).
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum NodeKind {
    /// A horizontal box (`hlist_node`).
    HBox,
    /// A vertical box (`vlist_node`).
    VBox,
    /// A character (a `char_node`, or a ligature's character).
    Glyph {
        /// Index into [`MathBox::fonts`].
        font: usize,
        /// The character code in the font.
        code: u8,
    },
    /// A rule (`rule_node`); running dimensions are already resolved.
    Rule,
    /// Glue (`glue_node`), with its size after glue setting.
    Glue {
        /// Leaders; `MathBox::draw_list` replicates box leaders.
        leaders: Option<Leaders>,
    },
    /// A kern (`kern_node`).
    Kern,
    /// A `\special` (§1341 `whatsit_node` of subtype `special_node`),
    /// which takes no space; a graphics driver's drawing instructions
    /// (PGF's `pgfsys` drivers) are specials at the current point.
    /// Index into [`MathBox::specials`].
    Special(usize),
    /// A node that takes no space in the drawing (or, for `Math`, only
    /// its width).
    Other(OtherKind),
}

/// Leaders on a glue node (§149, §626, §635).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Leaders {
    /// `\leaders`, `\cleaders` or `\xleaders`.
    pub kind: LeaderKind,
    /// What is repeated over the glue's space.
    pub content: LeaderContent,
}

/// The kinds of leaders (§149 `a_leaders`, `c_leaders`, `x_leaders`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeaderKind {
    /// `\leaders`: aligned boxes.
    Aligned,
    /// `\cleaders`: centered boxes.
    Centered,
    /// `\xleaders`: expanded boxes.
    Expanded,
}

/// What leaders repeat.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LeaderContent {
    /// A rule: one rule fills the glue (the glue node's size is the rule's).
    Rule,
    /// A box: the glue node's only child, at its position for one copy.
    Box,
}

/// Nodes that do not draw anything.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum OtherKind {
    /// `math_node` (`\mathsurround`), which moves right by its width.
    Math,
    /// `penalty_node`.
    Penalty,
    /// `whatsit_node` other than a `\special` (`\write`, `\openout`,
    /// `\closeout`, language).
    Whatsit,
    /// `mark_node`.
    Mark,
    /// `ins_node`.
    Insert,
    /// `adjust_node`.
    Adjust,
    /// `disc_node`, which does not print within a box (§622).
    Discretionary,
    /// `unset_node` or any other node `hlist_out`/`vlist_out` skip.
    Unset,
}

impl MathBox {
    /// Width of the formula's box in sp. Example: `$x$` -> the width of
    /// `x` in `cmmi10`.
    pub fn width(&self) -> i32 {
        self.root.width
    }

    /// Height of the formula's box in sp.
    pub fn height(&self) -> i32 {
        self.root.height
    }

    /// Depth of the formula's box in sp.
    pub fn depth(&self) -> i32 {
        self.root.depth
    }

    /// The font of a glyph node, `None` for other nodes.
    /// Example: a glyph of `cmmi10` -> `Some(Font { name: "cmmi10", .. })`.
    pub fn font_of(&self, node: &Node) -> Option<&Font> {
        match node.kind {
            NodeKind::Glyph { font, .. } => self.fonts.get(font),
            _ => None,
        }
    }

    /// The text of a special node, `None` for other nodes.
    /// Example: the node of `\special{pdf:code 0 g}` -> `Some("pdf:code 0 g")`.
    pub fn special_of(&self, node: &Node) -> Option<&str> {
        match node.kind {
            NodeKind::Special(i) => self.specials.get(i).map(String::as_str),
            _ => None,
        }
    }
}

impl Node {
    /// The node's outer rectangle `(left, top, right, bottom)` in sp when
    /// its parent's reference point is at `(px, py)`, normalized so that
    /// `left<=right` and `top<=bottom`.
    /// Example: glyph at `(10, 0)`, `w=5 h=7 d=2`, parent `(0,0)` -> `(10,-7,15,2)`.
    pub fn rect(&self, px: i32, py: i32) -> (i32, i32, i32, i32) {
        let (x, y) = (px + self.x, py + self.y);
        let (l, r) = (x, x + self.width);
        let (t, b) = (y - self.height, y + self.depth);
        (l.min(r), t.min(b), l.max(r), t.max(b))
    }
}
