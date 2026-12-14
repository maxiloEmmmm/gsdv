use std::time::Duration;

use egui::{Color32, Event, Key, Modifiers, PointerButton, Pos2, RectAlign, pos2};
use egui_antd::{
    Button, ColorFormat, ColorPickerOptions, ColorPickerState, ComponentDefaults, ComponentTokens,
    ConfigProvider, DialogAction, DialogClosePlacement, DialogFooter, DialogOptions,
    DrawerPlacement, DrawerPresentation, DrawerResizeEvent, DrawerResizeOptions, Input,
    InputVariant, PopupBehavior, PopupOptions, PopupTrigger, Size, TOUR_CENTER, TextKind, Theme,
    ThemeMetrics, TourAction, TourEvent, TourOptions, TourPresentation, TourStep,
    color_picker_controlled, drawer_resizable, drawer_with, modal_loading, modal_with, popover_on,
    tooltip_content_with, tour_with, typography,
};

/// Replace the indicators and actions, then use the custom controls to complete the tour.
#[test]
fn tour_accepts_custom_indicators_and_actions() {
    let mut harness = Harness::builder().with_size([520.0, 380.0]).build_ui_state(
        |ui, state: &mut (Option<usize>, Option<TourEvent>)| {
            let presentation = TourPresentation {
                min_width: Some(220.0),
                indicators: Some(|ui, index, total| {
                    typography(ui, TextKind::Body, format!("{} / {total}", index + 1));
                }),
                actions: Some(|ui, index, total| {
                    let label = if index + 1 == total {
                        "Done"
                    } else {
                        "Continue"
                    };
                    ui.add(Button::primary(label).size(Size::Small))
                        .clicked()
                        .then_some(TourAction::Next)
                }),
                ..Default::default()
            };
            if let Some(event) = tour_with(
                ui.ctx(),
                ui.make_persistent_id("custom tour"),
                &mut state.0,
                &[
                    TourStep {
                        title: "Upload File",
                        description: "Put your files here.",
                    },
                    TourStep {
                        title: "Save",
                        description: "Save your changes.",
                    },
                ],
                TourOptions::default(),
                &[presentation; 2],
            ) {
                state.1 = Some(event);
            }
        },
        (Some(0), None),
    );
    harness.run_steps(4);
    let indicator = harness.get_by_label("1 / 2").rect();
    let proceed = harness.get_by_label("Continue");
    assert!(proceed.rect().left() > indicator.right());
    let image = harness.render().expect("render custom Tour footer");
    assert!(
        image
            .pixels()
            .any(|pixel| pixel.0 == Theme::LIGHT.primary.normal.to_array())
    );
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = std::path::PathBuf::from(root).join("tour");
        std::fs::create_dir_all(&folder).expect("create Tour capture directory");
        image
            .save(folder.join("custom-indicators-actions.png"))
            .expect("save custom Tour fixture");
    }
    harness.get_by_label("Continue").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), (Some(1), Some(TourEvent::Changed(1))));
    harness.get_by_label("2 / 2");
    harness.get_by_label("Done").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), (None, Some(TourEvent::Finished)));
}
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Center a one-step tour on an off-center target and keep the close button above its cover.
#[test]
fn single_tour_centers_its_card_and_places_close_above_its_cover() {
    let mut harness = Harness::builder()
        .with_size([520.0, 380.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (Option<usize>, Option<TourEvent>)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                let title = |ui: &mut egui::Ui| {
                    typography(ui, TextKind::Strong, "Import a file");
                };
                let description = |ui: &mut egui::Ui| {
                    typography(ui, TextKind::Body, "Drag it here or use Upload.");
                };
                let target = ui
                    .new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                        pos2(160.0, 144.0),
                        egui::vec2(100.0, 40.0),
                    )))
                    .add(Button::primary("Upload"));
                if let Some(event) = tour_with(
                    ui.ctx(),
                    ui.make_persistent_id("centered tour"),
                    &mut state.0,
                    &[TourStep {
                        title: "Unused fallback title",
                        description: "",
                    }],
                    TourOptions {
                        targets: &[Some(target.rect)],
                        placement: TOUR_CENTER,
                        ..Default::default()
                    },
                    &[TourPresentation {
                        title: Some(&title),
                        description: Some(&description),
                        cover: Some(|ui| {
                            let (rect, _) = ui
                                .allocate_exact_size(egui::vec2(220.0, 48.0), egui::Sense::hover());
                            ui.painter()
                                .rect_filled(rect, 4.0, Color32::from_rgb(230, 244, 255));
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Files",
                                egui::FontId::proportional(14.0),
                                Color32::from_rgb(22, 119, 255),
                            );
                        }),
                        indicators: Some(|ui, _, _| {
                            typography(ui, TextKind::Body, "Custom step counter");
                        }),
                        min_width: Some(220.0),
                        ..Default::default()
                    }],
                ) {
                    state.1 = Some(event);
                }
            },
            (Some(0), None),
        );
    harness.run_steps(4);
    assert!(harness.query_by_label("Custom step counter").is_none());
    assert!(harness.query_by_label("Unused fallback title").is_none());
    harness.get_by_label("Drag it here or use Upload.");
    let title = harness.get_by_label("Import a file").rect();
    let close = harness.get_by_label("Close tour").rect();
    let finish = harness.get_by_label("Finish").rect();
    let target = harness.get_by_label("Upload").rect();
    assert!(((title.left() + close.right()) * 0.5 - target.center().x).abs() < 4.0);
    assert!(title.top() - close.bottom() > 45.0);
    assert!(close.top() < target.center().y && finish.bottom() > target.center().y);
    let image = harness.render().expect("render centered tour");
    assert_eq!(image.get_pixel(20, 20).0, [127, 127, 127, 255]);
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = std::path::PathBuf::from(root).join("tour");
        std::fs::create_dir_all(&folder).expect("create Tour capture directory");
        image
            .save(folder.join("centered-single-cover.png"))
            .expect("save centered tour");
    }
    harness.get_by_label("Close tour").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), (None, Some(TourEvent::Closed(0))));
}

/// Replace the Tour card and reveal a clipped target using the host's scroll area.
#[test]
fn tour_custom_panel_requests_host_scroll_and_completes() {
    use std::cell::Cell;

    let mut harness = Harness::builder()
        .with_size([520.0, 360.0])
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(
            |ui,
             (active, pending, requests, event): &mut (
                Option<usize>,
                bool,
                usize,
                Option<TourEvent>,
            )| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().scroll.fade.strength = 0.0;
                let viewport = egui::ScrollArea::vertical()
                    .max_height(135.0)
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.add_space(360.0);
                        let target = ui.add(Button::new("Manage files"));
                        if std::mem::take(pending) {
                            target.scroll_to_me(Some(egui::Align::Center));
                        }
                        target.rect
                    });
                let request = Cell::new(None);
                let scroll = |event| request.set(Some(event));
                let panel = |ui: &mut egui::Ui, info: egui_antd::TourPanelInfo<'_>| {
                    assert_eq!(
                        (info.index, info.total, info.step.title),
                        (0, 1, "Fallback heading")
                    );
                    typography(ui, TextKind::Strong, "Files guide");
                    ui.add(Button::primary("Finish guide"))
                        .clicked()
                        .then_some(TourAction::Next)
                };
                *event = tour_with(
                    ui.ctx(),
                    ui.make_persistent_id("scroll tour"),
                    active,
                    &[TourStep {
                        title: "Fallback heading",
                        description: "Fallback instructions",
                    }],
                    TourOptions {
                        targets: &[Some(viewport.inner)],
                        ..Default::default()
                    },
                    &[TourPresentation {
                        panel: Some(&panel),
                        panel_frame: Some(
                            egui::Frame::new()
                                .fill(Color32::from_rgb(230, 244, 255))
                                .inner_margin(10)
                                .corner_radius(8),
                        ),
                        scroll_into_view: Some(&scroll),
                        scroll_viewport: Some(viewport.inner_rect),
                        ..Default::default()
                    }],
                )
                .or(*event);
                if let Some(request) = request.get() {
                    assert_eq!(request.index, 0);
                    assert_eq!(request.target, viewport.inner);
                    assert_eq!(request.viewport, viewport.inner_rect);
                    assert!(!request.viewport.contains_rect(request.target));
                    *requests += 1;
                    *pending = true;
                }
            },
            (Some(0), false, 0, None),
        );
    harness.run_steps(35);
    assert_eq!(harness.state().2, 1);
    assert!(harness.query_by_label("Fallback heading").is_none());
    assert!(harness.query_by_label("Close tour").is_none());
    let heading = harness.get_by_label("Files guide").rect();
    let target = harness.get_by_label("Manage files").rect();
    assert!(target.top() < 135.0);
    assert!(heading.top() > target.bottom());
    let frame = capture_anchored(&mut harness, "tour", "custom-panel-scroll");
    assert_eq!(
        frame
            .get_pixel(heading.left() as u32 + 1, heading.top() as u32 + 1)
            .0,
        [230, 244, 255, 255]
    );
    pointer_click_anchored(&mut harness, "Finish guide");
    assert_eq!(
        (harness.state().0, harness.state().3),
        (None, Some(TourEvent::Finished))
    );
}

