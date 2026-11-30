//! 图元的高亮 / 选中分组（G2 `elementHighlight` / `elementSelect` 及 `ByColor` / `ByX`）与键盘焦点顺序。
//!
//! 图元由图表给出（实现 [`Member`]）；这里只决定「哪些图元算一组」「焦点按什么顺序移动」。
//! 哪个交互开着、开了几个（终端每个开着的变体都发一次，egui 按 ByColor > ByX > 自身取第一个）
//! 由各后端决定：两个后端的规则本来就不同，不统一。

use std::collections::HashSet;
use std::sync::Arc;

/// 分组方式。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    /// 只有图元自己（`elementHighlight` / `elementSelect`）。
    Element,
    /// 颜色通道的值相同（`…ByColor`）。
    Color,
    /// x 通道的值相同（`…ByX`）。
    X,
}

impl By {
    /// 高亮交互的名字。例：`By::Color.highlight() -> "elementHighlightByColor"`
    pub fn highlight(self) -> &'static str {
        match self {
            By::Element => "elementHighlight",
            By::Color => "elementHighlightByColor",
            By::X => "elementHighlightByX",
        }
    }

    /// 选中交互的名字。例：`By::X.select() -> "elementSelectByX"`
    pub fn select(self) -> &'static str {
        match self {
            By::Element => "elementSelect",
            By::Color => "elementSelectByColor",
            By::X => "elementSelectByX",
        }
    }
}

/// 可分组、可获得焦点的图元（由图表的图元类型实现）。
pub trait Member {
    /// 通道值的类型（比较是否同组用）。
    type Value: PartialEq;
    /// 图元的 key（选中、高亮、焦点都按它记）。
    fn key(&self) -> &Arc<str>;
    /// 所在视图（只在同一视图里分组）。
    fn view(&self) -> usize;
    /// 颜色通道的值。
    fn color_value(&self) -> &Self::Value;
    /// x 通道的值。
    fn x_value(&self) -> &Self::Value;
    /// 包围盒左上角（按位置排焦点顺序用）。
    fn corner(&self) -> (f64, f64);
    /// 是否有 tooltip 内容（按位置排焦点时只取有内容的图元）。
    fn has_tip(&self) -> bool;
}

/// 与 `of` 同组的图元 key。`By::Element` 直接是 `of` 自己的 key：egui 的列式项不在图元表里，
/// 不能靠遍历找到自己；终端的 `of` 本就来自图元表，遍历的结果也只有它的 key，两者一致。
///
/// 例：`group(all, a, By::Color)` -> 与 `a` 同视图、颜色值相同的所有图元 key；`By::Element -> {a.key}`
pub fn group<'a, M: Member + 'a>(
    all: impl IntoIterator<Item = &'a M>,
    of: &M,
    by: By,
) -> HashSet<Arc<str>> {
    if by == By::Element {
        return HashSet::from([of.key().clone()]);
    }
    all.into_iter()
        .filter(|e| e.view() == of.view())
        .filter(|e| match by {
            By::Color => e.color_value() == of.color_value(),
            _ => e.x_value() == of.x_value(),
        })
        .map(|e| e.key().clone())
        .collect()
}

/// 键盘焦点的顺序。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FocusOrder {
    /// 终端：只取有 tooltip 内容的图元，按（视图，左边，上边）排序；←→ 到头停住。
    Position,
    /// egui：全部图元按图元表的序号；←→ 到头绕回。
    Index,
}

/// 按 `order` 排好的焦点序列。
///
/// 例：`Position`，图元（视图 0，x 5）、（视图 0，x 1）、（无内容）-> `[x 1, x 5]`；`Index` -> 原顺序全部
pub fn focus_order<M: Member>(all: &[M], order: FocusOrder) -> Vec<&M> {
    match order {
        FocusOrder::Index => all.iter().collect(),
        FocusOrder::Position => {
            let mut v: Vec<&M> = all.iter().filter(|e| e.has_tip()).collect();
            // 稳定排序：位置相同的保持图元表顺序。
            v.sort_by(|a, b| {
                let (ax, ay) = a.corner();
                let (bx, by) = b.corner();
                a.view()
                    .cmp(&b.view())
                    .then(ax.total_cmp(&bx))
                    .then(ay.total_cmp(&by))
            });
            v
        }
    }
}

/// 焦点在长度 `len` 的序列里移一步：没有焦点时到第一个；`wrap` 时到头绕回（egui），否则停住（终端）。
/// 要求 `len > 0`。
///
/// 例：`step(3, Some(2), true, true) -> 0`；`step(3, Some(2), true, false) -> 2`；`step(3, None, false, _) -> 0`
pub fn step(len: usize, current: Option<usize>, forward: bool, wrap: bool) -> usize {
    match (current, forward, wrap) {
        (None, _, _) => 0,
        (Some(i), true, true) => (i + 1) % len,
        (Some(i), false, true) => (i + len - 1) % len,
        (Some(i), true, false) => (i + 1).min(len - 1),
        (Some(i), false, false) => i.saturating_sub(1),
    }
}

/// 终端 ↑↓：与 `cur` 同视图、左边相差不到一格的图元（同一 x 位置的各系列），按上边排序（稳定）。
///
/// 例：`order` 里 `a (x 3, y 9)`、`b (x 3.5, y 2)`、`c (x 8)`，`cur = a` -> `[b, a]`
pub fn same_column<'a, M: Member>(order: &[&'a M], cur: &M) -> Vec<&'a M> {
    let (cx, _) = cur.corner();
    let mut same: Vec<&M> = order
        .iter()
        .copied()
        .filter(|e| e.view() == cur.view() && (e.corner().0 - cx).abs() < 1.0)
        .collect();
    same.sort_by(|a, b| a.corner().1.total_cmp(&b.corner().1));
    same
}

/// 序列里 key 为 `key` 的位置（按 key 的内容比较）。例：`[a, b, c]` 里找 `"b"` -> `Some(1)`
pub fn position<M: Member>(order: &[&M], key: &str) -> Option<usize> {
    order.iter().position(|e| &**e.key() == key)
}
