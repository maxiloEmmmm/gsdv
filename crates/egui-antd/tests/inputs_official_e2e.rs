#![cfg(feature = "gallery")]

#[path = "../gallery/demos/input_official_examples.rs"]
mod input_examples;
#[path = "../gallery/demos/slider_examples.rs"]
mod slider_examples;
#[path = "../gallery/demos/controls_styles_examples.rs"]
mod styles_examples;

use egui::{Key, Pos2, Role, vec2};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use slider_examples::SliderExamples;
use std::{env, fs, path::PathBuf};

/// Enter text in the official plain input. Example: `Ant Design` remains after blur.
#[test]
fn official_plain_input() {
    let mut ui = fixture([620.0, 90.0], input_examples::basic, String::new());
    capture(&mut ui, "input", "70-official-plain");
    ui.get_by_label("Basic usage").click();
    ui.run_steps(3);
    ui.event(egui::Event::Text("Ant Design".into()));
    ui.run_steps(3);
    assert_eq!(ui.state(), "Ant Design");
}

/// Verify advertised sizes with the same icon and independent text state.
#[test]
fn official_size_scale() {
    let mut ui = fixture(
        [620.0, 140.0],
        input_examples::sizes,
        std::array::from_fn(|_| String::new()),
    );
    let heights = ["large size", "default size", "small size"]
        .map(|label| ui.get_by_label(label).rect().height());
    assert_eq!(heights, [40.0, 32.0, 24.0]);
    capture(&mut ui, "input", "72-official-size-scale");
    ui.get_by_label("small size").click();
    ui.run_steps(3);
    ui.event(egui::Event::Text("Ada".into()));
    ui.run_steps(3);
    assert_eq!(ui.state()[2], "Ada");
}

/// Verify the four surface variants accept edits independently of the paired Search field.
#[test]
fn official_input_variants() {
    let mut ui = fixture(
        [620.0, 245.0],
        input_examples::variants,
        std::array::from_fn(|_| String::new()),
    );
    capture(&mut ui, "input", "74-official-input-variants");
    for (index, name) in [
        "Outlined",
        "Filled",
        "Borderless",
        "Underlined",
        "Filled search",
    ]
    .into_iter()
    .enumerate()
    {
        ui.get_by_label(name).click();
        ui.run_steps(3);
        ui.event(egui::Event::Text(index.to_string()));
        ui.run_steps(3);
        assert_eq!(ui.state()[index], index.to_string());
    }
}

/// Check the single-line limit and both resizable and fixed multiline count fields.
#[test]
fn official_multiple_counters() {
    let mut ui = fixture(
        [620.0, 345.0],
        input_examples::counts,
        std::array::from_fn(|_| String::new()),
    );
    assert_eq!(ui.get_by_label("disable resize").rect().height(), 120.0);
    capture(&mut ui, "input", "76-official-multiple-counters");
    for (index, label) in ["Input with count", "can resize", "disable resize"]
        .into_iter()
        .enumerate()
    {
        ui.get_by_label(label).click();
        ui.run_steps(3);
        ui.event(egui::Event::Paste("abcdefghijklmnopqrstuvwxyz".into()));
        ui.run_steps(3);
        assert_eq!(ui.state()[index].len(), if index == 0 { 20 } else { 26 });
    }
    capture(&mut ui, "input", "78-official-multiple-counters-edited");
}

/// Verify independent four-row fields, multiline editing and the official six-character limit.
#[test]
fn official_four_row_textareas() {
    let mut ui = fixture(
        [620.0, 255.0],
        input_examples::textarea,
        [String::new(), String::new()],
    );
    capture(&mut ui, "input", "80-official-fixed-rows");
    for (label, value) in [("Notes", "Ant\nDesign"), ("maxLength is 6", "abcdefgh")] {
        ui.get_by_label(label).click();
        ui.run_steps(3);
        ui.event(egui::Event::Paste(value.into()));
        ui.run_steps(3);
    }
    assert_eq!(ui.state(), &["Ant\nDesign", "abcdef"]);
    capture(&mut ui, "input", "82-official-fixed-rows-edited");
}