/// Show custom confirmation content and block a disabled destructive action.
#[test]
fn popconfirm_custom_content_keeps_disabled_confirmation_inactive() {
    use egui_antd::{ButtonColor, PopconfirmOptions, popconfirm_with};
    let mut harness = Harness::builder()
        .with_size([490.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (bool, bool)| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                if popconfirm_with(
                    ui,
                    "Delete document",
                    "Default title",
                    PopconfirmOptions {
                        placement: RectAlign::BOTTOM_START,
                        title_content: Some(|ui| {
                            typography(ui, TextKind::Strong, "Delete the draft?");
                        }),
                        description_content: Some(|ui| {
                            typography(ui, TextKind::Body, "Only the draft will be removed.");
                        }),
                        confirm_label: "Delete",
                        confirm_color: ButtonColor::Danger,
                        confirm_disabled: state.0,
                        ..Default::default()
                    },
                ) {
                    state.1 = true;
                }
            },
            (true, false),
        );
    harness.run_steps(3);
    harness.get_by_label("Delete document").click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Default title").is_none());
    harness.get_by_label("Delete the draft?");
    harness.get_by_label("Only the draft will be removed.");
    assert!(
        harness
            .get_by_label("Delete")
            .accesskit_node()
            .is_disabled()
    );
    harness.get_by_label("Delete").click();
    harness.run_steps(3);
    assert!(!harness.state().1);
    harness.state_mut().0 = false;
    harness.hover_at(pos2(450.0, 220.0));
    harness.run_steps(3);
    let capture = harness.render().expect("render custom confirmation");
    assert!(
        capture
            .pixels()
            .any(|pixel| pixel.0 == Theme::LIGHT.error.normal.to_array())
    );
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let path = std::path::PathBuf::from(root).join("popconfirm");
        std::fs::create_dir_all(&path).expect("create confirmation directory");
        capture
            .save(path.join("custom-danger-content.png"))
            .expect("save confirmation screenshot");
    }
    harness.get_by_label("Delete").click();
    harness.run_steps(4);
    assert!(harness.state().1);
    assert!(harness.query_by_label("Delete the draft?").is_none());
}

/// Compare custom and hidden confirmation icons, then accept the custom prompt.
#[test]
fn popconfirm_renders_custom_and_hidden_icons() {
    use egui_antd::{
        IconColors, IconStyle, OfficialIcon, PopconfirmIcon, PopconfirmOptions, popconfirm_with,
    };
    let mut harness = Harness::builder()
        .with_size([490.0, 300.0])
        .with_pixels_per_point(1.0)
        .build_ui_state(
            |ui, confirmed| {
                let red = Color32::from_rgb(255, 0, 0);
                let glyph = OfficialIcon::find("question-circle", IconStyle::Outlined)
                    .expect("official question-circle glyph");
                for (label, icon) in [
                    (
                        "Custom icon",
                        PopconfirmIcon::Custom(
                            glyph,
                            IconColors {
                                primary: red,
                                secondary: red,
                            },
                        ),
                    ),
                    ("Hidden icon", PopconfirmIcon::Hidden),
                ] {
                    if popconfirm_with(
                        ui,
                        label,
                        "Delete the task",
                        PopconfirmOptions {
                            placement: RectAlign::BOTTOM_START,
                            description: Some("Are you sure to delete this task?"),
                            icon,
                            ..Default::default()
                        },
                    ) {
                        *confirmed += 1;
                    }
                }
            },
            0,
        );
    let mut insets = Vec::new();
    for (label, file, has_icon) in [
        ("Hidden icon", "hidden-icon.png", false),
        ("Custom icon", "custom-icon.png", true),
    ] {
        let anchor = harness.get_by_label(label).rect();
        harness.get_by_label(label).click();
        harness.run_steps(6);
        let title = harness.get_by_label("Delete the task").rect();
        insets.push(title.left() - anchor.left());
        let frame = harness.render().expect("render confirmation icon");
        assert_eq!(
            frame
                .pixels()
                .any(|px| px[0] > 220 && px[1] < 90 && px[2] < 90),
            has_icon
        );
        if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
            let folder = std::path::PathBuf::from(root).join("popconfirm");
            std::fs::create_dir_all(&folder).expect("create Popconfirm capture directory");
            frame
                .save(folder.join(file))
                .expect("save confirmation icon");
        }
        harness
            .get_by_label(if has_icon { "OK" } else { "Cancel" })
            .click();
        harness.run_steps(6);
        assert!(harness.query_by_label("Delete the task").is_none());
    }
    assert_eq!(insets[1] - insets[0], 22.0);
    assert_eq!(*harness.state(), 1);
}

/// Check both dialogs report their settled visibility exactly once per transition.
#[test]
fn dialog_visibility_callback_waits_for_motion() {
    for drawer in [false, true] {
        let mut harness = Harness::builder()
            .with_size([500.0, 360.0])
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                move |ui, state: &mut (bool, Vec<bool>)| {
                    if ui.add(Button::new("Show document")).clicked() {
                        state.0 = true;
                    }
                    let id = ui.make_persistent_id("document dialog");
                    let options = DialogOptions {
                        size: 260.0,
                        after_open_change: Some(|ctx, id, visible| {
                            ctx.data_mut(|data| data.insert_temp(id.with("callback"), visible));
                        }),
                        ..Default::default()
                    };
                    let content = |ui: &mut egui::Ui| typography(ui, TextKind::Body, "Document");
                    if drawer {
                        drawer_with(
                            ui.ctx(),
                            id,
                            &mut state.0,
                            "Details",
                            DrawerPlacement::Right,
                            options,
                            DrawerPresentation::default(),
                            content,
                        );
                    } else {
                        modal_with(
                            ui.ctx(),
                            id,
                            &mut state.0,
                            "Details",
                            options,
                            content,
                            None,
                        );
                    }
                    if let Some(result) =
                        ui.data_mut(|data| data.remove_temp::<bool>(id.with("callback")))
                    {
                        state.1.push(result);
                    }
                },
                (false, Vec::new()),
            );
        harness.run_steps(4);
        assert!(harness.state().1.is_empty());
        for _ in 0..2 {
            harness.get_by_label("Show document").click();
            harness.run_steps(3);
            assert_ne!(harness.state().1.last(), Some(&true));
            harness.run_steps(24);
            assert_eq!(harness.state().1.last(), Some(&true));
            harness.key_press(Key::Escape);
            harness.run_steps(3);
            assert_eq!(harness.state().1.last(), Some(&true));
            harness.run_steps(24);
            assert_eq!(harness.state().1.last(), Some(&false));
        }
        assert_eq!(harness.state().1, [true, false, true, false]);
    }
}

