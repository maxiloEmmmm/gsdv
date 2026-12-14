use egui::{Color32, Id, Pos2, Stroke, Ui, epaint::RoundedRect, epaint::tessellator::path};
use egui_antd::{
    AntApp, AntDirection, AntLocale, Button, ButtonTokens, ButtonWaveEffect, ButtonWaveFrame,
    CardOptions, ColorPickerOptions, ColorPickerState, ComponentDefaults, ComponentTokens,
    ConfigProvider, ConfirmOptions, Date, DatePickerOptions, DialogOptions, Feedback,
    FeedbackOptions, FormLayout, FormLayoutOptions, Input, NoticePlacement, NotificationOptions,
    NotificationPresentation, OptionItem, PaginationOptions, PaginationState, PrimaryToken,
    RadioButtonItem, RadioButtonOptions, RegionalSettings, SearchOptions, SelectMode,
    SelectOptions, SelectPresentation, Size, Status, Table, TableBody, TableColumn, TableOptions,
    TablePresentation, TableSelection, TableState, TextKind, Theme, ThemeMetrics,
    TimePickerBehavior, card_with, color_picker_controlled, date_picker, date_range_picker,
    divider, form_field_with, form_with_layout, input_number, input_search_with, modal_confirm,
    modal_with, pagination_with, radio_buttons, segmented, select_with, switch, tabs,
    time_picker_with, typography,
};

/// State for the two separate App feedback hosts.
pub struct AppExamples {
    /// Basic App holds all feedback for the first example.
    basic: AntApp,
    /// Configured App keeps one message and places notifications at bottom left.
    configured: AntApp,
    /// Whether the warning modal is open.
    warning: bool,
}

impl Default for AppExamples {
    /// Start with no open feedback. Example: the first configured message is numbered one.
    fn default() -> Self {
        Self {
            basic: AntApp::default(),
            configured: AntApp {
                feedback: Feedback::with_options(FeedbackOptions {
                    max_messages: Some(1),
                    notification_placement: NoticePlacement::BottomLeft,
                    ..Default::default()
                }),
                ..Default::default()
            },
            warning: false,
        }
    }
}

impl AppExamples {
    /// Render App feedback controls. Example: a second configured message replaces the first.
    pub fn show(&mut self, ui: &mut Ui) {
        let id = ui.scope_id();
        self.basic.show(ui, id.with("basic app"), |ui, feedback| {
            ui.horizontal_wrapped(|ui| {
                if ui.add(Button::primary("Open message")).clicked() {
                    feedback.message(ui.ctx(), Status::Success, "Success!");
                }
                if ui.add(Button::primary("Open modal")).clicked() {
                    self.warning = true;
                }
                if ui.add(Button::primary("Open notification")).clicked() {
                    feedback.notification_with(
                        ui.ctx(),
                        None,
                        Status::Info,
                        "Notification topLeft",
                        "Hello, Ant Design!!",
                        NotificationOptions {
                            placement: NoticePlacement::TopLeft,
                            ..Default::default()
                        },
                        NotificationPresentation::default(),
                    );
                }
            });
            modal_confirm(
                ui.ctx(),
                id.with("warning"),
                &mut self.warning,
                "This is a warning message",
                ConfirmOptions::notice(Status::Warning),
                |ui| typography(ui, TextKind::Body, "some messages...some messages..."),
            );
        });
        self.configured
            .show(ui, id.with("configured app"), |ui, feedback| {
                ui.horizontal_wrapped(|ui| {
                    if ui.add(Button::primary("Message for only one")).clicked() {
                        feedback.message(ui.ctx(), Status::Success, "Success!");
                    }
                    if ui
                        .add(Button::primary("Notification for bottomLeft"))
                        .clicked()
                    {
                        feedback.notification(
                            ui.ctx(),
                            Status::Info,
                            "Notification",
                            "Hello, Ant Design!!",
                        );
                    }
                });
            });
    }
}

