//! App repaint 唤醒：uiloop `RepaintGate` 的薄包装。
//!
//! 只处理 egui 唤醒频率，不表达业务状态。后台任务仍然只能投 `AppEvent`；
//! 这里把多路唤醒合并到同一个帧时间片上（合并、帧时间片、避开 egui 零延迟连画两帧
//! 等逻辑都在 `uiloop::egui::RepaintGate` 里），并保留 gsdv 的 perf 计数。

use eframe::egui;

/// 跨线程共享的 repaint 唤醒控制器；与事件循环共用同一个闸门。
#[derive(Clone)]
pub(crate) struct RepaintController {
    gate: uiloop::egui::RepaintGate,
}

impl RepaintController {
    /// 使用事件循环的闸门，保证事件唤醒与业务唤醒合并在同一个时间片上。
    pub(crate) fn from_gate(gate: uiloop::egui::RepaintGate) -> Self {
        Self { gate }
    }

    /// 请求一次 repaint，适用于后台任务完成或 UI 状态变脏后的唤醒。
    pub(crate) fn request_repaint(&self, ctx: &egui::Context) {
        crate::workspace::perf_log::count("repaint_gate.request");
        self.attach(ctx);
        if self.gate.request_repaint() {
            crate::workspace::perf_log::count("repaint_gate.scheduled");
        } else {
            crate::workspace::perf_log::count("repaint_gate.coalesced");
        }
    }

    fn attach(&self, ctx: &egui::Context) {
        if !self.gate.is_attached() {
            self.gate.attach(ctx);
        }
    }
}