/// Make sure blurred dialog masks soften the host pixels and still accept pointer dismissal.
#[test]
fn modal_and_drawer_blur_the_backdrop() {
    for drawer in [false, true] {
        let mut harness = Harness::builder()
            .with_size([460.0, 300.0])
            .with_pixels_per_point(1.0)
            .with_step_dt(1.0 / 60.0)
            .build_ui_state(
                move |ui, state: &mut (bool, bool)| {
                    let bounds = ui.ctx().content_rect();
                    ui.painter().rect_filled(bounds, 0, Color32::WHITE);
                    ui.painter().rect_filled(
                        egui::Rect::from_min_max(bounds.min, pos2(32.0, bounds.bottom())),
                        0,
                        Color32::BLACK,
                    );
                    for (label, blur) in [("Open dimmed", false), ("Open blurred", true)] {
                        if ui.add(Button::new(label)).clicked() {
                            *state = (true, blur);
                        }
                    }
                    let options = DialogOptions {
                        size: 240.0,
                        mask_blur: state.1,
                        ..Default::default()
                    };
                    let content =
                        |ui: &mut egui::Ui| typography(ui, TextKind::Body, "Panel content");
                    let id = ui.make_persistent_id("blurred dialog");
                    if drawer {
                        drawer_with(
                            ui.ctx(),
                            id,
                            &mut state.0,
                            "Details",
                            DrawerPlacement::Right,
                            options,
                            DrawerPresentation::default(),
                            content,
                        );
                    } else {
                        modal_with(
                            ui.ctx(),
                            id,
                            &mut state.0,
                            "Details",
                            options,
                            content,
                            None,
                        );
                    }
                },
                (false, false),
            );
        let mut gradients = Vec::new();
        for (label, file) in [
            ("Open dimmed", "plain-mask.png"),
            ("Open blurred", "blurred-mask.png"),
        ] {
            harness.get_by_label(label).click();
            harness.run_steps(35);
            harness.get_by_label("Panel content");
            let frame = harness.render().expect("render dialog backdrop");
            let edge = frame.get_pixel(31, 155)[0].abs_diff(frame.get_pixel(32, 155)[0]);
            gradients.push(edge);
            if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
                let folder =
                    std::path::PathBuf::from(root).join(if drawer { "drawer" } else { "modal" });
                std::fs::create_dir_all(&folder).expect("create dialog capture directory");
                frame.save(folder.join(file)).expect("save dialog mask");
            }
            let outside = pos2(45.0, 155.0);
            harness.hover_at(outside);
            harness.drag_at(outside);
            harness.step();
            harness.drop_at(outside);
            harness.run_steps(24);
            assert!(!harness.state().0);
        }
        assert!(gradients[0] > 130 && gradients[1] < 35, "{gradients:?}");
    }
}

/// Verify that each drawer casts its shadow toward the exposed viewport. Example: Right darkens pixels to its left.
#[test]
fn drawer_shadows_follow_the_exposed_edge() {
    for (placement, name, edge, inward) in [
        (DrawerPlacement::Left, "left", [160, 150], [1, 0]),
        (DrawerPlacement::Right, "right", [300, 150], [-1, 0]),
        (DrawerPlacement::Top, "top", [230, 160], [0, 1]),
        (DrawerPlacement::Bottom, "bottom", [230, 140], [0, -1]),
    ] {
        let mut harness = Harness::builder()
            .with_size([460.0, 300.0])
            .with_pixels_per_point(1.0)
            .build_ui(move |ui| {
                let mut open = true;
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                drawer_with(
                    ui.ctx(),
                    ui.make_persistent_id(name),
                    &mut open,
                    "Details",
                    placement,
                    DialogOptions {
                        size: 160.0,
                        drawer_motion: false,
                        ..Default::default()
                    },
                    DrawerPresentation::default(),
                    |_| {},
                );
            });
        harness.run_steps(5);
        let frame = harness.render().expect("render the drawer shadow");
        let sample = |distance: i32| {
            frame.get_pixel(
                (edge[0] + inward[0] * distance) as u32,
                (edge[1] + inward[1] * distance) as u32,
            )[0]
        };
        if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
            let folder = std::path::PathBuf::from(root).join("drawer");
            std::fs::create_dir_all(&folder).expect("create drawer capture directory");
            frame
                .save(folder.join(format!("shadow-{name}.png")))
                .expect("save directional shadow");
        }
        let [fill, near, middle, far] = [-3, 3, 12, 40].map(sample);
        assert_eq!(fill, 255, "{name} drawer fill");
        assert!(
            near < middle && middle < far && far.saturating_sub(near) > 7,
            "{name} shadow profile: {near}, {middle}, {far}"
        );
    }
}

/// Verify that scoped brand and feedback palettes paint independently.
#[test]
fn provider_keeps_feedback_colors_independent_of_the_brand() {
    use egui_antd::{ButtonColor, ButtonVariant, Status, alert};

    let mut harness = Harness::builder()
        .with_size([460.0, 210.0])
        .with_theme(egui::Theme::Light)
        .build_ui(|ui| {
            let theme = Theme::DARK.with_primary_color(Color32::from_rgb(114, 46, 209));
            ConfigProvider::new(theme).show(ui, |ui| {
                ui.add(Button::primary("Dark brand solid"));
                ui.add(
                    Button::new("Dark brand fill")
                        .color(ButtonColor::Primary)
                        .variant(ButtonVariant::Filled),
                );
                alert(ui, Status::Info, "Information", "", false);
                let mut theme = Theme::LIGHT;
                theme.success.background = Color32::from_rgb(219, 247, 236);
                ConfigProvider::new(theme).show(ui, |ui| {
                    alert(ui, Status::Success, "Completed", "", false);
                });
            });
        });
    harness.run_steps(3);
    let frame = harness.render().expect("render independent palettes");
    for (label, sample_offset, expected) in [
        ("Dark brand solid", 7.0, [100, 42, 181, 255]),
        ("Dark brand fill", 7.0, [48, 28, 77, 255]),
        ("Information", 5.0, [17, 26, 44, 255]),
        ("Completed", 5.0, [219, 247, 236, 255]),
    ] {
        let bounds = harness.get_by_label(label).rect();
        let x = if label.starts_with("Dark") {
            bounds.left() + sample_offset
        } else {
            bounds.right() + sample_offset
        };
        assert_eq!(
            frame.get_pixel(x as u32, bounds.center().y as u32).0,
            expected,
            "{label}"
        );
    }
}

/// Open a custom tooltip by hover and expose a plain-text description on the anchor.
#[test]
fn rich_tooltip_renders_content_and_dismisses_after_pointer_exit() {
    let mut harness = Harness::builder()
        .with_size([480.0, 260.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.025)
        .build_ui(|ui| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            let anchor = ui.add(Button::new("Search"));
            tooltip_content_with(
                anchor,
                "Search shortcut Control K",
                Color32::from_gray(46),
                PopupOptions {
                    placement: RectAlign::BOTTOM_START,
                    trigger: PopupTrigger::Hover,
                    ..Default::default()
                },
                PopupBehavior::default(),
                None,
                |ui, ink| {
                    egui_antd::paint_text(ui, "Shortcut", egui::FontId::proportional(14.0), ink);
                    egui_antd::paint_text(ui, "Control K", egui::FontId::monospace(13.0), ink);
                },
            );
        });
    harness.run_steps(3);
    let anchor = harness.get_by_label("Search");
    assert_eq!(
        anchor.accesskit_node().description().as_deref(),
        Some("Search shortcut Control K")
    );
    assert!(harness.query_by_label("Shortcut").is_none());
    harness.hover_at(anchor.rect().center());
    harness.run_steps(9);
    let title = harness.get_by_label("Shortcut").rect();
    let key = harness.get_by_label("Control K").rect();
    assert!(title.bottom() <= key.top());
    let frame = harness.render().expect("render rich tooltip");
    assert!(frame.pixels().any(|pixel| pixel.0 == [46, 46, 46, 255]));
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = std::path::PathBuf::from(root).join("tooltip");
        std::fs::create_dir_all(&directory).expect("create tooltip directory");
        frame
            .save(directory.join("rich-content.png"))
            .expect("save rich tooltip");
    }
    harness.hover_at(pos2(450.0, 220.0));
    harness.run_steps(9);
    assert!(harness.query_by_label("Shortcut").is_none());
}

