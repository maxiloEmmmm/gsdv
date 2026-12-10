//! Agent 主界面的外置脚本工具。
//!
//! 本模块只维护外置工具的扫描、刷新、执行和 modal 绘制。所有慢 IO 都
//! 通过后台 runtime 完成，结果再回到唯一 AppEvent 队列。

use super::*;
use egui_antd as ant;
pub(super) use gsdv_core::workspace::extra_tools::*;
use tokio::io::AsyncReadExt;

impl GsdvGuiApp {
    /// 切换外置工具 modal，只允许在 Agent 主界面打开。
    pub(super) fn toggle_extra_tools(&mut self) {
        if self.ctl.layer(LayerKind::ExtraTools).is_some() {
            self.ctl.close_extra_tools();
            return;
        }
        if !self.extra_tools_shortcut_context_allowed() {
            return;
        }
        self.ctl
            .set_layer(LayerKind::ExtraTools, Some(AppLayer::ExtraTools));
        self.ctl.mark_extra_tools_scan_due();
        self.ctl.request_app_repaint();
    }

    /// 绘制外置工具右侧抽屉。
    pub(super) fn extra_tools_dialog(&mut self, ctx: &egui::Context) {
        let Some(id) = self.ctl.layer_id(LayerKind::ExtraTools) else {
            return;
        };
        let mut action_request = None;
        let mut interrupt_request = None;
        let mut close_requested = false;
        self.workspace_drawer(ctx, LayerKind::ExtraTools, |app, ui| {
            extra_tools_drawer_ui(
                ui,
                &mut app.ctl.extra_tools,
                &mut action_request,
                &mut interrupt_request,
                &mut close_requested,
                app.ctl.app_language,
            );
        });
        if close_requested {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CloseOverlay(id)));
        }
        if let Some(key) = interrupt_request {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::ExtraToolInterruptRequested { key },
            ));
        }
        if let Some((key, action)) = action_request {
            self.queue_frontend_event(AppEvent::Workspace(
                WorkspaceEvent::ExtraToolActionRequested { key, action },
            ));
        }
    }

    /// 返回当前快捷键上下文是否允许打开外置工具。
    fn extra_tools_shortcut_context_allowed(&self) -> bool {
        self.active_app_dialog().is_none()
            && self.ctl.layer(LayerKind::Notifications).is_none()
            && !self.ctl.workspace_terminal_drawer_is_open()
            && !self.ctl.helix_drawer_is_open()
            && self
                .ctl
                .current_workspace()
                .is_some_and(|workspace| workspace.center_mode == CenterMode::Agent)
    }
}

/// 绘制右侧抽屉里的外置工具内容。
fn extra_tools_drawer_ui(
    ui: &mut Ui,
    state: &mut ExtraToolsState,
    action_request: &mut Option<(ExtraToolKey, String)>,
    interrupt_request: &mut Option<ExtraToolKey>,
    close_requested: &mut bool,
    language: AppLanguage,
) {
    let _ = close_requested;
    let layout = extra_tool_layout(state);
    ui.vertical(|ui| {
        egui_antd::AntScrollArea::vertical()
            .id_salt("extra-tools-scroll")
            .show(ui, |ui| {
                extra_tool_section_ui(
                    ui,
                    ExtraToolScope::Global,
                    &mut state.global,
                    layout,
                    action_request,
                    interrupt_request,
                    language,
                );
                ui.add_space(18.0);
                extra_tool_section_ui(
                    ui,
                    ExtraToolScope::Workspace,
                    &mut state.workspace,
                    layout,
                    action_request,
                    interrupt_request,
                    language,
                );
            });
    });
}

/// 计算所有分区共享的 card 尺寸。
fn extra_tool_layout(state: &ExtraToolsState) -> ExtraToolLayout {
    let max_rows = state
        .global
        .iter()
        .chain(state.workspace.iter())
        .filter_map(|card| {
            card.metadata
                .as_ref()
                .filter(|metadata| metadata.tool_type == ExtraToolType::Card && metadata.input_need)
                .map(|metadata| metadata.input_rows.max(1))
        })
        .max()
        .unwrap_or(1);
    let visible_rows = max_rows.clamp(1, EXTRA_TOOL_MAX_VISIBLE_INPUT_ROWS);
    let input_height = visible_rows as f32 * EXTRA_TOOL_INPUT_ROW_HEIGHT;
    ExtraToolLayout {
        card_width: EXTRA_TOOL_CARD_WIDTH,
        card_height: EXTRA_TOOL_CARD_BASE_HEIGHT + input_height,
        input_height,
    }
}

