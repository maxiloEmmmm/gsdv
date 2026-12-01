//! workspace chrome 绘制与轻量 UI helper。
//!
//! 这里承接 rail、tab、状态点和 editor gutter 等无状态界面片段，
//! 避免 `app.rs` 同时承担顶层状态机和具体控件实现。

use super::*;
use crate::gui::repaint_gate;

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

/// Returns all agent slots that belong to one workspace.
pub(super) fn agent_slots_for_workspace(workspace: &WorkspaceViewData) -> Vec<AgentSlotId> {
    std::iter::once(AgentSlotId::Main)
        .chain(
            workspace
                .subagents
                .iter()
                .filter(|subagent| subagent.workflow_target.is_none())
                .map(|subagent| AgentSlotId::Subagent(subagent.id.clone())),
        )
        .collect()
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

/// 绘制 main/subagent 槽位右键菜单，动作始终绑定被点击的槽位。
///
/// 适用场景：Agent tab 右键操作。示例：running -> `Stop(slot)`。
pub(super) fn agent_slot_context_menu(
    ui: &mut Ui,
    slot: AgentSlotId,
    manually_stopped: bool,
    current_agent_kind: AgentKind,
    current_agent_model: Option<&str>,
    current_agent_model_provider: Option<&str>,
    current_agent_effort: Option<&str>,
    current_agent_fast_mode: Option<bool>,
    current_agent_work_dir: Option<&Path>,
    current_agent_helix_work_dir: Option<&Path>,
    current_agent_name: Option<&str>,
    current_session_id: Option<&str>,
    spotlight_level: Option<u8>,
    allow_spotlight: bool,
    shared_launch_settings: bool,
    action: &mut Option<AgentTabAction>,
    language: AppLanguage,
) {
    let process_action = if manually_stopped {
        (
            i18n::text(language, "Start agent"),
            AgentTabAction::Start(slot.clone()),
        )
    } else {
        (
            i18n::text(language, "Stop agent"),
            AgentTabAction::Stop(slot.clone()),
        )
    };
    if egui_antd::menu_action(ui, process_action.0).clicked() {
        *action = Some(process_action.1);
        ui.close();
    }
    if allow_spotlight {
        egui_antd::submenu(ui, i18n::text(language, "Spotlight registration"), |ui| {
            if spotlight_level.is_some() {
                if egui_antd::menu_action(ui, i18n::text(language, "Remove spotlight registration"))
                    .clicked()
                {
                    *action = Some(AgentTabAction::RemoveSpotlight(slot.clone()));
                    ui.close();
                }
                egui_antd::divider(ui, None);
            }
            for level in 1..=3 {
                if egui_antd::menu_option(
                    ui,
                    spotlight_level == Some(level),
                    i18n::text(
                        language,
                        match level {
                            1 => "Spotlight level 1",
                            2 => "Spotlight level 2",
                            _ => "Spotlight level 3",
                        },
                    ),
                )
                .clicked()
                {
                    *action = Some(AgentTabAction::SetSpotlightLevel(slot.clone(), level));
                    ui.close();
                }
            }
        });
    }
    egui_antd::divider(ui, None);
    if let Some(session_id) = current_session_id {
        if egui_antd::menu_action(ui, i18n::text(language, "Copy session ID")).clicked() {
            *action = Some(AgentTabAction::CopySessionId(session_id.to_string()));
            ui.close();
        }
    } else {
        ui.add_enabled_ui(false, |ui| {
            egui_antd::menu_action(ui, i18n::text(language, "Copy session ID (after chat)"))
        })
        .inner;
    }
    if egui_antd::menu_action(ui, i18n::text(language, "Restart agent")).clicked() {
        *action = Some(AgentTabAction::Restart(slot.clone()));
        ui.close();
    }
    if egui_antd::menu_action(ui, i18n::text(language, "Set model")).clicked() {
        *action = Some(AgentTabAction::SetModel {
            slot: slot.clone(),
            model: current_agent_model.unwrap_or_default().to_string(),
        });
        ui.close();
    }
    let provider_label = i18n::text(language, "Set model provider");
    let provider_label =
        current_agent_model_provider.map(|provider| format!("{provider_label} ({provider})"));
    if current_agent_kind.supports_model_provider()
        && egui_antd::menu_action(
            ui,
            provider_label
                .as_deref()
                .unwrap_or_else(|| i18n::text(language, "Set model provider")),
        )
        .clicked()
    {
        *action = Some(AgentTabAction::SetModelProvider {
            slot: slot.clone(),
            model_provider: current_agent_model_provider.unwrap_or_default().to_string(),
        });
        ui.close();
    }
    if egui_antd::menu_action(ui, i18n::text(language, "Set work-dir")).clicked() {
        *action = Some(AgentTabAction::SetWorkDir {
            slot: slot.clone(),
            work_dir: current_agent_work_dir
                .map(|path| path.to_string_lossy().to_string())
                .unwrap_or_default(),
        });
        ui.close();
    }
    if egui_antd::menu_action(ui, i18n::text(language, "Set Code work-dir")).clicked() {
        *action = Some(AgentTabAction::SetHelixWorkDir {
            slot: slot.clone(),
            work_dir: current_agent_helix_work_dir
                .map(|path| path.to_string_lossy().to_string())
                .unwrap_or_default(),
        });
        ui.close();
    }
    if let Some(name) = current_agent_name
        && egui_antd::menu_action(ui, i18n::text(language, "Rename subagent")).clicked()
    {
        if let AgentSlotId::Subagent(id) = &slot {
            *action = Some(AgentTabAction::RenameSubagent {
                id: id.clone(),
                name: name.to_string(),
            });
        }
        ui.close();
    }
    if shared_launch_settings {
        let label = if current_agent_kind.supports_fast_mode() {
            "Effort · high     Fast · on"
        } else {
            "Effort · high"
        };
        ui.add_enabled_ui(false, |ui| egui_antd::menu_action(ui, label));
    } else {
        egui_antd::submenu(ui, i18n::text(language, "Effort"), |ui| {
            let current = current_agent_effort.unwrap_or_default();
            if egui_antd::menu_option(
                ui,
                current.is_empty(),
                i18n::text(language, "Default effort"),
            )
            .clicked()
            {
                *action = Some(AgentTabAction::SetEffort {
                    slot: slot.clone(),
                    effort: None,
                });
                ui.close();
            }
            for effort in current_agent_kind.effort_levels() {
                if egui_antd::menu_option(ui, current == *effort, *effort).clicked() {
                    *action = Some(AgentTabAction::SetEffort {
                        slot: slot.clone(),
                        effort: Some((*effort).to_string()),
                    });
                    ui.close();
                }
            }
        });
        if current_agent_kind.supports_fast_mode() {
            egui_antd::submenu(ui, i18n::text(language, "Fast mode"), |ui| {
                if egui_antd::menu_option(
                    ui,
                    current_agent_fast_mode.is_none(),
                    i18n::text(language, "Default fast mode"),
                )
                .clicked()
                {
                    *action = Some(AgentTabAction::SetFastMode {
                        slot: slot.clone(),
                        fast_mode: None,
                    });
                    ui.close();
                }
                if egui_antd::menu_option(ui, current_agent_fast_mode == Some(true), "On").clicked()
                {
                    *action = Some(AgentTabAction::SetFastMode {
                        slot: slot.clone(),
                        fast_mode: Some(true),
                    });
                    ui.close();
                }
                if egui_antd::menu_option(ui, current_agent_fast_mode == Some(false), "Off")
                    .clicked()
                {
                    *action = Some(AgentTabAction::SetFastMode {
                        slot: slot.clone(),
                        fast_mode: Some(false),
                    });
                    ui.close();
                }
            });
        }
    }
    egui_antd::submenu(ui, i18n::text(language, "Switch agent"), |ui| {
        for agent_kind in AgentKind::all() {
            if agent_kind == current_agent_kind {
                continue;
            }
            if egui_antd::menu_action(ui, agent_kind.title()).clicked() {
                *action = Some(AgentTabAction::Switch {
                    slot: slot.clone(),
                    next_kind: agent_kind,
                });
                ui.close();
            }
        }
    });
}

/// Collapses main and subagent state into one workspace-level activity.
pub(super) fn workspace_effective_activity(workspace: &WorkspaceViewData) -> WorkspaceActivity {
    if workspace.activity == WorkspaceActivity::Busy
        || workspace
            .subagents
            .iter()
            .any(|subagent| subagent.activity == WorkspaceActivity::Busy)
    {
        return WorkspaceActivity::Busy;
    }
    if workspace.activity == WorkspaceActivity::Error
        || workspace
            .subagents
            .iter()
            .any(|subagent| subagent.activity == WorkspaceActivity::Error)
    {
        return WorkspaceActivity::Error;
    }
    if workspace.activity == WorkspaceActivity::Idle
        || workspace
            .subagents
            .iter()
            .any(|subagent| subagent.activity == WorkspaceActivity::Idle)
    {
        return WorkspaceActivity::Idle;
    }
    WorkspaceActivity::Unknown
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
    reviewer_helix_open: bool,
) -> Option<TerminalSurfaceKind> {
    if reviewer_helix_open {
        return Some(TerminalSurfaceKind::Helix);
    }
    if workspace_terminal_open {
        return Some(TerminalSurfaceKind::Workspace);
    }
    if workspace.route == Route::Reviewer {
        return None;
    }
    match workspace.center_mode {
        CenterMode::Agent | CenterMode::Terminal => Some(TerminalSurfaceKind::Agent),
        CenterMode::Editor | CenterMode::Preview => None,
    }
}

/// 返回当前 Unix 毫秒，适用于轻量 UI 排序时间戳。
pub(super) fn current_unix_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis().min(u128::from(u64::MAX)) as u64)
        .unwrap_or_default()
}

