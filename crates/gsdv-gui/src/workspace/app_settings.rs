//! The settings dialog: its pages as vertical tabs on the left, the page shown on the right, and what
//! each page edits. A page only changes the settings held by the app and marks them for saving; the
//! font pickers are in [`super::app_dialogs`].
use super::app_dialogs::font_settings_editor;
use super::*;
use egui_antd::{TextKind, typography};
use gsdv_core::codex_extras::{CodexExtra, CodexExtras};

/// Width of the tabs in points.
const TABS: f32 = 156.0;

/// A page of the settings, e.g. Fonts.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum SettingsPage {
    /// Theme, language, frame rate and what gsdv runs on.
    #[default]
    General,
    /// What new workspaces start, the automatic go, the quick replies.
    Agent,
    /// What Codex brings along.
    Codex,
    /// The fonts.
    Fonts,
    /// The network proxy.
    Proxy,
    /// The web page and its API.
    Remote,
    /// The pomodoro clock.
    Pomodoro,
}

impl SettingsPage {
    /// Every page, top first.
    const ALL: [Self; 7] = [
        Self::General,
        Self::Agent,
        Self::Codex,
        Self::Fonts,
        Self::Proxy,
        Self::Remote,
        Self::Pomodoro,
    ];

    /// Its name and icon. Example: Fonts -> ("Fonts", "font-size").
    fn label(self) -> (&'static str, &'static str) {
        match self {
            Self::General => ("General", "setting"),
            Self::Agent => ("Agent", "robot"),
            Self::Codex => ("Codex", "appstore"),
            Self::Fonts => ("Fonts", "font-size"),
            Self::Proxy => ("Network proxy", "global"),
            Self::Remote => ("Remote server", "cloud-server"),
            Self::Pomodoro => ("Pomodoro", "clock-circle"),
        }
    }
}

