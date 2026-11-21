//! TUI 字符布局、终端快照和 ANSI 差量渲染。

use super::*;

/// TUI Markdown 内容使用的低亮暗色色板。
///
/// 适用场景：Workflow、Dir 预览和 Markdown 编辑器共享颜色。示例：正文 -> GUI dark markdown text。
#[derive(Debug, Clone, Copy)]
pub(super) struct TuiMarkdownPalette {
    /// Markdown 内容区域背景。
    pub background: (u8, u8, u8),
    /// 普通正文和编辑器原文。
    pub body: (u8, u8, u8),
    /// 一级、二级标题。
    pub heading: (u8, u8, u8),
    /// 三级及以下标题。
    pub subheading: (u8, u8, u8),
    /// 引用、空状态等次要内容。
    pub muted: (u8, u8, u8),
    /// 代码块文字。
    pub code: (u8, u8, u8),
    /// Markdown 分隔线。
    pub rule: (u8, u8, u8),
}

/// 返回与 GUI dark Markdown 一致的终端色板。
///
/// 适用场景：TUI 固定深色表面。示例：body -> `#A3AEBB`。
pub(super) fn tui_markdown_palette() -> TuiMarkdownPalette {
    let mode = theme::ThemeMode::Dark;
    let background = color32_rgb(theme::bg_for(mode));
    let body = color32_rgb(theme::markdown_text_for(mode));
    let heading = color32_rgb(theme::primary_for(mode));
    let muted = color32_rgb(theme::muted_for(mode));
    TuiMarkdownPalette {
        background,
        body,
        heading,
        subheading: mix_rgb(body, heading, 0.55),
        muted,
        code: mix_rgb(body, heading, 0.24),
        rule: mix_rgb(background, muted, 0.32),
    }
}

/// 把 egui RGB 颜色转换成终端 RGB 元组。
///
/// 适用场景：TUI 复用 GUI 色板。示例：`Color32(1,2,3)` -> `(1,2,3)`。
fn color32_rgb(color: egui::Color32) -> (u8, u8, u8) {
    (color.r(), color.g(), color.b())
}

/// 按比例混合两种终端 RGB 颜色。
///
/// 适用场景：从正文与 primary 派生代码色。示例：amount=0 -> from。
fn mix_rgb(from: (u8, u8, u8), to: (u8, u8, u8), amount: f32) -> (u8, u8, u8) {
    let amount = amount.clamp(0.0, 1.0);
    let channel = |from: u8, to: u8| {
        (f32::from(from) * (1.0 - amount) + f32::from(to) * amount).round() as u8
    };
    (
        channel(from.0, to.0),
        channel(from.1, to.1),
        channel(from.2, to.2),
    )
}

pub(super) use termframe::weighted_lengths;

/// 生成 pane 布局的低成本比较摘要。
///
/// 适用场景：避免每轮无意义重绘。示例：tab 变化 -> 不同字符串。
pub(super) fn pane_layout_fingerprint(panes: &[PaneLayout]) -> String {
    panes
        .iter()
        .map(|pane| {
            format!(
                "{}:{:?}:{}:{}:{}:{}:{}:{}",
                pane.target.workspace_index,
                pane.target.slot,
                pane.rect.x,
                pane.rect.y,
                pane.rect.width,
                pane.rect.height,
                pane.row_index,
                pane.column_index
            )
        })
        .collect::<Vec<_>>()
        .join("|")
}

/// 返回响应终端宽度的 sidebar 宽度。
///
/// 适用场景：窄 SSH 终端。示例：80 cols -> 19。
pub(super) fn sidebar_width(width: u16, collapsed: bool) -> u16 {
    if collapsed {
        0
    } else if width < 100 {
        TUI_COMPACT_SIDEBAR_WIDTH
    } else {
        TUI_SIDEBAR_WIDTH
    }
}

/// 生成 Agent 状态单字符。
///
/// 适用场景：rail 与 tab。示例：Busy -> `●`，Stopped -> `■`。
pub(super) fn status_marker(
    activity: WorkspaceActivity,
    stopped: bool,
    busy_frame: usize,
) -> &'static str {
    if stopped {
        return "■";
    }
    match activity {
        WorkspaceActivity::Busy => ["◐", "◓", "◑", "◒"][busy_frame % 4],
        WorkspaceActivity::Idle => "○",
        WorkspaceActivity::Error => "!",
        WorkspaceActivity::Unknown => "·",
    }
}

