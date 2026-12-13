//! 一个 Live Panel 的公式文档：面板里全部 md 块的公式按面板顺序（块树先序）排成一份 LaTeX 文档。
//!
//! - 块 1 的 `\newcommand` 在块 3 里可用：公式键沿面板顺序链下去（`markdown_math::chain_key`），
//!   块 k 变了只让 k 及其后的公式换键，排版服务只排后缀（引擎前缀复用）。
//! - 每份 md 块各自在后台解析、公式从 0 编号；[`PanelMath::sync`] 按面板顺序接着重新编号
//!   （`number_math_from`），于是绘制时块里公式的序号就是面板文档里的序号，
//!   md 块与文档预览走同一个 `PreviewRenderContext { math }`。
//! - 第一个还没解析完的 md 块之后的公式不提交（它们的上下文还不完整），显示为排版中。
//! - 状态归 `LivePanelView` 所有；排版任务与 forget 由 app 交给 `math_service`。

use crate::workspace::markdown_math::MarkdownMath;
use crate::workspace::markdown_preview::{self, MarkdownBlock};
use crate::workspace::math_service::{FormulaKey, FormulaResult, MathJob, MathTarget};
use std::sync::Arc;

/// 一个面板的公式文档。
#[derive(Debug)]
pub(crate) struct PanelMath {
    /// 面板文档键（作用域 + 面板 id），也是排版服务里的归属。
    doc: String,
    /// 全面板公式的状态（序号是面板内序号）。
    math: MarkdownMath,
}

/// 面板公式文档交给排版服务的工作（app 在同步 / 合并事件后取走）。
#[derive(Debug, Default)]
pub(crate) struct PanelMathWork {
    /// 不再显示的面板文档（服务丢掉它排队的任务）。
    pub(crate) forget: Vec<MathTarget>,
    /// 最新一份排版任务（同一面板新的覆盖旧的）。
    pub(crate) job: Option<MathJob>,
}

/// 面板文档键。示例：`panel_doc("/ws", "build")` -> `"/ws\u{1f}build"`。
pub(crate) fn panel_doc(scope: &str, panel: &str) -> String {
    format!("{scope}\u{1f}{panel}")
}

impl PanelMath {
    /// 空文档。示例：`PanelMath::new(panel_doc("/ws", "p"))`。
    pub(crate) fn new(doc: String) -> PanelMath {
        PanelMath {
            doc,
            math: MarkdownMath::default(),
        }
    }

    /// 文档键。示例：`PanelMath::new("/ws\u{1f}p".into()).doc()` -> `"/ws\u{1f}p"`。
    pub(crate) fn doc(&self) -> &str {
        &self.doc
    }

    /// 排版服务里的归属。示例：文档 `"/ws\u{1f}p"` -> `MathTarget::LivePanel { key: "/ws\u{1f}p" }`。
    pub(crate) fn target(&self) -> MathTarget {
        MathTarget::LivePanel {
            key: self.doc.clone(),
        }
    }

    /// 绘制读的公式状态。
    pub(crate) fn math(&self) -> &MarkdownMath {
        &self.math
    }

    /// 按面板顺序的 md 块解析结果（`None` = 还没解析完）重新编号并同步；公式键列表变了时返回排版任务。
    /// 编号覆盖全部已解析的块；提交的公式只到第一个没解析完的块之前。
    /// 示例：块 `[$a$]`、`[$b$ $c$]` -> 序号 0 / 1、2，任务 `[a, b, c]`；
    /// 块 `[$a$]`、未解析、`[$c$]` -> `c` 编号 1，任务 `[a]`。
    pub(crate) fn sync<'a>(
        &mut self,
        blocks: impl IntoIterator<Item = Option<&'a mut Vec<MarkdownBlock>>>,
    ) -> Option<MathJob> {
        let mut next = 0;
        let mut complete = true;
        let mut sources = Vec::new();
        for parsed in blocks {
            let Some(parsed) = parsed else {
                complete = false;
                continue;
            };
            next = markdown_preview::number_math_from(parsed, next);
            if complete {
                sources.extend(markdown_preview::collect_math(parsed));
            }
        }
        let (generation, formulas) = self.math.sync(&sources)?;
        Some(MathJob {
            target: self.target(),
            generation,
            formulas,
        })
    }

    /// 合并排版结果（键对得上的才收）。返回是否有公式变化。
    /// 示例：块 3 的 `f:\R\to\R` 排好 -> `true`，下一帧画出公式。
    pub(crate) fn apply_typeset(&mut self, results: Vec<(FormulaKey, FormulaResult)>) -> bool {
        self.math.apply_typeset(results)
    }

    /// 当前代数报告排版资源不可用。返回是否接收。示例：资源缺失 -> 公式显示源码。
    pub(crate) fn apply_unavailable(&mut self, generation: u64, reason: Arc<str>) -> bool {
        self.math.apply_unavailable(generation, reason)
    }
}
