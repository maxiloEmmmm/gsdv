//! workspace chrome 绘制与轻量 UI helper。
//!
//! 这里承接 rail、tab、状态点和 editor gutter 等无状态界面片段，
//! 避免 `app.rs` 同时承担顶层状态机和具体控件实现。

use super::*;
use crate::workspace::repaint_gate;

pub(super) fn panel_frame() -> Frame {
    Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .inner_margin(Margin::symmetric(4, 3))
}

/// 返回 Outline 折叠恢复条使用的紧凑 frame。
///
/// 适用场景：28px 宽度内只容纳一个 22px 展开按钮。
/// 例：`collapsed=true -> 2px horizontal margin`。
pub(super) fn collapsed_outline_panel_frame() -> Frame {
    Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .inner_margin(Margin::symmetric(1, 3))
}

pub(super) fn workspace_mode_tabs(
    ui: &mut Ui,
    current_mode: CenterMode,
    markdown_outline_collapsed: bool,
    language: AppLanguage,
    mut set_mode: impl FnMut(CenterMode),
) -> Option<AgentTabAction> {
    let mut action = None;
    ui.horizontal(|ui| {
        for (label, mode, active) in [
            (
                i18n::text(language, "Agent"),
                CenterMode::Agent,
                current_mode == CenterMode::Agent,
            ),
            (
                i18n::text(language, "Md"),
                markdown_tab_mode(current_mode),
                matches!(current_mode, CenterMode::Editor | CenterMode::Preview),
            ),
        ] {
            let button = shell_tab(ui, active, label);
            if button.clicked() {
                set_mode(mode);
            }
            if matches!(mode, CenterMode::Editor | CenterMode::Preview) {
                egui_antd::context_menu(ui, &button, |ui| {
                    let (label, collapsed) = if markdown_outline_collapsed {
                        (i18n::text(language, "Show outline"), false)
                    } else {
                        (i18n::text(language, "Hide outline"), true)
                    };
                    if egui_antd::menu_action(ui, label).clicked() {
                        action = Some(AgentTabAction::SetMarkdownOutlineCollapsed(collapsed));
                        ui.close();
                    }
                });
            }
        }
    });
    action
}

pub(super) fn markdown_tab_mode(current_mode: CenterMode) -> CenterMode {
    match current_mode {
        CenterMode::Preview => CenterMode::Preview,
        _ => CenterMode::Editor,
    }
}