impl GsdvGuiApp {
    /// The tabs beside the page they show, `footer` points left free under both. Example: a click on
    /// "Fonts" -> the font pickers, from the top; the dialog opened again -> still there.
    pub(super) fn settings_pages(&mut self, ui: &mut Ui, footer: f32) {
        let language = self.ctl.app_language;
        let height = (ui.available_height() - footer).max(120.0);
        let size = Vec2::new(ui.available_width(), height);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        let (tabs, page) = area.split_left_right_at_x(area.left() + TABS);
        let column = |rect| {
            let layout = Layout::top_down(Align::Min);
            egui::UiBuilder::new().max_rect(rect).layout(layout)
        };
        ui.scope_builder(column(tabs), |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            for page in SettingsPage::ALL {
                let (name, icon) = page.label();
                let options = egui_antd::TreeItemOptions {
                    selected: self.settings_page == page,
                    icon: Some(shell_icon(icon)),
                    ..Default::default()
                };
                let name = i18n::text(language, name);
                if egui_antd::tree_item(ui, name, options).clicked() {
                    self.settings_page = page;
                }
            }
        });
        let rule = Stroke::new(1.0, theme::border());
        ui.painter().vline(page.left() + 12.0, page.y_range(), rule);
        let page = page.with_min_x(page.left() + 32.0);
        ui.scope_builder(column(page), |ui| {
            // Each page has a scroll position of its own.
            egui_antd::AntScrollArea::vertical()
                .id_salt(("settings-page", self.settings_page as usize))
                .max_height(height)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
                    self.settings_page_content(ui, language);
                });
        });
    }

    /// What the page shown edits; a change is marked for saving. Example: Pomodoro, 25 -> 30 work
    /// minutes -> the runtime settings are saved.
    fn settings_page_content(&mut self, ui: &mut Ui, language: AppLanguage) {
        let runtime = &mut self.ctl.runtime_settings;
        let mut changed = false;
        match self.settings_page {
            SettingsPage::General => {
                let theme = match self.ctl.workspace.theme_mode {
                    theme::ThemeMode::Light => "Light",
                    theme::ThemeMode::Dark => "Dark",
                };
                settings_row(
                    ui,
                    i18n::text(language, "Theme"),
                    i18n::text(language, theme),
                );
                if language_settings_editor(ui, &mut self.ctl.app_language) {
                    i18n::apply_component_locale(ui.ctx(), self.ctl.app_language);
                    self.ctl.pending_language_settings_save = true;
                }
                changed = rendering_editor(ui, runtime, language);
                ui.add_space(6.0);
                for (name, value) in [
                    ("Terminal backend", "alacritty_terminal"),
                    ("Workspace persistence", "~/.gsdv/store"),
                    ("Agent status", "live hook events (memory only)"),
                ] {
                    settings_row(ui, i18n::text(language, name), value);
                }
            }
            SettingsPage::Agent => {
                if default_agent_settings_editor(ui, &mut self.ctl.default_agent_kind, language) {
                    self.ctl.workspace.agent_launch.kind = self.ctl.default_agent_kind;
                    self.ctl.pending_default_agent_kind_save = true;
                }
                ui.add_space(6.0);
                changed = agent_editor(ui, runtime, &mut self.quick_reply_draft, language);
            }
            SettingsPage::Codex => {
                let (now, busy) = (self.ctl.codex_extras.as_ref(), self.ctl.codex_extras_busy);
                if let Some(want) = codex_extras_editor(ui, now, busy, language) {
                    self.ctl
                        .queue_app_event(WorkspaceEvent::SetCodexExtras(want));
                }
            }
            SettingsPage::Fonts => {
                self.pending_font_settings_save |= font_settings_editor(
                    ui,
                    &mut self.font_settings,
                    &self.system_fonts,
                    &mut self.default_font_filter,
                    &mut self.default_fallback_font_filter,
                    &mut self.agent_font_filter,
                    &mut self.agent_fallback_font_filter,
                    &mut self.terminal_font_filter,
                    &mut self.terminal_fallback_font_filter,
                    &mut self.editor_font_filter,
                    &mut self.editor_fallback_font_filter,
                    language,
                );
            }
            SettingsPage::Proxy => {
                let settings = &mut self.ctl.workspace.network_settings;
                if network_settings_editor(ui, settings, language) {
                    self.ctl.pending_network_settings_save = true;
                }
                ui.add_space(6.0);
                let baseline = self.ctl.network_settings_dialog_baseline.as_ref();
                let (kind, text) = match network_settings_changed_since(baseline, settings) {
                    true => (
                        TextKind::Warning,
                        "Proxy changes are saved. Close Settings to restart open terminals, agents, and Helix sessions immediately.",
                    ),
                    false => (
                        TextKind::Secondary,
                        "Proxy changes apply when terminal-backed sessions start.",
                    ),
                };
                typography(ui, kind, i18n::text(language, text));
            }
            SettingsPage::Remote => {
                let before = runtime.remote_server_settings();
                changed = remote_server_editor(ui, runtime, language);
                keep_in_bounds(runtime);
                self.ctl.pending_remote_server_restart |=
                    changed && before != runtime.remote_server_settings();
            }
            SettingsPage::Pomodoro => changed = pomodoro_editor(ui, runtime, language),
        }
        keep_in_bounds(&mut self.ctl.runtime_settings);
        self.ctl.pending_runtime_settings_save |= changed;
    }
}