/// Cross the gap before the close delay expires and click a real control inside the card.
#[test]
fn hover_keeps_interactive_content_open_until_exit() {
    let mut harness = Harness::builder()
        .with_size([420.0, 300.0])
        .with_step_dt(0.025)
        .build_ui_state(
            |ui, clicks| {
                let anchor = ui.add(Button::new("Inspect"));
                popover_on(
                    ui,
                    &anchor,
                    PopupOptions {
                        placement: RectAlign::BOTTOM_START,
                        ..Default::default()
                    },
                    PopupBehavior {
                        mouse_enter_delay: Duration::from_millis(150),
                        mouse_leave_delay: Duration::from_millis(200),
                        ..Default::default()
                    },
                    None,
                    |ui| {
                        if ui.add(Button::primary("Copy item")).clicked() {
                            *clicks += 1;
                        }
                    },
                );
            },
            0,
        );
    let trigger = harness.get_by_label("Inspect").rect();
    harness.hover_at(trigger.center());
    harness.run_steps(4);
    assert!(harness.query_by_label("Copy item").is_none());
    harness.run_steps(6);
    let button = harness.get_by_label("Copy item").rect();
    harness.hover_at(pos2(
        trigger.center().x,
        (trigger.bottom() + button.top()) / 2.0,
    ));
    harness.run_steps(4);
    harness.hover_at(button.center());
    harness.run_steps(12);
    harness.get_by_label("Copy item").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), 1);
    harness.hover_at(pos2(400.0, 280.0));
    harness.run_steps(4);
    harness.get_by_label("Copy item");
    harness.run_steps(12);
    assert!(harness.query_by_label("Copy item").is_none());
}

/// Closing a dialog by keyboard restores the control that launched it.
#[test]
fn modal_restores_trigger_focus_after_keyboard_dismissal() {
    let mut harness = Harness::builder().with_size([550.0, 420.0]).build_ui_state(
        |ui, open: &mut bool| {
            if ui.add(Button::new("Edit profile")).clicked() {
                *open = true;
            }
            modal_with(
                ui.ctx(),
                ui.make_persistent_id("focus example"),
                open,
                "Profile",
                DialogOptions {
                    modal_motion: false,
                    ..Default::default()
                },
                |ui| {
                    ui.add(Button::new("Change name"));
                },
                None,
            );
        },
        false,
    );
    harness.get_by_label("Edit profile").focus();
    harness.run_steps(2);
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    harness.get_by_label("Change name").focus();
    harness.run_steps(2);
    assert!(harness.get_by_label("Change name").is_focused());
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert!(!*harness.state());
    assert!(harness.get_by_label("Edit profile").is_focused());
}

/// Dismiss a nested modal with Escape, then use the restored parent controls.
#[test]
fn nested_modal_routes_input_to_the_top_dialog() {
    let mut harness = Harness::builder().with_size([640.0, 430.0]).build_ui_state(
        |ui, state: &mut (bool, bool, usize)| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            if ui.add(Button::new("Open parent dialog")).clicked() {
                state.0 = true;
            }
            let options = DialogOptions {
                modal_motion: false,
                centered: true,
                ..Default::default()
            };
            modal_with(
                ui.ctx(),
                ui.make_persistent_id("parent dialog"),
                &mut state.0,
                "Parent dialog",
                options,
                |ui| {
                    let launch = ui.add(Button::new("Open nested dialog"));
                    if launch.clicked() {
                        state.1 = true;
                    }
                    ui.add_space(75.0);
                    modal_with(
                        ui.ctx(),
                        ui.make_persistent_id("nested dialog"),
                        &mut state.1,
                        "Nested dialog",
                        DialogOptions {
                            size: 280.0,
                            ..options
                        },
                        |ui| {
                            if ui.add(Button::new("Run nested action")).clicked() {
                                state.2 += 1;
                            }
                        },
                        None,
                    );
                },
                None,
            );
        },
        (false, false, 0),
    );
    harness.get_by_label("Open parent dialog").click();
    harness.run_steps(4);
    harness.get_by_label("Open nested dialog").click();
    harness.run_steps(5);
    let action = harness.get_by_label("Run nested action").rect().center();
    harness.hover_at(action);
    harness.drag_at(action);
    harness.step();
    harness.drop_at(action);
    harness.run_steps(4);
    assert_eq!(*harness.state(), (true, true, 1));
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = std::path::PathBuf::from(root).join("modal");
        std::fs::create_dir_all(&folder).expect("create Modal capture directory");
        harness
            .render()
            .expect("render nested Modal")
            .save(folder.join("nested-modal.png"))
            .expect("save nested Modal");
    }
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert_eq!(*harness.state(), (true, false, 1));
    harness.get_by_label("Open nested dialog");
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    assert_eq!(*harness.state(), (false, false, 1));
}

/// Disable modal and drawer motion through ConfigProvider and click their settled hit areas.
#[test]
fn dialogs_inherit_disabled_motion() {
    for is_drawer in [false, true] {
        let mut harness = Harness::builder()
            .with_size([520.0, 380.0])
            .with_theme(egui::Theme::Light)
            .with_step_dt(0.025)
            .build_ui_state(
                move |ui, open: &mut bool| {
                    ui.painter()
                        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                    if ui.add(Button::new("Open details")).clicked() {
                        *open = true;
                    }
                    ConfigProvider::new(Theme::LIGHT).show_with(
                        ui,
                        ThemeMetrics {
                            motion: false,
                            ..ThemeMetrics::NORMAL
                        },
                        ComponentTokens::current(ui),
                        ComponentDefaults::default(),
                        |ui| {
                            let id = ui.make_persistent_id("no motion dialog");
                            let options = DialogOptions {
                                size: 320.0,
                                ..Default::default()
                            };
                            let details = |ui: &mut egui::Ui| {
                                typography(ui, TextKind::Body, "Locked document");
                            };
                            if is_drawer {
                                drawer_with(
                                    ui.ctx(),
                                    id,
                                    open,
                                    "Details",
                                    DrawerPlacement::Right,
                                    options,
                                    DrawerPresentation::default(),
                                    details,
                                );
                            } else {
                                modal_with(ui.ctx(), id, open, "Details", options, details, None);
                            }
                        },
                    );
                },
                false,
            );
        harness.get_by_label("Open details").click();
        harness.run_steps(2);
        let early = harness.get_by_label("Close").rect();
        if is_drawer {
            assert_eq!(early.left(), 224.0, "{early:?}");
        } else {
            assert_eq!(early.width(), 24.0);
        }
        let opening = harness.render().expect("render settled dialog immediately");
        assert_eq!(opening.get_pixel(1, 1).0, [140, 140, 140, 255]);
        harness.run_steps(15);
        assert_eq!(harness.get_by_label("Close").rect(), early);
        harness.get_by_label("Close").click();
        harness.run_steps(2);
        assert!(!*harness.state());
        let closed = harness
            .render()
            .expect("render dismissed dialog immediately");
        assert_eq!(closed.get_pixel(1, 1).0, [255, 255, 255, 255]);
    }
}