/// Input values used by the ConfigProvider examples.
#[derive(Default)]
pub struct ProviderExamples {
    /// Selected control density.
    size: usize,
    /// Value typed into the scoped input.
    value: String,
    /// Active language option.
    locale: usize,
    /// Current pagination selection.
    page: PaginationState,
    /// Direction option for the mirrored control.
    direction: usize,
    /// Shared value to compare switch thumb direction.
    checked: bool,
    /// Current border-radius option.
    radius: usize,
    /// Whether the button derives hover and press colors from its own seed.
    algorithm: bool,
    /// Scoped feedback state for the configured holder controls.
    holder: HolderExample,
    /// Values for the full upstream size matrix.
    size_matrix: SizeMatrix,
    /// Editable parameters for the official theme example.
    theme_editor: ThemeEditor,
    /// Locale-sensitive fields and modal shown in a separate regional scope.
    locale_matrix: LocaleMatrix,
    /// Direction-sensitive controls in the official style matrix.
    direction_matrix: DirectionMatrix,
}

/// Preserve switch values and rating when changing the regional direction.
struct DirectionMatrix {
    /// Index of the LTR or RTL option.
    direction: usize,
    /// Main switch exposed to the person using the gallery.
    checked: bool,
    /// Checked loading switch.
    busy_checked: bool,
    /// Compact loading switch.
    busy_small: bool,
    /// Current star rating.
    stars: f64,
}

impl Default for DirectionMatrix {
    /// Begin in LTR with a checked switch and two and a half stars.
    fn default() -> Self {
        Self {
            direction: 0,
            checked: true,
            busy_checked: true,
            busy_small: false,
            stars: 2.5,
        }
    }
}

impl DirectionMatrix {
    /// Mirror checked and loading switches and star hit targets.
    /// Example: the rightmost star is the first in RTL.
    fn show(&mut self, ui: &mut Ui) {
        let id = ui.scope_id().with("direction matrix");
        ui.horizontal_wrapped(|ui| {
            typography(ui, TextKind::Body, "Change direction of components:");
            radio_buttons(
                ui,
                id,
                "Component direction",
                &["LTR", "RTL"].map(RadioButtonItem::new),
                &mut self.direction,
                RadioButtonOptions::default(),
            );
        });
        ui.add_space(8.0);
        ConfigProvider::new(Theme::current(ui)).show_regional(
            ui,
            RegionalSettings {
                direction: Some([AntDirection::Ltr, AntDirection::Rtl][self.direction]),
                ..Default::default()
            },
            |ui| {
                typography(ui, TextKind::Body, "Switch example");
                ui.horizontal_wrapped(|ui| {
                    egui_antd::switch_with(
                        ui,
                        "Direction switch",
                        &mut self.checked,
                        Default::default(),
                    );
                    egui_antd::switch_with(
                        ui,
                        "Direction loading switch",
                        &mut self.busy_checked,
                        egui_antd::SwitchOptions {
                            loading: true,
                            ..Default::default()
                        },
                    );
                    egui_antd::switch_with(
                        ui,
                        "Direction small loading switch",
                        &mut self.busy_small,
                        egui_antd::SwitchOptions {
                            loading: true,
                            size: Some(Size::Small),
                            ..Default::default()
                        },
                    );
                });
                typography(ui, TextKind::Body, "Rate example");
                egui_antd::rate_with(ui, 5, &mut self.stars, Default::default());
            },
        );
    }
}

/// Keep temporal selections and a controlled modal through switches in language.
#[derive(Default)]
struct LocaleMatrix {
    /// English or Simplified Chinese radio index.
    language: usize,
    /// Selected day in the regional date field.
    date: Option<Date>,
    /// Selected time in the regional time field.
    time: Option<egui_antd::Time>,
    /// Selected range in the two regional date fields.
    range: [Option<Date>; 2],
    /// Whether the regional modal is open.
    open: bool,
    /// Current page of the 50-row catalogue.
    page: PaginationState,
}

