use egui::{Color32, Rect, Ui};
use egui_antd::{
    Button, CheckboxStyle, ComponentDefaults, ComponentTokens, ConfigProvider, Input,
    InputNumberCursor, InputNumberFieldOptions, OtpAppearance, OtpOptions, PasswordOptions,
    SearchOptions, Size, SwitchOptions, SwitchStyle, Theme, ThemeMetrics, checkbox_with,
    focus_input_number, input_number_field, input_number_optional, input_otp_with,
    input_password_with, input_search_with, switch_with,
};

/// Paint the object and checked-dependent checkbox styles.
pub fn checks(ui: &mut Ui, values: &mut [bool; 2]) -> [Rect; 2] {
    let theme = Theme::current(ui);
    let object = checkbox_with(
        ui,
        "Object styles",
        &mut values[0],
        false,
        CheckboxStyle {
            radius: Some(6),
            text: Some(Color32::BLUE),
            ..Default::default()
        },
    );
    ui.add_space(8.0);
    let text = if values[1] {
        theme.warning.normal
    } else {
        theme.muted
    };
    let function = checkbox_with(
        ui,
        "Function styles",
        &mut values[1],
        false,
        CheckboxStyle {
            border: Some(theme.warning.normal),
            checked_fill: Some(theme.warning.normal),
            text: Some(text),
            ..Default::default()
        },
    );
    [object.rect, function.rect]
}

/// Paint three track and thumb styles while keeping the same switch behavior.
pub fn switches(ui: &mut Ui, values: &mut [bool; 3]) -> [Rect; 3] {
    let colors = [
        Color32::from_rgb(245, 210, 210),
        Color32::from_rgb(189, 227, 195),
        Color32::from_rgb(25, 118, 210),
    ];
    std::array::from_fn(|index| {
        let style = if index == 2 {
            SwitchStyle {
                width: Some(32.0),
                height: Some(14.0),
                thumb_size: Some(20.0),
                thumb_inset: Some(-3.0),
                checked_color: Some(colors[index].gamma_multiply(0.5)),
                thumb_color: Some(colors[index]),
                ..Default::default()
            }
        } else {
            SwitchStyle {
                width: Some(40.0),
                checked_color: Some(colors[index]),
                unchecked_color: Some(colors[index]),
                ..Default::default()
            }
        };
        let response = switch_with(
            ui,
            [
                "Object switch",
                "Function switch",
                "Custom indicator switch",
            ][index],
            &mut values[index],
            SwitchOptions {
                size: Some(if index == 0 {
                    Size::Small
                } else {
                    Size::Middle
                }),
                checked_label: if index < 2 { "on" } else { "" },
                unchecked_label: if index < 2 { "off" } else { "" },
                style,
                ..Default::default()
            },
        );
        ui.add_space(8.0);
        response.rect
    })
}

/// Focus the numeric editor after activating a corresponding button.
pub fn number_focus(ui: &mut Ui, value: &mut f64) {
    let mut focus = None;
    ui.horizontal_wrapped(|ui| {
        for (label, cursor) in [
            ("Focus at first", InputNumberCursor::Start),
            ("Focus at last", InputNumberCursor::End),
            ("Focus to select all", InputNumberCursor::All),
            ("Focus prevent scroll", InputNumberCursor::Preserve),
        ] {
            if ui.add(Button::new(label)).clicked() {
                focus = Some(cursor);
            }
        }
    });
    let field = input_number_field(
        ui,
        "Focus number",
        value,
        f64::NEG_INFINITY..=f64::INFINITY,
        InputNumberFieldOptions {
            hide_label: true,
            width: ui.available_width(),
            ..Default::default()
        },
    );
    if let Some(cursor) = focus {
        focus_input_number(&field, cursor);
    }
}