/// Map the Ant Select index to a typed setting. Example: select Chinese -> AppLanguage::Chinese.
fn settings_select<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    label: &str,
    value: &mut T,
    choices: &[T],
    title: impl Fn(T) -> &'static str,
) -> bool {
    let options: Vec<_> = choices
        .iter()
        .map(|&choice| egui_antd::OptionItem {
            label: title(choice),
            enabled: true,
        })
        .collect();
    let mut selected = choices.iter().position(|choice| choice == value);
    let response = egui_antd::select_with(
        ui,
        ui.make_persistent_id(id),
        label,
        &options,
        egui_antd::SelectMode::Single(&mut selected),
        egui_antd::SelectOptions {
            show_label: false,
            presentation: egui_antd::SelectPresentation {
                field_width: Some(180.0),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    if response.changed()
        && let Some(index) = selected
    {
        *value = choices[index];
        return true;
    }
    false
}

/// Edit a bounded setting at its stored precision. Example: 14 px + 0.25 -> 14.25 px.
pub(super) fn settings_number<T: egui::emath::Numeric>(
    ui: &mut Ui,
    label: &str,
    value: &mut T,
    bounds: std::ops::RangeInclusive<T>,
    step: f64,
    suffix: &str,
) -> bool {
    let mut number = value.to_f64();
    let response = egui_antd::input_number_field(
        ui,
        label,
        &mut number,
        bounds.start().to_f64()..=bounds.end().to_f64(),
        egui_antd::InputNumberFieldOptions {
            number: egui_antd::InputNumberOptions {
                step,
                precision: Some(if T::INTEGRAL { 0 } else { 2 }),
                ..Default::default()
            },
            hide_label: true,
            suffix,
            ..Default::default()
        },
    );
    if response.changed() {
        *value = T::from_f64(number);
    }
    response.changed()
}

/// Align descriptions, values and editable controls on one grid. Example: Theme and Interface language share a value column.
pub(super) fn settings_field<R>(ui: &mut Ui, label: &str, control: impl FnOnce(&mut Ui) -> R) -> R {
    let label_width = (ui.available_width() * 0.38).min(188.0);
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(
            Vec2::new(label_width, 22.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_min_width(label_width);
                typography(ui, TextKind::Secondary, label);
            },
        );
        control(ui)
    })
    .inner
}

/// Show a read-only setting. Example: Theme -> Dark.
fn settings_row(ui: &mut Ui, label: &str, value: &str) {
    settings_field(ui, label, |ui| typography(ui, TextKind::Body, value));
}

/// Select the application locale. Example: 中文 -> immediately change the interface language.
fn language_settings_editor(ui: &mut Ui, language: &mut AppLanguage) -> bool {
    let label = i18n::text(*language, "Interface language");
    settings_field(ui, label, |ui| {
        settings_select(
            ui,
            "app-language",
            label,
            language,
            i18n::app_languages(),
            i18n::language_label,
        )
    })
}

/// Select the default agent. Example: Claude -> newly added workspaces use Claude.
fn default_agent_settings_editor(
    ui: &mut Ui,
    default_agent_kind: &mut AgentKind,
    language: AppLanguage,
) -> bool {
    let label = i18n::text(language, "New workspace agent");
    settings_field(ui, label, |ui| {
        settings_select(
            ui,
            "default-agent-kind",
            label,
            default_agent_kind,
            &AgentKind::all(),
            AgentKind::title,
        )
    })
}

/// What Codex brings along, a box each, and a button that leaves only images. Returns what the user asks
/// for; the boxes show Codex's file. Example: plugins on, its box clicked -> the same with plugins off.
fn codex_extras_editor(
    ui: &mut Ui,
    now: Option<&Result<CodexExtras, String>>,
    busy: bool,
    language: AppLanguage,
) -> Option<CodexExtras> {
    let tr = |key| i18n::text(language, key);
    let now = match now? {
        Ok(now) => *now,
        Err(error) => {
            typography(ui, TextKind::Warning, error);
            return None;
        }
    };
    let mut want = now;
    ui.add_enabled_ui(!busy, |ui| {
        for extra in CodexExtra::ALL {
            let mut on = now.is_on(extra);
            if egui_antd::checkbox(ui, tr(extra.label()), &mut on).changed() {
                want = want.with(extra, on);
            }
        }
        ui.add_space(4.0);
        if secondary_action(ui, tr("imagegen only")).clicked() {
            want = CodexExtras::ONLY_IMAGEGEN;
        }
    });
    typography(
        ui,
        TextKind::Secondary,
        tr("Edits Codex's config.toml, for new chats."),
    );
    (want != now).then_some(want)
}

/// How often gsdv may draw. Example: 30 -> 60 -> true.
fn rendering_editor(ui: &mut Ui, settings: &mut RuntimeSettings, language: AppLanguage) -> bool {
    let mut changed = false;
    settings_field(ui, i18n::text(language, "Max FPS"), |ui| {
        changed |= settings_number(
            ui,
            i18n::text(language, "Max FPS"),
            &mut settings.max_frame_rate,
            data::MIN_MAX_FRAME_RATE..=data::MAX_MAX_FRAME_RATE,
            1.0,
            "",
        );
    });
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(language, "Caps application-scheduled repaint requests."),
    );
    changed
}

/// The automatic go of a stuck agent and the quick replies; `draft` is the text of a new one. Example:
/// "go" typed and added -> the list ends with go, true.
fn agent_editor(
    ui: &mut Ui,
    settings: &mut RuntimeSettings,
    draft: &mut String,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    settings_field(
        ui,
        i18n::text(language, "Auto go after idle minutes"),
        |ui| {
            changed |= settings_number(
                ui,
                i18n::text(language, "Auto go after idle minutes"),
                &mut settings.agent_busy_auto_go_minutes,
                data::MIN_AGENT_BUSY_AUTO_GO_MINUTES..=data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
                1.0,
                "",
            );
        },
    );
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(
            language,
            "Sends go once when a Busy agent has no new output.",
        ),
    );
    ui.add_space(6.0);
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(language, "Quick replies"),
    );
    changed |= quick_replies_editor(ui, settings, draft, language);
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(
            language,
            "Shown in the Agent right-click menu and under TUI agent terminals.",
        ),
    );
    changed
}

