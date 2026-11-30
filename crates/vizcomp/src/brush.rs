//! 框选（G2 brushFilter / brushXFilter / brushYFilter / brushHighlight）：拖动的状态迁移，以及松开后
//! 把框换成视口窗口。框在哪个视图、开没开框选、框里有哪些图元由图表判断。
//!
//! 状态是宿主的 `Option<(起点, 终点)>`（后端坐标，`u16` 格 / 像素）。

use crate::viewport::{self, Window};

/// 拖动中的一步。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// 开始拖动（图表已确认此处可以框选）。
    Start((u16, u16)),
    /// 指针移到这里。
    Move((u16, u16)),
    /// 松开。
    End,
}

/// 框选状态迁移：返回新的框（`Some(None)` 表示结束框选、清除；`None` 表示不变——没有进行中的框选
/// 时的移动 / 松开）。
///
/// 例：`on(None, Start((3, 4))) -> Some(Some(((3, 4), (3, 4))))`；
/// `on(Some(((3, 4), (3, 4))), Move((9, 9))) -> Some(Some(((3, 4), (9, 9))))`；`on(None, End) -> None`
#[allow(clippy::type_complexity)]
pub fn on(
    cur: Option<((u16, u16), (u16, u16))>,
    step: Step,
) -> Option<Option<((u16, u16), (u16, u16))>> {
    match (cur, step) {
        (_, Step::Start(p)) => Some(Some((p, p))),
        (Some((a, _)), Step::Move(p)) => Some(Some((a, p))),
        (Some(_), Step::End) => Some(None),
        (None, _) => None,
    }
}

/// 松开后的过滤窗口：框在当前窗口 `cur` 里的归一化区间 `[u, v]`（先排序、各自夹到 `[0, 1]`）换成
/// 定义域里的新窗口。
///
/// 例：`span(None, 0.75, 0.25) -> (0.25, 0.75)`；`span(Some((0.5, 1.0)), 0.0, 0.5) -> (0.5, 0.75)`
pub fn span(cur: Option<Window>, u: f64, v: f64) -> Window {
    let (lo, hi) = (u.min(v).clamp(0.0, 1.0), u.max(v).clamp(0.0, 1.0));
    viewport::compose(cur, lo, hi)
}
