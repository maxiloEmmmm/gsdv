//! 预览公式的 AppEvent 处理：解析结果到达时同步公式状态并提交排版，排版结果到达时按归属合并
//! （文档预览 -> 文档状态，Live Panel -> 面板公式文档，见 `live_panel_math`）；绘制收集的光栅请求
//! 派到 blocking 池，纹理到达时存入 `math_raster` 缓存。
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

    /// 把一次绘制收集的光栅请求投递成 `AppEvent::MathRaster`；egui 会丢弃的 pass 不投递。
    /// 示例：两条可见公式缺纹理 -> 一个带两条请求的事件；没有请求 -> 什么都不做。
    pub(super) fn queue_math_raster(
        &self,
        ctx: &egui::Context,
        requests: Vec<math_raster::RasterRequest>,
    ) {
        if requests.is_empty() || ctx.will_discard() {
            return;
        }
        self.queue_frontend_event(AppEvent::MathRaster(requests));
    }

    /// `MathRaster` 处理：去掉已有或在途的，其余记为在途、各派一个 blocking 任务（texpaint + 上传纹理），
    /// 完成后投递 `MathRastered`。
    /// 示例：`x^2` 首次可见 -> 一个任务，稍后 `MathRastered { key, Ready }`。
    pub(super) fn apply_math_raster(&mut self, requests: Vec<math_raster::RasterRequest>) {
        let Some(ctx) = self.egui_ctx.clone() else {
            return;
        };
        for request in self.math_rasters.begin(requests) {
            let fonts = self.math_rasters.fonts();
            let tx = self.app_event_tx.clone();
            let ctx = ctx.clone();
            let repaint_controller = self.repaint_controller.clone();
            // 分离任务：句柄丢弃不影响运行，结果经事件回来。
            drop(gsdv_core::task::spawn_blocking_on(
                &self.ctl.workspace.background_runtime,
                move || {
                    let raster = request.item.rasterize(&fonts, request.params, &ctx);
                    let _ = tx.send(AppEvent::MathRastered {
                        key: request.key,
                        raster,
                    });
                    repaint_controller.request_repaint(&ctx);
                },
            ));
        }
    }

    /// `MathRastered` 处理：存入纹理缓存（LRU 淘汰在缓存内部）；存入时重画；图变成“太大 / 画不出”时让
    /// 持有它的文档预览重新测量。
    /// 示例：`x^2` 的纹理到了 -> 下一帧画出 `x^2`。
    pub(super) fn apply_math_rastered(
        &mut self,
        key: math_raster::RasterKey,
        raster: math_raster::Raster,
    ) {
        let pass = self
            .egui_ctx
            .as_ref()
            .map_or(0, egui::Context::cumulative_pass_nr);
        // 图的区域就是 TeX 盒子，纹理就绪不改块高；太大 / 画失败时区域变成错误框（块高变了），
        // 持有这张图的文档预览要像排版结果到达时一样重新测量（Live Panel 每帧排版，不缓存块位置）。
        let resizes_block = !matches!(raster, math_raster::Raster::Ready { .. });
        if self.math_rasters.accept(key, raster, pass) {
            if resizes_block {
                for view in self.docs.values_mut() {
                    if view.markdown_tikz.holds(key.item()) || view.markdown_typst.holds(key.item())
                    {
                        invalidate_preview_metrics(view);
                    }
                }
            }
            self.ctl.render_dirty = true;
        }
    }

    /// 文档归属 -> 它的 GUI 文档状态（workspace 已关闭时 `None`；公式与 TikZ 图共用）。
    pub(super) fn math_document_view(
        &mut self,
        target: &MathTarget,
    ) -> Option<&mut DesktopDocument> {
        let MathTarget::Document { workspace } = target else {
            return None;
        };
        let index = self.workspace_document_index(workspace)?;
        let id = self.ctl.workspace.slots.get(index)?.id;
        self.docs.get_mut(&id)
    }
}
