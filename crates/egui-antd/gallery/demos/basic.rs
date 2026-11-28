use egui::{Color32, Frame, Ui};
use egui_antd::{
    Button, ButtonColor, ButtonShape, ButtonVariant, Decimal, DecimalInputOptions, IconPlacement,
    IconStyle, Input, InputNumberFormat, InputNumberOptions, InputVariant, OfficialIcon,
    OtpOptions, PresetColor, SearchAction, TextKind, input_decimal, input_number_formatted,
    input_otp, input_password, input_search, typography,
};

#[path = "button_examples.rs"]
mod button_examples;

/// Values edited by the Button and Input examples.
#[derive(Default)]
pub struct Basic {
    /// Number of invocations of the icon-only Search action.
    search_count: usize,
    /// Name edited in the filled length-limited field.
    alias: String,
    /// Credential edited with native password masking.
    password: String,
    /// Text entered between two affixes.
    domain: String,
    /// Value shown without a border.
    borderless: String,
    /// Number shown by the currency formatter.
    amount: Option<f64>,
    /// Exact string-mode value, including an empty state.
    decimal: Option<Option<Decimal>>,
    /// Text area content in the multiline example.
    notes: String,
    /// Query and submit count in the Search example.
    search: String,
    /// Number of explicit searches.
    searches: u32,
    /// Whether the password example reveals its value.
    visible_password: bool,
    /// Current character sequence in the OTP example.
    otp: String,
}