/// 绘制一个外置工具分区。
fn extra_tool_section_ui(
    ui: &mut Ui,
    scope: ExtraToolScope,
    cards: &mut [ExtraToolCard],
    layout: ExtraToolLayout,
    action_request: &mut Option<(ExtraToolKey, String)>,
    interrupt_request: &mut Option<ExtraToolKey>,
    language: AppLanguage,
) {
    ant::typography(
        ui,
        ant::TextKind::Strong,
        i18n::text(language, scope.title()),
    );
    ui.add_space(6.0);
    if cards.is_empty() {
        ant::typography(
            ui,
            ant::TextKind::Secondary,
            i18n::text(language, "No scripts"),
        );
        return;
    }
    let gap = 10.0;
    extra_tool_switch_grid_ui(ui, cards, action_request, language);
    if cards.iter().any(extra_tool_is_switch) && cards.iter().any(extra_tool_is_card) {
        ui.add_space(10.0);
    }
    let card_count = cards.iter().filter(|card| extra_tool_is_card(card)).count();
    if card_count == 0 {
        return;
    }
    let columns = ((ui.available_width() + gap) / (layout.card_width + gap))
        .floor()
        .max(1.0) as usize;
    egui::Grid::new(format!("extra-tools-grid-{:?}", scope))
        .num_columns(columns)
        .spacing(Vec2::new(gap, gap))
        .show(ui, |ui| {
            let mut visible_index = 0;
            for card in cards.iter_mut().filter(|card| extra_tool_is_card(card)) {
                extra_tool_card_ui(
                    ui,
                    layout,
                    card,
                    action_request,
                    interrupt_request,
                    language,
                );
                visible_index += 1;
                if visible_index % columns == 0 {
                    ui.end_row();
                }
            }
        });
}

/// 绘制 switch 工具网格。
fn extra_tool_switch_grid_ui(
    ui: &mut Ui,
    cards: &mut [ExtraToolCard],
    action_request: &mut Option<(ExtraToolKey, String)>,
    language: AppLanguage,
) {
    let switches = cards
        .iter()
        .filter(|card| extra_tool_is_switch(card))
        .count();
    if switches == 0 {
        return;
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing = Vec2::new(8.0, 8.0);
        ui.horizontal_wrapped(|ui| {
            for card in cards.iter_mut().filter(|card| extra_tool_is_switch(card)) {
                extra_tool_switch_ui(ui, card, action_request, language);
            }
        });
    });
}

/// 返回工具是否为 card 展示。
fn extra_tool_is_card(card: &ExtraToolCard) -> bool {
    card.metadata
        .as_ref()
        .map(|metadata| metadata.tool_type == ExtraToolType::Card)
        .unwrap_or(true)
}

/// 返回工具是否为 switch 展示。
fn extra_tool_is_switch(card: &ExtraToolCard) -> bool {
    card.metadata
        .as_ref()
        .is_some_and(|metadata| metadata.tool_type == ExtraToolType::Switch)
}

/// 绘制单个 switch 工具。
fn extra_tool_switch_ui(
    ui: &mut Ui,
    card: &mut ExtraToolCard,
    action_request: &mut Option<(ExtraToolKey, String)>,
    language: AppLanguage,
) {
    let current = extra_tool_switch_value(card);
    ui.push_id((&card.key.scope, &card.key.path), |ui| {
        let mut value = current.unwrap_or(false);
        ui.horizontal(|ui| {
            let response = ant::switch_with(
                ui,
                &card.label,
                &mut value,
                ant::SwitchOptions {
                    small: true,
                    disabled: current.is_none(),
                    loading: card.processing || card.value_in_flight,
                    ..Default::default()
                },
            );
            let caption =
                ant::typography(ui, ant::TextKind::Body, &card.label).interact(Sense::click());
            if response.changed()
                || (caption.clicked()
                    && current.is_some()
                    && !card.processing
                    && !card.value_in_flight)
            {
                *action_request = Some((card.key.clone(), (!current.unwrap_or(false)).to_string()));
            }
            let hint = if card.processing {
                Some("processing...")
            } else if card.value_in_flight {
                Some("loading...")
            } else if current.is_none() {
                Some("value must be true or false")
            } else {
                None
            };
            if let Some(hint) = hint {
                ant::tooltip(response.union(caption), i18n::text(language, hint));
            }
        });
    });
}

