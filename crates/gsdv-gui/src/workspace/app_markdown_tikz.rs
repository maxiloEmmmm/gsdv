//! 预览 TikZ 图的 AppEvent 处理：解析结果到达时同步图状态并提交排版（`texmath-tikz` 线程），
//! 排版结果（`AppEvent::Tikz`）到达时按归属合并（文档预览 -> 文档的图状态，Live Panel -> 面板图文档）。
//!
//! 一个 Markdown 文件（一个 Live Panel）的全部图块按文档顺序是一份 TikZ 文档，与公式文档分开：
//! 两者的快照不同（TikZ 快照多了 PGF），公式里的 `\newcommand` 在图里不可用、反之亦然；
//! 图之间像同一个 LaTeX 文档里一样共享全局定义（`\gdef`、PGF 的箭头缓存）。

use super::app_markdown_chart::invalidate_preview_metrics;
use super::*;
use crate::workspace::math_service::{MathJob, MathOutput, MathTarget};
use crate::workspace::tikz_picture::Picture;

impl GsdvGuiApp {
    /// 按文档最新解析结果同步图（`MarkdownParsed` / `DocumentLoaded` 之后调用）：图键列表变了时
    /// 提交一份排版任务（按 workspace 路径归属）。
    /// 示例：文档新增一个 ```` ```tikz ```` 块 -> 提交 `[它的 tikzpicture]`；内容没变 -> 什么都不做。
    pub(super) fn sync_document_tikz(&mut self, index: usize) {
        let Some(slot) = self.ctl.workspace.slots.get(index) else {
            return;
        };
        let workspace = slot.data.path.clone();
        let Some(view) = self.docs.get_mut(&slot.id) else {
            return;
        };
        let sources = markdown_preview::collect_tikz(&view.markdown_preview_blocks);
        let Some((generation, formulas)) = view.markdown_tikz.sync(&sources) else {
            return;
        };
        invalidate_preview_metrics(view);
        self.tikz.submit(MathJob {
            target: MathTarget::Document { workspace },
            generation,
            formulas,
        });
    }

    /// `Tikz` 处理：排版结果按键合并，资源不可用时记下原因（当前代数）；有可见变化时让预览重新测量
    /// （块高变了）。
    /// 示例：文档的图排好 -> 下一帧画出图大小的区域；TikZ 快照建不出来 -> 图显示源码，悬停说明原因。
    pub(super) fn apply_tikz_output(&mut self, output: MathOutput<Picture>) {
        match output {
            MathOutput::Typeset {
                target: MathTarget::LivePanel { key },
                results,
                ..
            } => {
                if self.live_panel_view.apply_tikz_typeset(&key, results) {
                    self.ctl.render_dirty = true;
                }
            }
            MathOutput::Typeset {
                target, results, ..
            } => {
                if let Some(view) = self.math_document_view(&target)
                    && view.markdown_tikz.apply_typeset(results)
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
                log::warn!("TikZ rendering unavailable: {reason}");
                let changed = match &target {
                    MathTarget::LivePanel { key } => self
                        .live_panel_view
                        .apply_tikz_unavailable(key, generation, reason),
                    MathTarget::Document { .. } => {
                        self.math_document_view(&target).is_some_and(|view| {
                            let changed = view.markdown_tikz.apply_unavailable(generation, reason);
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
