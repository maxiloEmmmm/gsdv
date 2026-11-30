use std::{cell::Cell, env, fs, path::PathBuf};

use egui::{Color32, Event, Id, Key, Rect, Role, Stroke, Ui};
use egui_antd::{
    CompletionOption, CompletionOptions, CompletionPopupStyle, ConfigProvider, FormAction,
    IconStyle, InputStatus, InputVariant, MentionsAutoSize, MentionsOptions, OfficialIcon, Size,
    TextKind, Theme, form, form_actions, get_mentions, mentions_with, typography,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

static OUTLINED: Theme = Theme {
    border: Color32::from_rgb(22, 119, 255),
    ..Theme::LIGHT
};
static FILLED: std::sync::LazyLock<Theme> =
    std::sync::LazyLock::new(|| Theme::LIGHT.with_primary_color(Color32::from_rgb(114, 46, 209)));

const MEMBERS: [CompletionOption<'_>; 3] = [
    CompletionOption {
        label: "afc163",
        value: "afc163",
        enabled: true,
    },
    CompletionOption {
        label: "zombieJ",
        value: "zombieJ",
        enabled: true,
    },
    CompletionOption {
        label: "yesmeck",
        value: "yesmeck",
        enabled: true,
    },
];

/// Draw an Ant themed canvas. Example: dark screenshots use #141414.
fn canvas(ui: &Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Theme::current(ui).surface);
}

/// Focus the named textarea and deliver actual text events.
fn type_text<State>(app: &mut Harness<'_, State>, name: &str, text: &str) {
    app.get_by_role_and_label(Role::MultilineTextInput, name)
        .focus();
    app.run_steps(3);
    app.event(Event::Text(text.into()));
    app.run_steps(4);
}

/// Save the rendered fixture. Example: mentions/native-public-placement.png.
fn capture<State>(app: &mut Harness<'_, State>, name: &str) -> image::RgbaImage {
    let image = app.render().expect("render Mentions");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join("mentions");
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join(format!("native-public-{name}.png"));
        let temp = file.with_extension("png.part");
        image
            .save_with_format(&temp, image::ImageFormat::Png)
            .unwrap();
        fs::rename(temp, file).unwrap();
    }
    image
}

/// Exercise the size, variant, readonly and validation examples in both color modes.
#[test]
fn mentions_matrix_checks_sizes_variants_and_readonly() {
    let cases = [
        (
            "Large",
            Size::Large,
            InputVariant::Outlined,
            InputStatus::Normal,
        ),
        (
            "Middle",
            Size::Middle,
            InputVariant::Outlined,
            InputStatus::Normal,
        ),
        (
            "Small",
            Size::Small,
            InputVariant::Outlined,
            InputStatus::Normal,
        ),
        (
            "Filled",
            Size::Middle,
            InputVariant::Filled,
            InputStatus::Normal,
        ),
        (
            "Borderless",
            Size::Middle,
            InputVariant::Borderless,
            InputStatus::Normal,
        ),
        (
            "Underlined",
            Size::Middle,
            InputVariant::Underlined,
            InputStatus::Normal,
        ),
        (
            "Disabled",
            Size::Middle,
            InputVariant::Outlined,
            InputStatus::Normal,
        ),
        (
            "Readonly",
            Size::Middle,
            InputVariant::Outlined,
            InputStatus::Normal,
        ),
        (
            "Error",
            Size::Middle,
            InputVariant::Outlined,
            InputStatus::Error,
        ),
        (
            "Warning",
            Size::Middle,
            InputVariant::Outlined,
            InputStatus::Warning,
        ),
    ];
    for (mode, theme, name) in [
        (egui::Theme::Light, Theme::LIGHT, "matrix-light"),
        (egui::Theme::Dark, Theme::DARK, "matrix-dark"),
    ] {
        let mut app = Harness::builder()
            .with_size([425.0, 760.0])
            .with_theme(mode)
            .with_render_cursor(false)
            .build_ui_state(
                |ui, (values, bounds): &mut ([String; 10], [Rect; 10])| {
                    ConfigProvider::new(theme).show(ui, |ui| {
                        canvas(ui);
                        for (index, (name, size, variant, status)) in cases.into_iter().enumerate()
                        {
                            bounds[index] = mentions_with(
                                ui,
                                name,
                                &mut values[index],
                                &MEMBERS,
                                MentionsOptions {
                                    field: CompletionOptions {
                                        placeholder: name,
                                        size: Some(size),
                                        variant: Some(variant),
                                        status,
                                        enabled: index != 6,
                                        ..Default::default()
                                    },
                                    read_only: index == 7,
                                    ..Default::default()
                                },
                            )
                            .rect;
                        }
                    });
                },
                (
                    std::array::from_fn(|index| {
                        if index >= 6 {
                            "@afc163".into()
                        } else {
                            String::new()
                        }
                    }),
                    [Rect::NOTHING; 10],
                ),
            );
        for (index, height) in [40.0, 32.0, 24.0].into_iter().enumerate() {
            assert_eq!(app.state().1[index].height(), height);
        }
        assert!(
            app.get_by_role_and_label(Role::MultilineTextInput, "Disabled")
                .accesskit_node()
                .is_disabled()
        );
        type_text(&mut app, "Readonly", "@");
        assert_eq!(app.state().0[7], "@afc163");
        assert!(app.query_by_role(Role::ListBoxOption).is_none());
        let image = capture(&mut app, name);
        for color in [theme.error.normal, theme.warning.normal] {
            assert!(
                image.pixels().any(|pixel| pixel.0 == color.to_array()),
                "{name}: {color:?}"
            );
        }
    }
}

