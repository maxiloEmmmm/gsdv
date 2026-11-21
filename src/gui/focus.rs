//! 键盘焦点辅助。

use eframe::egui;

/// 保持键盘焦点：只在没有焦点时请求。
///
/// egui 0.37 起每次 `request_focus` 都会打断输入法组字（`Memory::interrupt_ime` ->
/// `IMEOutput::should_interrupt_composition`，egui-winit 随即关开一次 IME）。
/// 每帧请求焦点会让中文拼音在选字前被清掉，最后只剩一个空格上屏。
pub(crate) fn keep_focus(response: &egui::Response) {
    if !response.has_focus() {
        response.request_focus();
    }
}

#[cfg(test)]
#[path = "focus_test.rs"]
mod tests;
