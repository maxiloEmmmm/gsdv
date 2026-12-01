//! mermaid 前端：`flowchart` / `graph` 与 `sequenceDiagram` 的手写解析，产出 [`diagram`] 的图模型。
//!
//! ```text
//! 源码 ──source::prepare（上限、frontmatter、%%{init}%%、图类型）──▶ 解析 ──▶ diagram::Parsed（模型 + 配置 + 警告）
//! ```
//!
//! 布局与绘制不在这里：`diagram::layout` 排版，`diagram::term::TermDiagram`（终端）与
//! `diagram::egui::layout` + `eguidiagram`（GUI）画。Markdown 是不可信输入，解析时按
//! [`diagram::diag::Limits`] 设上限，超出返回带行列与建议的错误。
//!
//! 示例：`mermaid::parse("flowchart LR\nA-->B")` -> 两个节点、一条边的 `Parsed`；
//! `mermaid::parse("flowchart LR\nA[x")` -> 带行列的错误。

pub mod config;
pub mod flowchart;
pub mod markdown;
pub mod sequence;
pub mod source;
#[cfg(feature = "validate")]
pub mod validate;

use diagram::diag::{Error, Limits};
use diagram::{Diagram, DiagramKind, Parsed};

/// 用默认上限解析。示例：`parse("sequenceDiagram\nA->>B: hi")` -> 两个参与者、一条消息。
pub fn parse(src: &str) -> Result<Parsed, Error> {
    parse_with(src, &Limits::default())
}

/// 按 `limits` 解析。示例：`max_nodes = 1` 时两个节点的图 -> 超过节点上限的错误。
pub fn parse_with(src: &str, limits: &Limits) -> Result<Parsed, Error> {
    let prepared = source::prepare(src, limits)?;
    let mut warnings = prepared.warnings.clone();
    let (diagram, title) = match prepared.kind {
        // 预处理只认出 flowchart / sequence；节点-边图来自 G6 前端。
        DiagramKind::Network => {
            return Err(diagram::diag::Error::at(1, 1, "not a mermaid diagram type"));
        }
        DiagramKind::Flowchart => (
            Diagram::Flowchart(flowchart::parse(&prepared, limits, &mut warnings)?),
            prepared.title.clone(),
        ),
        DiagramKind::Sequence => {
            let seq = sequence::parse(&prepared, limits, &mut warnings)?;
            let title = seq.title.clone().or(prepared.title.clone());
            (Diagram::Sequence(seq), title)
        }
    };
    Ok(Parsed {
        diagram,
        title,
        warnings,
        config: prepared.config.clone(),
    })
}
