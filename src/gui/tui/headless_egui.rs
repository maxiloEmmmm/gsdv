//! TUI 里的 egui Context 只是唤醒占位：app 代码共用 GUI 的 `request_repaint` 路径，
//! 但 TUI 从不跑 egui pass。
//!
//! egui 把每次 repaint 请求的 `RepaintCause`（约 48 字节）追加到 viewport 的列表里，只在
//! `begin_pass` 时清空；TUI 不跑 pass，这个 Vec 就随事件量无限增长（soak 下约 0.5 MB/min，
//! 1 小时后单个 48 MiB 分配）。这里按固定间隔跑一个空 pass 把它回收掉。

use eframe::egui;
use std::time::{Duration, Instant};

/// 空 pass 的最小间隔：一秒内的请求数有界（受帧闸门约束），代价是每秒一次几十微秒。
pub(super) const HEADLESS_EGUI_RECYCLE_INTERVAL: Duration = Duration::from_secs(1);

/// 定期回收无头 egui Context 的 repaint 记账。
pub(super) struct HeadlessEguiRecycler {
    last: Option<Instant>,
}

impl HeadlessEguiRecycler {
    pub(super) fn new() -> Self {
        Self { last: None }
    }

    /// 距上次回收满一个间隔就跑一个空 pass；返回是否跑了。
    pub(super) fn maybe_recycle(&mut self, ctx: &egui::Context, now: Instant) -> bool {
        if self.last.is_some_and(|last| {
            now.saturating_duration_since(last) < HEADLESS_EGUI_RECYCLE_INTERVAL
        }) {
            return false;
        }
        self.last = Some(now);
        run_empty_pass(ctx);
        true
    }
}

/// 一个没有 UI、没有输入的 pass：只为让 egui 轮转 repaint causes 等每 pass 记账。
fn run_empty_pass(ctx: &egui::Context) {
    ctx.begin_pass(egui::RawInput::default());
    let mut output = ctx.end_pass();
    // 没有渲染后端消费纹理增量，丢掉即可。
    output.textures_delta.clear();
}

#[cfg(test)]
#[path = "headless_egui_test.rs"]
mod tests;