/// Open a top-aligned popup, then clear one-row and multiline editors.
#[test]
fn mentions_opens_above_and_clears_custom_icons() {
    let mut top = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([425.0, 280.0])
        .build_ui_state(
            |ui, value| {
                canvas(ui);
                ui.add_space(132.0);
                mentions_with(
                    ui,
                    "Team",
                    value,
                    &MEMBERS,
                    MentionsOptions {
                        placement_top: true,
                        ..Default::default()
                    },
                );
            },
            String::new(),
        );
    type_text(&mut top, "Team", "@");
    assert!(
        top.get_by_label("yesmeck").rect().bottom()
            <= top
                .get_by_role_and_label(Role::MultilineTextInput, "Team")
                .rect()
                .top()
    );
    capture(&mut top, "placement");

    let mut clear = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([425.0, 280.0])
        .build_ui_state(
            |ui, values: &mut [String; 3]| {
                canvas(ui);
                for (index, name) in ["Default clear", "Custom clear", "Three rows"]
                    .into_iter()
                    .enumerate()
                {
                    mentions_with(
                        ui,
                        name,
                        &mut values[index],
                        &MEMBERS,
                        MentionsOptions {
                            field: CompletionOptions {
                                allow_clear: true,
                                ..Default::default()
                            },
                            rows: if index == 2 { 3 } else { 1 },
                            clear_icon: (index == 1).then(|| {
                                OfficialIcon::find("close-square", IconStyle::Filled).unwrap()
                            }),
                            ..Default::default()
                        },
                    );
                }
            },
            std::array::from_fn(|_| "hello world".to_owned()),
        );
    clear
        .get_by_role_and_label(Role::MultilineTextInput, "Custom clear")
        .focus();
    clear.run_steps(3);
    capture(&mut clear, "clear-ready");
    clear.get_by_label("Clear Custom clear").click();
    clear.run_steps(3);
    assert!(clear.state()[1].is_empty());
    assert!(
        clear
            .get_by_role_and_label(Role::MultilineTextInput, "Custom clear")
            .is_focused()
    );
    capture(&mut clear, "clear-done");
    clear.get_by_label("Clear Three rows").click();
    clear.run_steps(3);
    assert!(clear.state()[2].is_empty());
}