/// Renders one main/subagent tab inside the Agent surface.
pub(super) fn agent_slot_tab_button(
    ui: &mut Ui,
    label: &str,
    activity: WorkspaceActivity,
    active: bool,
    spotlight_level: Option<u8>,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let (dot, _) = activity_style(activity);
    let mut button = shell_tab_button(active, label).style(egui_antd::ButtonStyle {
        padding_x: Some(15.0),
        ..Default::default()
    });
    if spotlight_level.is_some() {
        button = button.icon(shell_icon("star"), egui_antd::IconPlacement::End);
    }
    let response = ui.add(button);
    let center = egui::pos2(response.rect.left() + 10.0, response.rect.center().y);
    paint_activity_dot(
        ui,
        &response,
        center,
        dot,
        activity,
        true,
        repaint_controller,
    );
    response.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// 根据当前源码行数计算编辑器行号 gutter 宽度。
pub(super) fn editor_line_number_gutter_width(text: &str) -> f32 {
    let digits = text.split('\n').count().max(1).to_string().len();
    (digits as f32 * 9.0 + 18.0).max(34.0)
}

/// 为手绘行号 gutter 预留横向空间。
pub(super) fn reserve_editor_line_number_gutter(ui: &mut Ui, width: f32) -> egui::Rect {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
    rect
}

/// 基于 TextEdit 实际折行布局绘制源码行号。
pub(super) fn paint_editor_line_number_gutter(
    ui: &mut Ui,
    gutter_rect: egui::Rect,
    output: &TextEditOutput,
    font: egui::FontId,
) {
    let clip_rect = egui::Rect::from_min_max(
        egui::pos2(gutter_rect.left(), output.text_clip_rect.top()),
        egui::pos2(gutter_rect.right(), output.text_clip_rect.bottom()),
    );
    let painter = ui.painter().with_clip_rect(clip_rect);
    let mut source_line = 1usize;
    let mut first_visual_row = true;
    for row in &output.galley.rows {
        if first_visual_row {
            // 触发条件：一条源码行被 TextEdit 自动折成多条视觉行。
            // 不能按 '\n' 拼 Label：Label 不知道 TextEdit 的折行位置。
            // 防止回归：行号居中、截断或与折行后的文本错位。
            let pos = egui::pos2(
                gutter_rect.right() - 6.0,
                output.galley_pos.y + row.rect().top(),
            );
            painter.text(
                pos,
                Align2::RIGHT_TOP,
                source_line.to_string(),
                font.clone(),
                theme::muted(),
            );
        }
        if row.ends_with_newline {
            source_line += 1;
            first_visual_row = true;
        } else {
            first_visual_row = false;
        }
    }
}

pub(super) fn agent_markdown_toggle_modes(
    current_mode: CenterMode,
    previous_mode: CenterMode,
) -> (CenterMode, CenterMode) {
    match current_mode {
        CenterMode::Editor | CenterMode::Preview => (CenterMode::Agent, current_mode),
        CenterMode::Agent | CenterMode::Terminal => {
            let markdown_mode = match previous_mode {
                CenterMode::Editor | CenterMode::Preview => previous_mode,
                CenterMode::Agent | CenterMode::Terminal => CenterMode::Editor,
            };
            (markdown_mode, previous_mode)
        }
    }
}

pub(super) fn default_terminal_input_target(
    workspace: &WorkspaceViewData,
    workspace_terminal_open: bool,
    helix_open: bool,
) -> Option<TerminalSurfaceKind> {
    if helix_open {
        return Some(TerminalSurfaceKind::Helix);
    }
    if workspace_terminal_open {
        return Some(TerminalSurfaceKind::Workspace);
    }
    match workspace.center_mode {
        CenterMode::Agent | CenterMode::Terminal => Some(TerminalSurfaceKind::Agent),
        CenterMode::Editor | CenterMode::Preview => None,
    }
}

pub(super) fn network_settings_changed_since(
    baseline: Option<&NetworkSettings>,
    current: &NetworkSettings,
) -> bool {
    baseline.is_some_and(|baseline| baseline != current)
}

pub(super) fn bottom_bar_frame() -> Frame {
    Frame::new()
        .fill(theme::bg())
        .stroke(Stroke::new(1.0, theme::border()))
        .inner_margin(Margin::symmetric(8, 0))
}

pub(super) fn theme_mode_switch(
    ui: &mut Ui,
    mode: theme::ThemeMode,
    language: AppLanguage,
) -> egui::Response {
    let compact = ui.available_width() < 36.0;
    let mut dark = mode == theme::ThemeMode::Dark;
    let response = egui_antd::switch_with(
        ui,
        "",
        &mut dark,
        egui_antd::SwitchOptions {
            small: true,
            checked_icon: (!compact).then(|| shell_icon("moon")),
            unchecked_icon: (!compact).then(|| shell_icon("sun")),
            ..Default::default()
        },
    );
    egui_antd::tooltip(response, i18n::text(language, "Toggle light/dark mode"))
}

/// Toggle the rail focus filter. Example: click -> show only focused workspaces.
pub(super) fn workspace_focus_filter_switch(
    ui: &mut Ui,
    mut enabled: bool,
    language: AppLanguage,
) -> egui::Response {
    let response = egui_antd::switch_with(
        ui,
        "",
        &mut enabled,
        egui_antd::SwitchOptions {
            small: true,
            ..Default::default()
        },
    );
    egui_antd::tooltip(
        response,
        i18n::text(language, "Show focused workspaces only"),
    )
}

/// Resolve a shell glyph from the bundled Ant icon set. Example: "plus" -> outlined plus.
pub(super) fn shell_icon(name: &str) -> egui_antd::OfficialIcon {
    egui_antd::OfficialIcon::find(name, egui_antd::IconStyle::Outlined)
        .expect("shell icon must exist in the bundled Ant icon set")
}

/// Choose a compact tab button appearance. Example: active Agent -> primary filled tab.
fn shell_tab_button(active: bool, label: &str) -> egui_antd::Button<'_> {
    use egui_antd::{Button, ButtonColor, ButtonVariant, Size};
    Button::new(label)
        .size(Size::Small)
        .color(if active {
            ButtonColor::Primary
        } else {
            ButtonColor::Default
        })
        .variant(if active {
            ButtonVariant::Filled
        } else {
            ButtonVariant::Text
        })
}

