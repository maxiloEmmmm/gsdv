//! 节点与 combo 画出来占的框（输出单位）：渲染（[`super::layout`] 的第 3、4 步）与去重叠共用这一份度量。
//!
//! 框的度量只有一个所有者：节点框怎么取整、标签贴在哪、combo 的内边距（字符格里至少一格）与标签怎么占位，
//! 都在这里定义；去重叠通过 [`Boxes`]（`graphlayout::overlap::Frames`）拿到的就是画出来的框，嵌套多深都
//! 不会因为"布局以为的框比画出来的小"而累加误差。

use super::label::{anchor, around, radial, turn_about, turned_bounds};
use super::layout::{Measured, Units};
use super::{ComboShape, LabelTurn, NetCombo, NetLabel, Network};
use vizshape::geom::{Point, Rect, ShapeKind, Symbol};

/// 节点框：中心 `c`、尺寸 `size`（输出单位），字符格取整到格子。
///
/// 示例：字符格、中心 `(5, 2)`、尺寸 `(3, 2)` -> `(4, 1, 3, 2)`（`3.5` 取整到 `4`）。
pub(super) fn node_rect(c: Point, size: (f64, f64), u: Units) -> Rect {
    u.snap(Rect::new(
        c.x - size.0 / 2.0,
        c.y - size.1 / 2.0,
        size.0,
        size.1,
    ))
}

/// 标签的偏移（输出单位）：字符格里不偏（偏几个像素在格子里只会压线），GUI 用 G6 的 `labelOffsetX/Y`。
///
/// 示例：GUI、偏移 `(0, 4)` -> `(0, 4)`；字符格 -> `(0, 0)`。
pub(super) fn offset(l: &NetLabel, u: Units) -> (f64, f64) {
    let fin = |v: f64| if v.is_finite() { v } else { 0.0 };
    if u.cells {
        (0.0, 0.0)
    } else {
        (fin(l.offset.0), fin(l.offset.1))
    }
}

/// 节点标签（转之前）的框：按九宫格贴在节点框 `node` 外（或正中），字符格取整。
///
/// 示例：字符格、节点 `(4, 1, 3, 2)`、标签 6×1、`Bottom` -> `(3, 3, 6, 1)`（`2.5` 取整到 `3`）；
/// 一格的节点 `(4, 1, 1, 1)`、标签 3×1、`Right` -> `(6, 1, 3, 1)`。
pub(super) fn label_rect(node: Rect, l: &NetLabel, m: &Measured, u: Units) -> Rect {
    let mut rect = u.snap(around(node, m.size, l.placement, offset(l, u)));
    // 只有一个字符的节点没有边框隔着，左右两侧的文字留一格空。
    if u.cells && node.w <= 1.0 {
        if rect.x >= node.right() {
            rect.x += 1.0;
        } else if rect.right() <= node.x {
            rect.x -= 1.0;
        }
    }
    rect
}

/// 转过的节点标签（只在 GUI；字符格总是横排）：返回中心已就位的水平框与转角。`radial` 是径向标签用的
/// （第一个根节点的中心, 本节点是叶子）；本节点就是根或没有根时为 `None`，标签不转。
///
/// 示例：`LabelTurn::Element(0.5)`、标签框 `r` -> `r` 绕节点中心转 0.5 后的框与 0.5。
pub(super) fn turned(
    l: &NetLabel,
    m: &Measured,
    r: Rect,
    node: Rect,
    radial_root: Option<(Point, bool)>,
    u: Units,
) -> (Rect, f64) {
    if u.cells {
        return (r, 0.0);
    }
    match l.turn {
        LabelTurn::None | LabelTurn::AlongEdge => (r, 0.0),
        LabelTurn::Element(a) => (turn_about(r, node.center(), a, (0.0, 0.0)), a),
        LabelTurn::Label { angle, shift } => {
            (turn_about(r, anchor(r, l.placement), angle, shift), angle)
        }
        LabelTurn::Radial { offset } => match radial_root {
            Some((root, leaf)) => radial(node, m.size, root, offset, leaf),
            None => (r, 0.0),
        },
    }
}

/// 一个 combo 画出来的样子（输出单位）。
pub(super) struct ComboFrame {
    /// 框（GUI 的圆 combo 是圆的外接正方形）。
    pub(super) rect: Rect,
    /// 形状：GUI 的圆 combo 画成圆，其余（含字符格里的圆 combo）画成框。
    pub(super) kind: ShapeKind,
    /// 标签的框。
    pub(super) label: Option<Rect>,
    /// 整体占的框：框 ∪ 标签（父 combo 按它包住子 combo，去重叠按它推开兄弟）。
    pub(super) outer: Rect,
}