/// The web page: on or off, where it listens and its password. Example: port 20050 -> 20051 -> true.
fn remote_server_editor(
    ui: &mut Ui,
    settings: &mut RuntimeSettings,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    changed |= egui_antd::checkbox(
        ui,
        i18n::text(language, "Enable remote server"),
        &mut settings.remote_server_enabled,
    )
    .changed();
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(
            language,
            "Listens for the built-in remote HTTP and WebSocket API.",
        ),
    );
    ui.add_space(4.0);
    settings_field(ui, i18n::text(language, "Listen address"), |ui| {
        changed |= ui
            .add(
                egui_antd::Input::new(&mut settings.remote_server_host)
                    .width(220.0)
                    .placeholder(data::DEFAULT_REMOTE_SERVER_HOST),
            )
            .changed();
    });
    settings_field(ui, i18n::text(language, "Port"), |ui| {
        changed |= settings_number(
            ui,
            i18n::text(language, "Port"),
            &mut settings.remote_server_port,
            data::MIN_REMOTE_SERVER_PORT..=data::MAX_REMOTE_SERVER_PORT,
            1.0,
            "",
        );
    });
    settings_field(ui, i18n::text(language, "Web password"), |ui| {
        let value = &mut settings.remote_server_password;
        let none = i18n::text(language, "empty: no login");
        changed |= ui
            .add(egui_antd::Input::new(value).width(220.0).placeholder(none))
            .changed();
    });
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(
            language,
            "Changes restart the listener after Settings events are processed.",
        ),
    );
    changed
}

/// The pomodoro clock. Example: 25 -> 30 work minutes -> true.
fn pomodoro_editor(ui: &mut Ui, settings: &mut RuntimeSettings, language: AppLanguage) -> bool {
    let mut changed = false;
    changed |= egui_antd::checkbox(
        ui,
        i18n::text(language, "Enable pomodoro"),
        &mut settings.pomodoro_enabled,
    )
    .changed();
    ui.add_space(6.0);
    settings_field(ui, i18n::text(language, "Work minutes"), |ui| {
        changed |= settings_number(
            ui,
            i18n::text(language, "Work minutes"),
            &mut settings.pomodoro_work_minutes,
            data::MIN_POMODORO_MINUTES..=data::MAX_POMODORO_MINUTES,
            1.0,
            "",
        );
    });
    settings_field(ui, i18n::text(language, "Rest minutes"), |ui| {
        changed |= settings_number(
            ui,
            i18n::text(language, "Rest minutes"),
            &mut settings.pomodoro_rest_minutes,
            data::MIN_POMODORO_MINUTES..=data::MAX_POMODORO_MINUTES,
            1.0,
            "",
        );
    });
    settings_field(
        ui,
        i18n::text(language, "Warning remaining percent"),
        |ui| {
            changed |= settings_number(
                ui,
                i18n::text(language, "Warning remaining percent"),
                &mut settings.pomodoro_warning_remaining_percent,
                data::MIN_POMODORO_WARNING_REMAINING_PERCENT
                    ..=data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
                1.0,
                "%",
            );
        },
    );
    typography(
        ui,
        TextKind::Secondary,
        i18n::text(
            language,
            "Rest shows a pixel cat; state resets when gsdv restarts.",
        ),
    );
    changed
}

/// Bring every number into its range and an empty address back to the default one. Example: 0 fps -> the
/// least allowed.
fn keep_in_bounds(settings: &mut RuntimeSettings) {
    settings.max_frame_rate = settings
        .max_frame_rate
        .clamp(data::MIN_MAX_FRAME_RATE, data::MAX_MAX_FRAME_RATE);
    settings.agent_busy_auto_go_minutes = settings.agent_busy_auto_go_minutes.clamp(
        data::MIN_AGENT_BUSY_AUTO_GO_MINUTES,
        data::MAX_AGENT_BUSY_AUTO_GO_MINUTES,
    );
    settings.pomodoro_work_minutes = settings
        .pomodoro_work_minutes
        .clamp(data::MIN_POMODORO_MINUTES, data::MAX_POMODORO_MINUTES);
    settings.pomodoro_rest_minutes = settings
        .pomodoro_rest_minutes
        .clamp(data::MIN_POMODORO_MINUTES, data::MAX_POMODORO_MINUTES);
    settings.pomodoro_warning_remaining_percent =
        settings.pomodoro_warning_remaining_percent.clamp(
            data::MIN_POMODORO_WARNING_REMAINING_PERCENT,
            data::MAX_POMODORO_WARNING_REMAINING_PERCENT,
        );
    settings.remote_server_host = settings.remote_server_host.trim().to_string();
    if settings.remote_server_host.is_empty() {
        settings.remote_server_host = data::DEFAULT_REMOTE_SERVER_HOST.to_string();
    }
    settings.remote_server_port = settings
        .remote_server_port
        .clamp(data::MIN_REMOTE_SERVER_PORT, data::MAX_REMOTE_SERVER_PORT);
}