/// Render a tab with an independent hit target. Example: right-click Work-flow -> context menu.
pub(super) fn shell_tab(ui: &mut Ui, active: bool, label: &str) -> egui::Response {
    ui.add(shell_tab_button(active, label))
}

/// Fit navigation tabs alongside their commands. Example: long Japanese labels become named icon targets.
pub(super) fn outline_header_tab(
    ui: &mut Ui,
    active: bool,
    label: &str,
    icon: &str,
    icons_only: bool,
) -> egui::Response {
    let button = if icons_only {
        egui_antd::Button::icon_only(label, shell_icon(icon))
    } else {
        egui_antd::Button::new(label)
    };
    let button = button
        .size(egui_antd::Size::Small)
        .style(egui_antd::ButtonStyle {
            padding_x: Some(4.0),
            ..Default::default()
        })
        .color(if active {
            egui_antd::ButtonColor::Primary
        } else {
            egui_antd::ButtonColor::Default
        })
        .variant(if active {
            egui_antd::ButtonVariant::Filled
        } else {
            egui_antd::ButtonVariant::Text
        });
    egui_antd::tooltip(ui.add(button), label)
}

/// Draw an icon with its accessible name and hover help. Example: "plus" -> Add.
pub(super) fn rail_header_icon_button(ui: &mut Ui, label: &str, icon: &str) -> egui::Response {
    let response = ui.add(
        egui_antd::Button::icon_only(label, shell_icon(icon))
            .variant(egui_antd::ButtonVariant::Text)
            .size(egui_antd::Size::Small),
    );
    egui_antd::tooltip(response, label)
}

/// Add a workspace from the header. Example: plus -> directory picker.
pub(super) fn rail_header_add_button(ui: &mut Ui) -> egui::Response {
    rail_header_icon_button(ui, "Add", "plus")
}

/// Toggle rail width. Example: expanded -> collapse affordance.
pub(super) fn rail_header_collapse_button(ui: &mut Ui, expanded: bool) -> egui::Response {
    let (label, icon) = if expanded {
        ("Collapse workspace rail", "menu-fold")
    } else {
        ("Expand workspace rail", "menu-unfold")
    };
    rail_header_icon_button(ui, label, icon)
}

/// Toggle the outline. Example: collapsed -> restore affordance.
pub(super) fn outline_panel_collapse_button(ui: &mut Ui, expanded: bool) -> egui::Response {
    let (label, icon) = if expanded {
        ("Collapse outline", "menu-fold")
    } else {
        ("Expand outline", "menu-unfold")
    };
    rail_header_icon_button(ui, label, icon)
}

/// Render a collapsed workspace as an initial with its current activity. Example: demo -> D.
pub(super) fn compact_workspace_rail_row(
    ui: &mut Ui,
    workspace: &WorkspaceViewData,
    active: bool,
    blocked: Option<&str>,
    language: AppLanguage,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let initial = workspace_initial(&workspace.name);
    let response = ui.add(shell_tab_button(active, &initial).shape(egui_antd::ButtonShape::Circle));
    let activity = workspace_effective_activity(workspace);
    let (color, status) = activity_style(activity);
    let status = i18n::text(language, status);
    paint_corner_activity(ui, &response, color, activity, repaint_controller);
    if let Some(blocked) = blocked {
        // A warning corner marks NMK 待确认 items even when the rail is collapsed.
        let corner = response.rect.right_top() + Vec2::new(-3.0, 3.0);
        ui.painter()
            .circle_filled(corner, 3.0, egui_antd::Theme::current(ui).warning.normal);
        let tip = format!("{}\n{}\n{blocked}", workspace.name, status);
        return egui_antd::tooltip(response, &tip);
    }
    egui_antd::tooltip(response, &format!("{}\n{}", workspace.name, status))
}

