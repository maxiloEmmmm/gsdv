//! A box's draw list into the instruction model: specials parsed, the
//! containers they open and close nested, TeX positions made relative
//! to the enclosing container.

use super::content::parse_ops;
use super::model::Op;
use super::special::{Special, parse_special};
use crate::DrawItem;
use crate::dvips_color::ColorSpecial;

/// The kind of an open container, with what its op needs at the end.
enum Kind {
    /// The box's top level (never closed by a special).
    Top,
    /// `gsdv1:begin`.
    Picture,
    /// `gsdv1:box` with its matrix.
    TextBox([f64; 6]),
    /// `gsdv1:smask` with width, height, depth.
    SoftMask(i32, i32, i32),
    /// `gsdv1:group` with bounding box, isolated, knockout.
    Group([f64; 4], bool, bool),
}

/// An open container.
struct Frame {
    /// What it is.
    kind: Kind,
    /// Its origin, absolute sp.
    x: i32,
    /// Its origin, absolute sp (y down).
    y: i32,
    /// Its instructions so far.
    ops: Vec<Op>,
}

impl Frame {
    /// The finished container as an op of its parent, whose origin is
    /// `(px, py)`. Example: a picture at (5, 0) in a parent at (0, 0) ->
    /// `Picture { x: 5, y: 0, .. }`.
    fn into_op(self, px: i32, py: i32) -> Op {
        let (x, y, ops) = (self.x - px, self.y - py, self.ops);
        match self.kind {
            Kind::Top | Kind::Picture => Op::Picture { x, y, ops },
            Kind::TextBox(matrix) => Op::TextBox { x, y, matrix, ops },
            Kind::SoftMask(width, height, depth) => Op::SoftMask {
                x,
                y,
                width,
                height,
                depth,
                ops,
            },
            Kind::Group(bbox, isolated, knockout) => Op::Group {
                x,
                y,
                bbox,
                isolated,
                knockout,
                ops,
            },
        }
    }

    /// The name of the special that closes it. Example: `TextBox` -> `"ebox"`.
    fn closer(&self) -> &'static str {
        match self.kind {
            Kind::Top => "",
            Kind::Picture => "end",
            Kind::TextBox(_) => "ebox",
            Kind::SoftMask(..) => "esmask",
            Kind::Group(..) => "egroup",
        }
    }
}

/// The instructions of a draw list (absolute sp, as
/// [`crate::MathBox::draw_list`] gives them) whose specials' texts are
/// `specials`. Unknown or unbalanced specials become
/// [`Op::Unsupported`]; containers left open at the end are closed and
/// reported the same way.
/// Example: `[Special(gsdv1:begin), Special(gsdv1:pdf 0 0 m 1 1 l S),
/// Special(gsdv1:end)]` -> `[Picture { x: 0, y: 0, ops: [MoveTo, LineTo, Stroke] }]`.
pub fn parse<S: AsRef<str>>(items: &[DrawItem], specials: &[S]) -> Vec<Op> {
    let mut stack = vec![Frame {
        kind: Kind::Top,
        x: 0,
        y: 0,
        ops: Vec::new(),
    }];
    for item in items {
        let top = stack.last_mut().expect("the top level stays");
        let (ox, oy) = (top.x, top.y);
        match *item {
            DrawItem::Glyph { x, y, font, code } => top.ops.push(Op::Glyph {
                x: x - ox,
                y: y - oy,
                font,
                code,
            }),
            DrawItem::Rule {
                x,
                y,
                width,
                height,
            } => top.ops.push(Op::Rule {
                x: x - ox,
                y: y - oy,
                width,
                height,
            }),
            DrawItem::Special { x, y, special } => {
                special_item(&mut stack, x, y, specials[special].as_ref());
            }
        }
    }
    while stack.len() > 1 {
        let f = stack.pop().expect("len > 1");
        let msg = format!("missing gsdv1:{}", f.closer());
        let parent = stack.last_mut().expect("len >= 1");
        let op = f.into_op(parent.x, parent.y);
        parent.ops.push(op);
        parent.ops.push(Op::Unsupported(msg));
    }
    stack.pop().map(|f| f.ops).unwrap_or_default()
}

/// Applies one special at absolute `(x, y)` to the container stack.
/// Example: `gsdv1:ebox` with a text box on top -> the box becomes an op
/// of its parent.
fn special_item(stack: &mut Vec<Frame>, x: i32, y: i32, text: &str) {
    let open = |kind| Frame {
        kind,
        x,
        y,
        ops: Vec::new(),
    };
    let top = stack.last_mut().expect("the top level stays");
    let (dx, dy) = (x - top.x, y - top.y);
    match parse_special(text) {
        Special::Begin => stack.push(open(Kind::Picture)),
        Special::Box(m) => stack.push(open(Kind::TextBox(m))),
        Special::SoftMask(w, h, d) => stack.push(open(Kind::SoftMask(w, h, d))),
        Special::Group(bbox, i, k) => stack.push(open(Kind::Group(bbox, i, k))),
        s @ (Special::End | Special::EndBox | Special::EndSoftMask | Special::EndGroup) => {
            let matches = matches!(
                (s, &top.kind),
                (Special::End, Kind::Picture)
                    | (Special::EndBox, Kind::TextBox(_))
                    | (Special::EndSoftMask, Kind::SoftMask(..))
                    | (Special::EndGroup, Kind::Group(..))
            );
            if matches {
                let f = stack.pop().expect("a container is open");
                let parent = stack.last_mut().expect("the top level stays");
                let op = f.into_op(parent.x, parent.y);
                parent.ops.push(op);
            } else {
                top.ops
                    .push(Op::Unsupported(format!("unbalanced {}", text.trim())));
            }
        }
        // dvipdfmx's `pdf:code`: in the container's user space, wherever
        // TeX put the special (a `Q` may come at another position than its
        // `q`, e.g. after a box inside \pgfsys@beginscope … \pgfsys@endscope).
        Special::Pdf(ops) => top.ops.extend(parse_ops(ops)),
        Special::Shade(width, height, shading) => top.ops.push(Op::Shading {
            x: dx,
            y: dy,
            width,
            height,
            shading,
        }),
        Special::Mark(name) => top.ops.push(Op::Mark {
            x: dx,
            y: dy,
            name: name.to_string(),
        }),
        Special::Color(c) => {
            // A color not understood (a dvips name) is reported; its push
            // still pushes, so that the matching pop leaves the outer color.
            if matches!(c, ColorSpecial::Push(None) | ColorSpecial::Set(None)) {
                top.ops.push(Op::Unsupported(text.trim().to_string()));
            }
            match c {
                ColorSpecial::Push(c) => top.ops.push(Op::ColorPush(c)),
                ColorSpecial::Pop => top.ops.push(Op::ColorPop),
                ColorSpecial::Set(Some(c)) => top.ops.push(Op::ColorSet(c)),
                ColorSpecial::Set(None) => {}
            }
        }
        Special::Unsupported(t) => top.ops.push(Op::Unsupported(t)),
    }
}
