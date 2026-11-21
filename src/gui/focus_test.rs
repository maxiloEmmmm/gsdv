use super::*;

/// 跑一帧：一个可聚焦控件 + 每帧设置 IME 输出（与 terminal 一样），返回本帧是否打断组字。
fn frame_interrupts_ime(ctx: &egui::Context, focus: impl Fn(&egui::Response)) -> bool {
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
        let (rect, response) =
            ui.allocate_exact_size(egui::vec2(200.0, 100.0), egui::Sense::click());
        focus(&response);
        ui.output_mut(|output| {
            output.ime = Some(egui::output::IMEOutput {
                purpose: egui::IMEPurpose::Terminal,
                rect,
                cursor_rect: rect,
                should_interrupt_composition: false,
            });
        });
    });
    output.textures_delta.clear();
    output
        .platform_output
        .ime
        .is_some_and(|ime| ime.should_interrupt_composition)
}

/// 已有焦点时 keep_focus 不再请求，不会打断输入法组字。
#[test]
fn keep_focus_does_not_interrupt_ime_once_focused() {
    let ctx = egui::Context::default();
    assert!(
        frame_interrupts_ime(&ctx, keep_focus),
        "首次获得焦点会打断一次"
    );
    for _ in 0..3 {
        assert!(!frame_interrupts_ime(&ctx, keep_focus));
    }
}

/// 对照：egui 0.37 里每帧 request_focus 会每帧打断组字（中文只剩空格的根因）。
#[test]
fn requesting_focus_every_frame_interrupts_ime_every_frame() {
    let ctx = egui::Context::default();
    for _ in 0..3 {
        assert!(frame_interrupts_ime(&ctx, |response| response.request_focus()));
    }
}