/// combo 的内边距（输出单位）：GUI 原样；字符格取整到格子且至少一格，否则成员的框线压在 combo 的框线上，
/// 取整后框边仍落在格子上。
///
/// 示例：字符格、10px、每列 8px -> `1`（1.25 取整）；0px -> `1`；GUI、10px -> `10`。
fn inset(px: f64, scale: f64, u: Units) -> f64 {
    let px = if px.is_finite() { px.max(0.0) } else { 0.0 };
    if u.cells {
        (px * scale).round().max(1.0)
    } else {
        px * scale
    }
}

/// combo 的框：成员的并 `inner` 四周加内边距（GUI 的圆 combo 取对角线为直径），标签 `label`（已测量）按
/// 九宫格贴在框外。
///
/// 示例：字符格、`inner (2, 2, 6, 3)`、内边距 10px（8px/列、16px/行）、标签 4×1 在下方 ->
/// 框 `(1, 1, 8, 5)`、标签 `(3, 6, 4, 1)`、整体 `(1, 1, 8, 6)`。
pub(super) fn combo_frame(
    combo: &NetCombo,
    inner: Rect,
    label: Option<&Measured>,
    u: Units,
) -> ComboFrame {
    let [pt, pr, pb, pl] = combo.padding;
    let (t, r, b, l) = (
        inset(pt, u.sy, u),
        inset(pr, u.sx, u),
        inset(pb, u.sy, u),
        inset(pl, u.sx, u),
    );
    let padded = Rect::new(inner.x - l, inner.y - t, inner.w + l + r, inner.h + t + b);
    let (rect, kind) = match (combo.shape, u.cells) {
        (ComboShape::Circle, false) => {
            let d = (padded.w.powi(2) + padded.h.powi(2)).sqrt();
            let cc = padded.center();
            (
                Rect::new(cc.x - d / 2.0, cc.y - d / 2.0, d, d),
                ShapeKind::Node(Symbol::Circle),
            )
        }
        // 字符格画不出大圆：圆 combo 也画成框。
        _ => (u.snap(padded), ShapeKind::Cluster),
    };
    let label = combo
        .label
        .as_ref()
        .zip(label)
        .map(|(l, m)| u.snap(around(rect, m.size, l.placement, offset(l, u))));
    let outer = label.map_or(rect, |lr| rect.union(&lr));
    ComboFrame {
        rect,
        kind,
        label,
        outer,
    }
}

/// 去重叠用的度量（输出单位）：节点框 ∪ 标签、combo 的整体框，与渲染用同一套函数算，
/// `graphlayout::overlap::separate_nested_by` 推开的就是画出来的框。
pub(super) struct Boxes<'a> {
    /// 图（节点标签、combo 的内边距 / 形状 / 标签）。
    pub(super) net: &'a Network,
    /// 节点框的尺寸（输出单位，字符格已是整格）。
    pub(super) sizes: &'a [(f64, f64)],
    /// 节点标签的测量结果（与 `net.nodes` 一一对应）。
    pub(super) node_labels: &'a [Option<Measured>],
    /// combo 标签的测量结果（与 `net.combos` 一一对应）。
    pub(super) combo_labels: &'a [Option<Measured>],
    /// 输出单位。
    pub(super) u: Units,
}

impl graphlayout::overlap::Frames for Boxes<'_> {
    /// 节点框 ∪ 标签（转过的按转后的外接框；径向标签依赖根节点的位置，这里按不转算）。
    ///
    /// 示例：字符格、中心 `(5, 2)`、尺寸 `(3, 2)`、6×1 的标签在下方 -> `(3, 1, 6, 3)`。
    fn node(&self, i: usize, c: graphlayout::Point) -> graphlayout::Rect {
        let size = self.sizes.get(i).copied().unwrap_or((0.0, 0.0));
        let r = node_rect(Point::new(c.x, c.y), size, self.u);
        let full = match (
            self.net.nodes.get(i).and_then(|n| n.label.as_ref()),
            self.node_labels.get(i).and_then(Option::as_ref),
        ) {
            (Some(l), Some(m)) => {
                let (lr, a) = turned(l, m, label_rect(r, l, m, self.u), r, None, self.u);
                r.union(&turned_bounds(lr, a))
            }
            _ => r,
        };
        graphlayout::Rect::new(full.x, full.y, full.w, full.h)
    }

    /// combo 的整体框（框 ∪ 标签）。
    ///
    /// 示例：见 [`combo_frame`]：`inner (2, 2, 6, 3)` -> `(1, 1, 8, 6)`。
    fn cluster(&self, c: usize, inner: graphlayout::Rect) -> graphlayout::Rect {
        let Some(combo) = self.net.combos.get(c) else {
            return inner;
        };
        let label = self.combo_labels.get(c).and_then(Option::as_ref);
        let inner = Rect::new(inner.x, inner.y, inner.w, inner.h);
        let o = combo_frame(combo, inner, label, self.u).outer;
        graphlayout::Rect::new(o.x, o.y, o.w, o.h)
    }
}
