//! ```` ```svg ```` 围栏：画板。大模型用 SVG 随便画，每次给整份；解析、比较、光栅都归 `svgboard`，
//! 桌面版与网页画同一份，终端只有一行占位（[`crate::fence::GUI_ONLY`]）。哪些围栏是画板只在这里决定。

/// 围栏 info 是不是画板：第一个词是 `svg`（不分大小写）。
///
/// 示例：`"svg"`、`"SVG file=plan.svg"` -> `true`；`"svgx"`、`"xml"` -> `false`。
pub fn is_svg_fence(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("svg"))
}