/// Chooses the Helix workdir for a terminal-detected file.
///
/// 触发条件：Agent 终端里的 path:line 被点击后打开 Helix。
/// 不能直接用 workspace dir：monorepo 内嵌 git repo 需要 hx LSP/搜索
/// 以文件所在 repo 为根。
/// 防止回归：文件不在 git repo 时仍能回退到当前 workspace。
pub(super) fn terminal_file_helix_workdir(workspace_dir: &Path, file_path: &Path) -> PathBuf {
    let start = file_path.parent().unwrap_or(file_path);
    start
        .ancestors()
        .take_while(|candidate| *candidate == workspace_dir || candidate.starts_with(workspace_dir))
        .find(|candidate| candidate.join(".git").exists())
        .map(Path::to_path_buf)
        .unwrap_or_else(|| workspace_dir.to_path_buf())
}

/// Resolves a terminal `path:line` path against the active workspace.
pub(super) fn resolve_terminal_file_line_path(workspace_dir: &Path, path: &Path) -> PathBuf {
    if let Some(expanded) = expand_terminal_home_path(path) {
        return expanded;
    }
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        workspace_dir.join(path)
    }
}

/// Expands shell-style home paths before terminal files are opened.
fn expand_terminal_home_path(path: &Path) -> Option<PathBuf> {
    let value = path.to_str()?;
    let home = crate::home::home_dir()?;
    if value == "~" {
        return Some(home);
    }
    value.strip_prefix("~/").map(|rest| home.join(rest))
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

/// Return from the reviewer. Example: arrow -> previous workspace route.
pub(super) fn rail_header_back_button(ui: &mut Ui) -> egui::Response {
    rail_header_icon_button(ui, "Back", "arrow-left")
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
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let initial = workspace_initial(&workspace.name);
    let response = ui.add(shell_tab_button(active, &initial).shape(egui_antd::ButtonShape::Circle));
    let activity = workspace_effective_activity(workspace);
    let (color, status) = activity_style(activity);
    let center = response.rect.right_bottom() - Vec2::splat(3.0);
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

/// Display an active workspace and its status. Example: Idle -> green indicator and Idle caption.
pub(super) fn workspace_rail_row(
    ui: &mut Ui,
    workspace: &WorkspaceViewData,
    active: bool,
    repaint_controller: &repaint_gate::RepaintController,
) -> egui::Response {
    let activity = workspace_effective_activity(workspace);
    let (color, status) = activity_style(activity);
    let response = egui_antd::tree_item(
        ui,
        Path::new(&workspace.name)
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or(&workspace.name),
        egui_antd::TreeItemOptions {
            selected: active,

            icon: Some(shell_icon("folder")),
            ..Default::default()
        },
    );
    // Overlay the activity at the folder edge to keep the whole row one click target.
    let center = egui::pos2(response.rect.left() + 23.0, response.rect.bottom() - 5.0);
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

/// Render a rail command. Example: "setting" -> gear and localized settings label.
pub(super) fn rail_nav_row(ui: &mut Ui, icon: &str, label: &str) -> egui::Response {
    ui.add(
        egui_antd::Button::new(label)
            .variant(egui_antd::ButtonVariant::Text)
            .icon(shell_icon(icon), egui_antd::IconPlacement::Start)
            .size(egui_antd::Size::Small)
            .block(true),
    )
}

pub(super) fn activity_style(activity: WorkspaceActivity) -> (Color32, &'static str) {
    match activity {
        WorkspaceActivity::Busy => (theme::primary(), "Busy"),
        WorkspaceActivity::Idle => (theme::success(), "Idle"),
        WorkspaceActivity::Error => (theme::danger(), "Error"),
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
    workspace.is_some_and(|workspace| workspace.route == Route::Workspace)
}
