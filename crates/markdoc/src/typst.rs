//! ```` ```typst ```` 围栏：Typst 块。GUI 用 Typst 编译器（库）把块体编成一份独立文档并光栅成图，
//! TUI 显示粗体占位 [`TYPST_PLACEHOLDER`]；哪些围栏算 Typst 块只在这里决定。
//!
//! 块体原样交给 Typst（不包装、不去空白），Typst 报错的位置就是块体里的位置。页面设置（宽高随内容、
//! 无边距、透明底、正文 10pt）由 GUI 的 Typst 库默认样式给出，块里的 `#set page(..)` 照常覆盖它。

/// 终端里代替每个 Typst 块的一行文字（粗体显示）；Live Panel 的宽度测量按它计宽。
///
/// 示例：```` ```typst ```` 块 -> 终端显示一行 `[Typst@gui]`。
pub const TYPST_PLACEHOLDER: &str = "[Typst@gui]";

/// 围栏 info 是不是 Typst 块：第一个词是 `typst`（不分大小写）。
///
/// 示例：`"typst"`、`"Typst page"` -> `true`；`"typ"`、`"typstx"` -> `false`。
pub fn is_typst_fence(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("typst"))
}
