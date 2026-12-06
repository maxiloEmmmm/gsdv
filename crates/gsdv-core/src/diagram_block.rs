/// 解析 / 布局错误（带块内行列与改法建议）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiagramError {
    /// 块内行号（从 1 开始；0 表示没有位置）。
    pub line: usize,
    /// 列号（从 1 开始）。
    pub col: usize,
    /// 原因。
    pub message: String,
    /// 改法建议。
    pub hint: Option<String>,
}

/// 围栏块的图语言。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DiagramLang {
    /// ```` ```mermaid ````：flowchart / sequenceDiagram 文字图。
    Mermaid,
    /// ```` ```g6 ````：G6 v5 options JSON（节点-边图，可交互）。
    G6,
}
impl DiagramError {
    pub fn from_termdiagram(error: &::diagram::diag::Error) -> Self {
        let d = error.diagnostic();
        Self {
            line: d.line,
            col: d.col,
            message: d.message.clone(),
            hint: d.hint.clone(),
        }
    }

    /// 错误框正文：`line 3:5 · 原因` 与下一行的 `hint: …`。
    ///
    /// 示例：`line 2:9 · unclosed "["` + `hint: close it with "]"`。
    pub fn text(&self) -> String {
        let mut out = if self.line > 0 {
            format!("line {}:{} · {}", self.line, self.col, self.message)
        } else {
            self.message.clone()
        };
        if let Some(hint) = &self.hint {
            out.push_str("\nhint: ");
            out.push_str(hint);
        }
        out
    }
}
impl DiagramLang {
    /// 围栏 info 的第一个词 -> 语言。示例：`g6 file=a.json` -> `Some(G6)`；`json` -> `None`。
    pub fn of_fence(info: &str) -> Option<DiagramLang> {
        if ::diagram::markdown::is_lang(info, "mermaid") {
            Some(DiagramLang::Mermaid)
        } else if ::diagram::markdown::is_lang(info, "g6") {
            Some(DiagramLang::G6)
        } else {
            None
        }
    }

    /// 语言名（错误框标题、代码块回退）。示例：`G6` -> `"g6"`。
    pub fn name(self) -> &'static str {
        match self {
            DiagramLang::Mermaid => "mermaid",
            DiagramLang::G6 => "g6",
        }
    }
}

/// 判断围栏 info 是否为图块（```` ```mermaid ```` 或 ```` ```g6 ````）。
///
/// 示例：`g6 file=a.json` -> true；`chart` -> false。
pub fn is_diagram_fence(info: &str) -> bool {
    DiagramLang::of_fence(info).is_some()
}

/// 错误框标题：写明是哪种图、哪个块（`file=` 的文件名或内联源码）。
///
/// 示例：`(Mermaid, Some("d/a.mmd"))` -> `mermaid error · d/a.mmd`；`(G6, None)` -> `g6 error`。
pub fn error_title(lang: DiagramLang, file: Option<&str>) -> String {
    match file {
        Some(file) => format!("{} error · {file}", lang.name()),
        None => format!("{} error", lang.name()),
    }
}