/// 从 value stdout 解析 switch 当前值。
fn extra_tool_switch_value(card: &ExtraToolCard) -> Option<bool> {
    match card.value.trim() {
        "true" => Some(true),
        "false" => Some(false),
        _ => None,
    }
}

/// 绘制单个外置工具 card。
fn extra_tool_card_ui(
    ui: &mut Ui,
    layout: ExtraToolLayout,
    card: &mut ExtraToolCard,
    action_request: &mut Option<(ExtraToolKey, String)>,
    interrupt_request: &mut Option<ExtraToolKey>,
    language: AppLanguage,
) {
    ui.push_id(egui::IdSalt::new((card.key.scope, &card.key.path)), |ui| {
        ant::card_presented(
            ui,
            "",
            ant::CardOptions {
                small: true,
                width: Some(layout.card_width),
                ..Default::default()
            },
            ant::CardPresentation {
                style: ant::CardStyle {
                    border_color: card.error.as_ref().map(|_| theme::danger_border()),
                    ..Default::default()
                },
                ..Default::default()
            },
            |ui| {
                ui.set_min_height((layout.card_height - 24.0).max(1.0));
                ant::typography(ui, ant::TextKind::Strong, &card.label);
                extra_tool_value_ui(ui, card, language);
                if card
                    .metadata
                    .as_ref()
                    .is_some_and(|metadata| metadata.input_need)
                {
                    extra_tool_input_ui(ui, layout, card, language);
                }
                ui.add_space(8.0);
                extra_tool_action_buttons(ui, card, action_request, interrupt_request, language);
            },
        );
    });
}

/// 绘制 card 的 value 区域。
fn extra_tool_value_ui(ui: &mut Ui, card: &ExtraToolCard, language: AppLanguage) {
    if card.processing {
        ant::typography(
            ui,
            ant::TextKind::Warning,
            i18n::text(language, "processing..."),
        );
    } else if card.value_in_flight && card.value.is_empty() {
        ant::typography(
            ui,
            ant::TextKind::Secondary,
            i18n::text(language, "loading..."),
        );
    } else {
        ant::typography(
            ui,
            ant::TextKind::Body,
            if card.value.is_empty() {
                "-"
            } else {
                &card.value
            },
        );
    }
    if let Some(error) = &card.error {
        ant::typography(ui, ant::TextKind::Danger, error);
    }
}

/// 绘制可滚动的多行 input 区域。
fn extra_tool_input_ui(
    ui: &mut Ui,
    layout: ExtraToolLayout,
    card: &mut ExtraToolCard,
    language: AppLanguage,
) {
    let desired_rows = card
        .metadata
        .as_ref()
        .map(|metadata| metadata.input_rows.max(1))
        .unwrap_or(1);
    let width = ui.available_width();
    ui.add(
        ant::Input::new(&mut card.input)
            .multiline(desired_rows)
            .width(width)
            .textarea_height(layout.input_height)
            .placeholder(i18n::text(language, "input")),
    );
}

/// 绘制单个 card 的 action 和中断按钮。
fn extra_tool_action_buttons(
    ui: &mut Ui,
    card: &mut ExtraToolCard,
    action_request: &mut Option<(ExtraToolKey, String)>,
    interrupt_request: &mut Option<ExtraToolKey>,
    language: AppLanguage,
) {
    ui.horizontal_wrapped(|ui| {
        let actions = card
            .metadata
            .as_ref()
            .map(|metadata| metadata.actions.as_slice())
            .unwrap_or_default();
        for action in actions {
            let response = ui.add(
                ant::Button::new(action.as_str())
                    .size(ant::Size::Small)
                    .enabled(!card.processing),
            );
            if response.clicked() {
                *action_request = Some((card.key.clone(), action.clone()));
            }
        }
        if card.processing
            && ui
                .add(
                    ant::Button::new(i18n::text(language, "Interrupt"))
                        .size(ant::Size::Small)
                        .color(ant::ButtonColor::Danger),
                )
                .clicked()
        {
            *interrupt_request = Some(card.key.clone());
        }
    });
}

pub(super) use shared::extra_tools::*;