/// Display an active workspace and its status. Example: Idle -> green indicator and Idle caption.
pub(super) fn workspace_rail_row(
    ui: &mut Ui,
    workspace: &WorkspaceViewData,
    active: bool,
    blocked: Option<&str>,
    language: AppLanguage,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let activity = workspace_effective_activity(workspace);
    let (color, status) = activity_style(activity);
    let status = i18n::text(language, status);
    let response = egui_antd::tree_item(
        ui,
        Path::new(&workspace.name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&workspace.name),
        egui_antd::TreeItemOptions {
            selected: active,
            // Its place is the activity's dot, which stands before the name.
            icon: Some(shell_icon("folder")),
            icon_color: Some(Color32::TRANSPARENT),
            // NMK 待确认 items after the name, e.g. "Question 2".
            trailing: blocked,
            color: None,
            ..Default::default()
        },
    );
    let center = egui::pos2(
        response.rect.left() + 4.0 + 0.5 * response.rect.height(),
        response.rect.center().y,
    );
    paint_activity_dot(
        ui,
        &response,
        center,
        color,
        activity,
        true,
        repaint_controller,
    );
    egui_antd::tooltip(response, &format!("{}\n{}", workspace.name, status))
}

/// The switch to the workspace's other view: its name, how many items wait for the user there and, as
/// a dot, its most pressing activity when that is worth a look. Example: ("N:M:K", busy, 2) ->
/// "N:M:K  ?2" and moving bars; idle -> the name alone.
pub(super) fn view_switch(
    ui: &mut Ui,
    (label, icon): (&str, &str),
    (activity, asked): (WorkspaceActivity, usize),
    compact: bool,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let asks = (asked > 0).then(|| format!("?{asked}"));
    let response = if compact {
        rail_header_icon_button(ui, label, icon)
    } else {
        egui_antd::tree_item(
            ui,
            label,
            egui_antd::TreeItemOptions {
                icon: Some(shell_icon(icon)),
                color: asks.is_some().then(theme::warning),
                trailing: asks.as_deref(),
                end: Some(egui_antd::TreeItemEnd {
                    text: "",
                    icon: None,
                }),
                ..Default::default()
            },
        )
    };
    // The count already says that the user is waited for.
    let told = !compact && asks.is_some() && activity == WorkspaceActivity::Waiting;
    let telling = matches!(
        activity,
        WorkspaceActivity::Waiting | WorkspaceActivity::Busy | WorkspaceActivity::Error
    );
    if (telling && !told) || (compact && asks.is_some()) {
        let activity = match asks {
            Some(_) if compact => WorkspaceActivity::Waiting,
            _ => activity,
        };
        let (color, _) = activity_style(activity);
        if compact {
            paint_corner_activity(ui, &response, color, activity, repaint_controller);
        } else {
            let center = response.rect.right_center() - Vec2::new(12.0, 0.0);
            paint_activity_dot(
                ui,
                &response,
                center,
                color,
                activity,
                true,
                repaint_controller,
            );
        }
    }
    response
}

/// Render a rail command in the icon and name columns of the workspace rows above it.
/// Example: "setting" -> gear and localized settings label, left aligned.
pub(super) fn rail_nav_row(ui: &mut Ui, icon: &str, label: &str) -> egui::Response {
    egui_antd::tree_item(
        ui,
        label,
        egui_antd::TreeItemOptions {
            icon: Some(shell_icon(icon)),
            ..Default::default()
        },
    )
}

/// An activity's dot color and name, e.g. Waiting -> (amber, "Waiting").
pub(super) fn activity_style(activity: WorkspaceActivity) -> (Color32, &'static str) {
    match activity {
        WorkspaceActivity::Waiting => (theme::warning(), "Waiting"),
        WorkspaceActivity::Busy => (theme::primary(), "Busy"),
        WorkspaceActivity::Idle => (theme::success(), "Idle"),
        WorkspaceActivity::Error => (theme::danger(), "Error"),
        WorkspaceActivity::Running => (theme::text(), "Running"),
        WorkspaceActivity::Unknown => (theme::muted(), "Unknown"),
    }
}

