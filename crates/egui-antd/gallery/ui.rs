#[path = "catalog.rs"]
pub mod catalog;
#[path = "demos/mod.rs"]
mod demos;

use egui::{Color32, Frame, Margin, Stroke, Ui, vec2};
use egui_antd::{
    Button, ButtonColor, ButtonTokens, ButtonVariant, ComponentDefaults, ComponentTokens,
    ConfigProvider, Input, InputStatus, InputTokens, PrimaryToken, Size, Status, TextKind, Theme,
    ThemeMetrics, typography,
};

/// Values edited by the interactive component gallery.
#[derive(Default)]
pub struct Gallery {
    /// Keeps the optional loopback inspector alive for this window.
    #[cfg(feature = "devtools")]
    inspector: Option<egui_kit::devtools::Server>,
    /// Component displayed in the main pane, or the overview.
    selected: Option<&'static catalog::Component>,
    /// Whether the native category navigation is shown.
    navigation: bool,
    /// Feedback and theme scope for the App demo.
    ant_app: demos::app_provider::AppExamples,
    /// Inherited settings examples for ConfigProvider.
    provider: demos::app_provider::ProviderExamples,
    /// Selected palette and density in the ConfigProvider example.
    theme_example: usize,
    /// Selected Input example group.
    input_examples: usize,
    /// Groups currently folded in the gallery sidebar.
    collapsed_groups: std::collections::BTreeSet<&'static str>,
    /// State for the supplemental Button and Input examples.
    basic: demos::basic::Basic,
    /// Keyed row heights and sample records for the Table gallery.
    wrapping_table: demos::data_entry::WrappingTable,
    /// Count of successful button activations.
    pub activations: usize,
    /// Name entered in the editable field.
    pub name: String,
    /// Value of the validation error example.
    pub email: String,
    /// Value of the warning example.
    pub handle: String,
}

impl Gallery {
    /// Prepare the gallery examples. Example: `Gallery::new()` starts with an invalid email.
    pub fn new() -> Self {
        Self {
            email: "hello@".into(),
            handle: "temporary".into(),
            ..Self::default()
        }
    }

    /// Select a component directly for a standalone capture. Example: `Gallery::for_component("select")`.
    pub fn for_component(slug: &str) -> Self {
        Self {
            selected: Some(catalog::component(slug).expect("known component")),
            ..Self::new()
        }
    }

    /// Expose the component tree in the interactive gallery. Example: `Gallery::new().with_navigation()`.
    #[cfg_attr(test, allow(dead_code))]
    pub fn with_navigation(mut self) -> Self {
        self.navigation = true;
        self
    }

    /// Attach an inspector for this gallery's lifetime. Example: use port zero for a free local port.
    #[cfg(feature = "devtools")]
    pub fn with_inspector(
        mut self,
        ctx: &egui::Context,
        addr: std::net::SocketAddr,
    ) -> std::io::Result<Self> {
        let server = egui_kit::devtools::attach(ctx, addr)?;
        eprintln!("EGUI_KIT_DEVTOOLS_ADDR={}", server.local_addr());
        self.inspector = Some(server);
        Ok(self)
    }