/// Draw a Drawer with an end-aligned close control and caller-provided header and footer actions.
#[test]
fn drawer_accepts_custom_header_and_footer() {
    let mut harness = Harness::builder().with_size([670.0, 430.0]).build_ui_state(
        |ui, state: &mut (bool, Option<DialogAction>)| {
            ui.painter()
                .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
            if ui.add(Button::new("Open details")).clicked() {
                state.0 = true;
            }
            let result = drawer_with(
                ui.ctx(),
                ui.make_persistent_id("drawer header"),
                &mut state.0,
                "Drawer with extra actions",
                DrawerPlacement::Right,
                DialogOptions {
                    size: 500.0,
                    drawer_motion: false,
                    close_placement: Some(DialogClosePlacement::End),
                    close_disabled: true,
                    extra: Some(|ui| {
                        ui.add(Button::primary("Apply"))
                            .clicked()
                            .then_some(DialogAction::Confirm)
                    }),
                    footer_render: Some(|ui| {
                        ui.add(Button::new("Cancel review"))
                            .clicked()
                            .then_some(DialogAction::Cancel)
                    }),
                    ..Default::default()
                },
                DrawerPresentation::default(),
                |ui| typography(ui, TextKind::Body, "Some contents..."),
            );
            if let Some(action) = result.and_then(|result| result.action) {
                state.1 = Some(action);
            }
        },
        (false, None),
    );
    harness.get_by_label("Open details").click();
    harness.run_steps(4);
    let title = harness.get_by_label("Drawer with extra actions").rect();
    let extra = harness.get_by_label("Apply").rect();
    let footer = harness.get_by_label("Cancel review").rect();
    let close = harness.get_by_label("Close");
    assert!(title.right() < extra.left() && extra.right() <= close.rect().left());
    assert!(close.accesskit_node().is_disabled());
    assert_eq!(footer.bottom(), 422.0);
    let image = harness.render().expect("render Drawer action slots");
    assert!(
        image
            .pixels()
            .any(|pixel| pixel.0 == Theme::LIGHT.primary.normal.to_array())
    );
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = std::path::PathBuf::from(root).join("drawer");
        std::fs::create_dir_all(&folder).expect("create Drawer capture directory");
        image
            .save(folder.join("custom-header-footer.png"))
            .expect("save Drawer fixture");
    }
    harness.get_by_label("Apply").click();
    harness.run_steps(4);
    assert_eq!(*harness.state(), (false, Some(DialogAction::Confirm)));
    harness.get_by_label("Open details").click();
    harness.run_steps(4);
    harness.get_by_label("Cancel review").click();
    harness.run_steps(4);
    assert_eq!(*harness.state(), (false, Some(DialogAction::Cancel)));
}

/// Finish a primary tour through a custom label and verify that the event is emitted once.
#[test]
fn primary_tour_reports_finish_and_step_overrides() {
    let mut harness = Harness::builder()
        .with_size([530.0, 410.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut (Option<usize>, Option<TourEvent>)| {
                let action = tour_with(
                    ui.ctx(),
                    ui.make_persistent_id("primary guide"),
                    &mut state.0,
                    &[
                        TourStep {
                            title: "Project overview",
                            description: "Find recent activity.",
                        },
                        TourStep {
                            title: "Invite teammates",
                            description: "Open the members panel.",
                        },
                    ],
                    TourOptions::default(),
                    &[
                        TourPresentation {
                            primary: true,
                            next_label: Some("Continue"),
                            ..Default::default()
                        },
                        TourPresentation {
                            close_label: Some(""),
                            next_label: Some("Got it"),
                            ..Default::default()
                        },
                    ],
                );
                if let Some(action) = action {
                    state.1 = Some(action);
                }
            },
            (Some(0), None),
        );
    harness.run_steps(3);
    let title = harness.get_by_label("Project overview").rect();
    let close = harness.get_by_label("Close tour").rect();
    assert_eq!(close.size(), egui::Vec2::splat(22.0));
    let primary = harness.render().expect("render primary tour");
    let left = (title.left() - 7.0) as u32;
    let top = title.center().y as u32;
    assert_eq!(
        primary.get_pixel(left, top).0,
        Theme::LIGHT.primary.normal.to_array()
    );
    let highlighted_pixels = |frame: &image::RgbaImage| {
        let min = close.min.round();
        let size = close.size().x as u32;
        (0..size)
            .flat_map(|x| {
                (0..size).map(move |y| frame.get_pixel(min.x as u32 + x, min.y as u32 + y))
            })
            // The 13.33-point outline has fractional coverage over the blue card.
            .filter(|pixel| pixel[0] > 96 && pixel[1] > 160 && pixel[2] > 235)
            .count()
    };
    let initial_ink = highlighted_pixels(&primary);
    assert!(
        initial_ink >= 8,
        "primary close glyph: {initial_ink} pixels in {close:?}"
    );
    harness.hover_at(close.center());
    harness.run_steps(3);
    let hovered = harness.render().expect("render primary close hover");
    let hovered_ink = highlighted_pixels(&hovered);
    assert!(
        hovered_ink >= 8,
        "hovered close glyph: {hovered_ink} pixels"
    );
    let corner = close.left_top() + egui::vec2(5.0, 3.0);
    assert_ne!(
        primary.get_pixel(corner.x as u32, corner.y as u32),
        hovered.get_pixel(corner.x as u32, corner.y as u32)
    );
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = std::path::PathBuf::from(root).join("tour");
        std::fs::create_dir_all(&folder).expect("create Tour capture directory");
        hovered
            .save(folder.join("primary-close-hover.png"))
            .expect("save primary Tour close hover");
    }
    harness.get_by_label("Continue").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), (Some(1), Some(TourEvent::Changed(1))));
    assert!(harness.query_by_label("Close tour").is_none());
    harness.get_by_label("Got it").click();
    harness.run_steps(3);
    assert_eq!(*harness.state(), (None, Some(TourEvent::Finished)));
    assert!(harness.query_by_label("Invite teammates").is_none());
}

/// Verify nested control configuration and explicit overrides. Example: a default button uses 24 points.
#[test]
fn provider_sizes_controls_and_restores_outer_defaults() {
    let mut harness = Harness::builder().with_size([580.0, 440.0]).build_ui_state(
        |ui, value: &mut String| {
            let provider = ConfigProvider::new(Theme::LIGHT);
            provider.show_with(
                ui,
                ThemeMetrics::NORMAL,
                ComponentTokens::default(),
                ComponentDefaults {
                    size: Some(Size::Small),
                    input_variant: Some(InputVariant::Filled),
                    disabled: None,
                },
                |ui| {
                    ui.add(Button::new("Small default"));
                    ui.add(Button::new("Explicit middle").size(Size::Middle));
                    ui.add(Input::new(value).placeholder("Filled default"))
                        .accessible_name("Filled default");
                    provider.show_with(
                        ui,
                        ThemeMetrics::NORMAL,
                        ComponentTokens::default(),
                        ComponentDefaults {
                            disabled: Some(true),
                            ..Default::default()
                        },
                        |ui| {
                            ui.add(Button::new("Disabled default"));
                        },
                    );
                    ui.add(Button::new("Small restored"));
                },
            );
            ui.add(Button::new("Middle outside"));
        },
        String::new(),
    );
    harness.run_steps(3);
    for label in [
        "Small default",
        "Disabled default",
        "Small restored",
        "Filled default",
    ] {
        assert_eq!(harness.get_by_label(label).rect().height(), 24.0, "{label}");
    }
    for label in ["Explicit middle", "Middle outside"] {
        assert_eq!(harness.get_by_label(label).rect().height(), 32.0);
    }
    assert!(
        harness
            .get_by_label("Disabled default")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        !harness
            .get_by_label("Small restored")
            .accesskit_node()
            .is_disabled()
    );
    let field = harness.get_by_label("Filled default").rect();
    let image = harness.render().expect("render configured inputs");
    let sample = image.get_pixel((field.right() - 12.0) as u32, field.center().y as u32);
    assert_eq!(sample.0, Theme::LIGHT.disabled_fill.to_array());
}

