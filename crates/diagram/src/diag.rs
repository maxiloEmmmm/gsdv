//! 诊断信息（错误与警告）和不可信输入的上限。
//!
//! Markdown 文件是不可信输入：源码大小、节点 / 边 / 消息数、嵌套深度、标签长度都有上限，
//! 超过时返回带位置的错误，而不是让解析或布局跑上几秒、吃掉几 GB 内存。

use std::fmt;

/// 严重程度。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Severity {
    /// 无法继续：整张图不渲染。
    Error,
    /// 可以渲染，但有内容被忽略或降级。
    Warning,
}

/// 警告的类别，便于宿主统计或按类别过滤。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum WarningKind {
    /// 能解析但这个后端不支持（如 `click` 交互、配置指令），已忽略。
    Ignored,
    /// 不认识的写法，已跳过这一行或这一部分。
    Unknown,
    /// 支持的写法里用了不支持的取值，已换成最接近的支持值（如未知的节点形状）。
    Degraded,
}

/// 一条诊断：行列从 1 开始，按字符计列。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// 严重程度。
    pub severity: Severity,
    /// 警告类别（错误时为 `Unknown`）。
    pub kind: WarningKind,
    /// 行号（从 1 开始；0 表示与位置无关）。
    pub line: usize,
    /// 列号（从 1 开始，按字符计）。
    pub col: usize,
    /// 说明。
    pub message: String,
    /// 改法建议。
    pub hint: Option<String>,
}

impl Diagnostic {
    /// 错误。
    pub fn error(line: usize, col: usize, message: impl Into<String>) -> Diagnostic {
        Diagnostic {
            severity: Severity::Error,
            kind: WarningKind::Unknown,
            line,
            col,
            message: message.into(),
            hint: None,
        }
    }

    /// 警告。
    pub fn warning(
        kind: WarningKind,
        line: usize,
        col: usize,
        message: impl Into<String>,
    ) -> Diagnostic {
        Diagnostic {
            severity: Severity::Warning,
            kind,
            line,
            col,
            message: message.into(),
            hint: None,
        }
    }

    /// 附上改法建议。
    pub fn hint(mut self, hint: impl Into<String>) -> Diagnostic {
        self.hint = Some(hint.into());
        self
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = match self.severity {
            Severity::Error => "error",
            Severity::Warning => "warning",
        };
        if self.line > 0 {
            write!(
                f,
                "{tag}: line {}, column {}: {}",
                self.line, self.col, self.message
            )?;
        } else {
            write!(f, "{tag}: {}", self.message)?;
        }
        if let Some(hint) = &self.hint {
            write!(f, " (hint: {hint})")?;
        }
        Ok(())
    }
}

/// 解析或布局失败。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Error(pub Diagnostic);

impl Error {
    /// 带位置的错误。
    pub fn at(line: usize, col: usize, message: impl Into<String>) -> Error {
        Error(Diagnostic::error(line, col, message))
    }

    /// 附上改法建议。
    pub fn hint(self, hint: impl Into<String>) -> Error {
        Error(self.0.hint(hint))
    }

    /// 诊断信息。
    pub fn diagnostic(&self) -> &Diagnostic {
        &self.0
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for Error {}

/// 不可信输入的上限。默认值足够写任何手工图；宿主可以收紧。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// 源码字节数。
    pub max_source_bytes: usize,
    /// flowchart 节点数（含子图）。
    pub max_nodes: usize,
    /// flowchart 边数（`A & B --> C & D` 按展开后的条数计）。
    pub max_edges: usize,
    /// sequenceDiagram 的语句数（消息、注释、激活、片段边界）。
    pub max_messages: usize,
    /// sequenceDiagram 参与者数。
    pub max_participants: usize,
    /// 子图 / 片段嵌套深度。
    pub max_depth: usize,
    /// 单个标签的字符数（超过时截断并警告）。
    pub max_label_chars: usize,
    /// 布局时的分层图规模（真实节点 + 长边的虚拟节点）。
    pub max_layout_nodes: usize,
    /// 渲染出的字符格数（宽 × 高）。
    pub max_cells: usize,
}

impl Default for Limits {
    fn default() -> Limits {
        Limits {
            max_source_bytes: 256 * 1024,
            max_nodes: 2_000,
            max_edges: 5_000,
            max_messages: 5_000,
            max_participants: 200,
            max_depth: 24,
            max_label_chars: 1_000,
            max_layout_nodes: 60_000,
            max_cells: 4_000_000,
        }
    }
}