impl LocaleMatrix {
    /// Share one locale across paging, temporal fields, and the modal.
    /// Example: 中文 shows the Chinese date placeholder and dialog actions.
    fn show(&mut self, ui: &mut Ui) {
        let id = ui.scope_id().with("locale matrix");
        ui.horizontal_wrapped(|ui| {
            typography(ui, TextKind::Body, "Change locale of components:");
            radio_buttons(
                ui,
                id,
                "Component language",
                &["English", "中文", "日本語"].map(RadioButtonItem::new),
                &mut self.language,
                RadioButtonOptions::default(),
            );
        });
        ui.add_space(8.0);
        let locale = [AntLocale::EnUs, AntLocale::ZhCn, AntLocale::JaJp][self.language];
        ConfigProvider::new(Theme::current(ui)).show_regional(
            ui,
            RegionalSettings {
                locale: Some(locale),
                ..Default::default()
            },
            |ui| {
                pagination_with(
                    ui,
                    id.with("pagination"),
                    50,
                    &mut self.page,
                    PaginationOptions {
                        show_size_changer: Some(true),
                        ..Default::default()
                    },
                );
                let labels = match locale {
                    AntLocale::EnUs => ["Select date", "Select time", "Start date", "End date"],
                    AntLocale::ZhCn => ["请选择日期", "请选择时间", "开始日期", "结束日期"],
                    AntLocale::JaJp => ["日付を選択", "時間を選択", "開始日付", "終了日付"],
                };
                let month = Date::from_ymd_opt(2026, 11, 1).expect("valid demo month");
                ui.horizontal_wrapped(|ui| {
                    date_picker(ui, id.with("date"), labels[0], month, &mut self.date);
                    time_picker_with(
                        ui,
                        id.with("time"),
                        labels[1],
                        &mut self.time,
                        egui_antd::TimePickerOptions::default(),
                        TimePickerBehavior::default(),
                    );
                    date_range_picker(
                        ui,
                        id.with("range"),
                        [labels[2], labels[3]],
                        month,
                        &mut self.range,
                        DatePickerOptions::default(),
                    );
                });
                if ui.add(Button::primary("Show Modal")).clicked() {
                    self.open = true;
                }
                modal_with(
                    ui.ctx(),
                    id.with("modal"),
                    &mut self.open,
                    "Locale Modal",
                    DialogOptions {
                        footer: Some(Default::default()),
                        ..Default::default()
                    },
                    |ui| typography(ui, TextKind::Body, "Locale Modal"),
                    None,
                );
            },
        );
    }
}

/// Preserve the theme form values across preview redraws.
struct ThemeEditor {
    /// Color seed for the shared preview controls.
    primary: Color32,
    /// Local seed or fixed primary for the Button.
    button: Color32,
    /// In-progress global color value.
    primary_draft: Color32,
    /// In-progress Button color value.
    button_draft: Color32,
    /// Popup state for global colors.
    primary_picker: ColorPickerState,
    /// Popup state for Button colors.
    button_picker: ColorPickerState,
    /// Corner radius edited by InputNumber.
    radius: f64,
    /// Whether Button derives interactive colors from its own seed.
    algorithm: bool,
    /// Text entered into the preview Input.
    input: String,
}

impl Default for ThemeEditor {
    /// Initialize the official colors and six-point radius.
    fn default() -> Self {
        let primary = Color32::from_rgb(22, 119, 255);
        let button = Color32::from_rgb(0, 185, 107);
        Self {
            primary,
            button,
            primary_draft: primary,
            button_draft: button,
            primary_picker: ColorPickerState::default(),
            button_picker: ColorPickerState::default(),
            radius: 6.0,
            algorithm: false,
            input: String::new(),
        }
    }
}

