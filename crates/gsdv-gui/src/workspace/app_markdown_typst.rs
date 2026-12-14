//! 预览 Typst 块的 AppEvent 处理：解析结果到达时同步 Typst 块状态并提交编译（Typst 进程，`typst_process`），
//! 编译结果（`AppEvent::Typst`）到达时按归属合并（文档预览 -> 文档的 Typst 块状态，Live Panel -> 面板）。
//!
//! 每个 Typst 块是一份独立的 Typst 文档：块之间不共享定义，键只看块体，改一块只重编这一块。

use super::app_markdown_chart::invalidate_preview_metrics;
use super::*;
use crate::workspace::math_service::{MathJob, MathOutput, MathTarget};
use crate::workspace::typst_doc::TypstDoc;

impl GsdvGuiApp {
    /// 按文档最新解析结果同步 Typst 块（`MarkdownParsed` / `DocumentLoaded` 之后调用）：键列表变了时
    /// 提交一份编译任务（按 workspace 路径归属）。
    /// 示例：文档新增一个 ```` ```typst ```` 块 -> 提交 `[它的块体]`；内容没变 -> 什么都不做。
    pub(super) fn sync_document_typst(&mut self, index: usize) {
        let Some(slot) = self.ctl.workspace.slots.get(index) else {
            return;
        };
        let workspace = slot.data.path.clone();
        let Some(view) = self.docs.get_mut(&slot.id) else {
            return;
        };
        let sources = markdown_preview::collect_typst(&view.markdown_preview_blocks);
        let Some((generation, formulas)) = view.markdown_typst.sync(&sources) else {
            return;
        };
        invalidate_preview_metrics(view);
        self.typst.submit(MathJob {
            target: MathTarget::Document { workspace },
            generation,
            formulas,
        });
    }

    /// `TypstComponent` 处理：存下块上方的提示（就绪时清掉），提示变了时让预览重新测量（块高变了）；
    /// 变成就绪时重新同步全部文档与 Live Panel 的 Typst 块（报过“不可用”的会重新提交）。
    /// 示例：`Downloading(42)` -> 块上方 “Typst component downloading 42%”；`Ready` -> 块被编译、画出。
    pub(super) fn apply_typst_component(&mut self, status: typst_component::ComponentStatus) {
        let ready = status == typst_component::ComponentStatus::Ready;
        let notice = status.notice();
        if notice != self.typst_notice {
            self.typst_notice = notice;
            for view in self.docs.values_mut() {
                invalidate_preview_metrics(view);
            }
            self.ctl.render_dirty = true;
        }
        if ready {
            for index in 0..self.ctl.workspace.slots.len() {
                self.sync_document_typst(index);
            }
            self.live_panel_view.resync_math();
            self.submit_live_panel_math();
        }
    }

    /// `Typst` 处理：编译结果按键合并，资源不可用时记下原因（当前代数）；有可见变化时让预览重新测量
    /// （块高变了）。
    /// 示例：文档的块编好 -> 下一帧画出块大小的纸卡片；编译出错 -> 错误框加源码。
    pub(super) fn apply_typst_output(&mut self, output: MathOutput<TypstDoc>) {
        match output {
            MathOutput::Typeset {
                target: MathTarget::LivePanel { key },
                results,
                ..
            } => {
                if self.live_panel_view.apply_typst_typeset(&key, results) {
                    self.ctl.render_dirty = true;
                }
            }
            MathOutput::Typeset {
                target, results, ..
            } => {
                if let Some(view) = self.math_document_view(&target)
                    && view.markdown_typst.apply_typeset(results)
                {
                    invalidate_preview_metrics(view);
                    self.ctl.render_dirty = true;
                }
            }
            MathOutput::Unavailable {
                target,
                generation,
                reason,
            } => {
                log::warn!("Typst rendering unavailable: {reason}");
                let changed = match &target {
                    MathTarget::LivePanel { key } => self
                        .live_panel_view
                        .apply_typst_unavailable(key, generation, reason),
                    MathTarget::Document { .. } => {
                        self.math_document_view(&target).is_some_and(|view| {
                            let changed = view.markdown_typst.apply_unavailable(generation, reason);
                            if changed {
                                invalidate_preview_metrics(view);
                            }
                            changed
                        })
                    }
                };
                if changed {
                    self.ctl.render_dirty = true;
                }
            }
        }
    }
}
