//! 浏览控件的 GPU 内容（mermaid 与其他只浏览、不交互的图）：[`show`] 与 [`crate::view::show`] 相同的浏览，
//! 内容走 GPU 场景（编译好之前、没有设备或设备丢失时这一帧走 CPU 形状）。GPU / CPU 对照见 `examples/gpu_parity.rs`
//! （mermaid 语料 715 张：差 > 32 级的像素平均 0.05%、最差 0.77%），所以 mermaid 可以直接切到这里。
//!
//! 动画：几何换了（`Arc` 不同）且有 `motion` 时播过渡，边流动与循环动效每帧推进（[`GpuDiagram`] 的时间线）；
//! [`show_response`] 返回下一帧的唤醒时间，宿主交给 `request_repaint_after` / uiloop。

use super::callback::DiagramPaint;
use super::host::{Drawn, GpuDiagram};
use super::state::ElemState;
use crate::motion::paint_frame;
use crate::paint::Transform;
use crate::style::Style;
use crate::view::{Browse, Content, Options, show_with};
use egui::{Painter, Response, Ui};
use std::sync::Arc;
use std::time::Instant;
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
    /// 图看得见（循环动效推进）。
    visible: bool,
    /// 这一帧走了 GPU。
    used_gpu: bool,
}

impl Content for GpuContent<'_> {
    /// 示例：场景就绪 -> 加一个回调；否则这一帧的 CPU 形状（过渡也照样插值）。
    fn paint(&mut self, painter: &Painter, tf: Transform) {
        let ctx = painter.ctx().clone();
        let now = ctx.input(|i| i.time);
        let drawn = self
            .gpu
            .frame(&ctx, self.geom, self.style, tf.scale, (now, self.visible));
        match drawn {
            Drawn::Gpu { scene, clock, .. } => {
                let frame = self.gpu.next_frame();
                let mut p = DiagramPaint::new(
                    scene,
                    self.state.clone(),
                    [tf.origin.x, tf.origin.y],
                    tf.scale,
                    frame,
                );
                p.clock = clock;
                painter.add(p.into_shape(painter.clip_rect()));
                self.used_gpu = true;
            }
            Drawn::Cpu => {
                let clock = self.gpu.clock();
                let loop_ms = self.gpu.loop_ms();
                let GpuDiagram { anim, scratch, .. } = &mut *self.gpu;
                painter.extend(paint_frame(
                    painter,
                    anim.frame(clock),
                    tf,
                    self.style,
                    loop_ms,
                    scratch,
                    &mut |_, _, _| {},
                ));
            }
        }
    }
}

/// [`show_response`] 的结果。
pub struct ShowResponse {
    /// egui 响应。
    pub response: Response,
    /// 下一帧的唤醒时间（过渡中、或有循环动效且可见时才有；宿主交给 `request_repaint_after`）。
    pub next_frame: Option<Instant>,
    /// 这一帧内容走了 GPU。
    pub gpu: bool,
}

/// 浏览控件，内容走 GPU（同 [`crate::view::show`] 的输入、小地图、焦点、冻结表头）。动画的唤醒时间见
/// [`show_response`] 或 [`GpuDiagram::next_wake`]。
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
    show_response(ui, geom, style, browse, gpu, opts).response
}

/// 同 [`show`]，另外返回下一帧的唤醒时间。换几何前宿主可以 [`GpuDiagram::set_cause`]（默认 `Data`）。
///
/// 示例：`let r = gpu::show_response(ui, &geom, &style, &mut browse, &mut gpu, &opts);`
/// `if let Some(t) = r.next_frame { ctx.request_repaint_after(t - Instant::now()) }`。
pub fn show_response(
    ui: &mut Ui,
    geom: &Arc<Geometry>,
    style: &Style,
    browse: &mut Browse,
    gpu: &mut GpuDiagram,
    opts: &Options,
) -> ShowResponse {
    let state = gpu.state.clone();
    let mut content = GpuContent {
        geom,
        style,
        gpu,
        state,
        visible: opts.visible,
        used_gpu: false,
    };
    let response = show_with(ui, geom, style, browse, opts, &mut content);
    let used = content.used_gpu;
    ShowResponse {
        response,
        next_frame: gpu.next_wake(),
        gpu: used,
    }
}
