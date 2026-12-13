//! Semantic equivalence of a picture typeset with the gsdv driver and
//! the dvipdfmx reference: both item lists parsed into
//! `texmath::pgf::Op`s (the reference after `translate`), fonts by name
//! and size, compared op by op.

use std::collections::HashMap;

use texmath::DrawItem;
use texmath::pgf::{Op, parse};

use crate::Item;

/// Fonts by `(name, size)`, numbered in order of first use, shared by
/// both sides of a comparison.
#[derive(Default)]
pub struct Fonts {
    /// `(name, size)` -> index.
    index: HashMap<(String, i64), usize>,
}

impl Fonts {
    /// The index of a font, new ones appended. Example: first font -> 0.
    fn of(&mut self, name: &str, size: i64) -> usize {
        let n = self.index.len();
        *self.index.entry((name.to_string(), size)).or_insert(n)
    }
}

/// The instructions of an item list. Example: `[s "gsdv1:begin", s "gsdv1:end"]`
/// -> `[Picture { x: 0, y: 0, ops: [] }]`.
pub fn ops_of(items: &[Item], fonts: &mut Fonts) -> Vec<Op> {
    let mut specials = Vec::new();
    let draw: Vec<DrawItem> = items
        .iter()
        .map(|it| match it {
            Item::Glyph(n, s, c, x, y) => DrawItem::Glyph {
                x: *x as i32,
                y: *y as i32,
                font: fonts.of(n, *s),
                code: *c as u8,
            },
            Item::Rule(x, y, w, h) => DrawItem::Rule {
                x: *x as i32,
                y: *y as i32,
                width: *w as i32,
                height: *h as i32,
            },
            Item::Special(x, y, t) => {
                specials.push(t.clone());
                DrawItem::Special {
                    x: *x as i32,
                    y: *y as i32,
                    special: specials.len() - 1,
                }
            }
        })
        .collect();
    parse(&draw, &specials)
}

/// `ops` without position marks, and how many there were. dvipdfmx
/// records `\pgfsys@markposition` with `\pdfsavepos` and a `\write` to
/// the aux file (no special; on rtex, which has no `\pdfsavepos`, not
/// at all), so marks have no counterpart in the reference.
/// Example: `[Mark, Save]` -> `([Save], 1)`.
pub fn without_marks(ops: Vec<Op>) -> (Vec<Op>, usize) {
    let mut marks = 0;
    let kept = ops
        .into_iter()
        .filter_map(|op| match op {
            Op::Mark { .. } => {
                marks += 1;
                None
            }
            Op::Picture { x, y, ops } => {
                let (ops, n) = without_marks(ops);
                marks += n;
                Some(Op::Picture { x, y, ops })
            }
            Op::TextBox { x, y, matrix, ops } => {
                let (ops, n) = without_marks(ops);
                marks += n;
                Some(Op::TextBox { x, y, matrix, ops })
            }
            Op::SoftMask {
                x,
                y,
                width,
                height,
                depth,
                ops,
            } => {
                let (ops, n) = without_marks(ops);
                marks += n;
                Some(Op::SoftMask {
                    x,
                    y,
                    width,
                    height,
                    depth,
                    ops,
                })
            }
            Op::Group {
                x,
                y,
                bbox,
                isolated,
                knockout,
                ops,
            } => {
                let (ops, n) = without_marks(ops);
                marks += n;
                Some(Op::Group {
                    x,
                    y,
                    bbox,
                    isolated,
                    knockout,
                    ops,
                })
            }
            other => Some(other),
        })
        .collect();
    (kept, marks)
}

/// One line per op, containers opening an indented block.
/// Example: `[Picture { ops: [Save] }]` -> `["Picture x=0 y=0", "  Save", "end"]`.
pub fn lines(ops: &[Op]) -> Vec<String> {
    let mut out = Vec::new();
    push_lines(ops, 0, &mut out);
    out
}

/// Appends the lines of `ops` at indentation `depth` (see [`lines`]).
/// Example: `[Save]`, 1 -> `["  Save"]`.
fn push_lines(ops: &[Op], depth: usize, out: &mut Vec<String>) {
    let pad = "  ".repeat(depth);
    for op in ops {
        let (head, inner) = match op {
            Op::Picture { x, y, ops } => (format!("Picture x={x} y={y}"), ops),
            Op::TextBox { x, y, matrix, ops } => (format!("TextBox x={x} y={y} {matrix:?}"), ops),
            Op::SoftMask {
                x,
                y,
                width,
                height,
                depth,
                ops,
            } => (
                format!("SoftMask x={x} y={y} {width} {height} {depth}"),
                ops,
            ),
            Op::Group {
                x,
                y,
                bbox,
                isolated,
                knockout,
                ops,
            } => (
                format!("Group x={x} y={y} {bbox:?} {isolated} {knockout}"),
                ops,
            ),
            other => {
                out.push(format!("{pad}{other:?}"));
                continue;
            }
        };
        out.push(format!("{pad}{head}"));
        push_lines(inner, depth + 1, out);
        out.push(format!("{pad}end"));
    }
}

/// `None` when the two op lists are equal, else where they first differ.
/// Example: `[Save]` vs `[Restore]` -> `Some("op 1 of 1/1: gsdv `Save` reference `Restore`")`.
pub fn difference(gsdv: &[Op], reference: &[Op]) -> Option<String> {
    if gsdv == reference {
        return None;
    }
    let (a, b) = (lines(gsdv), lines(reference));
    let k = a
        .iter()
        .zip(&b)
        .position(|(x, y)| x != y)
        .unwrap_or(a.len().min(b.len()));
    let show = |v: &[String]| {
        v.get(k)
            .map_or("<none>".to_string(), |s| s.trim().to_string())
    };
    Some(format!(
        "line {} of {}/{}: gsdv `{}` reference `{}`",
        k + 1,
        a.len(),
        b.len(),
        show(&a),
        show(&b)
    ))
}