impl ThemeEditor {
    /// Apply each edited token to the preview above the form.
    /// Example: changing Button's color does not recolor the form submit button.
    fn show(&mut self, ui: &mut Ui) {
        let id = ui.scope_id().with("theme editor");
        ConfigProvider::new(Theme::current(ui).with_primary_color(self.primary)).show_with(
            ui,
            ThemeMetrics {
                border_radius: self.radius.round() as u8,
                ..ThemeMetrics::current(ui)
            },
            ComponentTokens {
                button: Some(ButtonTokens {
                    primary: Some(if self.algorithm {
                        PrimaryToken::Seed(self.button)
                    } else {
                        PrimaryToken::Color(self.button)
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
            ComponentDefaults::default(),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(Input::new(&mut self.input).width(180.0))
                        .accessible_name("Theme editor input");
                    ui.add(Button::primary("Button"))
                        .accessible_name("Theme editor button");
                });
            },
        );
        ui.add_space(16.0);
        divider(ui, None);
        ui.add_space(16.0);
        let layout = FormLayoutOptions {
            layout: FormLayout::Horizontal,
            label_width: ui.available_width() / 6.0,
            ..Default::default()
        };
        form_with_layout(ui, id, layout, |ui| {
            form_field_with(ui, "Primary Color", false, &[], layout, None, |ui, _, _| {
                let update = color_picker_controlled(
                    ui,
                    "Primary Color",
                    &mut self.primary_draft,
                    ColorPickerOptions {
                        preview_color: Some(self.primary),
                        ..Default::default()
                    },
                    &mut self.primary_picker,
                );
                if update.change_complete {
                    self.primary = self.primary_draft;
                    ui.ctx().request_repaint();
                }
            });
            form_field_with(ui, "Border Radius", false, &[], layout, None, |ui, _, _| {
                input_number(ui, "Theme radius value", &mut self.radius, 0.0..=100.0);
            });
            form_field_with(ui, "algorithm", false, &[], layout, None, |ui, _, _| {
                switch(ui, "Button algorithm", &mut self.algorithm);
            });
            form_field_with(ui, "Primary Color", false, &[], layout, None, |ui, _, _| {
                let update = color_picker_controlled(
                    ui,
                    "Button Primary Color",
                    &mut self.button_draft,
                    ColorPickerOptions {
                        preview_color: Some(self.button),
                        ..Default::default()
                    },
                    &mut self.button_picker,
                );
                if update.change_complete {
                    self.button = self.button_draft;
                    ui.ctx().request_repaint();
                }
            });
            ui.horizontal(|ui| {
                ui.add_space(layout.label_width + 8.0);
                ui.add(Button::primary("Submit"));
            });
        });
    }
}

/// Editable values retained while the ConfigProvider size changes.
struct SizeMatrix {
    /// Index of the selected density.
    density: usize,
    /// Plain input contents.
    input: String,
    /// Search field contents.
    search: String,
    /// Text area contents.
    notes: String,
    /// The currently shown tab.
    tab: usize,
    /// Selection for the single-option picker.
    selection: Option<usize>,
    /// Chosen date, if any.
    date: Option<Date>,
    /// Chosen range endpoints.
    range: [Option<Date>; 2],
    /// State carried by the sample table.
    table: TableState<usize>,
    /// Visible pager for the three records, which fit on one page.
    table_pagination: PaginationState,
}

impl Default for SizeMatrix {
    /// Start at the upstream defaults. Example: Small, Tab 1, and the selected item demo.
    fn default() -> Self {
        Self {
            density: 0,
            input: String::new(),
            search: String::new(),
            notes: String::new(),
            tab: 0,
            selection: Some(0),
            date: None,
            range: [None; 2],
            table: TableState::default(),
            table_pagination: PaginationState::default(),
        }
    }
}

/// Display record for the Card's embedded two-column table.
struct Person {
    /// Stable row key.
    id: usize,
    /// Name rendered in the first column.
    name: &'static str,
    /// Formatted age rendered in the second column.
    age: &'static str,
}

impl SizeMatrix {
    /// Draw the official density comparison. Example: selecting Large resizes Input and DatePicker.
    fn show(&mut self, ui: &mut Ui) {
        let id = ui.scope_id().with("size matrix");
        radio_buttons(
            ui,
            id,
            "Component size",
            &["Small", "Medium", "Large"].map(RadioButtonItem::new),
            &mut self.density,
            RadioButtonOptions::default(),
        );
        ui.add_space(16.0);
        divider(ui, None);
        ui.add_space(16.0);
        let size = [Size::Small, Size::Middle, Size::Large][self.density];
        ConfigProvider::new(Theme::current(ui)).show_with(
            ui,
            ThemeMetrics::current(ui),
            ComponentTokens::default(),
            ComponentDefaults {
                size: Some(size),
                ..Default::default()
            },
            |ui| {
                let width = ui.available_width();
                ui.spacing_mut().item_spacing.y = 16.0;
                ui.add(Input::new(&mut self.input).width(width))
                    .accessible_name("Size matrix input");
                tabs(
                    ui,
                    &["Tab 1", "Tab 2", "Tab 3"],
                    &mut self.tab,
                    |ui, tab| {
                        typography(
                            ui,
                            TextKind::Body,
                            format!("Content of Tab Pane {}", tab + 1),
                        );
                    },
                );
                input_search_with(
                    ui,
                    "Size matrix search",
                    &mut self.search,
                    SearchOptions {
                        width: (width - ThemeMetrics::current(ui).height(size)).max(1.0),
                        clear_label: Some("Clear search input"),
                        ..Default::default()
                    },
                );
                ui.add(
                    Input::new(&mut self.notes)
                        .width(width)
                        .multiline(2)
                        .textarea_height([44.0, 51.75, 63.875][self.density])
                        .allow_clear("Clear text area"),
                )
                .accessible_name("Size matrix text area");
                select_with(
                    ui,
                    id.with("select"),
                    "Size matrix select",
                    &[OptionItem {
                        label: "demo",
                        enabled: true,
                    }],
                    SelectMode::Single(&mut self.selection),
                    SelectOptions {
                        show_label: false,
                        presentation: SelectPresentation {
                            field_width: Some([70.453, 78.203, 82.938][self.density]),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                let month = Date::from_ymd_opt(2026, 11, 1).expect("valid demo month");
                date_picker(ui, id.with("date"), "Select date", month, &mut self.date);
                date_range_picker(
                    ui,
                    id.with("range"),
                    ["Start date", "End date"],
                    month,
                    &mut self.range,
                    DatePickerOptions::default(),
                );
                ui.add(Button::new("Button"));
                card_with(
                    ui,
                    "Card",
                    CardOptions {
                        width: Some(width),
                        ..Default::default()
                    },
                    |ui| self.show_table(ui, id.with("table")),
                );
            },
        );
    }

    /// Draw the upstream people records. Example: John Brown is 32.
    fn show_table(&mut self, ui: &mut Ui, id: Id) {
        let width = ui.available_width();
        let rows = [
            Person {
                id: 1,
                name: "John Brown",
                age: "32",
            },
            Person {
                id: 2,
                name: "Jim Green",
                age: "42",
            },
            Person {
                id: 3,
                name: "Joe Black",
                age: "32",
            },
        ];
        let columns = [
            TableColumn {
                title: "Name",
                width: Some(width * 0.66),
                cell: |ui, person: &Person| {
                    typography(ui, TextKind::Body, person.name);
                },
                sort: None,
                sort_priority: None,
                filter: None,
            },
            TableColumn {
                title: "Age",
                width: Some(width * 0.34),
                cell: |ui, person: &Person| {
                    typography(ui, TextKind::Body, person.age);
                },
                sort: None,
                sort_priority: None,
                filter: None,
            },
        ];
        Table {
            id,
            rows: &rows,
            columns: &columns,
            row_key: |person| person.id,
            row_label: |person| person.name.to_owned(),
            selectable: false,
            page_size: None,
        }
        .show_with(
            ui,
            &mut self.table,
            TableOptions {
                selection: TableSelection::default(),
                body: TableBody::Paged(TablePresentation {
                    row_dividers: true,
                    ..Default::default()
                }),
            },
        )
        .row_move;
        ui.add_space(16.0);
        pagination_with(
            ui,
            id.with("pagination"),
            rows.len(),
            &mut self.table_pagination,
            PaginationOptions {
                align: egui::Align::Max,
                size: Some(
                    if ComponentDefaults::current(ui).size == Some(Size::Large) {
                        Size::Middle
                    } else {
                        Size::Small
                    },
                ),
                ..Default::default()
            },
        );
    }
}

/// Keep feedback and confirmation state in the holder's regional scope.
struct HolderExample {
    /// Feedback host shared by the message and notification actions.
    app: AntApp,
    /// Whether the confirmation is open.
    confirmation: bool,
}

impl Default for HolderExample {
    /// Keep a maximum of one notification and one message in the holder.
    fn default() -> Self {
        Self {
            app: AntApp {
                feedback: Feedback::with_options(FeedbackOptions {
                    max_messages: Some(1),
                    max_notifications: Some(1),
                    ..Default::default()
                }),
                ..Default::default()
            },
            confirmation: false,
        }
    }
}

impl HolderExample {
    /// Activate feedback from ordinary buttons and render it with small Chinese dialog actions.
    fn show(&mut self, ui: &mut Ui) {
        let id = ui.scope_id().with("configured feedback holder");
        let (message, notification, modal) = ui
            .horizontal_wrapped(|ui| {
                (
                    ui.add(Button::primary("message")).clicked(),
                    ui.add(Button::primary("notification")).clicked(),
                    ui.add(Button::primary("Modal")).clicked(),
                )
            })
            .inner;
        self.confirmation |= modal;
        let provider =
            ConfigProvider::new(Theme::LIGHT.with_primary_color(Color32::from_rgb(114, 46, 209)));
        provider.show_regional(
            ui,
            RegionalSettings {
                locale: Some(AntLocale::ZhCn),
                ..Default::default()
            },
            |ui| {
                provider.show_with(ui, ThemeMetrics::NORMAL, ComponentTokens::default(), ComponentDefaults {
                        size: Some(Size::Small),
                        ..Default::default()
                    }, |ui| {
                        self.app.show(ui, id, |ui, feedback| {
                            if message {
                                feedback.message(
                                    ui.ctx(),
                                    Status::Info,
                                    "This is a normal message",
                                );
                            }
                            if notification {
                                feedback.notification(
                                    ui.ctx(),
                                    Status::Info,
                                    "Notification Title",
                                    "This is the content of the notification. This is the content of the notification. This is the content of the notification.",
                                );
                            }
                            modal_confirm(
                                ui.ctx(),
                                id.with("confirm"),
                                &mut self.confirmation,
                                "Do you want to delete these items?",
                                ConfirmOptions::confirm(),
                                |ui| typography(ui, TextKind::Body, "Some descriptions"),
                            );
                        })
                    });
            },
        );
    }
}

impl ProviderExamples {
    /// Draw the scoped examples. Example: switching language only changes the inner pagination.
    pub fn show(&mut self, ui: &mut Ui) {
        let provider = ConfigProvider::new(Theme::LIGHT);
        segmented(
            ui,
            &["Small scope", "Medium scope", "Large scope"],
            &mut self.size,
        );
        provider.show_with(
            ui,
            ThemeMetrics::NORMAL,
            ComponentTokens::default(),
            ComponentDefaults {
                size: Some([Size::Small, Size::Middle, Size::Large][self.size]),
                ..Default::default()
            },
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(Input::new(&mut self.value).placeholder("Scoped size input"))
                        .accessible_name("Scoped size input");
                    ui.add(Button::new("Scoped size button"));
                    ui.add(Button::new("Explicit size").size(Size::Middle));
                })
            },
        );
        ui.add_space(8.0);
        segmented(ui, &["English scope", "中文作用域"], &mut self.locale);
        provider.show_regional(
            ui,
            RegionalSettings {
                locale: Some([AntLocale::EnUs, AntLocale::ZhCn][self.locale]),
                ..Default::default()
            },
            |ui| {
                pagination_with(
                    ui,
                    Id::unique("provider demo pages"),
                    100,
                    &mut self.page,
                    PaginationOptions {
                        quick_jump_button: Some(""),
                        ..Default::default()
                    },
                );
            },
        );
        ui.add_space(8.0);
        segmented(ui, &["Left to right", "Right to left"], &mut self.direction);
        provider.show_regional(
            ui,
            RegionalSettings {
                direction: Some([AntDirection::Ltr, AntDirection::Rtl][self.direction]),
                ..Default::default()
            },
            |ui| {
                egui_antd::switch(ui, "Scoped direction switch", &mut self.checked);
            },
        );
        ui.add_space(8.0);
        segmented(ui, &["Radius 6", "Radius 2"], &mut self.radius);
        egui_antd::checkbox(ui, "Button color algorithm", &mut self.algorithm);
        let button = Color32::from_rgb(0, 185, 107);
        provider.show_with(
            ui,
            ThemeMetrics {
                border_radius: [6, 2][self.radius],
                ..ThemeMetrics::NORMAL
            },
            ComponentTokens {
                button: Some(ButtonTokens {
                    primary: Some(if self.algorithm {
                        PrimaryToken::Seed(button)
                    } else {
                        PrimaryToken::Color(button)
                    }),
                    ..Default::default()
                }),
                ..Default::default()
            },
            ComponentDefaults::default(),
            |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.add(Input::new(&mut self.value).placeholder("Themed input"))
                        .accessible_name("Themed input");
                    ui.add(Button::primary("Themed button"));
                })
            },
        );
        ui.add_space(8.0);
        self.holder.show(ui);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            for (label, effect) in [
                ("Disabled", ButtonWaveEffect::Disabled),
                ("Default", ButtonWaveEffect::Default),
                ("Inset", ButtonWaveEffect::Paint(inset_wave)),
            ] {
                provider.show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        button: Some(ButtonTokens {
                            wave: Some(effect),
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| ui.add(Button::primary(label)),
                );
            }
        });
        ui.add_space(16.0);
        ui.scope_builder(
            egui::UiBuilder::new()
                .accessibility_role(egui::Role::Group)
                .accessibility_label("Size matrix"),
            |ui| self.size_matrix.show(ui),
        );
        ui.add_space(24.0);
        self.theme_editor.show(ui);
        ui.add_space(24.0);
        self.locale_matrix.show(ui);
        ui.add_space(24.0);
        self.direction_matrix.show(ui);
    }
}

