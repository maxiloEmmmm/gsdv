//! 修订标记（track changes）：插入的文字写在 `<ins>…</ins>` 里，删除的写在 `<del>…</del>` 里，
//! 都是 CommonMark 行内 HTML，解析后是成对的 `Event::InlineHtml`。写法与识别都只在这里：
//! 生成方（文档变更视图）用这里的常量写，GUI 预览与终端渲染用 [`mark`] 认，插入画绿色，
//! 删除画红色加删除线。
//!
//! 示例：`超时 <del>30</del><ins>60</ins> 秒` -> 「超时 」、删除的「30」、插入的「60」、「 秒」。

/// 插入段开始。
pub const INS_OPEN: &str = "<ins>";
/// 插入段结束。
pub const INS_CLOSE: &str = "</ins>";
/// 删除段开始。
pub const DEL_OPEN: &str = "<del>";
/// 删除段结束。
pub const DEL_CLOSE: &str = "</del>";

/// 一个修订标记。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// `<ins>`：之后的文字是插入的。
    InsOpen,
    /// `</ins>`。
    InsClose,
    /// `<del>`：之后的文字是删除的。
    DelOpen,
    /// `</del>`。
    DelClose,
}

/// 行内 HTML 是不是修订标记（不分大小写，忽略首尾空白）。
///
/// 示例：`"<ins>"` -> `Some(Mark::InsOpen)`；`"</DEL>"` -> `Some(Mark::DelClose)`；`"<b>"` -> `None`。
pub fn mark(html: &str) -> Option<Mark> {
    let tag = html.trim();
    [
        (INS_OPEN, Mark::InsOpen),
        (INS_CLOSE, Mark::InsClose),
        (DEL_OPEN, Mark::DelOpen),
        (DEL_CLOSE, Mark::DelClose),
    ]
    .into_iter()
    .find(|(text, _)| tag.eq_ignore_ascii_case(text))
    .map(|(_, mark)| mark)
}