/// Draw both styled number fields with their independent radius and theme colors.
pub fn number_styles(ui: &mut Ui, values: &mut [Option<f64>; 2]) -> [Rect; 2] {
    std::array::from_fn(|index| {
        let mut theme = Theme::current(ui);
        theme.border = if index == 0 {
            theme.primary.normal
        } else {
            Color32::from_rgb(114, 46, 209)
        };
        if index == 1 {
            theme.surface = Color32::from_gray(252);
        }
        let metrics = ThemeMetrics {
            border_radius: 8,
            ..ThemeMetrics::current(ui)
        };
        let label = if index == 0 { "Object" } else { "Function" };
        let rect = ConfigProvider::new(theme)
            .show_with(
                ui,
                metrics,
                ComponentTokens::current(ui),
                ComponentDefaults::default(),
                |ui| {
                    input_number_optional(
                        ui,
                        label,
                        &mut values[index],
                        f64::NEG_INFINITY..=f64::INFINITY,
                        InputNumberFieldOptions {
                            hide_label: true,
                            width: 200.0,
                            placeholder: label,
                            size: Some(if index == 0 {
                                Size::Middle
                            } else {
                                Size::Large
                            }),
                            ..Default::default()
                        },
                    )
                },
            )
            .inner
            .rect;
        ui.add_space(8.0);
        rect
    })
}

/// Values for the six styled input variants.
#[derive(Clone)]
pub struct StyledInputs {
    /// Text values for the normal, textarea, password, OTP, and search fields.
    pub values: [String; 6],
    /// Whether the password is visible during editing.
    pub visible: bool,
}

impl Default for StyledInputs {
    /// Start with the documented TextArea and Password strings.
    fn default() -> Self {
        Self {
            values: ["", "", "TextArea", "Password", "", ""].map(str::to_owned),
            visible: false,
        }
    }
}

/// Draw the semantic style example and preserve all six field states.
pub fn input_styles(ui: &mut Ui, state: &mut StyledInputs) {
    let theme = Theme::current(ui);
    let mut outline = theme;
    outline.border = Color32::from_rgb(105, 111, 199);
    ui.add(
        Input::new(&mut state.values[0])
            .placeholder("Object")
            .width(ui.available_width()),
    );
    ui.add_space(16.0);
    ui.add(
        Input::new(&mut state.values[1])
            .theme(&outline)
            .placeholder("Function")
            .width(ui.available_width()),
    );
    ui.add_space(16.0);
    let mut area = theme;
    area.border = Color32::from_rgb(189, 227, 195);
    ui.add(
        Input::new(&mut state.values[2])
            .theme(&area)
            .multiline(2)
            .resizable(false)
            .show_count(true)
            .count_color(area.border)
            .width(ui.available_width()),
    )
    .accessible_name("Styled TextArea");
    // The browser positions the counter outside the textarea over this gap.
    // Input reserves one line for it, so subtract that line from the gap.
    let count_height =
        ThemeMetrics::line_height(ThemeMetrics::current(ui).font(Size::Middle).size).round();
    ui.add_space(16.0 - count_height);
    outline.border = Color32::from_rgb(245, 211, 196);
    ConfigProvider::new(outline).show(ui, |ui| {
        input_password_with(
            ui,
            "Styled password",
            &mut state.values[3],
            &mut state.visible,
            PasswordOptions {
                width: ui.available_width(),
                ..Default::default()
            },
        );
    });
    ui.add_space(16.0);
    input_otp_with(
        ui,
        ui.id().with("styled otp"),
        &mut state.values[4],
        OtpOptions {
            length: 6,
            label: "Styled OTP",
            formatter: None,
            enabled: true,
        },
        OtpAppearance {
            separator: Some("*"),
            border_color: Some(Color32::from_rgb(110, 140, 251)),
            ..Default::default()
        },
    );
    ui.add_space(16.0);
    let blue = Color32::from_rgb(77, 168, 218);
    outline.border = blue;
    outline.text = blue;
    ConfigProvider::new(outline).show(ui, |ui| {
        input_search_with(
            ui,
            "Styled search",
            &mut state.values[5],
            SearchOptions {
                size: Some(Size::Large),
                placeholder: "Search",
                width: (ui.available_width() - 40.0).max(40.0),
                ..Default::default()
            },
        );
    });
}
