//! egui-wgpu paint 回调：`prepare` 写视图统一变量与变了的状态，`paint` 按绘制表画进 egui 的 render pass。

use super::scene::GpuScene;
use super::state::ElemState;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use vizgpu::egui_wgpu;
use vizgpu::wgpu;

/// 一次绘制：场景、这一帧的状态与视图（内容原点在屏幕上的位置、当前缩放）。
pub struct DiagramPaint {
    /// 场景。
    pub scene: Arc<GpuScene>,
    /// 元素状态。
    pub state: Arc<ElemState>,
    /// 内容坐标原点在屏幕上的位置（逻辑像素）。
    pub origin: [f32; 2],
    /// 当前缩放（内容单位 → 逻辑像素）。
    pub zoom: f32,
    /// 帧号（同一帧的多个回调按视图分槽）。
    pub frame: u64,
    /// 不画文字（小地图）。
    pub skip_glyphs: bool,
    /// `prepare` 认领的视图槽。
    slot: AtomicUsize,
}

impl DiagramPaint {
    /// 新回调。示例：`DiagramPaint::new(scene, state, [10.0, 20.0], 1.0, frame)` -> 在 (10, 20) 处按 1:1 画。
    pub fn new(
        scene: Arc<GpuScene>,
        state: Arc<ElemState>,
        origin: [f32; 2],
        zoom: f32,
        frame: u64,
    ) -> DiagramPaint {
        DiagramPaint {
            scene,
            state,
            origin,
            zoom,
            frame,
            skip_glyphs: false,
            slot: AtomicUsize::new(0),
        }
    }

    /// 包成 egui 形状（`rect` 是回调区域，egui 按画家的裁剪区设 scissor）。
    ///
    /// 示例：`painter.add(paint.into_shape(rect))`。
    pub fn into_shape(self, rect: egui::Rect) -> egui::Shape {
        egui_wgpu::Callback::new_paint_callback(rect, self).into()
    }
}

impl egui_wgpu::CallbackTrait for DiagramPaint {
    /// 写视图与状态、认领视图槽。示例：同一帧第二个视图不同的回调 -> 另一个槽。
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &egui_wgpu::ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        _resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let ppp = screen.pixels_per_point;
        let size = [
            screen.size_in_pixels[0] as f32 / ppp,
            screen.size_in_pixels[1] as f32 / ppp,
        ];
        let view = self.scene.view(size, ppp, self.origin, self.zoom);
        let slot = self
            .scene
            .prepare(device, queue, self.frame, view, &self.state);
        self.slot.store(slot, Ordering::Relaxed);
        Vec::new()
    }

    /// 按绘制表画。示例：5 条绘制命令 -> 5 次 draw。
    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        _resources: &egui_wgpu::CallbackResources,
    ) {
        // 视图统一变量按整个屏幕换算（egui 默认把 viewport 设成回调区域）；裁剪仍是 egui 设的 scissor。
        pass.set_viewport(
            0.0,
            0.0,
            info.screen_size_px[0] as f32,
            info.screen_size_px[1] as f32,
            0.0,
            1.0,
        );
        self.scene
            .draw(pass, self.slot.load(Ordering::Relaxed), self.skip_glyphs);
    }
}
