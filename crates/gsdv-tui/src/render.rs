//! Text and column chrome for the terminal workspace.
use gsdv_core::data::WorkspaceActivity;
use termframe::Line as RenderLine;
use termframe::text::pad_to_width;

/// 生成 Agent 状态单字符。
///
/// 适用场景：rail 与 tab。示例：Busy -> `◐`，Waiting -> `?`，Stopped -> `■`。
pub fn status_marker(
    activity: WorkspaceActivity,
    stopped: bool,
    busy_frame: usize,
) -> &'static str {
    if stopped {
        return "■";
    }
    match activity {
        WorkspaceActivity::Busy => ["◐", "◓", "◑", "◒"][busy_frame % 4],
        WorkspaceActivity::Waiting => "?",
        WorkspaceActivity::Idle => "○",
        WorkspaceActivity::Error => "!",
        WorkspaceActivity::Running => "●",
        WorkspaceActivity::Unknown => "·",
    }
}

/// 添加指定前景、背景和粗体状态的覆盖文字。
///
/// 适用场景：tab、状态和层级菜单。示例：active tab -> 蓝底白字。
pub fn styled_overlay_text(
    frame: &mut [RenderLine],
    y: u16,
    x: u16,
    text: &str,
    fg: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
) {
    let style = termframe::Style::new()
        .fg(fg)
        .bg(bg)
        .attr(termframe::Style::BOLD, bold);
    termframe::frame::styled_text(frame, y, x, text, style);
}

/// 绘制列标题和右侧分隔线。
///
/// 适用场景：所有 Column View 导航列。示例：标题使用蓝色强调。
pub fn draw_column_chrome(frame: &mut [RenderLine], x: u16, width: u16, height: u16, title: &str) {
    styled_overlay_text(
        frame,
        0,
        x,
        &pad_to_width(title, width),
        (147, 197, 253),
        (15, 23, 42),
        true,
    );
    let separator_x = x.saturating_add(width);
    for y in 0..height {
        // The navigation can sit above a styled pane background, which covers base text.
        styled_overlay_text(
            frame,
            y,
            separator_x,
            "│",
            (71, 85, 105),
            (11, 16, 22),
            false,
        );
    }
}