/// While the Modal loads, neither content nor confirmation is interactive.
#[test]
fn loading_modal_mounts_content_and_footer_only_when_ready() {
    let mut harness = Harness::builder().with_size([560.0, 440.0]).build_ui_state(
        |ui, state: &mut (bool, bool)| {
            modal_loading(
                ui.ctx(),
                ui.make_persistent_id("loading"),
                &mut state.0,
                "Loading dialog",
                DialogOptions {
                    modal_motion: false,
                    footer: Some(DialogFooter {
                        ok_label: "Apply details",
                        cancel_label: None,
                        confirm_loading: false,
                    }),
                    ..Default::default()
                },
                state.1,
                |ui| {
                    ui.add(Button::new("Edit details"));
                },
            );
        },
        (true, true),
    );
    harness.run_steps(3);
    harness.get_by_label("Loading dialog");
    assert!(harness.query_by_label("Edit details").is_none());
    assert!(harness.query_by_label("Apply details").is_none());
    let loading = harness.render().expect("render loading dialog");
    harness.state_mut().1 = false;
    harness.run_steps(3);
    harness.get_by_label("Edit details");
    harness.get_by_label("Apply details");
    assert_ne!(loading, harness.render().expect("render loaded dialog"));
}

/// Keep caller-owned format, color and observed completion events through pointer frames.
struct ColorFixture {
    /// Controlled panel visibility and format.
    picker: ColorPickerState,
    /// Current selected color.
    color: Color32,
    /// Number of completed user edits.
    completed: usize,
    /// Number of user-selected format changes.
    formats: usize,
}

/// Change the notation externally and verify that a drag emits exactly one completion on release.
#[test]
fn color_picker_synchronizes_format_and_only_completes_on_release() {
    let mut harness = Harness::builder().with_size([480.0, 380.0]).build_ui_state(
        |ui, fixture: &mut ColorFixture| {
            let update = color_picker_controlled(
                ui,
                "Custom color",
                &mut fixture.color,
                ColorPickerOptions::default(),
                &mut fixture.picker,
            );
            fixture.completed += usize::from(update.change_complete);
            fixture.formats += usize::from(update.format_changed);
        },
        ColorFixture {
            picker: ColorPickerState {
                open: true,
                format: ColorFormat::Rgb,
            },
            color: Color32::from_rgb(22, 119, 255),
            completed: 0,
            formats: 0,
        },
    );
    harness.run_steps(4);
    harness.get_by_label("Color red");
    harness.get_by_label("Color format").click();
    harness.run_steps(3);
    harness.get_by_label("HSB").click();
    harness.run_steps(3);
    assert_eq!(harness.state().picker.format, ColorFormat::Hsb);
    assert_eq!(harness.state().formats, 1);
    assert_eq!(harness.state().completed, 0);
    harness.state_mut().picker.format = ColorFormat::Hex;
    harness.run_steps(3);
    harness.get_by_label("Hex color");
    let start = harness
        .get_by_label("Saturation and brightness")
        .rect()
        .center();
    harness.hover_at(start);
    harness.step();
    harness.drag_at(start);
    harness.step();
    let end = start + egui::vec2(50.0, -20.0);
    harness.hover_at(end);
    harness.run_steps(2);
    assert_ne!(harness.state().color, Color32::from_rgb(22, 119, 255));
    assert_eq!(harness.state().completed, 0);
    harness.drop_at(end);
    harness.run_steps(4);
    assert_eq!(harness.state().completed, 1);
    harness.state_mut().picker.open = false;
    harness.run_steps(3);
    assert!(harness.query_by_label("Hex color").is_none());
}

/// Controlled sizes and observed pointer events for a drawer resize interaction.
struct ResizeFixture {
    /// Whether the drawer is open.
    open: bool,
    /// Current panel thickness.
    width: f32,
    /// Number of pointer resize starts.
    starts: usize,
    /// Number of pointer resize ends.
    ends: usize,
}