/// Attach a workspace activity badge. Example: idle -> success dot and busy -> moving bars.
pub(super) fn paint_activity_dot(
    ui: &Ui,
    anchor: &egui::Response,
    center: egui::Pos2,
    color: Color32,
    activity: WorkspaceActivity,
    compact: bool,
    repaint_controller: &repaint_gate::RepaintController,
) {
    if activity == WorkspaceActivity::Busy {
        paint_busy_activity_indicator(ui, center, compact, repaint_controller);
    } else {
        egui_antd::badge_on(
            ui,
            anchor,
            egui_antd::BadgeContent::Dot,
            egui_antd::BadgeOptions {
                color: Some(color),
                offset: center - anchor.rect.right_top(),
                ..Default::default()
            },
        );
    }
}

/// Attach an activity to the lower right corner of a round or icon button in a narrow rail: the same dot
/// for each, at work with a ring that spreads from it. There is no room for the moving bars of a row.
/// Example: busy -> a blue dot with a ring; idle -> a green dot.
pub(super) fn paint_corner_activity(
    ui: &Ui,
    anchor: &egui::Response,
    color: Color32,
    activity: WorkspaceActivity,
    repaint_controller: &repaint_gate::RepaintController,
) {
    let center = anchor.rect.right_bottom() - Vec2::splat(3.0);
    if activity == WorkspaceActivity::Busy {
        repaint_controller.request_repaint(ui.ctx());
        // One ring in 1.4 seconds, from the dot's edge as far as the rail has room.
        let way = (ui.input(|input| input.time) / 1.4).fract() as f32;
        let ring = Stroke::new(1.0, color.gamma_multiply(1.0 - way));
        ui.painter().circle_stroke(center, 3.5 + 1.5 * way, ring);
    }
    egui_antd::badge_on(
        ui,
        anchor,
        egui_antd::BadgeContent::Dot,
        egui_antd::BadgeOptions {
            color: Some(color),
            offset: center - anchor.rect.right_top(),
            ..Default::default()
        },
    );
}

/// Three bars that move while an agent works, centered on `center`. Example: compact -> 8 points wide.
pub(super) fn paint_busy_activity_indicator(
    ui: &Ui,
    center: egui::Pos2,
    compact: bool,
    repaint_controller: &repaint_gate::RepaintController,
) {
    repaint_controller.request_repaint(ui.ctx());
    let time = ui.input(|input| input.time) as f32;
    let colors = [theme::primary(), theme::warning(), theme::danger()];
    let scale = if compact { 0.78 } else { 1.0 };
    let bar_width = 2.1 * scale;
    let gap = 1.8 * scale;
    let max_height = 10.0 * scale;
    let min_height = 3.5 * scale;
    let total_width = bar_width * 3.0 + gap * 2.0;
    let left = center.x - total_width * 0.5;
    let baseline = center.y + max_height * 0.45;

    for (index, color) in colors.into_iter().enumerate() {
        let phase = time * 8.5 + index as f32 * 1.7;
        let beat = (phase.sin() + 1.0) * 0.5;
        let height = min_height + beat * (max_height - min_height);
        let x = left + index as f32 * (bar_width + gap);
        let rect = egui::Rect::from_min_max(
            egui::pos2(x, baseline - height),
            egui::pos2(x + bar_width, baseline),
        );
        ui.painter()
            .rect_filled(rect, CornerRadius::same(2), color.gamma_multiply(1.08));
    }
}

pub(super) fn workspace_initial(name: &str) -> String {
    name.chars()
        .find(|ch| ch.is_alphanumeric())
        .map(|ch| ch.to_uppercase().collect())
        .unwrap_or_else(|| "W".to_string())
}

pub(super) fn should_show_outline_panel(workspace: Option<&WorkspaceViewData>) -> bool {
    workspace.is_some()
}

pub(super) use gsdv_core::workspace::agent_slots::*;