/// 返回 activity 在深色 xterm 表面上的语义前景色。
///
/// 适用场景：workspace、专注列表和 tab。示例：Busy -> bright green。
pub(super) fn activity_color(activity: WorkspaceActivity, stopped: bool) -> (u8, u8, u8) {
    if stopped {
        return (250, 204, 21);
    }
    match activity {
        WorkspaceActivity::Busy => (74, 222, 128),
        WorkspaceActivity::Idle => (34, 211, 238),
        WorkspaceActivity::Error => (248, 113, 113),
        WorkspaceActivity::Unknown => (148, 163, 184),
    }
}

/// 返回 Busy 动画当前帧的交替语义色。
///
/// 适用场景：Busy marker 与 pane header。示例：偶数帧绿色，奇数帧青色。
pub(super) fn busy_animation_color(busy_frame: usize) -> (u8, u8, u8) {
    if busy_frame % 2 == 0 {
        (74, 222, 128)
    } else {
        (34, 211, 238)
    }
}

/// 返回 current Busy 的高对比文字色。
///
/// 适用场景：蓝色 current 背景会吞掉绿/青状态色。示例：偶数帧亮黄，奇数帧白色。
pub(super) fn current_busy_color(busy_frame: usize) -> (u8, u8, u8) {
    if busy_frame % 2 == 0 {
        (250, 204, 21)
    } else {
        (255, 255, 255)
    }
}

/// 裁剪并补齐固定显示宽度，保证 ANSI 背景完整覆盖 hit region。
pub(super) fn pad_display_text(text: &str, width: u16) -> String {
    termframe::text::pad_to_width(text, width)
}

/// 绘制一个具有选择背景和 activity 语义色的左侧导航行。
///
/// 适用场景：普通 workspace rail 与专注列表。示例：selected -> 蓝底白字。
pub(super) fn draw_navigation_row(
    frame: &mut [RenderLine],
    y: u16,
    width: u16,
    text: &str,
    activity: WorkspaceActivity,
    stopped: bool,
    selected: bool,
    busy_frame: usize,
) {
    let background = if selected {
        (37, 99, 235)
    } else {
        (11, 16, 22)
    };
    set_base_text(frame, y, 0, &" ".repeat(width as usize), width);
    styled_overlay_text(
        frame,
        y,
        0,
        &pad_display_text(text, width),
        if selected && !stopped && activity == WorkspaceActivity::Busy {
            current_busy_color(busy_frame)
        } else if selected {
            (255, 255, 255)
        } else {
            activity_color(activity, stopped)
        },
        background,
        selected || activity == WorkspaceActivity::Busy,
    );
    if !stopped && activity == WorkspaceActivity::Busy && width > 1 {
        let marker_color = busy_animation_color(busy_frame);
        styled_overlay_text(
            frame,
            y,
            1,
            status_marker(activity, stopped, busy_frame),
            if selected {
                current_busy_color(busy_frame)
            } else {
                marker_color
            },
            background,
            true,
        );
    }
}

/// 绘制具有稳定宽度、active 背景和 activity 颜色的 Agent tab。
///
/// 适用场景：多 tab pane header。示例：active -> 蓝底；Busy inactive -> 绿字。
pub(super) fn draw_agent_tab(
    frame: &mut [RenderLine],
    y: u16,
    x: u16,
    width: u16,
    text: &str,
    activity: WorkspaceActivity,
    stopped: bool,
    active: bool,
    busy_frame: usize,
) {
    let background = if active {
        (37, 99, 235)
    } else if stopped {
        (66, 49, 12)
    } else {
        (30, 41, 59)
    };
    set_base_text(frame, y, x, &" ".repeat(width as usize), width);
    styled_overlay_text(
        frame,
        y,
        x,
        &pad_display_text(text, width),
        if active && !stopped && activity == WorkspaceActivity::Busy {
            current_busy_color(busy_frame)
        } else if active {
            (255, 255, 255)
        } else {
            activity_color(activity, stopped)
        },
        background,
        active || activity == WorkspaceActivity::Busy,
    );
    if !stopped && activity == WorkspaceActivity::Busy && width > 1 {
        let marker_color = busy_animation_color(busy_frame);
        styled_overlay_text(
            frame,
            y,
            x.saturating_add(1),
            status_marker(activity, stopped, busy_frame),
            if active {
                current_busy_color(busy_frame)
            } else {
                marker_color
            },
            background,
            true,
        );
    }
}

