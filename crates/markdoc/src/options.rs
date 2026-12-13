//! pulldown-cmark 解析选项的唯一来源。

use pulldown_cmark::Options;

/// gsdv 全部 Markdown 解析共用的 pulldown-cmark 选项（唯一来源），只由 [`crate::parse`] 使用；
/// 消费者从 `parse` 取事件，不直接构造 `Parser`。
///
/// CJK 友好强调让全角标点旁的 `**` 能闭合；`$…$` / `$$…$$` 解析成公式事件
/// （`InlineMath` / `DisplayMath`），gsdv 的收紧规则见 [`crate::parse`]。
/// 示例：`**TFM（TeX Font Metric）**是一个文件` -> 粗体 `TFM（TeX Font Metric）` + 文本 `是一个文件`。
pub(crate) fn parse_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_SMART_PUNCTUATION
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_GFM
        | Options::ENABLE_CJK_FRIENDLY_EMPHASIS
        | Options::ENABLE_MATH
}
