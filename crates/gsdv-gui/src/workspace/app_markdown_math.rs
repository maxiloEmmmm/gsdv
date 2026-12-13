//! 预览公式的 AppEvent 处理：解析结果到达时同步公式状态并提交排版，排版结果到达时按归属合并
//! （文档预览 -> 文档状态，Live Panel -> 面板公式文档，见 `live_panel_math`）。
//!
//! 状态在 `markdown_math`，排版在 `math_service` 的线程上；这里只合并状态、提交任务。

use super::app_markdown_chart::invalidate_preview_metrics;
use super::*;
use crate::workspace::math_service::{FormulaKey, FormulaResult, MathJob, MathTarget};

impl GsdvGuiApp {
    /// 按文档最新解析结果同步公式（`MarkdownParsed` / `DocumentLoaded` 之后调用）：公式键列表变了时
    /// 提交一份排版任务（按 workspace 路径归属）。
    /// 示例：文档新增 `$x^2$` -> 提交 `[x^2]`；内容没变 -> 什么都不做。
    pub(super) fn sync_document_math(&mut self, index: usize) {
        let Some(slot) = self.ctl.workspace.slots.get(index) else {
            return;
        };
        let workspace = slot.data.path.clone();
        let Some(view) = self.docs.get_mut(&slot.id) else {
            return;
        };
        let sources = markdown_preview::collect_math(&view.markdown_preview_blocks);
        let Some((generation, formulas)) = view.markdown_math.sync(&sources) else {
            return;
        };
        invalidate_preview_metrics(view);
        self.math.submit(MathJob {
            target: MathTarget::Document { workspace },
            generation,
            formulas,
        });
    }

    /// `MathTypeset` 处理：按归属合并结果；有公式变化时让预览重新测量（行高、块高可能变了）。
    /// 示例：文档的 `x^2` 排好 -> 下一帧画出公式。
    pub(super) fn apply_math_typeset(
        &mut self,
        target: MathTarget,
        _generation: u64,
        results: Vec<(FormulaKey, FormulaResult)>,
    ) {
        if let MathTarget::LivePanel { key } = &target {
            if self.live_panel_view.apply_math_typeset(key, results) {
                self.ctl.render_dirty = true;
            }
            return;
        }
        let Some(view) = self.math_document_view(&target) else {
            return;
        };
        if view.markdown_math.apply_typeset(results) {
            invalidate_preview_metrics(view);
            self.ctl.render_dirty = true;
        }
    }

    /// `MathUnavailable` 处理：记下原因（公式显示源码）。
    /// 示例：LaTeX 资源缺失 -> 公式显示源码，悬停说明原因。
    pub(super) fn apply_math_unavailable(
        &mut self,
        target: MathTarget,
        generation: u64,
        reason: Arc<str>,
    ) {
        log::warn!("formula rendering unavailable: {reason}");
        if let MathTarget::LivePanel { key } = &target {
            if self
                .live_panel_view
                .apply_math_unavailable(key, generation, reason)
            {
                self.ctl.render_dirty = true;
            }
            return;
        }
        let Some(view) = self.math_document_view(&target) else {
            return;
        };
        if view.markdown_math.apply_unavailable(generation, reason) {
            invalidate_preview_metrics(view);
            self.ctl.render_dirty = true;
        }
    }

    /// 文档归属 -> 它的 GUI 文档状态（workspace 已关闭时 `None`）。
    fn math_document_view(&mut self, target: &MathTarget) -> Option<&mut DesktopDocument> {
        let MathTarget::Document { workspace } = target else {
            return None;
        };
        let index = self.workspace_document_index(workspace)?;
        let id = self.ctl.workspace.slots.get(index)?.id;
        self.docs.get_mut(&id)
    }
}
