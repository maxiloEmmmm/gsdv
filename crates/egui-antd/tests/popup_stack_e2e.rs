use std::{env, fs, path::PathBuf};

use egui::{Color32, Event, Id, Key, Modifiers, PointerButton, Pos2, Vec2, emath::RectAlign, pos2};
use egui_antd::{
    Button, ComponentDefaults, ComponentTokens, ConfigProvider, DialogOptions, Feedback,
    FeedbackEventKind, FeedbackOptions, MessageOptions, MessageTokens, NoticePlacement,
    NotificationOptions, NotificationPresentation, NotificationTokens, PopupBehavior, PopupOptions,
    PopupType, Status, Theme, ThemeMetrics, modal_with, tooltip_content_with, typography,
    with_popup_z_index,
};
use egui_kittest::{Harness, kittest::Queryable};
use image::RgbaImage;

const MESSAGE: Color32 = Color32::from_rgb(229, 221, 255);
const NOTIFICATION: Color32 = Color32::from_rgb(219, 238, 255);
const TOOLTIP: Color32 = Color32::from_rgb(114, 46, 209);

/// Render the same two overlapping notices across every phase. Example: raising Message keeps its original event key.
struct Notices {
    /// Persistent host across stacking changes.
    feedback: Feedback,
    /// Live configuration selected through the buttons.
    phase: usize,
    /// Notice activations in dispatch order.
    activations: Vec<Id>,
}

