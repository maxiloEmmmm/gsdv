//! 检查 Markdown 里某种图的围栏块（feature `term`）：解析 → 布局 → 按宽度渲染 → 自检。
//! 前端（`mermaid::validate`、`g6::validate`）传入自己的语言名与解析函数；`validate` 工具（termchart、mermaid 的示例）
//! 与 gsdv 的 `chart-check` 共用。

use crate::diag::{Diagnostic, Error};
use crate::markdown::{Block, fenced_blocks};
use crate::term::TermDiagram;
use crate::{Diagram, Parsed, check};

/// 一个块的检查结果。
#[derive(Debug, Clone)]
pub struct BlockReport {
    /// 围栏所在行（从 1 开始）。
    pub line: usize,
    /// 图类型（`flowchart` / `sequenceDiagram` / `g6`），解析失败时为空。
    pub kind: &'static str,
    /// 解析 / 布局错误（行号已换算成 Markdown 文件里的行号）。
    pub error: Option<String>,
    /// 警告（同上）。
    pub warnings: Vec<String>,
    /// 布局自检发现的问题（框重叠等，属于本库的 bug）。
    pub issues: Vec<String>,
    /// 渲染需要的宽度（列）。
    pub needed_width: usize,
    /// 是否放进了 `width`。
    pub fits: bool,
    /// 预览（纯文字或 ANSI）。
    pub preview: Option<String>,
}

impl BlockReport {
    /// 没有错误；`strict` 时警告与自检问题也算失败。
    pub fn ok(&self, strict: bool) -> bool {
        self.error.is_none() && self.issues.is_empty() && (!strict || self.warnings.is_empty())
    }

    /// 只有错误的报告（引用本身出错）。示例：`failed(3, "d/x.mmd: file not found")`。
    fn failed(line: usize, message: String) -> BlockReport {
        BlockReport {
            line,
            kind: "",
            error: Some(message),
            warnings: Vec::new(),
            issues: Vec::new(),
            needed_width: 0,
            fits: true,
            preview: None,
        }
    }
}

/// 块引用的外部文件（`file=`）读出来的源码。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct External {
    /// 写在围栏里的文件名（报告里的前缀）。
    pub name: String,
    /// 文件内容（图的源码）。
    pub source: String,
}

/// 把块内的行号换算成文件里的行号（块内第 1 行在围栏下一行）。
fn shift(d: &Diagnostic, fence_line: usize) -> String {
    let mut d = d.clone();
    if d.line > 0 {
        d.line += fence_line;
    }
    d.to_string()
}

/// 检查 Markdown 里所有 ```` ```lang ```` 块。每个块先交给 `resolve`：`None` = 检查块内源码；`Some(Ok)` = 检查引用
/// 文件的源码（错误与警告的行号是文件里的行号，前面加 `文件名: `）；`Some(Err)` = 引用本身的错误。
/// `preview`：0 不出预览，1 纯文字，2 ANSI。
///
/// 为什么文件解析交给宿主：引用的安全规则（只读工作区 / Markdown 目录内的普通文件、大小上限、不读 URL）
/// 在宿主的图表引用解析器里，本 crate 不依赖它。
///
/// 示例：`check_markdown_with(md, "mermaid", &mermaid::parse, 100, 0, |_| None)` -> 每个 mermaid 块一份报告。
pub fn check_markdown_with(
    markdown: &str,
    lang: &str,
    parse: &dyn Fn(&str) -> Result<Parsed, Error>,
    width: usize,
    preview: u8,
    resolve: impl Fn(&Block) -> Option<Result<External, String>>,
) -> Vec<BlockReport> {
    fenced_blocks(markdown, lang)
        .into_iter()
        .map(|b| match resolve(&b) {
            None => check_source(parse(&b.source), b.line, width, preview),
            Some(Err(message)) => BlockReport::failed(b.line, message),
            Some(Ok(ext)) => {
                let mut report = check_source(parse(&ext.source), 0, width, preview);
                report.line = b.line;
                let prefix = |s: &mut String| *s = format!("{}: {s}", ext.name);
                if let Some(e) = report.error.as_mut() {
                    prefix(e);
                }
                report.warnings.iter_mut().for_each(prefix);
                report
            }
        })
        .collect()
}

/// 检查一份解析结果：`fence_line` 是源码在文件里的起始行减 1（单独的文件传 0）。
///
/// 示例：`check_source(mermaid::parse("flowchart LR\nA-->B"), 0, 80, 1)` -> 没有错误、带纯文字预览的报告。
pub fn check_source(
    parsed: Result<Parsed, Error>,
    fence_line: usize,
    width: usize,
    preview: u8,
) -> BlockReport {
    let mut report = BlockReport {
        line: fence_line,
        kind: "",
        error: None,
        warnings: Vec::new(),
        issues: Vec::new(),
        needed_width: 0,
        fits: true,
        preview: None,
    };
    let mut d = match parsed.map(TermDiagram::new) {
        Ok(d) => d,
        Err(e) => {
            report.error = Some(shift(e.diagnostic(), fence_line));
            return report;
        }
    };
    report.kind = match d.parsed().diagram {
        Diagram::Flowchart(_) => "flowchart",
        Diagram::Sequence(_) => "sequenceDiagram",
        Diagram::Network(_) => "g6",
    };
    report.warnings = d.warnings().iter().map(|w| shift(w, fence_line)).collect();
    let (attempt, text) = match d.render(width) {
        Ok(r) => {
            report.needed_width = r.needed_width;
            report.fits = r.fits;
            let text = match preview {
                1 => Some(r.grid.to_plain()),
                2 => Some(r.grid.to_ansi()),
                _ => None,
            };
            (r.attempt, text)
        }
        Err(e) => {
            report.error = Some(shift(e.diagnostic(), fence_line));
            return report;
        }
    };
    report.preview = text;
    if let Ok(geom) = d.geometry(attempt) {
        let geom = geom.clone();
        let mut issues = match &d.parsed().diagram {
            Diagram::Flowchart(f) => check::flowchart_issues(f, &geom),
            Diagram::Sequence(s) => {
                let mut v = check::geometry_issues(&geom);
                v.extend(crate::sequence::check_layout(s, &geom));
                v
            }
            Diagram::Network(_) => check::geometry_issues(&geom),
        };
        // 字符格对齐只要求正交走线的图（flowchart / 序列图）；节点-边图的斜边是盲文点，端点不在格线上。
        if !matches!(d.parsed().diagram, Diagram::Network(_)) {
            issues.extend(check::grid_issues(&geom));
        }
        report.issues = issues;
    }
    report
}
