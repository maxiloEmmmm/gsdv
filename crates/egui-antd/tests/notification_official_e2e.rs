use std::{env, fs, path::PathBuf, time::Duration};

use egui::{Color32, Id, Ui};
use egui_antd::{
    Button, ButtonColor, ComponentDefaults, ConfigProvider, Feedback, FeedbackEvent,
    FeedbackEventKind, FeedbackOptions, IconPlacement, IconStyle, MessageOptions, NoticePlacement,
    NotificationOptions, NotificationPresentation, OfficialIcon, PresetColor, Status, Theme,
    divider, switch,
};
use egui_kittest::{Harness, kittest::Queryable};

const BODY: &str = "This is the content of the notification. This is the content of the notification. This is the content of the notification.";
const STACK_BODY: &str = "This is the content of the notification.";
const OPEN: &str = "Open the notification box";
const TITLE: &str = "Notification Title";
/// Verify the configured purple-to-cyan progress strip in the official Notification example.
#[test]
fn notification_progress_uses_the_configured_gradient() {
    use egui_antd::{ComponentTokens, NotificationProgressFill, NotificationTokens, ThemeMetrics};

    let mut harness = native(
        |ui, feedback: &mut Feedback| {
            ConfigProvider::new(Theme::LIGHT).show_with(
                ui,
                ThemeMetrics::NORMAL,
                ComponentTokens {
                    notification: Some(NotificationTokens {
                        progress_bg: Some(NotificationProgressFill::Linear([
                            Color32::from_rgb(98, 83, 225),
                            Color32::from_rgb(4, 190, 254),
                        ])),
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                ComponentDefaults::default(),
                |ui| {
                    if ui
                        .add(Button::primary("Show custom progress color"))
                        .clicked()
                    {
                        feedback.notification_with(
                            ui.ctx(),
                            Some(Id::unique("notification gradient")),
                            Status::Info,
                            "Customize progress bar color",
                            "You can use component token to customize the progress bar color",
                            NotificationOptions {
                                duration: Some(Duration::from_secs(20)),
                                show_progress: true,
                                ..Default::default()
                            },
                            NotificationPresentation {
                                hide_status_icon: true,
                                ..Default::default()
                            },
                        );
                    }
                    feedback.show(ui.ctx(), Id::unique("official gradient"));
                },
            );
        },
        Feedback::default(),
    );
    harness.get_by_label("Show custom progress color").click();
    harness.run_steps(8);
    let card = harness.get_by_role(egui::Role::Alert).rect();
    let frame = capture(&mut harness, "notification", "progress-color-1");
    let row = card.bottom() as u32 - 1;
    let start = frame.get_pixel(card.left() as u32 + 45, row).0;
    let end = frame.get_pixel(card.right() as u32 - 55, row).0;
    assert!(
        start[0] > end[0] + 40 && start[1] + 50 < end[1],
        "{start:?}, {end:?}"
    );
}
/// Compare instance colors, outline and shadow with the semantic styles from Ant Design.
#[test]
fn feedback_renders_native_semantic_styles() {
    for (component, labels) in [
        ("message", ["Object style", "Function style"]),
        (
            "notification",
            ["Default Notification", "Error Notification"],
        ),
    ] {
        let mut harness = native(
            move |ui, feedback: &mut Feedback| {
                ui.horizontal(|ui| {
                    for (index, label) in labels.into_iter().enumerate() {
                        let button = if index == usize::from(component == "message") {
                            Button::primary(label)
                        } else {
                            Button::new(label)
                        };
                        if ui.add(button).clicked() {
                            let style = official_feedback_style(index == 1);
                            let key = Id::unique(label);
                            let status = if index == 1 {
                                Status::Error
                            } else {
                                Status::Success
                            };
                            if component == "message" {
                                feedback.message_with(
                                    ui.ctx(),
                                    Some(key),
                                    status,
                                    if index == 1 {
                                        "This is a message with function styles"
                                    } else {
                                        "This is a message with object styles"
                                    },
                                    MessageOptions {
                                        style,
                                        ..Default::default()
                                    },
                                );
                            } else {
                                feedback.notification_with(
                                    ui.ctx(),
                                    Some(key),
                                    status,
                                    TITLE,
                                    "This is a notification description.",
                                    NotificationOptions {
                                        duration: None,
                                        ..Default::default()
                                    },
                                    NotificationPresentation {
                                        style,
                                        ..Default::default()
                                    },
                                );
                            }
                        }
                    }
                });
                feedback.show(ui.ctx(), Id::unique("official card styles"));
            },
            Feedback::default(),
        );
        for (index, label) in labels.into_iter().enumerate() {
            harness.get_by_label(label).click();
            harness.run_steps(6);
            let image = capture(
                &mut harness,
                component,
                &format!("style-class-{}", index + 1),
            );
            let style = official_feedback_style(index == 1);
            for color in [
                style.background.unwrap(),
                style.border.unwrap().color,
                style.shadow.unwrap().color,
                style.icon_color.unwrap(),
            ] {
                assert!(
                    image.pixels().any(|pixel| pixel.0 == color.to_array()),
                    "{component} {label} {color:?}"
                );
            }
        }
    }
}

/// Read the example's chosen semantic colors. Example: an error uses a pink background.
fn official_feedback_style(error: bool) -> egui_antd::FeedbackStyle {
    let (background, border, shadow, title, description) = if error {
        (
            [255, 242, 240],
            [255, 204, 199],
            [255, 204, 199],
            [207, 19, 34],
            [92, 0, 17],
        )
    } else {
        (
            [246, 255, 237],
            [149, 222, 100],
            [217, 247, 190],
            [35, 120, 4],
            [63, 102, 0],
        )
    };
    let color = |[r, g, b]: [u8; 3]| Color32::from_rgb(r, g, b);
    egui_antd::FeedbackStyle {
        background: Some(color(background)),
        border: Some(egui::Stroke::new(2.0, color(border))),
        radius: Some(16),
        shadow: Some(egui::epaint::Shadow {
            offset: [4, 4],
            blur: 0,
            spread: 0,
            color: color(shadow),
        }),
        icon_color: Some(color(title)),
        title_color: Some(color(title)),
        strong_title: true,
        description_color: Some(color(description)),
    }
}

/// Confirm all four automatic status icons and timed progress in both hover modes.
#[test]
fn notifications_match_official_status_icons_and_hover_progress() {
    let statuses = [
        (
            "Success",
            Status::Success,
            PresetColor::Green,
            [82, 196, 26],
        ),
        ("Info", Status::Info, PresetColor::Blue, [22, 119, 255]),
        (
            "Warning",
            Status::Warning,
            PresetColor::Yellow,
            [250, 173, 20],
        ),
        ("Error", Status::Error, PresetColor::Red, [255, 77, 79]),
    ];
    let mut harness = native(
        move |ui, state: &mut Feedback| {
            ui.horizontal(|ui| {
                for (label, status, color, _) in statuses {
                    if ui
                        .add(Button::new(label).color(ButtonColor::Preset(color)))
                        .clicked()
                    {
                        state.notification(ui.ctx(), status, TITLE, BODY);
                    }
                }
            });
            state.show(ui.ctx(), Id::unique("official status icons"));
        },
        Feedback::default(),
    );
    for (index, (label, _, _, ink)) in statuses.into_iter().enumerate() {
        harness.get_by_label(label).click();
        harness.run_steps(6);
        let card = harness.get_by_role(egui::Role::Alert).rect();
        let frame = capture(
            &mut harness,
            "notification",
            &format!("with-icon-{}", index + 1),
        );
        let x = card.left() as u32 + 24;
        let y = card.top() as u32 + 20;
        assert!(
            (y..y + 24).any(|row| (x..x + 24).any(|col| frame.get_pixel(col, row).0[..3] == ink))
        );
        harness.get_by_label("Dismiss").click();
        harness.run_steps(6);
    }

    let mut harness = native(
        |ui, state: &mut Feedback| {
            ui.horizontal(|ui| {
                for (label, pause_on_hover) in
                    [("Pause on hover", true), ("Don't pause on hover", false)]
                {
                    if ui.add(Button::primary(label)).clicked() {
                        state.notification_with(
                            ui.ctx(),
                            Some(Id::unique(label)),
                            Status::Info,
                            TITLE,
                            BODY,
                            NotificationOptions {
                                pause_on_hover,
                                show_progress: true,
                                ..Default::default()
                            },
                            NotificationPresentation {
                                hide_status_icon: true,
                                ..Default::default()
                            },
                        );
                    }
                }
            });
            state.show(ui.ctx(), Id::unique("official timed notices"));
        },
        Feedback::default(),
    );
    for (index, label) in ["Pause on hover", "Don't pause on hover"]
        .into_iter()
        .enumerate()
    {
        harness.get_by_label(label).click();
        harness.run_steps(6);
        capture(
            &mut harness,
            "notification",
            &format!("show-with-progress-{}", index + 1),
        );
        harness.hover_at(harness.get_by_role(egui::Role::Alert).rect().center());
        harness.run_steps(55);
        if index == 0 {
            harness.get_by_label(TITLE);
            harness.get_by_label("Dismiss").click();
            harness.run_steps(6);
        }
        assert!(harness.query_by_label(TITLE).is_none());
    }
}

/// Compare all six resting anchors and manually close every notice.
#[test]
fn notifications_match_official_placements() {
    let placements = [
        ("top", "border-top", NoticePlacement::Top),
        ("bottom", "border-bottom", NoticePlacement::Bottom),
        ("topLeft", "radius-upleft", NoticePlacement::TopLeft),
        ("topRight", "radius-upright", NoticePlacement::TopRight),
        (
            "bottomLeft",
            "radius-bottomleft",
            NoticePlacement::BottomLeft,
        ),
        (
            "bottomRight",
            "radius-bottomright",
            NoticePlacement::BottomRight,
        ),
    ];
    for contextual in [false, true] {
        let mut harness = native(
            move |ui, feedback: &mut Feedback| {
                for (index, pair) in placements.chunks(2).enumerate() {
                    if contextual && index == 0 {
                        continue;
                    }
                    if index > usize::from(contextual) {
                        divider(ui, None);
                    }
                    ui.horizontal(|ui| {
                        for &(name, icon, placement) in pair {
                            let icon = OfficialIcon::find(icon, IconStyle::Outlined).unwrap();
                            if ui
                                .add(Button::primary(name).icon(icon, IconPlacement::Start))
                                .clicked()
                            {
                                feedback.notification_with(
                                    ui.ctx(),
                                    None,
                                    Status::Info,
                                    format!("Notification {name}"),
                                    if contextual {
                                        "Hello, Ant Design!"
                                    } else {
                                        BODY
                                    },
                                    NotificationOptions {
                                        placement,
                                        ..Default::default()
                                    },
                                    NotificationPresentation::default(),
                                );
                            }
                        }
                    });
                }
                feedback.show(ui.ctx(), Id::unique("official notifications"));
            },
            Feedback::default(),
        );
        for (index, (name, _, placement)) in
            placements
                .iter()
                .enumerate()
                .skip(if contextual { 2 } else { 0 })
        {
            harness.get_by_label(name).click();
            harness.run_steps(6);
            let bounds = harness.get_by_role(egui::Role::Alert).rect();
            let x = match placement {
                NoticePlacement::TopLeft | NoticePlacement::BottomLeft => 24.0,
                NoticePlacement::TopRight | NoticePlacement::BottomRight => 492.0,
                _ => 258.0,
            };
            assert!((bounds.left() - x).abs() <= 1.0, "{name}: {bounds:?}");
            if name.starts_with("top") {
                assert!((bounds.top() - 24.0).abs() <= 1.0, "{name}: {bounds:?}");
            } else {
                assert!((bounds.bottom() - 616.0).abs() <= 1.0, "{name}: {bounds:?}");
            }
            let stem = if contextual {
                format!("hooks-{}", index - 1)
            } else {
                format!("placement-{}", index + 1)
            };
            capture(&mut harness, "notification", &stem);
            harness.get_by_label("Dismiss").click();
            harness.run_steps(6);
            assert!(harness.query_by_role(egui::Role::Alert).is_none());
        }
    }
}

/// Check collapsed, unfolded and disabled stacking on the same four entries.
#[test]
fn notification_stack_can_change_while_notices_are_open() {
    let mut harness = native(
        |ui, state: &mut (Feedback, bool)| {
            ui.horizontal(|ui| {
                if switch(ui, "Enabled", &mut state.1).changed() {
                    state
                        .0
                        .set_stack_thresholds(ui.ctx(), None, state.1.then_some(3));
                }
            });
            divider(ui, None);
            if ui.add(Button::primary(OPEN)).clicked() {
                state.0.notification_with(
                    ui.ctx(),
                    Some(Id::unique(ui.input(|input| input.time.to_bits()))),
                    Status::Info,
                    TITLE,
                    STACK_BODY,
                    NotificationOptions {
                        duration: None,
                        ..Default::default()
                    },
                    NotificationPresentation {
                        hide_status_icon: true,
                        ..Default::default()
                    },
                );
            }
            state.0.show(ui.ctx(), Id::unique("official stack"));
        },
        (Feedback::default(), true),
    );
    for _ in 0..4 {
        harness.get_by_label(OPEN).click();
        harness.run_steps(6);
    }
    assert_eq!(harness.query_all_by_role(egui::Role::Alert).count(), 1);
    capture(&mut harness, "notification", "stack-1");
    let point = harness.get_by_role(egui::Role::Alert).rect().center();
    harness.hover_at(point);
    harness.run_steps(6);
    assert_eq!(harness.query_all_by_role(egui::Role::Alert).count(), 4);
    capture(&mut harness, "notification", "stack-expanded");
    harness.get_by_label("Enabled").click();
    harness.run_steps(6);
    assert_eq!(harness.query_all_by_role(egui::Role::Alert).count(), 4);
    capture(&mut harness, "notification", "stack-disabled");
    harness.get_by_label("Enabled").click();
    harness.run_steps(6);
    assert_eq!(harness.query_all_by_role(egui::Role::Alert).count(), 1);
}

/// Distinguish queue eviction from manual close across placements.
#[test]
fn notification_max_count_evicts_across_placements_without_a_close_event() {
    let mut harness = native(
        |ui, state: &mut (Feedback, Vec<FeedbackEvent>)| {
            ui.add_space(150.0);
            ui.horizontal(|ui| {
                for (name, placement) in [
                    ("First", NoticePlacement::TopLeft),
                    ("Second", NoticePlacement::TopRight),
                    ("Third", NoticePlacement::BottomRight),
                ] {
                    if ui.add(Button::new(name)).clicked() {
                        state.0.notification_with(
                            ui.ctx(),
                            Some(Id::unique(name)),
                            Status::Info,
                            format!("{name} notice"),
                            "Notification",
                            NotificationOptions {
                                placement,
                                duration: None,
                                ..Default::default()
                            },
                            NotificationPresentation {
                                hide_status_icon: true,
                                report_close: true,
                                ..Default::default()
                            },
                        );
                    }
                }
            });
            state.0.show(ui.ctx(), Id::unique("bounded queue"));
            state.1.extend(state.0.take_events());
        },
        (
            Feedback::with_options(FeedbackOptions {
                max_notifications: Some(2),
                ..Default::default()
            }),
            Vec::new(),
        ),
    );
    for name in ["First", "Second", "Third"] {
        harness.get_by_label(name).click();
        harness.run_steps(6);
    }
    assert!(harness.query_by_label("First notice").is_none());
    harness.get_by_label("Second notice");
    harness.get_by_label("Third notice");
    assert!(harness.state().1.is_empty());
    capture(&mut harness, "notification", "max-count");
    let close = harness.query_all_by_label("Dismiss").next().unwrap();
    close.click();
    harness.run_steps(6);
    assert_eq!(
        harness.state().1,
        [FeedbackEvent {
            key: Id::unique("Second"),
            kind: FeedbackEventKind::Close
        }]
    );
}

/// Drive a persistent notification, a plain notification and an explicitly colored icon.
#[test]
fn notifications_match_official_basic_duration_and_custom_icon() {
    for demo in ["basic", "duration", "custom-icon"] {
        let mut harness = native(
            move |ui, state: &mut (Feedback, Vec<FeedbackEvent>)| {
                if ui.add(Button::primary(OPEN)).clicked() {
                    let detail = if demo == "duration" {
                        "I will never close automatically. This is a purposely very very long description that has many many characters and words."
                    } else {
                        BODY
                    };
                    state.0.notification_with(
                        ui.ctx(),
                        Some(Id::unique(demo)),
                        Status::Info,
                        TITLE,
                        detail,
                        NotificationOptions {
                            duration: (demo != "duration").then_some(Duration::from_millis(4500)),
                            ..Default::default()
                        },
                        NotificationPresentation {
                            hide_status_icon: true,
                            icon: (demo == "custom-icon")
                                .then(|| OfficialIcon::find("smile", IconStyle::Outlined).unwrap()),
                            icon_color: Some(Color32::from_rgb(16, 142, 233)),
                            clickable: true,
                            report_close: true,
                            ..Default::default()
                        },
                    );
                }
                state.0.show(ui.ctx(), Id::unique("official single notice"));
                state.1.extend(state.0.take_events());
            },
            (Feedback::default(), Vec::new()),
        );
        harness.get_by_label(OPEN).click();
        harness.run_steps(6);
        capture(&mut harness, "notification", &format!("{demo}-1"));
        if demo == "duration" {
            harness.run_steps(60);
            harness.get_by_label(TITLE);
        }
        if demo == "basic" {
            let point = harness.get_by_label(TITLE).rect().center();
            harness.drag_at(point);
            harness.step();
            harness.drop_at(point);
            harness.step();
            assert_eq!(
                harness.state().1.last().unwrap().kind,
                FeedbackEventKind::Activate
            );
        }
        harness.get_by_label("Dismiss").click();
        harness.run_steps(6);
        assert!(harness.query_by_label(TITLE).is_none());
        assert_eq!(
            harness.state().1.last().unwrap().kind,
            FeedbackEventKind::Close
        );
    }
}

/// Compare independent Message levels, persistent loading, and expiry-triggered sequences.
#[test]
fn messages_match_official_type_duration_and_sequence() {
    let cases = [
        (
            "info",
            "Static Method",
            "This is a normal message",
            Status::Info,
            3.0,
        ),
        (
            "hooks",
            "Display normal message",
            "Hello, Ant Design!",
            Status::Info,
            3.0,
        ),
        (
            "duration",
            "Customized display duration",
            "This is a prompt message for success, and it will disappear in 10 seconds",
            Status::Success,
            10.0,
        ),
        (
            "loading",
            "Display a loading indicator",
            "Action in progress..",
            Status::Info,
            2.5,
        ),
        (
            "thenable",
            "Display sequential messages",
            "Action in progress..",
            Status::Info,
            2.5,
        ),
        (
            "other",
            "Success",
            "This is a success message",
            Status::Success,
            3.0,
        ),
        (
            "other",
            "Error",
            "This is an error message",
            Status::Error,
            3.0,
        ),
        (
            "other",
            "Warning",
            "This is a warning message",
            Status::Warning,
            3.0,
        ),
    ];
    for (demo, trigger, content, status, duration) in cases {
        let mut harness = native(
            move |ui, state: &mut (Feedback, Option<f64>, usize)| {
                let now = ui.input(|input| input.time);
                let key = Id::unique("message sequence");
                if demo == "other" {
                    ui.horizontal(|ui| {
                        for label in ["Success", "Error", "Warning"] {
                            if ui.add(Button::new(label)).clicked() && label == trigger {
                                state.0.message(ui.ctx(), status, content);
                            }
                        }
                    });
                } else {
                    let button = if matches!(demo, "info" | "hooks") {
                        Button::primary(trigger)
                    } else {
                        Button::new(trigger)
                    };
                    if ui.add(button).clicked() {
                        state.0.message_with(
                            ui.ctx(),
                            Some(key),
                            status,
                            content,
                            MessageOptions {
                                duration: (demo != "loading")
                                    .then(|| Duration::from_secs_f64(duration)),
                                loading: matches!(demo, "loading" | "thenable"),
                                report_close: true,
                                ..Default::default()
                            },
                        );
                        if demo == "loading" {
                            state.1 = Some(now + duration);
                        }
                    }
                }
                if state.1.is_some_and(|deadline| now >= deadline) {
                    state.1 = None;
                    state.0.destroy(ui.ctx(), Some(key));
                }
                state.0.show(ui.ctx(), Id::unique("official message"));
                for event in state.0.take_events() {
                    if demo == "thenable" && event.kind == FeedbackEventKind::Close && state.2 < 2 {
                        state.2 += 1;
                        state.0.message_with(
                            ui.ctx(),
                            Some(key),
                            if state.2 == 1 {
                                Status::Success
                            } else {
                                Status::Info
                            },
                            "Loading finished",
                            MessageOptions {
                                duration: Some(Duration::from_millis(2500)),
                                report_close: true,
                                ..Default::default()
                            },
                        );
                    }
                }
            },
            (Feedback::default(), None, 0),
        );
        harness.get_by_label(trigger).click();
        harness.run_steps(6);
        harness.get_by_label(content);
        let index = match trigger {
            "Error" => 2,
            "Warning" => 3,
            _ => 1,
        };
        capture(&mut harness, "message", &format!("{demo}-{index}"));
        if demo == "thenable" {
            harness.run_steps(24);
            harness.get_by_label("Loading finished");
            assert_eq!(harness.state().2, 1);
            capture(&mut harness, "message", "thenable-success");
            harness.run_steps(25);
            assert_eq!(harness.state().2, 2);
            capture(&mut harness, "message", "thenable-info");
        } else {
            harness.run_steps((duration * 10.0) as usize);
            assert!(harness.query_by_label(content).is_none());
        }
    }
}

/// Create a white canvas with a controllable clock. Example: ten frames represent one second.
fn native<State: 'static>(
    draw: impl FnMut(&mut Ui, &mut State) + 'static,
    state: State,
) -> Harness<'static, State> {
    let mut draw = draw;
    let mut harness = Harness::builder()
        .with_size([900.0, 640.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.1)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(8.0);
                ConfigProvider::new(Theme::LIGHT).show(ui, |ui| draw(ui, state));
            },
            state,
        );
    harness.run_steps(3);
    harness
}

/// Publish the painted frame within its component. Example: Notification placement appears under notification/.
fn capture<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    name: &str,
) -> image::RgbaImage {
    let image = harness.render().expect("render official feedback fixture");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join(component);
        fs::create_dir_all(&directory).expect("create feedback capture directory");
        image
            .save(directory.join(format!("official-{name}.png")))
            .expect("save feedback capture");
    }
    image
}
