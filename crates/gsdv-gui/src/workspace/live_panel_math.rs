//! 一个 Live Panel 的公式文档：面板里全部 md 块的公式按面板顺序（块树先序）排成一份 LaTeX 文档。
//!
//! - 块 1 的 `\newcommand` 在块 3 里可用：公式键沿面板顺序链下去（`markdown_math::chain_key`），
//!   块 k 变了只让 k 及其后的公式换键，排版服务只排后缀（引擎前缀复用）。
//! - 每份 md 块各自在后台解析、公式从 0 编号；[`PanelMath::sync`] 按面板顺序接着重新编号
//!   （`number_math_from`），于是绘制时块里公式的序号就是面板文档里的序号，
//!   md 块与文档预览走同一个 `PreviewRenderContext { math }`。
//! - 第一个还没解析完的 md 块之后的公式不提交（它们的上下文还不完整），显示为排版中。
//! - ```` ```tikz ```` 图块同样按面板顺序编号（`number_tikz_from`），是面板的另一份 TeX 文档
//!   （TikZ 快照，与公式文档分开），走同样的前缀与提交规则。
//! - ```` ```typst ```` 块同样按面板顺序编号（`number_typst_from`）；每块是一份独立的 Typst 文档，
//!   提交规则相同（第一个没解析完的块之前），键只看块体。
//! - 状态归 `LivePanelView` 所有；排版任务与 forget 由 app 交给 `math_service`（公式、TikZ、Typst 各一个服务）。

use crate::workspace::markdown_math::MarkdownMath;
use crate::workspace::markdown_preview::{self, MarkdownBlock};
use crate::workspace::math_service::{
    FormulaKey, FormulaResult, MathJob, MathTarget, TypesetResult,
};
use crate::workspace::tikz_picture::Picture;
use crate::workspace::typst_doc::TypstDoc;
use std::sync::Arc;

/// 一个面板的公式文档。
#[derive(Debug)]
pub(crate) struct PanelMath {
    /// 面板文档键（作用域 + 面板 id），也是排版服务里的归属。
    doc: String,
    /// 全面板公式的状态（序号是面板内序号）。
    math: MarkdownMath,
    /// 全面板 TikZ 图的状态（序号是面板内图序号）。
    tikz: MarkdownMath<Picture>,
    /// 全面板 Typst 块的状态（序号是面板内 Typst 块序号）。
    typst: MarkdownMath<TypstDoc>,
}

/// 面板公式文档交给排版服务的工作（app 在同步 / 合并事件后取走）。
#[derive(Debug, Default)]
pub(crate) struct PanelMathWork {
    /// 不再显示的面板文档（服务丢掉它排队的任务）。
    pub(crate) forget: Vec<MathTarget>,
    /// 最新一份公式排版任务（同一面板新的覆盖旧的）。
    pub(crate) job: Option<MathJob>,
    /// 最新一份 TikZ 图排版任务（同上）。
    pub(crate) tikz_job: Option<MathJob>,
    /// 最新一份 Typst 块编译任务（同上）。
    pub(crate) typst_job: Option<MathJob>,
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
            tikz: MarkdownMath::default(),
            typst: MarkdownMath::default(),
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

    /// 绘制读的 TikZ 图状态。
    pub(crate) fn tikz(&self) -> &MarkdownMath<Picture> {
        &self.tikz
    }

    /// 绘制读的 Typst 块状态。
    pub(crate) fn typst(&self) -> &MarkdownMath<TypstDoc> {
        &self.typst
    }

    /// 按面板顺序的 md 块解析结果（`None` = 还没解析完）重新编号公式与图并同步；键列表变了时把排版任务
    /// 写进 `work`（覆盖未取走的旧任务）。编号覆盖全部已解析的块；提交的只到第一个没解析完的块之前。
    /// 示例：块 `[$a$]`、`[$b$ $c$]` -> 序号 0 / 1、2，公式任务 `[a, b, c]`；
    /// 块 `[$a$]`、未解析、`[$c$]` -> `c` 编号 1，公式任务 `[a]`；块里一个 ```` ```tikz ```` -> 图任务 `[它]`；
    /// ```` ```typst ```` 同理进 Typst 任务。
    pub(crate) fn sync<'a>(
        &mut self,
        blocks: impl IntoIterator<Item = Option<&'a mut Vec<MarkdownBlock>>>,
        work: &mut PanelMathWork,
    ) {
        let (mut next, mut next_picture, mut next_typst) = (0, 0, 0);
        let mut complete = true;
        let (mut sources, mut pictures, mut typst) = (Vec::new(), Vec::new(), Vec::new());
        for parsed in blocks {
            let Some(parsed) = parsed else {
                complete = false;
                continue;
            };
            next = markdown_preview::number_math_from(parsed, next);
            next_picture = markdown_preview::number_tikz_from(parsed, next_picture);
            next_typst = markdown_preview::number_typst_from(parsed, next_typst);
            if complete {
                sources.extend(markdown_preview::collect_math(parsed));
                pictures.extend(markdown_preview::collect_tikz(parsed));
                typst.extend(markdown_preview::collect_typst(parsed));
            }
        }
        if let Some((generation, formulas)) = self.math.sync(&sources) {
            work.job = Some(MathJob {
                target: self.target(),
                generation,
                formulas,
            });
        }
        if let Some((generation, formulas)) = self.tikz.sync(&pictures) {
            work.tikz_job = Some(MathJob {
                target: self.target(),
                generation,
                formulas,
            });
        }
        if let Some((generation, formulas)) = self.typst.sync(&typst) {
            work.typst_job = Some(MathJob {
                target: self.target(),
                generation,
                formulas,
            });
        }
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

    /// 合并 TikZ 图的排版结果（键对得上的才收）。返回是否有图变化。
    /// 示例：块 2 的图排好 -> `true`，下一帧画出图大小的区域。
    pub(crate) fn apply_tikz_typeset(
        &mut self,
        results: Vec<(FormulaKey, TypesetResult<Picture>)>,
    ) -> bool {
        self.tikz.apply_typeset(results)
    }

    /// 当前代数报告 TikZ 资源不可用。返回是否接收。示例：TikZ 快照建不出来 -> 图显示源码。
    pub(crate) fn apply_tikz_unavailable(&mut self, generation: u64, reason: Arc<str>) -> bool {
        self.tikz.apply_unavailable(generation, reason)
    }

    /// 合并 Typst 块的编译结果（键对得上的才收）。返回是否有块变化。
    /// 示例：块 2 的 Typst 块编好 -> `true`，下一帧画出纸卡片。
    pub(crate) fn apply_typst_typeset(
        &mut self,
        results: Vec<(FormulaKey, TypesetResult<TypstDoc>)>,
    ) -> bool {
        self.typst.apply_typeset(results)
    }

    /// 当前代数报告 Typst 不可用。返回是否接收。示例：Typst 起不来 -> 块显示源码。
    pub(crate) fn apply_typst_unavailable(&mut self, generation: u64, reason: Arc<str>) -> bool {
        self.typst.apply_unavailable(generation, reason)
    }
}
