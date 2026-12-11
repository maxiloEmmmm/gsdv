//! 键盘模式徽标：可交互的图（G2 图表、G6 / mermaid 图示）右上角的小徽标，是进入 / 退出图的键盘模式的唯一入口。
//!
//! 规则（两个后端相同）：点 / 拖图本身只做交互（选中、tooltip、图例、刷选、平移），不改键盘焦点；徽标在指针
//! 在图上或已进入键盘模式时显示，按下它进入 / 退出；进入后 Esc、点别处也退出。图太窄时没有徽标。
//!
//! 这里只放两个后端共用的文字；位置与绘制各后端自己算（终端按格、egui 按像素，见 gsdv-tui 的
//! `tui/keys_badge.rs` 与 egui-kit 的 `helper::keys_badge`）。
//!
//! 示例：`label(false) -> "keys"`，`label(true) -> "keys · Esc"`。

/// 徽标文字：`[没进入时, 进入后]`。终端后端两侧各补一个空格作内边距。
pub const LABELS: [&str; 2] = ["keys", "keys · Esc"];

/// 键盘模式是否进入时的徽标文字。
///
/// 适用场景：两个后端画徽标、量徽标宽度。示例：`label(true) -> "keys · Esc"`。
pub fn label(focused: bool) -> &'static str {
    LABELS[usize::from(focused)]
}
