//! headless 渲染与读回：GPU / CPU 对照、截图、性能关卡。

use super::scene::GpuScene;
use super::state::ElemState;
use egui::Color32;
use std::sync::atomic::{AtomicU64, Ordering};
use vizgpu::{VizGpu, clear_pass};

/// 离屏帧号（视图槽按帧认领；与屏幕帧号错开）。
static FRAME: AtomicU64 = AtomicU64::new(1 << 40);

/// 离屏画一帧并读回 RGBA8（物理像素 `size_points × ppp`，底色 `clear`，不透明）：内容原点在 `origin`、缩放 `zoom`。
///
/// 示例：`render(&gpu, &scene, [400.0, 300.0], 2.0, [8.0, 8.0], 1.0, WHITE, &ElemState::default())`
/// -> `(800, 600, 800 × 600 × 4 字节)`。
#[allow(clippy::too_many_arguments)]
pub fn render(
    gpu: &VizGpu,
    scene: &GpuScene,
    size_points: [f32; 2],
    ppp: f32,
    origin: [f32; 2],
    zoom: f32,
    clear: Color32,
    state: &ElemState,
) -> Result<(u32, u32, Vec<u8>), String> {
    let (w, h) = (
        (size_points[0] * ppp).round().max(1.0) as u32,
        (size_points[1] * ppp).round().max(1.0) as u32,
    );
    let view = scene.view(size_points, ppp, origin, zoom);
    let frame = FRAME.fetch_add(1, Ordering::Relaxed);
    let slot = scene.prepare(&gpu.device, &gpu.queue, frame, view, state);
    let c = [clear.r(), clear.g(), clear.b(), 255];
    let rgba = gpu.render_offscreen([w, h], c, |encoder, target| {
        let mut pass = clear_pass(encoder, target, c);
        scene.draw(&mut pass, slot, false);
        Vec::new()
    })?;
    Ok((w, h, rgba))
}