/// Check that validation colors and prefix icons preserve keyboard editing.
#[test]
fn official_validation_prefixes_are_editable() {
    let mut ui = fixture(
        [620.0, 185.0],
        input_examples::statuses,
        std::array::from_fn(|_| String::new()),
    );
    capture(&mut ui, "input", "84-official-validation-states");
    ui.get_by_label("Error with prefix").click();
    ui.run_steps(3);
    ui.key_press(Key::Tab);
    ui.run_steps(3);
    assert!(ui.get_by_label("Warning with prefix").is_focused());
    ui.event(egui::Event::Text("Ready".into()));
    ui.run_steps(3);
    assert_eq!(ui.state()[3], "Ready");
}

/// Keep the integer and decimal fields synchronized with rail and keyboard edits.
#[test]
fn numeric_slider_pairs_synchronize_both_controls() {
    let mut ui = slider("input-number");
    let rail = ui.get_by_label("Integer slider").rect();
    click_at(&mut ui, rail.right_center() - vec2(6.0, 0.0));
    assert_eq!(ui.state().numbers[0], Some(20.0));
    ui.get_by_label("Decimal number").click();
    ui.run_steps(4);
    ui.key_press(Key::ArrowUp);
    ui.run_steps(4);
    assert_eq!(ui.state().numbers[1], Some(0.01));
    assert_eq!(
        ui.get_by_label("Decimal slider")
            .accesskit_node()
            .numeric_value(),
        Some(0.01)
    );
    capture(&mut ui, "slider", "50-official-input-number");
}

/// Update the active endpoint color when the slider crosses its midpoint.
#[test]
fn slider_icon_follows_the_current_half() {
    let mut ui = slider("icon-slider");
    let control = ui.get_by_label("Mood slider").rect();
    let before = capture(&mut ui, "slider", "52-official-icon-low");
    click_at(&mut ui, control.right_center() - vec2(12.0, 0.0));
    assert!(ui.state().mood >= 10.0);
    let after = capture(&mut ui, "slider", "54-official-icon-high");
    assert_ne!(before, after);
}

/// Format one handle's tooltip and hide the other handle's tooltip.
#[test]
fn slider_formatter_and_null_tip() {
    let mut ui = slider("tip-formatter");
    let first = ui.get_by_label("Percentage slider").rect().center();
    click_at(&mut ui, first);
    assert_eq!(ui.state().tips[0], 50.0);
    ui.get_by_label("50%");
    capture(&mut ui, "slider", "56-official-tip-formatter");
    let second = ui.get_by_label("Silent slider").rect().center();
    click_at(&mut ui, second);
    assert_eq!(ui.state().tips[1], 50.0);
    assert!(ui.query_by_label("50%").is_none());
    capture(&mut ui, "slider", "58-official-tip-hidden");
}

/// Apply independent styles to horizontal and reverse vertical sliders and move both handles.
#[test]
fn slider_styles_preserve_direction_and_controls() {
    let mut ui = slider("style-class");
    let vertical = ui.get_by_label("Styled vertical").rect();
    assert_eq!(vertical.height(), 300.0);
    click_at(&mut ui, vertical.left_center() + vec2(12.0, 56.0));
    assert!(ui.state().styled[1] > 60.0);
    capture(&mut ui, "slider", "60-official-style");
}

/// Validate all OTP surface variants, bulk entry and the disabled model.
#[test]
fn otp_documented_variants_edit_independently() {
    let mut ui = fixture(
        [620.0, 580.0],
        |ui, values| {
            input_examples::otp(ui, values);
        },
        std::array::from_fn(|_| String::new()),
    );
    for (index, label, text, expected) in [
        (0, "With formatter (Upcase)", "ab3cd4", "AB3CD4"),
        (1, "With Disabled", "ABCDEF", ""),
        (2, "With Length (8)", "123456789", "12345678"),
        (4, "With custom display character", "123", "123"),
        (6, "With custom function separator", "ABC", "ABC"),
    ] {
        let role = if index == 4 {
            Role::PasswordInput
        } else {
            Role::TextInput
        };
        let editor = ui.get_by_role_and_label(role, label);
        if index == 1 {
            assert!(editor.accesskit_node().is_disabled());
            let point = editor.rect().center();
            click_at(&mut ui, point);
            ui.event(egui::Event::Paste(text.to_owned()));
            ui.run_steps(3);
            assert_eq!(ui.state()[index], expected);
            continue;
        }
        editor.click();
        ui.run_steps(3);
        ui.event(egui::Event::Paste(text.to_owned()));
        ui.run_steps(3);
        assert_eq!(ui.state()[index], expected);
    }
    capture(&mut ui, "input", "60-official-otp");
}

