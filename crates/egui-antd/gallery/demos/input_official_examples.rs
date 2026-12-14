use egui::{Color32, Id, Rect, Ui};
use egui_antd::{
    IconStyle, Input, InputStatus, InputVariant, OfficialIcon, OtpAppearance, OtpOptions,
    PopupBehavior, PopupOptions, PopupTrigger, RateOptions, SearchOptions, Size, TextKind, Theme,
    checkbox, grid, input_otp_with, input_search_with, rate_with, tooltip_with, typography,
};

/// Render the plain Input example. Example: typing saves the same text the field displays.
pub fn basic(ui: &mut Ui, value: &mut String) {
    ui.add(
        Input::new(value)
            .placeholder("Basic usage")
            .width(ui.available_width()),
    )
    .accessible_name("Basic usage");
}

/// Display the three input sizes with the upstream user icon. Example: large measures 40 points.
pub fn sizes(ui: &mut Ui, values: &mut [String; 3]) {
    for ((size, label), value) in [
        (Size::Large, "large size"),
        (Size::Middle, "default size"),
        (Size::Small, "small size"),
    ]
    .into_iter()
    .zip(values)
    {
        let mut field = Input::new(value)
            .placeholder(label)
            .size(size)
            .width(ui.available_width());
        if let Some(icon) = OfficialIcon::find("user", IconStyle::Outlined) {
            field = field.prefix_icon(icon);
        }
        ui.add(field).accessible_name(label);
    }
}

/// Display the four surfaces and a filled Search. Example: Borderless still accepts input.
pub fn variants(ui: &mut Ui, values: &mut [String; 5]) {
    for ((variant, label), value) in [
        (InputVariant::Outlined, "Outlined"),
        (InputVariant::Filled, "Filled"),
        (InputVariant::Borderless, "Borderless"),
        (InputVariant::Underlined, "Underlined"),
    ]
    .into_iter()
    .zip(&mut values[..4])
    {
        ui.add(
            Input::new(value)
                .placeholder(label)
                .variant(variant)
                .width(ui.available_width()),
        )
        .accessible_name(label);
        ui.add_space(4.0);
    }
    input_search_with(
        ui,
        "Filled search",
        &mut values[4],
        SearchOptions {
            placeholder: "Filled",
            width: (ui.available_width() - 32.0).max(32.0),
            variant: Some(InputVariant::Filled),
            ..Default::default()
        },
    );
}

/// Compare single-line and multiline counters. Example: the last textarea stays 120 points high.
pub fn counts(ui: &mut Ui, values: &mut [String; 3]) {
    let width = ui.available_width();
    let [single, adjustable, fixed] = values;
    ui.add(
        Input::new(single)
            .width(width)
            .show_count(true)
            .max_length(20),
    )
    .accessible_name("Input with count");
    ui.add_space(24.0);
    ui.add(
        Input::new(adjustable)
            .placeholder("can resize")
            .width(width)
            .multiline(2)
            .show_count(true)
            .max_length(100),
    )
    .accessible_name("can resize");
    // TextArea reserves the counter line that overlaps the browser's following gap.
    ui.add_space(2.0);
    ui.add(
        Input::new(fixed)
            .placeholder("disable resize")
            .width(width)
            .multiline(2)
            .textarea_height(120.0)
            .resizable(false)
            .show_count(true)
            .max_length(100),
    )
    .accessible_name("disable resize");
}

/// Render both four-row examples. Example: the second field stores at most six characters.
pub fn textarea(ui: &mut Ui, values: &mut [String; 2]) {
    let [notes, limited] = values;
    let width = ui.available_width();
    ui.add(Input::new(notes).multiline(4).width(width))
        .accessible_name("Notes");
    ui.add_space(14.0);
    ui.add(
        Input::new(limited)
            .multiline(4)
            .max_length(6)
            .placeholder("maxLength is 6")
            .width(width),
    )
    .accessible_name("maxLength is 6");
}

/// Render both validation states with and without the clock glyph. Example: a warning remains editable.
pub fn statuses(ui: &mut Ui, values: &mut [String; 4]) {
    let icon = OfficialIcon::find("clock-circle", IconStyle::Outlined);
    let width = ui.available_width();
    for ((label, status, prefixed), value) in [
        ("Error", InputStatus::Error, false),
        ("Warning", InputStatus::Warning, false),
        ("Error with prefix", InputStatus::Error, true),
        ("Warning with prefix", InputStatus::Warning, true),
    ]
    .into_iter()
    .zip(values)
    {
        let mut field = Input::new(value)
            .status(status)
            .placeholder(label)
            .width(width);
        if let Some(icon) = icon.filter(|_| prefixed) {
            field = field.prefix_icon(icon);
        }
        ui.add(field).accessible_name(label);
    }
}

