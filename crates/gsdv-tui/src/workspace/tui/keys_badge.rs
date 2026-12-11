//! TUI 预览（与 Live Panel md 块）里可交互图的键盘模式徽标：位置、点击判定与绘制（按格）。
//!
//! G2 图表（```` ```chart ````）与图块（```` ```mermaid ```` / ```` ```g6 ````）共用这一份：点 / 拖图本身不改焦点，
//! 键盘模式只经可交互区域第一行右侧的徽标进入 / 退出（路由见 `ChartPointer::press_keys_badge`）。徽标在指针
//! 在图上或已进入时显示；文字归 `vizcomp::keys_badge`（与 GUI 共用），两侧各补一格内边距。
//!
//! 示例：区域 `(10, 5, 40)`、没进入、指针在图上 -> 第 5 行 44..50 列画 ` keys `。

use super::*;

/// 徽标底色用的空白（比最长的徽标长）：按徽标宽度取前缀，绘制不分配字符串。
const BLANK: &str = "                ";

/// 徽标在屏幕上的位置：可交互区域 `(x, y, width)` 第一行的右侧，返回 `(x, y, 宽)`；区域太窄（放不下徽标再留
/// 4 列）时没有徽标。绘制与点击判定共用。
///
/// 示例：区域 `(10, 5, 40)`、没进入 -> `Some((44, 5, 6))`；区域宽 8 -> `None`。
pub(super) fn place(x: u16, y: u16, width: u16, focused: bool) -> Option<(u16, u16, u16)> {
    let w = vizcomp::keys_badge::label(focused).chars().count() as u16 + 2;
    (width >= w + 4).then(|| (x + width - w, y, w))
}

/// 屏幕格 `(column, row)` 是否在区域 `(x, y, width)` 的徽标上。
///
/// 示例：区域 `(10, 5, 40)`、没进入 -> `(46, 5)` 为真，`(46, 6)` 为假。
pub(super) fn hit(x: u16, y: u16, width: u16, focused: bool, column: u16, row: u16) -> bool {
    place(x, y, width, focused)
        .is_some_and(|(bx, by, w)| row == by && (bx..bx + w).contains(&column))
}

/// 画徽标（`focused` 或 `hovered` 时）：没进入时深蓝底浅蓝字（与选中元素的浅蓝底区分开），进入后白字蓝底。
/// 返回画出的位置 `(x, y, 宽)`，没画时 `None`（调用方据此把按键提示排在徽标左边）。
///
/// 示例：`draw(lines, (10, 5, 40), true, false)` -> 第 5 行 38..50 列画 ` keys · Esc `，返回 `Some((38, 5, 12))`。
pub(super) fn draw(
    lines: &mut [RenderLine],
    (x, y, width): (u16, u16, u16),
    focused: bool,
    hovered: bool,
) -> Option<(u16, u16, u16)> {
    if !(focused || hovered) {
        return None;
    }
    let (bx, by, w) = place(x, y, width, focused)?;
    let (fg, bg) = if focused {
        ((255, 255, 255), (37, 99, 235))
    } else {
        ((191, 219, 254), (30, 58, 138))
    };
    styled_overlay_text(lines, by, bx, &BLANK[..usize::from(w)], fg, bg, false);
    styled_overlay_text(
        lines,
        by,
        bx + 1,
        vizcomp::keys_badge::label(focused),
        fg,
        bg,
        false,
    );
    Some((bx, by, w))
}