    /// Render component categories and switch the active demo when selected.
    fn navigate(&mut self, ui: &mut Ui) {
        ui.spacing_mut().item_spacing = vec2(6.0, 5.0);
        egui::Panel::left(egui::Id::unique("component_navigation"))
            .default_size(190.0)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(Theme::LIGHT.surface).inner_margin(10))
            .show(ui, |ui| {
                typography(ui, TextKind::Title, "Components");
                if navigation_row(ui, "Overview", self.selected.is_none()) {
                    self.selected = None;
                }
                egui::ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        for group in catalog::COMPONENTS
                            .chunk_by(|first, second| first.group == second.group)
                        {
                            let name = group[0].group;
                            let folded = self.collapsed_groups.contains(name);
                            if ui
                                .add(
                                    Button::new(name)
                                        .variant(ButtonVariant::Text)
                                        .size(Size::Small),
                                )
                                .clicked()
                            {
                                if folded {
                                    self.collapsed_groups.remove(name);
                                } else {
                                    self.collapsed_groups.insert(name);
                                }
                            }
                            if !self.collapsed_groups.contains(name) {
                                for component in group {
                                    let active = self
                                        .selected
                                        .is_some_and(|selected| selected.slug == component.slug);
                                    if navigation_row(ui, component.title, active) {
                                        self.selected = Some(component);
                                    }
                                }
                            }
                        }
                    });
            });
    }

    /// Draw a component's own demo. Example: selecting "Select" displays a region picker.
    fn show_component(&mut self, ui: &mut Ui, component: &catalog::Component) {
        typography(ui, TextKind::Title, component.title);
        ui.add_space(10.0);
        let slug = component.slug;
        ui.push_id(slug, |ui| match slug {
            "app" => self.ant_app.show(ui),
            "config-provider" => {
                let outer = ui.add(Button::primary("Default theme"));
                let theme = Theme::current(ui).with_primary_color(Color32::from_rgb(114, 46, 209));
                ConfigProvider::new(theme).show(ui, |ui| {
                    ui.add(Button::primary("Local theme"));
                });
                egui_antd::tooltip(outer, "Default Ant Design theme");
                self.show_theme_example(ui);
                self.provider.show(ui);
            }
            "table" => demos::data_entry::table_demo(ui, &mut self.wrapping_table),
            "icon" => demos::official_icons::show(ui),
            "input-number" => {
                if !demos::pickers::show_official_controls(ui, "input-number") {
                    demos::pickers::show(ui, "input-number");
                    self.basic.numbers(ui);
                }
            }
            "button" => {
                let id = ui.scope_id().with("button usage example");
                let mut example = ui
                    .data(|data| data.get_temp::<usize>(id))
                    .unwrap_or_default();
                egui_antd::segmented(
                    ui,
                    &["Overview", "Basic", "Danger", "Ghost", "Disabled"],
                    &mut example,
                );
                ui.data_mut(|data| data.insert_temp(id, example));
                if example == 0 {
                    self.show_buttons(ui);
                    self.basic.buttons(ui);
                } else {
                    ui.push_id(example, |ui| {
                        demos::button_usage_examples::button_usage(
                            ui,
                            example,
                            &mut self.activations,
                        )
                    });
                }
            }
            "input" => {
                if demos::pickers::show_official_controls(ui, "input") {
                    return;
                }
                egui_antd::segmented(
                    ui,
                    &[
                        "Basic input",
                        "Variants and affixes",
                        "TextArea, Search, Password and OTP",
                    ],
                    &mut self.input_examples,
                );
                ui.add_space(6.0);
                match self.input_examples {
                    0 => self.show_inputs(ui),
                    1 => self.basic.inputs(ui),
                    _ => self.basic.specialized_inputs(ui),
                }
            }
            _ => {
                let shown = demos::visual::show(ui, slug)
                    || demos::pickers::show(ui, slug)
                    || demos::data_entry::show(ui, slug);
                assert!(shown, "missing gallery component {slug}");
            }
        });
    }

    /// Switch Ant Design's palette and density in the same panel.
    fn show_theme_example(&mut self, ui: &mut Ui) {
        ui.add_space(12.0);
        egui_antd::segmented(
            ui,
            &["Light", "Dark", "Compact", "Dark compact"],
            &mut self.theme_example,
        );
        let dark = matches!(self.theme_example, 1 | 3);
        let compact = self.theme_example >= 2;
        let theme = if dark { Theme::DARK } else { Theme::LIGHT };
        let metrics = if compact {
            ThemeMetrics::COMPACT
        } else {
            ThemeMetrics::NORMAL
        };
        ConfigProvider::new(theme).show_with(
            ui,
            metrics,
            ComponentTokens::current(ui),
            ComponentDefaults::default(),
            |ui| {
                Frame::new()
                    .fill(theme.surface)
                    .stroke(Stroke::new(1.0, theme.border))
                    .corner_radius(8)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width().min(400.0));
                        typography(ui, TextKind::Body, "Themed controls");
                        ui.add(Button::primary("Publish"));
                        let label = typography(ui, TextKind::Body, "Project name");
                        ui.add(
                            Input::new(&mut self.name)
                                .labelled_by(label.id)
                                .width(210.0),
                        );
                        egui_antd::alert(ui, Status::Success, "Theme applied", "", false);
                    });
            },
        );
        ui.add_space(8.0);
        let button_color = Color32::from_rgb(0, 185, 107);
        let input_color = Color32::from_rgb(235, 47, 150);
        ConfigProvider::new(theme).show_with(
            ui,
            metrics,
            ComponentTokens {
                button: Some(ButtonTokens {
                    primary: Some(PrimaryToken::Seed(button_color)),
                    padding_inline: Some(24.0),
                    ..Default::default()
                }),
                input: Some(InputTokens {
                    primary: Some(PrimaryToken::Seed(input_color)),
                    focus_border: Some(input_color),
                    ..Default::default()
                }),
                ..Default::default()
            },
            ComponentDefaults::default(),
            |ui| {
                ui.horizontal(|ui| {
                    ui.add(Button::primary("Scoped submit"));
                    ui.add(Input::new(&mut self.handle).width(150.0))
                        .accessible_name("Scoped input");
                });
            },
        );
    }

    /// Show the same controls in the native app and the rendering harness.
    pub fn show(&mut self, ui: &mut Ui) {
        ui.spacing_mut().scroll.fade.strength = 0.0;
        if self.navigation {
            self.navigate(ui);
        }
        ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
        let canvas = if self.selected.is_some() {
            Theme::current(ui).surface
        } else {
            Color32::from_gray(245)
        };
        egui::CentralPanel::default()
            .frame(Frame::new().fill(canvas).inner_margin(24))
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.selected.map(|page| page.slug))
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        if let Some(component) = self.selected {
                            self.show_component(ui, component);
                            return;
                        }
                        typography(ui, TextKind::Title, "Ant Design for egui");
                        ui.add_space(10.0);
                        self.show_buttons(ui);
                        ui.add_space(8.0);
                        self.show_inputs(ui);
                    });
            });
    }

    /// Show examples of the native Button variants.
    fn show_buttons(&mut self, ui: &mut Ui) {
        card(ui, "Button", |ui| {
            ui.horizontal_wrapped(|ui| {
                if ui.add(Button::primary("Save changes")).clicked() {
                    self.activations += 1;
                }
                ui.add(Button::new("Cancel"));
                ui.add(Button::new("Add item").variant(ButtonVariant::Dashed));
                ui.add(Button::new("Preview").variant(ButtonVariant::Filled));
                ui.add(Button::new("More").variant(ButtonVariant::Text));
                ui.add(Button::new("Details").variant(ButtonVariant::Link));
            });
            ui.horizontal_wrapped(|ui| {
                ui.add(Button::new("Small").size(Size::Small));
                ui.add(Button::new("Large").size(Size::Large));
                ui.add(
                    Button::new("Delete")
                        .color(ButtonColor::Danger)
                        .variant(ButtonVariant::Solid),
                );
                let saving = ui.add(Button::primary("Saving").loading(true));
                let unavailable = ui.add(Button::new("Unavailable").enabled(false));
                if saving.clicked() || unavailable.clicked() {
                    self.activations += 100;
                }
            });
            typography(
                ui,
                TextKind::Body,
                format!("Save activations: {}", self.activations),
            );
        });
    }

    /// Show the native Input and validation examples.
    fn show_inputs(&mut self, ui: &mut Ui) {
        card(ui, "Input", |ui| {
            let name = typography(ui, TextKind::Body, "Display name");
            ui.add(
                Input::new(&mut self.name)
                    .labelled_by(name.id)
                    .placeholder("e.g. Alex Chen")
                    .allow_clear("Clear display name")
                    .width(320.0),
            );
            let email = typography(ui, TextKind::Body, "Email");
            ui.add(
                Input::new(&mut self.email)
                    .labelled_by(email.id)
                    .status(InputStatus::Error)
                    .width(320.0),
            );
            let handle = typography(ui, TextKind::Body, "Handle");
            ui.add(
                Input::new(&mut self.handle)
                    .labelled_by(handle.id)
                    .status(InputStatus::Warning)
                    .size(Size::Small)
                    .width(320.0),
            );
            let account = typography(ui, TextKind::Body, "Account ID");
            let mut account_id = String::from("AC-1042");
            ui.add(
                Input::new(&mut account_id)
                    .labelled_by(account.id)
                    .enabled(false)
                    .size(Size::Large)
                    .width(320.0),
            );
        });
    }
}

