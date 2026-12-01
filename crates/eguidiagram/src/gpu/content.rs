//! 浏览控件的 GPU 内容（mermaid 与其他只浏览、不交互的图）：[`show`] 与 [`crate::view::show`] 相同的浏览，
//! 内容走 GPU 场景（编译好之前、没有设备或设备丢失时这一帧走 CPU 形状）。GPU / CPU 对照见 `examples/gpu_parity.rs`
//! （mermaid 语料 715 张：差 > 32 级的像素平均 0.05%、最差 0.77%），所以 mermaid 可以直接切到这里。

use super::callback::DiagramPaint;
use super::host::GpuDiagram;
use super::state::ElemState;
use crate::paint::{Transform, shapes};
use crate::style::Style;
use crate::view::{Browse, Content, Options, show_with};
use egui::{Painter, Response, Ui};
use std::sync::Arc;
use vizshape::geom::Geometry;

/// GPU 内容：场景就绪时一个 paint 回调，否则 CPU 形状。
struct GpuContent<'a> {
    /// 几何。
    geom: &'a Arc<Geometry>,
    /// 外观。
    style: &'a Style,
    /// GPU 缓存。
    gpu: &'a mut GpuDiagram,
    /// 空状态（浏览不交互）。
    state: Arc<ElemState>,
}

impl Content for GpuContent<'_> {
    /// 示例：场景就绪 -> 加一个回调；否则 `shapes(..)`。
    fn paint(&mut self, painter: &Painter, tf: Transform) {
        let ctx = painter.ctx().clone();
        let now = ctx.input(|i| i.time);
        if let Some(scene) = self.gpu.scene(&ctx, self.geom, self.style, tf.scale, now) {
            let frame = self.gpu.next_frame();
            let p = DiagramPaint::new(
                scene,
                self.state.clone(),
                [tf.origin.x, tf.origin.y],
                tf.scale,
                frame,
            );
            painter.add(p.into_shape(painter.clip_rect()));
        } else {
            painter.extend(shapes(painter, self.geom, tf, self.style));
        }
    }
}

/// 浏览控件，内容走 GPU（同 [`crate::view::show`] 的输入、小地图、焦点、冻结表头）。
///
/// 示例：`eguidiagram::gpu::show(ui, &geom, &style, &mut browse, &mut gpu, &Options::default())`。
pub fn show(
    ui: &mut Ui,
    geom: &Arc<Geometry>,
    style: &Style,
    browse: &mut Browse,
    gpu: &mut GpuDiagram,
    opts: &Options,
) -> Response {
    let state = gpu.state.clone();
    let mut content = GpuContent {
        geom,
        style,
        gpu,
        state,
    };
    show_with(ui, geom, style, browse, opts, &mut content)
}