/// Drag inward and outward from the right edge. Example: a 200-point drawer clamps at 280 and 160.
#[test]
fn drawer_drags_respects_bounds_and_reports_phases() {
    let mut harness = Harness::builder()
        .with_size([500.0, 300.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state: &mut ResizeFixture| {
                ui.painter().rect_filled(ui.max_rect(), 0, Color32::WHITE);
                if let Some((_, DrawerResizeEvent { started, ended, .. })) = drawer_resizable(
                    ui.ctx(),
                    ui.make_persistent_id("resizable"),
                    &mut state.open,
                    "Resizable drawer",
                    DrawerPlacement::Right,
                    &mut state.width,
                    DialogOptions {
                        drawer_motion: false,
                        ..Default::default()
                    },
                    DrawerResizeOptions {
                        min_size: 160.0,
                        max_size: 280.0,
                    },
                    |ui| typography(ui, TextKind::Body, "Drawer contents"),
                ) {
                    state.starts += usize::from(started);
                    state.ends += usize::from(ended);
                }
            },
            ResizeFixture {
                open: true,
                width: 200.0,
                starts: 0,
                ends: 0,
            },
        );
    harness.run_steps(4);
    let from = pos2(302.0, 148.0);
    let to = pos2(172.0, 148.0);
    drag(&mut harness, from, to);
    assert_eq!(harness.state().width, 280.0);
    assert_eq!((harness.state().starts, harness.state().ends), (1, 1));
    let inset = harness.get_by_label("Drawer contents").rect().left();
    assert!(
        (inset - 244.0).abs() <= 1.0,
        "drawer body starts at {inset}"
    );
    drag(&mut harness, pos2(222.0, 148.0), pos2(420.0, 148.0));
    assert_eq!(harness.state().width, 160.0);
    assert_eq!((harness.state().starts, harness.state().ends), (2, 2));
    assert!(harness.state().open);
}

/// Send pointer input through egui. Example: a down–move–up sequence resizes the panel.
fn drag(harness: &mut Harness<'_, ResizeFixture>, from: Pos2, to: Pos2) {
    harness.hover_at(from);
    harness.step();
    harness.drag_at(from);
    harness.step();
    harness.hover_at(to);
    harness.run_steps(4);
    harness.drop_at(to);
    harness.run_steps(4);
}

/// Open on a secondary click, keep the initial pointer position, and synchronize Escape.
#[test]
fn context_trigger_anchors_once_and_updates_controlled_visibility() {
    let mut harness = Harness::builder()
        .with_size([440.0, 320.0])
        .with_step_dt(0.025)
        .build_ui_state(
            |ui, open| {
                let anchor = ui.add(Button::new("Document actions"));
                popover_on(
                    ui,
                    &anchor,
                    PopupOptions {
                        placement: RectAlign::BOTTOM_START,
                        arrow: false,
                        ..Default::default()
                    },
                    PopupBehavior {
                        triggers: &[PopupTrigger::ContextMenu, PopupTrigger::Click],
                        auto_adjust_overflow: false,
                        ..Default::default()
                    },
                    Some(open),
                    |ui| typography(ui, TextKind::Body, "Quick actions"),
                );
            },
            false,
        );
    let point = harness.get_by_label("Document actions").rect().center();
    harness.hover_at(point);
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos: point,
            button: PointerButton::Secondary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(3);
    assert!(*harness.state());
    let initial = harness.get_by_label("Quick actions").rect();
    assert!((initial.left() - point.x - 12.0).abs() <= 1.0);
    harness.hover_at(Pos2::new(400.0, 260.0));
    harness.run_steps(3);
    assert_eq!(harness.get_by_label("Quick actions").rect(), initial);
    harness.key_press(Key::Escape);
    harness.run_steps(3);
    assert!(!*harness.state());
    assert!(harness.query_by_label("Quick actions").is_none());
    *harness.state_mut() = true;
    harness.run_steps(3);
    harness.get_by_label("Quick actions");
    *harness.state_mut() = false;
    harness.run_steps(3);
    assert!(harness.query_by_label("Quick actions").is_none());
}

/// Match Ant's top-left arrow placement and disabled child behavior through native pointer movement.
#[test]
fn tooltip_moves_the_panel_with_the_arrow_and_explains_disabled_children() {
    let fill = Color32::from_rgb(114, 46, 209);
    let labels = ["Edge arrow", "Center arrow", "No arrow", "Disabled trigger"];
    let mut harness = Harness::builder()
        .with_size([620.0, 320.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_step_dt(0.025)
        .build_ui_state(
            |ui, bodies: &mut [egui::Rect; 4]| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(77.0);
                ui.horizontal(|ui| {
                    ui.add_space(12.0);
                    ui.spacing_mut().item_spacing.x = 16.0;
                    for (index, label) in labels.into_iter().enumerate() {
                        let disabled = index == 3;
                        let anchor = ui
                            .allocate_ui_with_layout(
                                egui::vec2(128.0, 32.0),
                                egui::Layout::top_down(egui::Align::Min),
                                |ui| ui.add_enabled(!disabled, Button::new(label).block(true)),
                            )
                            .inner;
                        let message = if disabled {
                            "Available when disabled"
                        } else {
                            "Hint"
                        };
                        tooltip_content_with(
                            anchor,
                            message,
                            fill,
                            PopupOptions {
                                placement: if disabled {
                                    RectAlign::BOTTOM
                                } else {
                                    RectAlign::TOP_START
                                },
                                arrow: index != 2,
                                ..Default::default()
                            },
                            PopupBehavior {
                                arrow_point_at_center: index == 1,
                                ..Default::default()
                            },
                            None,
                            |ui, ink| {
                                let top_left = ui.next_widget_position();
                                ui.set_min_size(egui::vec2(112.0, 22.0));
                                egui_antd::paint_text(
                                    ui,
                                    message,
                                    egui::FontId::proportional(14.0),
                                    ink,
                                );
                                bodies[index] = egui::Rect::from_min_max(
                                    top_left - egui::vec2(8.0, 6.0),
                                    ui.min_rect().max + egui::vec2(8.0, 6.0),
                                );
                            },
                        );
                    }
                });
            },
            [egui::Rect::NOTHING; 4],
        );
    for (index, (label, name)) in labels
        .into_iter()
        .zip(["edge-arrow", "center-arrow", "no-arrow", "disabled-trigger"])
        .enumerate()
    {
        let button = harness.get_by_label(label);
        if index == 3 {
            assert!(button.accesskit_node().is_disabled());
        }
        let anchor = button.rect();
        harness.hover_at(anchor.center());
        harness.run_steps(10);
        let body = harness.state()[index];
        assert!(body.is_positive(), "{label} did not open");
        let image = capture_anchored(&mut harness, "tooltip", name);
        let expected_body_left = match index {
            1 => anchor.center().x - 20.0,
            3 => body.left(),
            _ => anchor.left(),
        };
        assert!(
            (body.left() - expected_body_left).abs() <= 1.0,
            "{label}: {anchor:?} / {body:?}"
        );
        let (gap, arrow) = match index {
            0 => (
                anchor.top() - body.bottom(),
                pos2(body.left() + 20.0, body.bottom() + 3.0),
            ),
            1 | 2 => (
                anchor.top() - body.bottom(),
                pos2(anchor.center().x, body.bottom() + 2.0),
            ),
            _ => (
                body.top() - anchor.bottom(),
                pos2(anchor.center().x, body.top() - 3.0),
            ),
        };
        assert!(
            (gap - if index == 2 { 4.0 } else { 12.0 }).abs() <= 1.0,
            "{label}: {gap}"
        );
        assert_eq!(
            image
                .get_pixel(arrow.x.floor() as u32, arrow.y.floor() as u32)
                .0
                == fill.to_array(),
            index != 2,
            "{label} arrow at {arrow:?}",
        );
        harness.hover_at(pos2(609.0, 300.0));
        harness.run_steps(10);
        let message = if index == 3 {
            "Available when disabled"
        } else {
            "Hint"
        };
        assert!(harness.query_by_label(message).is_none());
    }
}

/// Verify the official controlled Popover lifecycle with a host action and a button inside the card.
#[test]
fn popover_synchronizes_host_visibility_and_closes_from_its_content() {
    let mut harness = Harness::builder()
        .with_size([620.0, 320.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, open: &mut bool| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(77.0);
                let anchor = ui.add(Button::new("Open popover"));
                ui.add_space(105.0);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Open from host")).clicked() {
                        *open = true;
                    }
                    if ui.add(Button::new("Close from host")).clicked() {
                        *open = false;
                    }
                });
                popover_on(
                    ui,
                    &anchor,
                    PopupOptions {
                        placement: RectAlign::BOTTOM_START,
                        trigger: PopupTrigger::Click,
                        arrow: true,
                    },
                    PopupBehavior {
                        arrow_point_at_center: true,
                        ..Default::default()
                    },
                    Some(open),
                    |ui| {
                        typography(ui, TextKind::Strong, "Controlled popover");
                        if ui
                            .add(
                                Button::new("Close from content")
                                    .variant(egui_antd::ButtonVariant::Link),
                            )
                            .clicked()
                        {
                            ui.close();
                        }
                    },
                );
            },
            false,
        );
    pointer_click_anchored(&mut harness, "Open from host");
    assert!(*harness.state());
    capture_anchored(&mut harness, "popover", "controlled-host-open");
    pointer_click_anchored(&mut harness, "Close from content");
    assert!(!*harness.state());
    assert!(harness.query_by_label("Controlled popover").is_none());
    capture_anchored(&mut harness, "popover", "controlled-content-close");
    pointer_click_anchored(&mut harness, "Open popover");
    assert!(*harness.state());
    pointer_click_anchored(&mut harness, "Close from host");
    assert!(!*harness.state());
}

/// Keep the Popconfirm child active while disabling automatic popup changes. Example: a disabled trigger can still cancel a host-opened prompt.
#[test]
fn popconfirm_accepts_controlled_open_with_its_trigger_disabled() {
    use egui_antd::{ButtonColor, PopconfirmAction, PopconfirmOptions, popconfirm_on};

    let mut harness = Harness::builder()
        .with_size([620.0, 320.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui,
             (disabled, open, action, trigger_clicks): &mut (
                bool,
                bool,
                Option<PopconfirmAction>,
                usize,
            )| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.add_space(77.0);
                let trigger = ui.add(Button::new("Delete a task").color(ButtonColor::Danger));
                *trigger_clicks += usize::from(trigger.clicked());
                ui.add_space(105.0);
                ui.horizontal(|ui| {
                    let toggle = if *disabled {
                        "Enable confirmation"
                    } else {
                        "Disable confirmation"
                    };
                    if ui.add(Button::new(toggle)).clicked() {
                        *disabled = !*disabled;
                    }
                    if ui.add(Button::new("Open from host")).clicked() {
                        *open = true;
                    }
                });
                let selected = popconfirm_on(
                    ui,
                    &trigger,
                    "Delete the task",
                    PopconfirmOptions {
                        disabled: *disabled,
                        description: Some("Are you sure to delete this task?"),
                        ..Default::default()
                    },
                    PopupOptions {
                        placement: RectAlign::BOTTOM,
                        trigger: PopupTrigger::Click,
                        ..Default::default()
                    },
                    PopupBehavior::default(),
                    Some(open),
                );
                if selected.is_some() {
                    *action = selected;
                }
            },
            (true, false, None, 0),
        );
    pointer_click_anchored(&mut harness, "Delete a task");
    assert_eq!(*harness.state(), (true, false, None, 1));
    assert!(harness.query_by_label("Delete the task").is_none());
    capture_anchored(&mut harness, "popconfirm", "disabled-trigger");
    pointer_click_anchored(&mut harness, "Open from host");
    assert!(harness.state().1);
    capture_anchored(&mut harness, "popconfirm", "disabled-controlled-open");
    pointer_click_anchored(&mut harness, "Cancel");
    assert_eq!(
        *harness.state(),
        (true, false, Some(PopconfirmAction::Cancel), 1)
    );
    pointer_click_anchored(&mut harness, "Enable confirmation");
    pointer_click_anchored(&mut harness, "Delete a task");
    assert!(harness.state().1);
    capture_anchored(&mut harness, "popconfirm", "enabled-trigger");
    pointer_click_anchored(&mut harness, "OK");
    assert_eq!(
        *harness.state(),
        (false, false, Some(PopconfirmAction::Confirm), 2)
    );
}