/// Draw all seven OTP appearances while retaining each independent model.
pub fn otp(ui: &mut Ui, values: &mut [String; 7]) -> Vec<Rect> {
    let mut rects = Vec::with_capacity(values.len());
    let formatter = |text: &str| text.to_uppercase();
    let colored = |index: usize| {
        Some((
            "—".to_owned(),
            if index % 2 == 0 {
                Color32::BLUE
            } else {
                Color32::RED
            },
        ))
    };
    for (index, title) in [
        "With formatter (Upcase)",
        "With Disabled",
        "With Length (8)",
        "With variant",
        "With custom display character",
        "With custom ReactNode separator",
        "With custom function separator",
    ]
    .into_iter()
    .enumerate()
    {
        typography(ui, TextKind::Strong, title);
        let response = input_otp_with(
            ui,
            Id::new(("official otp", index)),
            &mut values[index],
            OtpOptions {
                length: if index == 2 { 8 } else { 6 },
                label: title,
                formatter: (index == 0).then_some(&formatter as &dyn Fn(&str) -> String),
                enabled: index != 1,
            },
            OtpAppearance {
                variant: if index == 3 {
                    InputVariant::Filled
                } else {
                    InputVariant::Outlined
                },
                mask: (index == 4).then_some('🔒'),
                separator: (index == 5).then_some("/"),
                separator_render: (index == 6)
                    .then_some(&colored as &dyn Fn(usize) -> Option<(String, Color32)>),
                ..Default::default()
            },
        );
        rects.push(response.rect);
        ui.add_space(8.0);
    }
    rects
}

/// Constrain the current draft to the documented decimal grammar and show its focused preview.
pub fn input_tooltip(ui: &mut Ui, value: &mut String) -> Rect {
    let before = value.clone();
    let response = ui.add(
        Input::new(value)
            .placeholder("Input a number")
            .width(120.0)
            .max_length(16),
    );
    if response.changed() && !valid_decimal(value) {
        *value = before;
    }
    if response.lost_focus() {
        if value.ends_with('.') || value == "-" {
            value.pop();
        }
        let start = usize::from(value.starts_with('-'));
        let digits = value[start..].len() - value[start..].trim_start_matches('0').len();
        let integer = value[start + digits..].starts_with(|c: char| c.is_ascii_digit());
        let remove = if integer {
            digits
        } else {
            digits.saturating_sub(1)
        };
        value.replace_range(start..start + remove, "");
    }
    let text = if value.is_empty() {
        "Input a number".to_owned()
    } else if value == "-" {
        value.clone()
    } else {
        grouped_number(value)
    };
    let rect = response.rect;
    tooltip_with(
        response,
        &text,
        Color32::from_gray(46),
        PopupOptions {
            trigger: PopupTrigger::Focus,
            placement: egui::RectAlign::TOP_START,
            ..Default::default()
        },
        PopupBehavior::default(),
        None,
    );
    rect
}

/// Accept an optional sign and decimal point with ASCII digits. Example: -001. is a partial draft.
fn valid_decimal(value: &str) -> bool {
    let value = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    whole
        .bytes()
        .chain(fraction.bytes())
        .all(|c| c.is_ascii_digit())
}

/// Group thousands and preserve the useful fractional digits. Example: 001234.500 → 1,234.5.
fn grouped_number(value: &str) -> String {
    let negative = value.starts_with('-');
    let value = value.strip_prefix('-').unwrap_or(value);
    let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
    let whole = whole.trim_start_matches('0');
    let whole = if whole.is_empty() { "0" } else { whole };
    let rounded = fraction.trim_end_matches('0');
    let mut text = String::new();
    if negative {
        text.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index).is_multiple_of(3) {
            text.push(',');
        }
        text.push(digit);
    }
    if !rounded.is_empty() {
        text.push('.');
        text.push_str(rounded);
    }
    text
}

/// Show three star sizes, rating descriptions on hover, or a disabled two-star example.
pub fn rate(ui: &mut Ui, name: &str, values: &mut [f64; 3]) -> Vec<Rect> {
    let descriptions = ["terrible", "bad", "normal", "good", "wonderful"];
    let (sizes, count) = if name == "size" {
        ([Size::Large, Size::Middle, Size::Small], 3)
    } else {
        ([Size::Middle; 3], 1)
    };
    let mut boxes = Vec::with_capacity(count);
    for (size, value) in sizes.into_iter().zip(values.iter_mut()).take(count) {
        boxes.push(
            rate_with(
                ui,
                5,
                value,
                RateOptions {
                    size,
                    disabled: name == "disabled",
                    tooltips: if name == "text" { &descriptions } else { &[] },
                    ..Default::default()
                },
            )
            .rect,
        );
        if name == "text" && *value > 0.0 {
            typography(ui, TextKind::Body, descriptions[*value as usize - 1]);
        }
        ui.add_space(8.0);
    }
    boxes
}

/// Render five independently controlled options in the documented grid order.
pub fn checkbox_layout(ui: &mut Ui, values: &mut [bool; 5]) {
    for row in 0..2 {
        grid(ui, 3, |columns| {
            let start = row * 3;
            for ((column, value), label) in columns
                .iter_mut()
                .zip(values.iter_mut().skip(start))
                .zip(["A", "B", "C", "D", "E"].into_iter().skip(start))
            {
                checkbox(column, label, value);
            }
        });
    }
}

/// Wrap a stable test canvas with the standard foreground theme.
pub fn clear_canvas(ui: &Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Theme::LIGHT.surface);
}