/// Verify growing rows and resolve a query with a caller-painted avatar.
#[test]
fn mentions_auto_size_caps_rows_and_async_options_render() {
    let mut auto = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([425.0, 280.0])
        .build_ui_state(
            |ui, (value, height): &mut (String, f32)| {
                canvas(ui);
                *height = mentions_with(
                    ui,
                    "Auto size",
                    value,
                    &MEMBERS,
                    MentionsOptions {
                        auto_size: Some(MentionsAutoSize {
                            min_rows: 2,
                            max_rows: Some(3),
                        }),
                        field: CompletionOptions {
                            allow_clear: true,
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                )
                .rect
                .height();
            },
            (String::new(), 0.0),
        );
    let start = auto.state().1;
    type_text(&mut auto, "Auto size", "One\nTwo\nThree\nFour");
    assert_eq!(auto.state().1 - start, 22.0);
    assert!(auto.state().0.ends_with("Four"));
    capture(&mut auto, "auto-size");

    let mut remote = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([425.0, 280.0])
        .build_ui_state(
            |ui, (value, query, ready): &mut (String, String, bool)| {
                canvas(ui);
                let request = Cell::new(None);
                let loading = !query.is_empty() && !*ready;
                mentions_with(
                    ui,
                    "Remote",
                    value,
                    if *ready { &MEMBERS[1..2] } else { &[] },
                    MentionsOptions {
                        on_search: Some(&|term, _| request.set(Some(term.to_owned()))),
                        loading,
                        field: CompletionOptions {
                            unfiltered: true,
                            option_render: Some(&|painter, bounds, choice| {
                                let avatar = bounds.left_center() + egui::vec2(10.0, 0.0);
                                painter.circle_filled(avatar, 10.0, Theme::LIGHT.primary.normal);
                                painter.text(
                                    avatar,
                                    egui::Align2::CENTER_CENTER,
                                    "Z",
                                    egui::FontId::proportional(12.0),
                                    Color32::WHITE,
                                );
                                painter.text(
                                    bounds.left_center() + egui::vec2(28.0, 0.0),
                                    egui::Align2::LEFT_CENTER,
                                    choice.label,
                                    egui::FontId::proportional(14.0),
                                    Theme::LIGHT.text,
                                );
                            }),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                if let Some(term) = request.take() {
                    *query = term
                }
            },
            (String::new(), String::new(), false),
        );
    type_text(&mut remote, "Remote", "@z");
    assert_eq!(remote.state().1, "z");
    capture(&mut remote, "async-loading");
    remote.state_mut().2 = true;
    remote.run_steps(4);
    remote.get_by_role_and_label(Role::ListBoxOption, "zombieJ");
    capture(&mut remote, "async-results");
    remote.key_press(Key::Enter);
    remote.run_steps(4);
    assert_eq!(remote.state().0, "@zombieJ ");
}

/// Render the two semantic style examples and validate a Mentions form with two fields.
#[test]
fn mentions_form_validation_and_semantic_style() {
    let blue = Color32::from_rgb(22, 119, 255);
    let purple = Color32::from_rgb(114, 46, 209);
    let mut style = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([425.0, 280.0])
        .build_ui_state(
            |ui, inputs: &mut [String; 2]| {
                canvas(ui);
                mentions_with(
                    ui,
                    "Object",
                    &mut inputs[0],
                    &MEMBERS,
                    MentionsOptions {
                        rows: 2,
                        input: Some(&|input| input.theme(&OUTLINED)),
                        ..Default::default()
                    },
                );
                mentions_with(
                    ui,
                    "Function",
                    &mut inputs[1],
                    &MEMBERS,
                    MentionsOptions {
                        input: Some(&|input| input.theme(&FILLED)),
                        field: CompletionOptions {
                            variant: Some(InputVariant::Filled),
                            popup_style: CompletionPopupStyle {
                                border: Some(Stroke::new(1.0, purple)),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
            },
            [String::new(), String::new()],
        );
    type_text(&mut style, "Function", "@");
    let image = capture(&mut style, "style");
    for color in [blue, purple] {
        assert!(image.pixels().any(|pixel| pixel.0 == color.to_array()));
    }

    let mut form_app = Harness::builder()
        .with_theme(egui::Theme::Light)
        .with_size([425.0, 300.0])
        .build_ui_state(
            |ui, (coders, bio, submitted): &mut (String, String, bool)| {
                canvas(ui);
                form(ui, Id::unique("mention form"), |ui| {
                    mentions_with(
                        ui,
                        "Top coders",
                        coders,
                        &MEMBERS,
                        MentionsOptions::default(),
                    );
                    let coders_valid = get_mentions(coders, &["@"], " ").len() >= 2;
                    if *submitted && !coders_valid {
                        egui_antd::paint_text(
                            ui,
                            "Select at least two mentions",
                            egui::FontId::proportional(14.0),
                            Theme::LIGHT.error.normal,
                        );
                    }
                    mentions_with(
                        ui,
                        "Bio",
                        bio,
                        &MEMBERS,
                        MentionsOptions {
                            rows: 3,
                            ..Default::default()
                        },
                    );
                    if *submitted && bio.is_empty() {
                        egui_antd::paint_text(
                            ui,
                            "Enter a bio",
                            egui::FontId::proportional(14.0),
                            Theme::LIGHT.error.normal,
                        );
                    }
                    match form_actions(ui, true) {
                        Some(FormAction::Submit) => *submitted = true,
                        Some(FormAction::Reset) => {
                            coders.clear();
                            bio.clear();
                            *submitted = false;
                        }
                        None => {}
                    }
                    if *submitted && coders_valid && !bio.is_empty() {
                        typography(ui, TextKind::Body, "Submitted");
                    }
                });
            },
            (String::new(), String::new(), false),
        );
    form_app.get_by_label("Submit").click();
    form_app.run_steps(3);
    form_app.get_by_label("Select at least two mentions");
    form_app.get_by_label("Enter a bio");
    capture(&mut form_app, "form-invalid");
    type_text(&mut form_app, "Top coders", "@afc163 @zombieJ ");
    type_text(&mut form_app, "Bio", "Contributing to the project");
    form_app.get_by_label("Submit").click();
    form_app.run_steps(3);
    form_app.get_by_label("Submitted");
    capture(&mut form_app, "form-valid");
    form_app.get_by_label("Reset").click();
    form_app.run_steps(3);
    assert!(form_app.state().0.is_empty() && form_app.state().1.is_empty());
}