impl Basic {
    /// Demonstrate Ant Design's icon, shape, ghost and block buttons.
    pub fn buttons(&mut self, ui: &mut Ui) {
        let search =
            OfficialIcon::find("search", IconStyle::Outlined).expect("official search icon");
        let download =
            OfficialIcon::find("download", IconStyle::Outlined).expect("official download icon");
        typography(ui, TextKind::Body, "Icon and shape");
        ui.horizontal_wrapped(|ui| {
            if ui
                .add(Button::icon_only("Search records", search).shape(ButtonShape::Circle))
                .clicked()
            {
                self.search_count += 1;
            }
            ui.add(
                Button::primary("Download")
                    .shape(ButtonShape::Round)
                    .icon(download, IconPlacement::End),
            );
            typography(
                ui,
                TextKind::Body,
                format!("Search actions: {}", self.search_count),
            );
        });
        Frame::new()
            .fill(Color32::from_rgb(67, 67, 67))
            .corner_radius(6)
            .inner_margin(12)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add(Button::new("Ghost").ghost(true));
                    ui.add(Button::primary("Primary ghost").ghost(true));
                });
            });
        ui.add(Button::primary("Full-width action").block(true));
        ui.horizontal_wrapped(|ui| {
            for (label, variant, color) in [
                ("Solid", ButtonVariant::Solid, PresetColor::Cyan),
                ("Outlined", ButtonVariant::Outlined, PresetColor::Cyan),
                ("Dashed", ButtonVariant::Dashed, PresetColor::Purple),
                ("Filled", ButtonVariant::Filled, PresetColor::Volcano),
                ("Text", ButtonVariant::Text, PresetColor::Magenta),
                ("Link", ButtonVariant::Link, PresetColor::Geekblue),
            ] {
                ui.add(
                    Button::new(label)
                        .color(ButtonColor::Preset(color))
                        .variant(variant),
                );
            }
        });
        button_examples::show(ui);
    }

    /// Demonstrate the official field variants, text affixes and length limits.
    pub fn inputs(&mut self, ui: &mut Ui) {
        let alias = typography(ui, TextKind::Body, "Short alias");
        ui.add(
            Input::new(&mut self.alias)
                .labelled_by(alias.id)
                .variant(InputVariant::Filled)
                .max_length(4)
                .allow_clear("Clear short alias")
                .placeholder("Up to 4 characters")
                .width(250.0),
        );
        typography(
            ui,
            TextKind::Body,
            format!("{} / 4", self.alias.chars().count()),
        );
        let password = typography(ui, TextKind::Body, "Masked password");
        ui.add(
            Input::new(&mut self.password)
                .labelled_by(password.id)
                .password(true)
                .placeholder("Password")
                .width(250.0),
        );
        let domain = typography(ui, TextKind::Body, "Web address");
        ui.add(
            Input::new(&mut self.domain)
                .labelled_by(domain.id)
                .variant(InputVariant::Underlined)
                .prefix("https://")
                .suffix(".example.com")
                .width(250.0),
        );
        let plain = typography(ui, TextKind::Body, "Borderless text");
        ui.add(
            Input::new(&mut self.borderless)
                .labelled_by(plain.id)
                .variant(InputVariant::Borderless)
                .placeholder("Enter text")
                .width(250.0),
        );
    }

    /// Show the formatter and exact-step examples from Ant Design InputNumber.
    pub fn numbers(&mut self, ui: &mut Ui) {
        let amount = self.amount.get_or_insert(1000.0);
        let value = self.decimal.get_or_insert_with(|| Some(Decimal::from(1)));
        ui.add_space(10.0);
        let format = InputNumberFormat {
            format: &format_dollars,
            parse: &|text| text.replace(['$', ',', ' '], "").parse().ok(),
        };
        input_number_formatted(
            ui,
            "Currency",
            amount,
            0.0..=10_000.0,
            InputNumberOptions::default(),
            format,
        );
        typography(ui, TextKind::Body, format!("Currency value {amount}"));
        let step = "0.00000000000001"
            .parse::<Decimal>()
            .expect("exact demo step");
        input_decimal(
            ui,
            ui.scope_id().with("exact"),
            "Exact value",
            value,
            DecimalInputOptions {
                step: &step,
                min: Some(&Decimal::from(0)),
                max: Some(&Decimal::from(10)),
                precision: None,
                enabled: true,
                controls: true,
                clear_label: Some("Clear exact value"),
            },
        );
        if let Some(value) = value {
            typography(
                ui,
                TextKind::Body,
                format!("Exact result {}", value.to_plain_string()),
            );
        } else {
            typography(ui, TextKind::Body, "Exact result empty");
        }
    }

    /// Show the Ant Design TextArea, Search, Password and OTP variants.
    pub fn specialized_inputs(&mut self, ui: &mut Ui) {
        let label = typography(ui, TextKind::Body, "Project notes");
        ui.add(
            Input::new(&mut self.notes)
                .labelled_by(label.id)
                .multiline(3)
                .placeholder("Add project notes")
                .allow_clear("Clear notes")
                .width(290.0)
                .max_length(80),
        );
        typography(ui, TextKind::Body, "Search");
        if input_search(ui, "Project query", &mut self.search, "Run search", false)
            == Some(SearchAction::Submit)
        {
            self.searches += 1;
        }
        typography(
            ui,
            TextKind::Body,
            format!("Search submissions {}", self.searches),
        );
        typography(ui, TextKind::Body, "Password");
        input_password(
            ui,
            "Project password",
            &mut self.password,
            &mut self.visible_password,
        );
        typography(ui, TextKind::Body, "Verification code");
        input_otp(
            ui,
            ui.scope_id().with("project-code"),
            &mut self.otp,
            OtpOptions {
                length: 6,
                label: "Project code",
                formatter: Some(&str::to_ascii_uppercase),
                enabled: true,
            },
        );
        typography(ui, TextKind::Body, format!("Code {}", self.otp));
    }
}

/// Format the demo's integer dollars. Example: 1250 becomes "$ 1,250".
fn format_dollars(value: f64) -> String {
    let digits = format!("{value:.0}");
    let mut display = String::from("$ ");
    for (index, ch) in digits.chars().enumerate() {
        if index != 0 && (digits.len() - index).is_multiple_of(3) {
            display.push(',');
        }
        display.push(ch);
    }
    display
}