/// Verify default ordering, both directions of token changes and scoped instance priority.
/// Example: default Notification → Message token 2200 → Notification token 2300 → Message instance 2400.
#[test]
fn feedback_popup_order_changes_pixels_and_pointer_target_across_frames() {
    let message = Id::unique("stacked message");
    let notification = Id::unique("stacked notification");
    let phases = [
        "Default order",
        "Raise message",
        "Raise notification",
        "Override message",
    ];
    let mut harness = Harness::builder()
        .with_size([560.0, 330.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state: &mut Notices| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(204.0);
                ui.horizontal(|ui| {
                    for (phase, label) in phases.into_iter().enumerate() {
                        if ui.add(Button::new(label)).clicked() {
                            state.phase = phase;
                        }
                    }
                });
                if ui
                    .add(Button::primary("Show overlapping notices"))
                    .clicked()
                {
                    state.feedback.message_with(
                        ui.ctx(),
                        Some(message),
                        Status::Info,
                        "Message",
                        MessageOptions {
                            duration: None,
                            clickable: true,
                            ..Default::default()
                        },
                    );
                    state.feedback.notification_with(
                        ui.ctx(),
                        Some(notification),
                        Status::Info,
                        "Notification",
                        "Detailed notification",
                        NotificationOptions {
                            placement: NoticePlacement::Top,
                            duration: None,
                            closable: false,
                            ..Default::default()
                        },
                        NotificationPresentation {
                            clickable: true,
                            ..Default::default()
                        },
                    );
                }
                let (message_z, notification_z) = match state.phase {
                    0 => (None, None),
                    1 => (Some(2200), None),
                    _ => (Some(2200), Some(2300)),
                };
                let mut metrics = ThemeMetrics::NORMAL;
                metrics.motion = false;
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    metrics,
                    ComponentTokens {
                        message: Some(MessageTokens {
                            content_bg: Some(MESSAGE),
                            z_index_popup: message_z,
                            ..Default::default()
                        }),
                        notification: Some(NotificationTokens {
                            info_bg: Some(NOTIFICATION),
                            z_index_popup: notification_z,
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        let mut show = || {
                            state
                                .feedback
                                .show(ui.ctx(), Id::unique("overlapping notices"))
                        };
                        if state.phase == 3 {
                            with_popup_z_index(ui.ctx(), PopupType::Message, 2400, show);
                        } else {
                            show();
                        }
                    },
                );
                state.activations.extend(
                    state
                        .feedback
                        .take_events()
                        .into_iter()
                        .filter(|event| event.kind == FeedbackEventKind::Activate)
                        .map(|event| event.key),
                );
                if let Some(key) = state.activations.last() {
                    let last = if *key == message {
                        "Message"
                    } else {
                        "Notification"
                    };
                    typography(ui, egui_antd::TextKind::Body, format!("Last click: {last}"));
                }
            },
            Notices {
                feedback: Feedback::with_options(FeedbackOptions {
                    message_top: 48.0,
                    notification_top: 48.0,
                    ..Default::default()
                }),
                phase: 0,
                activations: Vec::new(),
            },
        );
    click_label(&mut harness, "Show overlapping notices");
    let same_position = pos2(280.0, 55.0);
    let mut expected = Vec::new();
    for (phase, (label, key, fill, component, name)) in [
        (
            phases[0],
            notification,
            NOTIFICATION,
            "notification",
            "native-stack-default",
        ),
        (
            phases[1],
            message,
            MESSAGE,
            "message",
            "native-stack-raised-token",
        ),
        (
            phases[2],
            notification,
            NOTIFICATION,
            "notification",
            "native-stack-raised-token",
        ),
        (
            phases[3],
            message,
            MESSAGE,
            "message",
            "native-stack-instance",
        ),
        (
            phases[0],
            notification,
            NOTIFICATION,
            "notification",
            "native-stack-restored",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        if phase != 0 {
            click_label(&mut harness, label);
        }
        let image = harness.render().expect("render overlapping notices");
        assert_eq!(pixel(&image, same_position), fill.to_array(), "{label}");
        click(&mut harness, same_position);
        expected.push(key);
        assert_eq!(harness.state().activations, expected, "{label}");
        capture(&mut harness, component, name);
    }
}

/// Control two simultaneously open portals. Example: top-level Tooltip at 1070 covers Modal at 1000.
struct DialogLayers {
    /// Controlled dialog visibility, also changed by Escape.
    modal_open: bool,
    /// Controlled tooltip visibility.
    tooltip_open: bool,
    /// Instance z-index for Modal when set.
    modal_z: Option<i32>,
    /// Instance z-index for Tooltip when set.
    tooltip_z: Option<i32>,
    /// A point strictly inside the large colored tooltip and the modal panel.
    overlap: Pos2,
}

/// Compare the built-in Tooltip/Modal ordering and verify raising and restoring a mounted modal.
/// Example: Tooltip 1070 → Modal 1200 → Tooltip 1300.
#[test]
fn tooltip_and_modal_use_default_and_scoped_instance_stacking() {
    let mut harness = Harness::builder()
        .with_size([560.0, 380.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state: &mut DialogLayers| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.vertical_centered(|ui| {
                    ui.add_space(190.0);
                    let anchor = ui.add(Button::new("Tooltip anchor"));
                    let show = || {
                        tooltip_content_with(
                            anchor,
                            "Tooltip",
                            TOOLTIP,
                            PopupOptions {
                                placement: RectAlign::TOP,
                                arrow: false,
                                ..Default::default()
                            },
                            PopupBehavior::default(),
                            Some(&mut state.tooltip_open),
                            |ui, _| {
                                state.overlap = ui.next_widget_position() + egui::vec2(12.0, 28.0);
                                typography(ui, egui_antd::TextKind::Body, "Tooltip");
                                ui.set_min_size(Vec2::new(125.0, 40.0));
                            },
                        );
                    };
                    if let Some(z) = state.tooltip_z {
                        with_popup_z_index(ui.ctx(), PopupType::Tooltip, z, show);
                    } else {
                        show();
                    }
                });
                let mut show = || {
                    modal_with(
                        ui.ctx(),
                        Id::unique("stacked modal"),
                        &mut state.modal_open,
                        "Modal",
                        DialogOptions {
                            size: 340.0,
                            modal_motion: false,
                            ..Default::default()
                        },
                        |ui| {
                            typography(ui, egui_antd::TextKind::Body, "Dialog contents");
                            ui.set_min_height(135.0);
                        },
                        None,
                    );
                };
                if let Some(z) = state.modal_z {
                    with_popup_z_index(ui.ctx(), PopupType::Modal, z, show);
                } else {
                    show();
                }
            },
            DialogLayers {
                modal_open: true,
                tooltip_open: true,
                modal_z: None,
                tooltip_z: None,
                overlap: Pos2::ZERO,
            },
        );
    for (modal_z, tooltip_z, fill, component, name) in [
        (None, None, TOOLTIP, "tooltip", "native-stack-above-modal"),
        (
            Some(1200),
            None,
            Color32::WHITE,
            "modal",
            "native-stack-raised",
        ),
        (
            Some(1200),
            Some(1300),
            TOOLTIP,
            "tooltip",
            "native-stack-instance",
        ),
    ] {
        harness.state_mut().modal_z = modal_z;
        harness.state_mut().tooltip_z = tooltip_z;
        harness.run_steps(4);
        let at = harness.state().overlap;
        assert!(
            at.x > 100.0 && at.y > 100.0,
            "expected visible tooltip, got {at:?}"
        );
        let image = capture(&mut harness, component, name);
        assert_eq!(pixel(&image, at), fill.to_array(), "{name} at {at:?}");
    }
    harness.key_press(Key::Escape);
    harness.run_steps(2);
    assert!(!harness.state().modal_open);
}

/// Send an actual pointer click at the center of a named button. Example: move the visible Raise message button.
fn click_label<State>(harness: &mut Harness<'_, State>, label: &str) {
    let at = harness.get_by_label(label).rect().center();
    click(harness, at);
}

/// Move and press/release a pointer. Example: clicking an overlapping pair activates the top notice.
fn click<State>(harness: &mut Harness<'_, State>, at: Pos2) {
    harness.hover_at(at);
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(2);
}

/// Read a single pixel at native scale. Example: [280, 55] samples both notice surfaces.
fn pixel(image: &RgbaImage, at: Pos2) -> [u8; 4] {
    image.get_pixel(at.x as u32, at.y as u32).0
}

/// Save real GPU output in the screenshot tree. Example: `notification/native-stack-default.png`.
fn capture<State>(harness: &mut Harness<'_, State>, component: &str, name: &str) -> RgbaImage {
    let image = harness.render().expect("render native popup stack");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = PathBuf::from(root).join(component);
        fs::create_dir_all(&directory).expect("create popup capture directory");
        let output = directory.join(format!("{name}.png"));
        let temporary = output.with_extension("png.part");
        image
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save popup capture");
        fs::rename(temporary, output).expect("publish popup capture");
    }
    image
}