/// Preview grouped numeric input only when focused and normalize its raw draft on blur.
#[test]
fn input_tooltip_formats_partial_numeric_draft() {
    let mut ui = fixture(
        [620.0, 200.0],
        |ui, value| {
            ui.add_space(54.0);
            input_examples::input_tooltip(ui, value);
        },
        String::new(),
    );
    let input = ui.get_by_role(Role::TextInput).rect();
    click_at(&mut ui, input.center());
    ui.event(egui::Event::Paste("001234.500".to_owned()));
    ui.run_steps(20);
    assert_eq!(ui.state(), "001234.500");
    ui.get_by_label("1,234.5");
    capture(&mut ui, "input", "62-official-tooltip");
    click_at(&mut ui, Pos2::new(360.0, 140.0));
    assert_eq!(ui.state(), "1234.500");
    assert!(ui.query_by_label("1,234.5").is_none());
}

/// Verify the rating dimensions, selection text, pointer clearing, and disabled state.
#[test]
fn rate_sizes_tooltips_and_disabled() {
    let mut sizes = fixture(
        [620.0, 210.0],
        |ui, values| {
            input_examples::rate(ui, "size", values);
        },
        [0.0; 3],
    );
    let mut heights: Vec<_> = sizes
        .query_all_by_label("Rate 1")
        .map(|node| node.rect().height())
        .collect();
    assert_eq!(heights.len(), 3);
    heights.sort_by(f32::total_cmp);
    assert!(heights.windows(2).all(|pair| pair[0] < pair[1]));
    capture(&mut sizes, "rate", "40-official-size");
    let mut text = fixture(
        [620.0, 210.0],
        |ui, values| {
            input_examples::rate(ui, "text", values);
        },
        [3.0, 0.0, 0.0],
    );
    text.get_by_label("normal");
    text.get_by_label("Rate 5").click();
    text.run_steps(20);
    assert_eq!(text.state()[0], 5.0);
    assert!(text.query_all_by_label("wonderful").next().is_some());
    capture(&mut text, "rate", "42-official-text");
    let mut disabled = fixture(
        [620.0, 210.0],
        |ui, values| {
            input_examples::rate(ui, "disabled", values);
        },
        [2.0, 0.0, 0.0],
    );
    let star = disabled.get_by_label("Rate 5");
    assert!(star.accesskit_node().is_disabled());
    let at = star.rect().center();
    click_at(&mut disabled, at);
    assert_eq!(disabled.state()[0], 2.0);
    capture(&mut disabled, "rate", "44-official-disabled");
}

/// Select independently across rows and validate equal-width grid columns.
#[test]
fn checkbox_layout_keeps_five_values_independent() {
    let mut ui = fixture([620.0, 210.0], input_examples::checkbox_layout, [false; 5]);
    let a = ui.get_by_label("A").rect();
    let b = ui.get_by_label("B").rect();
    let c = ui.get_by_label("C").rect();
    assert!((b.left() - a.left() - (c.left() - b.left())).abs() <= 1.0);
    for label in ["A", "E"] {
        ui.get_by_label(label).click();
        ui.run_steps(3);
    }
    assert_eq!(*ui.state(), [true, false, false, false, true]);
    capture(&mut ui, "checkbox", "40-official-layout");
}

/// Report the checked state and leave the customized colors visible after pointer edits.
#[test]
fn checkbox_and_switch_styles_preserve_activation() {
    let mut checks = fixture(
        [620.0, 210.0],
        |ui, state| {
            styles_examples::checks(ui, state);
        },
        [false, true],
    );
    capture(&mut checks, "checkbox", "42-official-style");
    for name in ["Object styles", "Function styles"] {
        checks.get_by_label(name).click();
        checks.run_steps(4);
    }
    assert_eq!(*checks.state(), [true, false]);
    capture(&mut checks, "checkbox", "44-official-style-toggled");

    let mut switches = fixture(
        [620.0, 210.0],
        |ui, state| {
            styles_examples::switches(ui, state);
        },
        [false, false, true],
    );
    capture(&mut switches, "switch", "40-official-style");
    for name in [
        "Object switch",
        "Function switch",
        "Custom indicator switch",
    ] {
        switches.get_by_role_and_label(Role::Switch, name).click();
        switches.run_steps(15);
    }
    assert_eq!(*switches.state(), [true, true, false]);
    capture(&mut switches, "switch", "42-official-style-toggled");
}