/// Send pointer packets at the center of an accessible button. Example: click the Popconfirm's Cancel button.
fn pointer_click_anchored<State>(harness: &mut Harness<'_, State>, label: &str) {
    let pos = harness.get_by_label(label).rect().center();
    harness.hover_at(pos);
    harness.step();
    for pressed in [true, false] {
        harness.event(Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        });
        harness.step();
    }
    harness.run_steps(5);
}

/// Save a native frame under its component directory. Example: `tooltip/native-center-arrow.png`.
fn capture_anchored<State>(
    harness: &mut Harness<'_, State>,
    component: &str,
    name: &str,
) -> image::RgbaImage {
    let rendered = harness.render().expect("render anchored popup");
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let directory = std::path::PathBuf::from(root).join(component);
        std::fs::create_dir_all(&directory).expect("create anchored popup capture directory");
        let output = directory.join(format!("native-{name}.png"));
        let temporary = output.with_extension("png.part");
        rendered
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save native popup capture");
        std::fs::rename(temporary, output).expect("publish native popup capture");
    }
    rendered
}

/// Match the measured Ant viewport geometry for both shifted and flipped popup placements.
#[test]
fn tooltip_family_flips_and_shifts_at_viewport_edges() {
    let purple = Color32::from_rgb(114, 46, 209);
    for (name, placement, target, adjust, center, arrow, expected, arrow_sample) in [
        (
            "flip-top-shift-left",
            RectAlign::TOP,
            [8.0, 2.0, 68.0],
            true,
            false,
            true,
            pos2(0.0, 46.0),
            Some(pos2(42.0, 43.0)),
        ),
        (
            "flip-top-and-left",
            RectAlign::TOP_START,
            [220.0, 2.0, 68.0],
            true,
            false,
            true,
            pos2(144.0, 46.0),
            Some(pos2(268.0, 43.0)),
        ),
        (
            "flip-top-and-left-point-center",
            RectAlign::TOP_START,
            [220.0, 2.0, 68.0],
            true,
            true,
            true,
            pos2(96.0, 46.0),
            Some(pos2(220.0, 43.0)),
        ),
        (
            "shift-right",
            RectAlign::BOTTOM,
            [224.0, 106.0, 68.0],
            true,
            false,
            true,
            pos2(156.0, 150.0),
            Some(pos2(258.0, 147.0)),
        ),
        (
            "flip-right-shift-up",
            RectAlign::RIGHT,
            [228.0, 182.0, 68.0],
            true,
            false,
            true,
            pos2(72.0, 181.0),
            Some(pos2(219.0, 198.0)),
        ),
        (
            "overflow-disabled",
            RectAlign::TOP_START,
            [220.0, 2.0, 68.0],
            false,
            false,
            true,
            pos2(220.0, -44.0),
            None,
        ),
        (
            "without-arrow",
            RectAlign::TOP_START,
            [214.0, 3.0, 80.0],
            true,
            true,
            false,
            pos2(150.0, 39.0),
            None,
        ),
    ] {
        let mut harness = Harness::builder()
            .with_size([300.0, 220.0])
            .with_pixels_per_point(1.0)
            .with_theme(egui::Theme::Light)
            .with_render_cursor(false)
            .build_ui_state(
                |ui, (open, body): &mut (bool, Pos2)| {
                    let anchor = overflow_target(ui, target);
                    tooltip_content_with(
                        anchor,
                        "Popup",
                        purple,
                        PopupOptions {
                            placement,
                            arrow,
                            ..Default::default()
                        },
                        PopupBehavior {
                            auto_adjust_overflow: adjust,
                            arrow_point_at_center: center,
                            ..Default::default()
                        },
                        Some(open),
                        |ui, ink| {
                            *body = ui.next_widget_position() - egui::vec2(8.0, 6.0);
                            ui.set_min_size(egui::vec2(128.0, 22.0));
                            egui_antd::paint_text(
                                ui,
                                "Popup",
                                egui::FontId::proportional(14.0),
                                ink,
                            );
                        },
                    );
                },
                (true, Pos2::ZERO),
            );
        harness.run_steps(7);
        assert_eq!(harness.state().1, expected, "{name}");
        let frame = capture_anchored(&mut harness, "tooltip", name);
        if let Some(sample) = arrow_sample {
            assert_eq!(
                frame.get_pixel(sample.x as u32, sample.y as u32).0,
                purple.to_array(),
                "{name}"
            );
        } else if adjust {
            assert_ne!(frame.get_pixel(274, 37).0, purple.to_array());
        } else {
            assert!(!frame.pixels().any(|pixel| pixel.0 == purple.to_array()));
        }
    }
}

/// Assert both corner flips keep Popover content and Popconfirm buttons interactive.
#[test]
fn popover_and_popconfirm_keep_actions_after_flipping_both_axes() {
    use egui_antd::{PopconfirmAction, PopconfirmOptions, popconfirm_on};
    let mut popover = Harness::builder()
        .with_size([300.0, 220.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (open, body): &mut (bool, Pos2)| {
                let anchor = overflow_target(ui, [7.0, 183.0, 68.0]);
                popover_on(
                    ui,
                    &anchor,
                    PopupOptions {
                        placement: RectAlign::BOTTOM_END,
                        trigger: PopupTrigger::Click,
                        arrow: true,
                    },
                    PopupBehavior::default(),
                    Some(open),
                    |ui| {
                        *body = ui.next_widget_position() - egui::Vec2::splat(12.0);
                        ui.set_min_size(egui::vec2(144.0, 22.0));
                        if ui
                            .add(
                                Button::new("Popup")
                                    .size(Size::Small)
                                    .variant(egui_antd::ButtonVariant::Link),
                            )
                            .clicked()
                        {
                            ui.close();
                        }
                    },
                );
            },
            (true, Pos2::ZERO),
        );
    popover.run_steps(7);
    assert_eq!(popover.state().1, pos2(7.0, 123.0));
    capture_anchored(&mut popover, "popover", "flip-bottom-and-right");
    pointer_click_anchored(&mut popover, "Popup");
    assert!(!popover.state().0);

    let mut confirm = Harness::builder()
        .with_size([300.0, 220.0])
        .with_pixels_per_point(1.0)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, (open, approved): &mut (bool, bool)| {
                let anchor = overflow_target(ui, [2.0, 152.0, 68.0]);
                if popconfirm_on(
                    ui,
                    &anchor,
                    "Popup",
                    PopconfirmOptions {
                        confirm_label: "Yes",
                        cancel_label: Some("No"),
                        title_content: Some(|ui| {
                            ui.set_min_size(egui::vec2(122.0, 22.0));
                            typography(ui, TextKind::Body, "Popup");
                        }),
                        ..Default::default()
                    },
                    PopupOptions {
                        placement: RectAlign::LEFT_START,
                        trigger: PopupTrigger::Click,
                        arrow: true,
                    },
                    PopupBehavior::default(),
                    Some(open),
                ) == Some(PopconfirmAction::Confirm)
                {
                    *approved = true;
                }
            },
            (true, false),
        );
    confirm.run_steps(7);
    let yes = confirm.get_by_label("Yes").rect();
    assert!((yes.bottom() - 172.0).abs() <= 1.0, "{yes:?}");
    let image = capture_anchored(&mut confirm, "popconfirm", "flip-left-and-top");
    assert_eq!(image.get_pixel(79, 168).0, Color32::WHITE.to_array());
    pointer_click_anchored(&mut confirm, "Yes");
    assert_eq!(*confirm.state(), (false, true));
}

/// Place an anchor at the same viewport position as the Chrome reference. Example: [8, 2, 68] locates the top-left target.
fn overflow_target(ui: &mut egui::Ui, [x, y, width]: [f32; 3]) -> egui::Response {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
        pos2(x, y),
        egui::vec2(width, 32.0),
    )));
    child.add(Button::new("Target").block(true))
}
