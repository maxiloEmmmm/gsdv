//! pulldown-cmark 解析选项的唯一来源。

use pulldown_cmark::Options;

/// gsdv 全部 Markdown 解析共用的 pulldown-cmark 选项（唯一来源）：GUI 预览、TUI 排版、
/// Live Panel 测量、图片路径收集与 chart 检查都调用它，保证同一段文字在各处解析一致。
///
/// CJK 友好强调让全角标点旁的 `**` 能闭合。
/// 示例：`**TFM（TeX Font Metric）**是一个文件` -> 粗体 `TFM（TeX Font Metric）` + 文本 `是一个文件`。
pub fn parse_options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_SMART_PUNCTUATION
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_GFM
        | Options::ENABLE_CJK_FRIENDLY_EMPHASIS
}