/// Draw an Ant Design menu row for the gallery navigation.
fn navigation_row(ui: &mut Ui, label: &str, active: bool) -> bool {
    let theme = Theme::current(ui);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), 28.0), egui::Sense::click());
    let fill = if active {
        theme.primary.background
    } else if response.hovered() {
        theme.hover_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 6, fill);
    ui.painter().text(
        rect.left_center() + vec2(12.0, 0.0),
        egui::Align2::LEFT_CENTER,
        label,
        egui::FontId::proportional(14.0),
        if active {
            theme.primary.normal
        } else {
            theme.text
        },
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::Button, response.enabled(), active, label)
    });
    response.clicked()
}

/// Match the platform font used by Ant's browser examples. Example: call once during Gallery setup.
pub fn configure_gallery_fonts(ctx: &egui::Context) {
    #[cfg(target_os = "macos")]
    {
        use std::sync::{Arc, OnceLock};

        static FONTS: OnceLock<Option<egui::FontDefinitions>> = OnceLock::new();
        let fonts = FONTS.get_or_init(|| {
            let bytes = std::fs::read("/System/Library/Fonts/SFNS.ttf").ok()?;
            let mut fonts = egui::FontDefinitions::default();
            let name = "Ant Design platform UI".to_owned();
            // Loading the file directly uses its display optical size. The system UI uses
            // the text optical size for Ant's default 14-point labels.
            let font = egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
                coords: egui::epaint::text::VariationCoords::new([(b"opsz", 17.0)]),
                ..Default::default()
            });
            fonts.font_data.insert(name.clone(), Arc::new(font));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, name);
            if let Ok(bytes) = std::fs::read("/System/Library/Fonts/Hiragino Sans GB.ttc") {
                let name = "Ant Design Chinese fallback".to_owned();
                fonts
                    .font_data
                    .insert(name.clone(), Arc::new(egui::FontData::from_owned(bytes)));
                for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                    fonts.families.entry(family).or_default().push(name.clone());
                }
            }
            Some(fonts)
        });
        if let Some(fonts) = fonts {
            ctx.set_fonts(fonts.clone());
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = ctx;
}

/// Group a set of examples on a white surface. Example: `card(ui, "Input", draw_fields)`.
fn card(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1.0, Color32::from_gray(230)))
        .corner_radius(8)
        .inner_margin(Margin::same(18))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            typography(ui, TextKind::Title, label);
            ui.add_space(4.0);
            content(ui);
        });
}

impl eframe::App for Gallery {
    /// Render the gallery on each frame. Example: selecting Save increments its count.
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        self.show(ui);
    }
}
