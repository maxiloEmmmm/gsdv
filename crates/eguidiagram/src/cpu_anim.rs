//! CPU 画家的动画时间线（没有 GPU 缓存时）：持有 [`Animator`] 与帧缓冲，每帧推进一次、画这一帧。
//!
//! 浏览控件（[`crate::view::show`]）与图控件（[`crate::graph_view`]）在没有 GPU 设备时都用它，GPU 缓存
//! （`gpu::GpuDiagram`）场景没就绪时的 CPU 帧也是同一个 [`paint_frame`]：几何换了且带 `motion` 就播过渡，
//! 流动与循环动效照常推进，与有没有 GPU 无关。
//!
//! 示例：
//! ```text
//! 帧 1：paint(g1) -> 画 g1
//! 帧 2：paint(g2)（`Arc` 换了、带 motion）-> 后台建过渡，这一帧仍画 g1
//! 帧 k：过渡建好 -> 画插值帧，next_wake() 约 16 ms 后；结束后画 g2、next_wake() == None
//! ```

use crate::motion::{Animator, Decorate, Hold, Scratch, paint_frame, spawn_tween};
use crate::paint::Transform;
use crate::style::Style;
use egui::{Painter, Shape};
use std::sync::Arc;
use std::time::Instant;
use vizshape::geom::Geometry;
use vizshape::tween::Cause;

/// 一张图的 CPU 动画状态（宿主持有，跨帧保留；换几何时保留它才会过渡）。
#[derive(Default)]
pub struct CpuAnim {
    /// 时间线（后台建过渡，最新者胜）。
    motion: Animator<()>,
    /// 过渡帧的复用缓冲。
    scratch: Scratch,
    /// 循环时间（毫秒；不可见时停在最后的值）。
    loop_ms: f32,
    /// 最近一帧算出的下一帧唤醒时间。
    next: Option<Instant>,
}

impl CpuAnim {
    /// 下一次换几何的原因（默认 `Data`，用一次后回到 `Data`）。示例：拖动松开 -> `set_cause(Cause::Layout)`。
    pub fn set_cause(&mut self, cause: Cause) {
        self.motion.set_cause(cause);
    }

    /// 拖动松开：被拖的元素留在落点，直到重排的几何到达并开始过渡。示例：见 [`Animator::hold`]。
    pub fn hold(&mut self, hold: Hold) {
        self.motion.hold(hold);
    }

    /// 等在跑的过渡构建完成（测试、探针）；结果在下一次 [`CpuAnim::paint`] 换入。示例：换几何后 `paint`、`wait`。
    pub fn wait(&mut self) {
        self.motion.wait();
    }

    /// 最近一帧算出的下一帧唤醒时间：过渡中约 16 ms 后，有循环动效且可见时约 33 ms 后，否则 `None`。
    ///
    /// 示例：静止、没有流动的图 -> `None`（闲时不重绘）。
    pub fn next_wake(&self) -> Option<Instant> {
        self.next
    }

    /// 推进到 `now` 并画这一帧：收下建好的过渡、几何换了就开后台构建，然后 [`paint_frame`]（`decorate` 同它）。
    /// `visible == false` 时循环时间不走，也不约下一帧。
    ///
    /// 示例：`painter.extend(anim.paint(p, &geom, &style, tf, Instant::now(), true, &mut |_, _, _| {}))`。
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        painter: &Painter,
        geom: &Arc<Geometry>,
        style: &Style,
        tf: Transform,
        now: Instant,
        visible: bool,
        decorate: &mut Decorate<'_>,
    ) -> Vec<Shape> {
        self.motion
            .update(geom, now, &mut spawn_tween(painter.ctx()));
        self.next = self.motion.next_frame(now, visible);
        if visible {
            self.loop_ms = vizcomp::anim_clock::loop_ms(now);
        }
        paint_frame(
            painter,
            self.motion.frame(now),
            tf,
            style,
            self.loop_ms,
            &mut self.scratch,
            decorate,
        )
    }
}