/// 返回 Agent 显示名。
///
/// 适用场景：pane tab。示例：Main -> workspace name，subagent -> 自定义名称。
pub(super) fn agent_title(app: &GsdvGuiApp, target: &AgentTarget) -> String {
    let Some(workspace) = app.workspaces.get(target.workspace_index) else {
        return "missing".to_string();
    };
    match &target.slot {
        AgentSlotId::Main => workspace.name.clone(),
        AgentSlotId::Subagent(id) => workspace
            .subagents
            .iter()
            .find(|item| &item.id == id)
            .map(|item| item.name.clone())
            .unwrap_or_else(|| id.clone()),
    }
}

/// 把本机 terminal viewport 的 ANSI 行写入完整 TUI frame。
///
/// 适用场景：Agent pane 与 workspace terminal。示例：viewport 第 0 行 -> rect 第 0 行。
pub(super) fn draw_terminal_tui_frame(
    frame: &mut [RenderLine],
    rect: TuiRect,
    terminal: &TerminalTuiFrame,
    underline: Option<(usize, usize, usize)>,
) {
    for (offset, ansi) in terminal
        .rows
        .iter()
        .take(usize::from(rect.height))
        .enumerate()
    {
        let y = rect.y.saturating_add(offset as u16);
        if let Some(line) = frame.get_mut(usize::from(y)) {
            let ansi = match underline {
                Some((row, start, end)) if row == offset => {
                    underline_ansi_columns(ansi, start, end)
                }
                _ => ansi.clone(),
            };
            line.push_raw(rect.x, ansi);
        }
    }
}

use termframe::text::underline_ansi_columns;

/// 把本机 terminal viewport 光标映射到完整 TUI 坐标。
///
/// 适用场景：当前 pane 获得输入焦点。示例：cell=(2,3) -> rect 偏移后坐标。
pub(super) fn terminal_tui_cursor_position(
    rect: TuiRect,
    terminal: &TerminalTuiFrame,
) -> Option<(u16, u16)> {
    let (col, row) = terminal.cursor?.position;
    Some((
        rect.x.saturating_add(
            u16::try_from(col)
                .unwrap_or(u16::MAX)
                .min(rect.width.saturating_sub(1)),
        ),
        rect.y.saturating_add(
            u16::try_from(row)
                .unwrap_or(u16::MAX)
                .min(rect.height.saturating_sub(1)),
        ),
    ))
}

/// 浮层默认配色：浅字深底。
const OVERLAY_STYLE: termframe::Style = termframe::Style {
    fg: Some(termframe::Rgb(230, 237, 243)),
    bg: Some(termframe::Rgb(24, 33, 43)),
    attrs: 0,
};

pub(super) use termframe::frame::{put_char, set_base_text};

/// 添加默认浮层配色的覆盖文字。
///
/// 适用场景：菜单和弹框。示例：box 覆盖 terminal。
pub(super) fn overlay_text(frame: &mut [RenderLine], y: u16, x: u16, text: &str) {
    termframe::frame::styled_text(frame, y, x, text, OVERLAY_STYLE);
}

/// 添加指定前景、背景和粗体状态的覆盖文字。
///
/// 适用场景：tab、状态和层级菜单。示例：active tab -> 蓝底白字。
pub(super) fn styled_overlay_text(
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

/// 绘制默认浮层配色的 modal 边框。
///
/// 适用场景：表单与确认。示例：title 放在顶边。
pub(super) fn draw_box(
    frame: &mut [RenderLine],
    x: u16,
    y: u16,
    width: u16,
    height: u16,
    title: &str,
) {
    termframe::frame::draw_box(
        frame,
        TuiRect::new(x, y, width, height),
        title,
        OVERLAY_STYLE,
    );
}

/// 按终端显示宽度裁剪文本。
pub(super) fn clip_text(text: &str, width: u16) -> String {
    termframe::text::clip_text(text, width)
}

/// 按 usize 显示宽度裁剪文本。
pub(super) fn clip_text_from_width(text: &str, width: usize) -> String {
    termframe::text::clip_text_to(text, width).to_string()
}

/// 返回 pane header 下方的 terminal 正文矩形。
///
/// 适用场景：绘制、命中和文本选择共用。示例：pane y=1,h=10 -> body y=2,h=9。
pub(super) fn pane_body_rect(pane: &PaneLayout) -> TuiRect {
    TuiRect {
        x: pane.rect.x,
        y: pane.rect.y.saturating_add(1),
        width: pane.rect.width,
        height: pane.rect.height.saturating_sub(1),
    }
}