/// 绘制快捷回复列表：每条一行带 `×` 删除（预设也可删），末尾输入框加“添加”按钮。
///
/// 示例：`["ok", "next"]` 点 ok 的 `×` -> `["next"]`，返回 true；输入 go 点添加 -> `["next", "go"]`。
fn quick_replies_editor(
    ui: &mut Ui,
    settings: &mut RuntimeSettings,
    draft: &mut String,
    language: AppLanguage,
) -> bool {
    let mut removed = None;
    for reply in &settings.agent_quick_replies {
        ui.horizontal(|ui| {
            if ui
                .add(egui_antd::Button::new("×").size(egui_antd::Size::Small))
                .clicked()
            {
                removed = Some(reply.clone());
            }
            typography(ui, TextKind::Body, reply);
        });
    }
    let mut changed = removed.is_some_and(|reply| settings.remove_agent_quick_reply(&reply));
    ui.horizontal(|ui| {
        let add_label = i18n::text(language, "Add");
        ui.add(
            egui_antd::Input::new(draft)
                .placeholder(i18n::text(language, "New quick reply"))
                .width((ui.available_width() - 72.0).max(80.0)),
        );
        if ui
            .add(egui_antd::Button::new(add_label).size(egui_antd::Size::Small))
            .clicked()
            && settings.add_agent_quick_reply(draft)
        {
            draft.clear();
            changed = true;
        }
    });
    changed
}

/// 绘制网络代理设置，适用于所有新启动的终端后端进程。
fn network_settings_editor(
    ui: &mut Ui,
    settings: &mut NetworkSettings,
    language: AppLanguage,
) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Enable proxy"),
            &mut settings.proxy_enabled,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "Disable this switch to keep proxy values saved without injecting them.",
            ),
        );
        ui.add_space(4.0);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "HTTP / HTTPS / SOCKS proxy"),
        );
        changed |= ui
            .add(
                egui_antd::Input::new(&mut settings.proxy)
                    .width(ui.available_width())
                    .placeholder("http://127.0.0.1:7890 or socks5://127.0.0.1:7891"),
            )
            .changed();
        if !settings.proxy_enabled {
            typography(
                ui,
                TextKind::Secondary,
                i18n::text(
                    language,
                    "Proxy is disabled; proxy and no_proxy values are saved but not injected.",
                ),
            );
        }
        ui.add_space(4.0);
        changed |= egui_antd::checkbox(
            ui,
            i18n::text(language, "Generate paired HTTP/SOCKS env vars"),
            &mut settings.mirror_proxy_protocol,
        )
        .changed();
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(
                language,
                "When enabled, http:// also sets all_proxy=socks5://..., and socks5:// also sets http_proxy/https_proxy=http://....",
            ),
        );
        ui.add_space(4.0);
        typography(
            ui,
            TextKind::Secondary,
            i18n::text(language, "Additional no_proxy entries"),
        );
        changed |= ui
            .add(
                egui_antd::Input::new(&mut settings.no_proxy)
                    .width(ui.available_width())
                    .placeholder("example.com,.internal,10.0.0.0/8"),
            )
            .changed();
        ui.add_space(4.0);
        typography(
            ui,
            TextKind::Secondary,
            format!(
                "{}: {}",
                i18n::text(language, "Built in, always included"),
                data::BUILTIN_NO_PROXY.join(", ")
            ),
        );
        typography(
            ui,
            TextKind::Secondary,
            format!(
                "{}: {}",
                i18n::text(language, "Effective no_proxy"),
                settings.effective_no_proxy()
            ),
        );
    });
    changed
}