/// Paint the official one-second expanding dot inside the rounded button.
/// Example: a left-side click illuminates the left edge first.
fn inset_wave(ui: &Ui, wave: ButtonWaveFrame) -> bool {
    if wave.elapsed >= 1.0 {
        return false;
    }
    let progress = crate::overlays::css_bezier(wave.elapsed, 0.0, 0.0, 0.58, 1.0);
    let radius = 100.0 * progress;
    let mut outline = Vec::new();
    path::rounded_rectangle(&mut outline, RoundedRect::new(wave.bounds, wave.radius));
    let mut dot: Vec<Pos2> = (0..48)
        .map(|index| {
            let angle = std::f32::consts::TAU * index as f32 / 48.0;
            wave.origin + radius * egui::Vec2::angled(angle)
        })
        .collect();
    let mut clipped = Vec::with_capacity(dot.len());
    // Both shapes are convex. Clip against the rounded outline to keep the expanding dot
    // inside the actual corners, where a rectangular painter clip would spill white.
    for (start, end) in outline.iter().zip(outline.iter().cycle().skip(1)) {
        let edge = *end - *start;
        let distance = |point: Pos2| {
            let delta = point - *start;
            edge.x * delta.y - edge.y * delta.x
        };
        let Some(mut previous) = dot.last().copied() else {
            break;
        };
        let mut before = distance(previous);
        for &current in &dot {
            let after = distance(current);
            if (before < 0.0) != (after < 0.0) {
                clipped.push(previous.lerp(current, before / (before - after)));
            }
            if after >= 0.0 {
                clipped.push(current);
            }
            previous = current;
            before = after;
        }
        std::mem::swap(&mut dot, &mut clipped);
        clipped.clear();
    }
    if dot.len() >= 3 && radius > f32::EPSILON {
        ui.painter().add(egui::Shape::convex_polygon(
            dot,
            Color32::from_white_alpha((166.0 * (1.0 - progress)).round() as u8),
            Stroke::NONE,
        ));
    }
    true
}
