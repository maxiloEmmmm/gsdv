//! ```` ```tikz ```` 围栏：TikZ 图块。GUI 用 TeX（texmath 的 TikZ 快照，`Mode::Text`）排版并绘制，
//! TUI 显示粗体占位 [`TIKZ_PLACEHOLDER`]；哪些围栏算图块、交给 TeX 的源码是什么，都只在这里决定。
//!
//! 规范规则（[`tikz_source`]）：块体自带图环境时原样排版——含 `\begin{tikzpicture}` 或
//! `\begin{pgfpicture}`，或以 `\tikz` 命令开头（`\tikz \draw …;`）；否则块体是图的内容，
//! 包进 `\begin{tikzpicture}` … `\end{tikzpicture}`。LLM 通常写完整环境（前面可以有
//! `\usetikzlibrary`、`\tikzset`），只写内容（`\draw (0,0) -- (1,1);`）也能排。块体首尾空白不排
//! （行尾换行在水平模式里是一个空格，会把图撑宽）。
//!
//! 图块不进文字流：块体是一份独立的 TeX 源码，不是 Markdown。

/// 终端里代替每个 TikZ 图块的一行文字（粗体显示）；Live Panel 的宽度测量按它计宽。
///
/// 示例：```` ```tikz ```` 块 -> 终端显示一行 `[TikZ@gui]`。
pub const TIKZ_PLACEHOLDER: &str = "[TikZ@gui]";

/// 包装块体时加在前面的环境开头。
const BEGIN: &str = "\\begin{tikzpicture}\n";

/// 包装块体时加在后面的环境结尾。
const END: &str = "\n\\end{tikzpicture}";

/// 围栏 info 是不是 TikZ 图块：第一个词是 `tikz`（不分大小写）。
///
/// 示例：`"tikz"`、`"TikZ scale=2"` -> `true`；`"tikzcd"`、`"latex"` -> `false`。
pub fn is_tikz_fence(info: &str) -> bool {
    info.split_whitespace()
        .next()
        .is_some_and(|word| word.eq_ignore_ascii_case("tikz"))
}

/// 一个图块交给 TeX 的源码，及其与块体的字符位置对应。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TikzSource {
    /// texmath 的输入（`Mode::Text`）。
    pub tex: String,
    /// `tex` 里块体文字之前的字符数（包装时是环境开头的长度）。
    prefix: usize,
    /// 块体开头被去掉的空白字符数。
    skipped: usize,
}

impl TikzSource {
    /// `tex` 里的字符位置（texmath 报错的位置）换成块体里的字符位置；落在包装部分时夹到块体两端。
    ///
    /// 示例：块体 `"\\draw x;"` 包装后，`tex` 位置 `20 + 6` -> 块体位置 6；位置 3（环境开头里）-> 0。
    pub fn body_position(&self, position: usize) -> usize {
        position.saturating_sub(self.prefix) + self.skipped
    }
}

/// 按规范规则（见模块文档）把块体变成 TeX 源码。
///
/// 示例：`"\\begin{tikzpicture}\\draw (0,0)--(1,0);\\end{tikzpicture}\n"` -> 原样（去掉行尾换行）；
/// `"\\draw (0,0) -- (1,0);\n"` -> `"\\begin{tikzpicture}\n\\draw (0,0) -- (1,0);\n\\end{tikzpicture}"`。
pub fn tikz_source(body: &str) -> TikzSource {
    let trimmed = body.trim();
    let skipped = body[..body.len() - body.trim_start().len()].chars().count();
    if has_picture(trimmed) {
        return TikzSource {
            tex: trimmed.to_string(),
            prefix: 0,
            skipped,
        };
    }
    TikzSource {
        tex: format!("{BEGIN}{trimmed}{END}"),
        prefix: BEGIN.chars().count(),
        skipped,
    }
}

/// 块体自带图环境：含 `\begin{tikzpicture}` / `\begin{pgfpicture}`，或以 `\tikz` 命令开头
/// （后面不是字母：`\tikzset`、`\tikzstyle` 不算）。
///
/// 示例：`"\\tikz[scale=2] \\draw x;"` -> `true`；`"\\tikzset{a/.style={}}\n\\draw x;"` -> `false`。
fn has_picture(body: &str) -> bool {
    if body.contains("\\begin{tikzpicture}") || body.contains("\\begin{pgfpicture}") {
        return true;
    }
    body.strip_prefix("\\tikz")
        .is_some_and(|rest| !rest.starts_with(|c: char| c.is_ascii_alphabetic()))
}