/// Focus the start, end and whole draft and confirm that keyboard typing applies to each position.
#[test]
fn input_number_focus_api_positions_the_caret() {
    let mut h = fixture([620.0, 210.0], styles_examples::number_focus, 999.0);
    for (label, input, expected) in [
        ("Focus at first", "1", 1999.0),
        ("Focus at last", "2", 19992.0),
        ("Focus to select all", "42", 42.0),
    ] {
        h.get_by_label(label).click();
        h.run_steps(4);
        assert!(h.get_by_label("Focus number").is_focused());
        if label == "Focus to select all" {
            capture(&mut h, "input-number", "40-official-focus");
        }
        h.get_by_label("Focus number").type_text(input);
        h.run_steps(4);
        assert_eq!(*h.state(), expected);
    }
    h.get_by_label("Focus prevent scroll").click();
    h.run_steps(4);
    assert!(h.get_by_label("Focus number").is_focused());
}

/// Interact with styled number inputs and editable Input variants.
#[test]
fn number_and_input_semantic_styles_are_editable() {
    let mut numbers = fixture(
        [620.0, 210.0],
        |ui, state| {
            styles_examples::number_styles(ui, state);
        },
        [None, None],
    );
    let function = numbers.get_by_label("Function").rect();
    assert_eq!(function.width(), 200.0);
    capture(&mut numbers, "input-number", "42-official-style");
    numbers.get_by_label("Function").click();
    numbers.run_steps(4);
    numbers.get_by_label("Function").type_text("42");
    numbers.run_steps(4);
    assert_eq!(numbers.state()[1], Some(42.0));

    let mut inputs = fixture(
        [620.0, 405.0],
        styles_examples::input_styles,
        styles_examples::StyledInputs::default(),
    );
    capture(&mut inputs, "input", "64-official-style");
    inputs.get_by_label("Styled OTP").click();
    inputs.run_steps(4);
    inputs.get_by_label("Styled OTP").type_text("1");
    inputs.run_steps(4);
    assert_eq!(inputs.state().values[4], "1");
}

/// Set up one controlled Slider example.
fn slider(example: &'static str) -> Harness<'static, SliderExamples> {
    fixture(
        [620.0, 400.0],
        move |ui, state: &mut SliderExamples| {
            ui.add_space(54.0);
            state.show(ui, example);
        },
        SliderExamples::default(),
    )
}

/// Activate an arbitrary viewport point and settle the resulting state.
fn click_at<S>(ui: &mut Harness<'_, S>, point: Pos2) {
    ui.hover_at(point);
    ui.step();
    for pressed in [true, false] {
        ui.event(egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        ui.step();
    }
    ui.run_steps(2);
}

/// Create the common white native viewport.
fn fixture<S: 'static>(
    size: [f32; 2],
    mut draw: impl FnMut(&mut egui::Ui, &mut S) + 'static,
    state: S,
) -> Harness<'static, S> {
    let mut ui = Harness::builder()
        .with_size(size)
        .with_theme(egui::Theme::Light)
        .with_pixels_per_point(1.0)
        .with_render_cursor(false)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            move |ui, state| {
                input_examples::clear_canvas(ui);
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                draw(ui, state);
            },
            state,
        );
    ui.run_steps(4);
    ui
}

/// Save the captured renderer output beneath the component directory.
fn capture<S>(ui: &mut Harness<'_, S>, component: &str, name: &str) -> image::RgbaImage {
    let frame = ui.render().expect("render input example");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join(component);
        fs::create_dir_all(&directory).expect("create input capture directory");
        frame
            .save(directory.join(format!("{name}.png")))
            .expect("save input capture");
    }
    frame
}
