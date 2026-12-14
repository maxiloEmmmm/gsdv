use std::{path::PathBuf, sync::Arc};

use egui::{Color32, Id, Popup, Ui};
use egui_antd::{
    AntLocale, ConfigProvider, DialogAction, DialogFooter, DialogOptions, PaginationOptions,
    PaginationSizeChanger, PaginationState, PopconfirmOptions, RegionalSettings, TextKind, Theme,
    modal_with, pagination_with, popconfirm_with, typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Page controls translate in nested scopes and still dispatch typed page jumps.
#[test]
fn pagination_inherits_locale_and_keeps_explicit_labels() {
    let mut harness = Harness::builder()
        .with_size([820.0, 320.0])
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, pages: &mut [PaginationState; 3]| {
                canvas(ui);
                language(ui, AntLocale::ZhCn, |ui| {
                    pagination_with(
                        ui,
                        Id::unique("chinese"),
                        200,
                        &mut pages[0],
                        PaginationOptions {
                            quick_jump_button: Some(""),
                            ..Default::default()
                        },
                    );
                    ui.add_space(16.0);
                    language(ui, AntLocale::EnUs, |ui| {
                        pagination_with(
                            ui,
                            Id::unique("english"),
                            200,
                            &mut pages[1],
                            PaginationOptions {
                                quick_jump_button: Some(""),
                                ..Default::default()
                            },
                        );
                    });
                    ui.add_space(16.0);
                    pagination_with(
                        ui,
                        Id::unique("custom"),
                        200,
                        &mut pages[2],
                        PaginationOptions {
                            quick_jump_button: Some("Apply"),
                            format_total: Some(&|_, _| "Custom total".into()),
                            size_changer: Some(PaginationSizeChanger {
                                label: "Custom size",
                                ..Default::default()
                            }),
                            ..Default::default()
                        },
                    );
                });
            },
            [PaginationState {
                current: 8,
                page_size: 10,
            }; 3],
        );
    harness.run_steps(4);
    for label in [
        "上一页",
        "下一页",
        "向前 5 页",
        "向后 5 页",
        "页",
        "确定",
        "Previous page",
        "Next page",
        "Jump to page",
        "confirm",
        "Apply",
        "Custom size",
    ] {
        assert!(
            harness.query_all_by_label(label).next().is_some(),
            "{label}"
        );
    }
    harness.get_by_value("Custom total");
    capture(&mut harness, "pagination", "regional-locale");
    harness.get_by_label("页码").click();
    harness.run_steps(4);
    harness.get_by_label("20 条/页").click();
    harness.run_steps(4);
    assert_eq!(harness.state()[0].page_size, 20);
    assert_eq!(harness.state()[1].page_size, 10);
    let jumper = harness.query_all_by_label("页").next().unwrap();
    jumper.click();
    harness.run_steps(3);
    harness.event(egui::Event::Text("3".into()));
    harness.run_steps(3);
    harness.get_by_label("确定").click();
    harness.run_steps(4);
    assert_eq!(harness.state()[0].current, 3);
    assert_eq!(harness.state()[1].current, 8);
}

/// Change locale while a modal is open, then dismiss it via the translated action.
#[test]
fn modal_updates_default_locale_and_prefers_explicit_footer() {
    let mut harness = Harness::builder()
        .with_size([720.0, 420.0])
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut (AntLocale, bool, bool, Option<DialogAction>)| {
                canvas(ui);
                language(ui, state.0, |ui| {
                    let footer = if state.2 {
                        DialogFooter {
                            ok_label: "OK",
                            ..Default::default()
                        }
                    } else {
                        DialogFooter::default()
                    };
                    if let Some(result) = modal_with(
                        ui.ctx(),
                        Id::unique("regional modal"),
                        &mut state.1,
                        "Confirm changes",
                        DialogOptions {
                            footer: Some(footer),
                            modal_motion: false,
                            ..Default::default()
                        },
                        |ui| {
                            typography(
                                ui,
                                TextKind::Body,
                                "A localized modal uses the provider language.",
                            );
                        },
                        None,
                    ) {
                        state.3 = result.action;
                    }
                });
            },
            (AntLocale::ZhCn, true, false, None),
        );
    harness.run_steps(4);
    for label in ["确定", "取消", "关闭"] {
        harness.get_by_label(label);
    }
    capture(&mut harness, "modal", "regional-zh-cn");
    harness.state_mut().0 = AntLocale::EnUs;
    harness.run_steps(4);
    for label in ["OK", "Cancel", "Close"] {
        harness.get_by_label(label);
    }
    capture(&mut harness, "modal", "regional-en-us");
    harness.state_mut().0 = AntLocale::ZhCn;
    harness.state_mut().2 = true;
    harness.run_steps(4);
    harness.get_by_label("OK");
    harness.get_by_label("取消");
    capture(&mut harness, "modal", "regional-explicit");
    harness.get_by_label("OK").click();
    harness.run_steps(4);
    assert!(!harness.state().1);
    assert_eq!(harness.state().3, Some(DialogAction::Confirm));
}

/// Switch an open app-localized modal from Japanese to Chinese and activate Cancel.
#[test]
fn open_modal_follows_application_locale_after_scoped_components() {
    let mut harness = Harness::builder()
        .with_size([720.0, 420.0])
        .with_context_setup(|ctx| {
            configure_fonts(ctx);
            AntLocale::JaJp.apply(ctx);
        })
        .build_ui_state(
            |ui, open| {
                canvas(ui);
                language(ui, AntLocale::EnUs, |ui| {
                    assert_eq!(AntLocale::current(ui), AntLocale::EnUs);
                });
                modal_with(
                    ui.ctx(),
                    Id::unique("application language"),
                    open,
                    "Settings",
                    DialogOptions {
                        footer: Some(DialogFooter::default()),
                        modal_motion: false,
                        ..Default::default()
                    },
                    |_| {},
                    None,
                );
            },
            true,
        );
    harness.run_steps(4);
    harness.get_by_label("閉じる");
    harness.get_by_label("キャンセル");
    capture(&mut harness, "modal", "regional-ja-jp");
    AntLocale::ZhCn.apply(&harness.ctx);
    harness.run_steps(4);
    harness.get_by_label("关闭");
    harness.get_by_label("取消").click();
    harness.run_steps(4);
    assert!(!harness.state());
}

/// Compare the painted modal with Ant's fixed top inset and centered placement.
#[test]
fn modal_top_inset_ignores_viewport_height() {
    let mut harness = Harness::builder()
        .with_size([820.0, 420.0])
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut (bool, bool)| {
                canvas(ui);
                modal_with(
                    ui.ctx(),
                    Id::unique("modal position"),
                    &mut state.0,
                    "Positioned modal",
                    DialogOptions {
                        centered: state.1,
                        modal_motion: false,
                        footer: Some(DialogFooter::default()),
                        ..Default::default()
                    },
                    |ui| {
                        typography(ui, TextKind::Body, "The dialog keeps its top inset.");
                    },
                    None,
                );
            },
            (true, false),
        );
    harness.run_steps(4);
    for (width, height, centered, inset, name) in [
        (820.0, 420.0, false, 100.0, "position-default-short"),
        (820.0, 610.0, false, 100.0, "position-default-tall"),
        (720.0, 420.0, false, 108.0, "position-default-narrow"),
        (820.0, 420.0, true, 0.0, "position-centered"),
    ] {
        harness.set_size(egui::vec2(width, height));
        harness.state_mut().1 = centered;
        harness.run_steps(4);
        let image = capture(&mut harness, "modal", name);
        // Sample away from ink and the rounded corners so the mask and panel pixels are distinct.
        let panel_rows: Vec<u32> = (0..image.height())
            .filter(|y| image.get_pixel(image.width() / 2, *y).0 == [255; 4])
            .collect();
        let top = *panel_rows.first().expect("painted modal top") as f32;
        let bottom = *panel_rows.last().expect("painted modal bottom") as f32 + 1.0;
        if centered {
            assert!(((top + bottom) * 0.5 - height * 0.5).abs() <= 1.0);
        } else {
            assert_eq!(top, inset);
        }
    }
    harness.get_by_label("OK").click();
    harness.run_steps(4);
    assert!(!harness.state().0);
}

/// Translate Popconfirm while open, then preserve a caller's literal OK label.
#[test]
fn popconfirm_updates_default_locale_and_prefers_explicit_label() {
    let mut harness = Harness::builder()
        .with_size([720.0, 360.0])
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, state: &mut (AntLocale, bool, bool)| {
                canvas(ui);
                ui.add_space(120.0);
                language(ui, state.0, |ui| {
                    if popconfirm_with(
                        ui,
                        "Delete item",
                        "Delete this item?",
                        PopconfirmOptions {
                            confirm_label: if state.1 { "OK" } else { "" },
                            cancel_label: Some(if state.1 { "No" } else { "" }),
                            description: Some("This action cannot be undone."),
                            ..Default::default()
                        },
                    ) {
                        state.2 = true;
                    }
                });
            },
            (AntLocale::ZhCn, false, false),
        );
    harness.run_steps(4);
    harness.get_by_label("Delete item").click();
    harness.run_steps(5);
    harness.get_by_label("确定");
    harness.get_by_label("取消");
    harness.remove_cursor();
    harness.run_steps(3);
    capture(&mut harness, "popconfirm", "regional-zh-cn");
    harness.state_mut().0 = AntLocale::EnUs;
    harness.run_steps(4);
    harness.get_by_label("OK");
    harness.get_by_label("Cancel");
    capture(&mut harness, "popconfirm", "regional-en-us");
    harness.state_mut().0 = AntLocale::ZhCn;
    harness.state_mut().1 = true;
    harness.run_steps(4);
    harness.get_by_label("OK");
    harness.get_by_label("No");
    capture(&mut harness, "popconfirm", "regional-explicit");
    harness.get_by_label("No").click();
    harness.run_steps(4);
    assert!(!harness.state().2);
    assert!(!Popup::is_any_open(&harness.ctx));
    harness.get_by_label("Delete item").click();
    harness.run_steps(4);
    harness.get_by_label("OK").click();
    harness.run_steps(4);
    assert!(harness.state().2);
    assert!(!Popup::is_any_open(&harness.ctx));
}

/// Paint the same white canvas used by the browser. Example: the edge is opaque white.
fn canvas(ui: &mut Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
    ui.add_space(16.0);
}

/// Apply the test language at widget render time. Example: a child can override ZhCn with EnUs.
fn language<R>(ui: &mut Ui, locale: AntLocale, content: impl FnOnce(&mut Ui) -> R) -> R {
    ConfigProvider::new(Theme::LIGHT)
        .show_regional(
            ui,
            RegionalSettings {
                locale: Some(locale),
                ..Default::default()
            },
            content,
        )
        .inner
}

/// Use the system font fallback so Chinese text is visible in real GPU screenshots.
fn configure_fonts(ctx: &egui::Context) {
    ctx.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
}

/// Render the current frame. Example: capture modal regional-zh-cn as a separate PNG.
fn capture<State>(harness: &mut Harness<'_, State>, slug: &str, state: &str) -> image::RgbaImage {
    let image = harness.render().expect("render regional state");
    if let Some(root) = std::env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join(slug);
        std::fs::create_dir_all(&folder).expect("create component capture directory");
        image
            .save(folder.join(format!("{state}.png")))
            .expect("write regional capture");
    }
    image
}

/// Confirm can await a host response while its modal remains mounted. Example: double-clicking OK starts one save.
#[test]
fn modal_waits_for_host_and_supports_disabled_footer_actions() {
    use egui_antd::Button;
    let mut harness = Harness::builder().with_size([820.0, 440.0]).build_ui_state(
        |ui, state: &mut (bool, usize, bool)| {
            canvas(ui);
            if ui.add(Button::primary("Open Modal")).clicked() {
                state.0 = true;
            }
            if let Some(result) = modal_with(
                ui.ctx(),
                Id::unique("async dialog"),
                &mut state.0,
                "Title",
                DialogOptions {
                    modal_motion: false,
                    modal_top: Some(20.0),
                    close_label: Some("Custom Close Button"),
                    defer_confirm_close: true,
                    ok_disabled: state.2,
                    cancel_disabled: state.2,
                    footer: Some(DialogFooter {
                        confirm_loading: state.1 > 0,
                        ..Default::default()
                    }),
                    ..Default::default()
                },
                |ui| {
                    typography(
                        ui,
                        TextKind::Body,
                        if state.1 > 0 {
                            "The modal will be closed after two seconds"
                        } else {
                            "Content of the modal"
                        },
                    );
                },
                None,
            ) && result.action == Some(DialogAction::Confirm)
            {
                state.1 += 1;
            }
        },
        (false, 0, false),
    );
    harness.get_by_label("Open Modal").click();
    harness.run_steps(4);
    harness.get_by_label("OK").click();
    harness.run_steps(3);
    assert!(harness.state().0);
    assert_eq!(harness.state().1, 1);
    harness.get_by_label("OK").click();
    harness.run_steps(3);
    assert_eq!(harness.state().1, 1);
    capture(&mut harness, "modal", "async-pending");
    harness.state_mut().0 = false;
    harness.run_steps(3);
    assert!(harness.query_by_label("OK").is_none());
    *harness.state_mut() = (true, 0, true);
    harness.run_steps(3);
    for label in ["OK", "Cancel"] {
        harness.get_by_label(label).click();
        harness.run_steps(3);
        assert!(harness.state().0);
    }
    capture(&mut harness, "modal", "footer-disabled");
    let modal = egui::AreaState::load(&harness.ctx, Id::unique("async dialog")).unwrap();
    assert_eq!(modal.rect().top(), 20.0);
    capture(&mut harness, "modal", "explicit-top");
    harness.get_by_label("Custom Close Button").click();
    harness.run_steps(3);
    assert!(!harness.state().0);
}

/// Resize an open modal across Ant breakpoints. Example: at 800 points its 70% width becomes 560.
#[test]
fn modal_switches_responsive_width_and_leaves_viewport_margins() {
    use egui_antd::{GridBreakpoint as B, ModalWidth as W};
    let id = Id::unique("responsive sizing");
    let mut harness = Harness::builder().with_size([820., 440.]).build_ui_state(
        |ui, responsive: &mut bool| {
            canvas(ui);
            let widths = [
                (B::Xs, W::Fraction(0.9)),
                (B::Sm, W::Fraction(0.8)),
                (B::Md, W::Fraction(0.7)),
                (B::Lg, W::Fraction(0.6)),
                (B::Xl, W::Fraction(0.5)),
                (B::Xxl, W::Fraction(0.4)),
            ];
            modal_with(
                ui.ctx(),
                id,
                &mut true,
                "Modal width",
                DialogOptions {
                    centered: true,
                    modal_motion: false,
                    size: 1000.,
                    responsive_width: if *responsive { &widths } else { &[] },
                    footer: Some(DialogFooter::default()),
                    ..Default::default()
                },
                |ui| {
                    typography(ui, TextKind::Body, "some contents...");
                },
                None,
            );
        },
        true,
    );
    for (viewport, expected, responsive) in [
        (400., 360., true),
        (640., 512., true),
        (800., 560., true),
        (1000., 600., true),
        (1280., 640., true),
        (1600., 640., true),
        (400., 384., false),
        (800., 768., false),
        (1280., 1000., false),
    ] {
        harness.set_size(egui::vec2(viewport, 440.));
        *harness.state_mut() = responsive;
        harness.run_steps(5);
        let rect = egui::AreaState::load(&harness.ctx, id).unwrap().rect();
        assert!(
            (rect.width() - expected).abs() <= 1.,
            "{viewport} => {rect:?}"
        );
        if (viewport == 800. && responsive) || (viewport == 1280. && !responsive) {
            capture(
                &mut harness,
                "modal",
                if responsive {
                    "width-responsive"
                } else {
                    "width-fixed"
                },
            );
        }
    }
}

/// Click each dismissal route and verify that the host can reload the skeleton in an open modal.
/// Example: Reload hides the footer until the next response arrives.
#[test]
fn modal_basic_actions_and_reloading_body() {
    use egui_antd::{Button, modal_loading};
    #[derive(Default)]
    struct State {
        /// Whether the user opened the modal.
        open: bool,
        /// Whether to demonstrate the Reload footer.
        reload_demo: bool,
        /// Whether the host is awaiting the next response.
        loading: bool,
        /// Most recent footer or header action.
        last_action: Option<DialogAction>,
    }
    let mut harness = Harness::builder().with_size([820.0, 440.0]).build_ui_state(
        |ui, state: &mut State| {
            canvas(ui);
            if ui.add(Button::primary("Open Modal")).clicked() {
                state.open = true;
                state.loading = state.reload_demo;
            }
            let options = DialogOptions {
                modal_motion: false,
                close_label: Some(if state.reload_demo {
                    "Close"
                } else {
                    "Custom Close Button"
                }),
                defer_confirm_close: state.reload_demo,
                footer: Some(if state.reload_demo {
                    DialogFooter {
                        ok_label: "Reload",
                        cancel_label: None,
                        confirm_loading: false,
                    }
                } else {
                    DialogFooter::default()
                }),
                ..Default::default()
            };
            if let Some(result) = modal_loading(
                ui.ctx(),
                Id::unique("loading fixture"),
                &mut state.open,
                if state.reload_demo {
                    "Loading Modal"
                } else {
                    "Basic Modal"
                },
                options,
                state.loading,
                |ui| {
                    for _ in 0..3 {
                        typography(ui, TextKind::Body, "Some contents...");
                    }
                },
            ) && let Some(action) = result.action
            {
                state.last_action = Some(action);
                state.loading = state.reload_demo && action == DialogAction::Confirm;
            }
        },
        State::default(),
    );
    for (label, action) in [
        ("Custom Close Button", DialogAction::Dismiss),
        ("Cancel", DialogAction::Cancel),
        ("OK", DialogAction::Confirm),
    ] {
        harness.get_by_label("Open Modal").click();
        harness.run_steps(3);
        harness.get_by_label("Basic Modal");
        if action == DialogAction::Dismiss {
            capture(&mut harness, "modal", "basic-open");
        }
        harness.get_by_label(label).click();
        harness.run_steps(3);
        assert!(!harness.state().open);
        assert_eq!(harness.state().last_action, Some(action));
    }
    harness.state_mut().reload_demo = true;
    harness.get_by_label("Open Modal").click();
    harness.run_steps(3);
    for cycle in 0..2 {
        harness.get_by_label("Loading Modal");
        assert!(harness.query_by_label("Reload").is_none());
        let loading = capture(&mut harness, "modal", "loading-body");
        harness.state_mut().loading = false;
        harness.run_steps(3);
        assert_ne!(loading, capture(&mut harness, "modal", "loading-ready"));
        if cycle == 0 {
            harness.get_by_label("Reload").click();
            harness.run_steps(3);
            assert!(harness.state().open && harness.state().loading);
        }
    }
    harness.get_by_label("Close").click();
    harness.run_steps(3);
    assert!(!harness.state().open);
}

/// Compare four colored notices and four decision flows with the Ant 6.7.2 demo.
/// Example: a disabled destructive OK cannot close the modal, and Cancel still works.
#[test]
fn modal_status_dialogs_match_actions_and_geometry() {
    use egui_antd::{ConfirmOptions, Status, modal_confirm};
    struct State {
        /// Which browser scenario to present.
        mode: usize,
        /// Host-controlled visibility.
        open: bool,
        /// Number of async submissions.
        submitted: usize,
        /// Host-controlled countdown content.
        seconds: usize,
    }
    let labels = [
        "static-info",
        "static-success",
        "static-error",
        "static-warning",
        "confirm-confirm",
        "confirm-delete",
        "confirm-disabled",
        "confirm-pending",
        "manual-updated",
    ];
    let mut harness = Harness::builder().with_size([820.0, 440.0]).build_ui_state(
        |ui, s: &mut State| {
            canvas(ui);
            let (title, body, mut options) = match s.mode {
                0 => (
                    "This is a notification message",
                    "some messages...some messages...",
                    ConfirmOptions::notice(Status::Info),
                ),
                1 => (
                    "",
                    "some messages...some messages...",
                    ConfirmOptions::notice(Status::Success),
                ),
                2 => (
                    "This is an error message",
                    "some messages...some messages...",
                    ConfirmOptions::notice(Status::Error),
                ),
                3 => (
                    "This is a warning message",
                    "some messages...some messages...",
                    ConfirmOptions::notice(Status::Warning),
                ),
                5 | 6 => (
                    "Are you sure delete this task?",
                    "Some descriptions",
                    ConfirmOptions::confirm(),
                ),
                7 => (
                    "Do you want to delete these items?",
                    "When clicked the OK button, this dialog will be closed after 1 second",
                    ConfirmOptions::confirm(),
                ),
                8 => (
                    "This is a notification message",
                    "",
                    ConfirmOptions::notice(Status::Success),
                ),
                _ => (
                    "Do you want to delete these items?",
                    "Some descriptions",
                    ConfirmOptions::confirm(),
                ),
            };
            options.dialog.modal_motion = false;
            if matches!(s.mode, 5 | 6) {
                options.danger = true;
                options.dialog.ok_disabled = s.mode == 6;
                options.dialog.footer = Some(DialogFooter {
                    ok_label: "Yes",
                    cancel_label: Some("No"),
                    confirm_loading: false,
                });
            }
            if s.mode == 7 {
                options.dialog.defer_confirm_close = true;
                options.dialog.footer.as_mut().unwrap().confirm_loading = s.submitted > 0;
            }
            let result = modal_confirm(
                ui.ctx(),
                Id::unique("confirm geometry"),
                &mut s.open,
                title,
                options,
                |ui| {
                    if s.mode == 8 {
                        typography(
                            ui,
                            TextKind::Body,
                            format!("This modal will be destroyed after {} second.", s.seconds),
                        );
                    } else if s.mode == 0 {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        ui.add_space(14.0);
                        typography(ui, TextKind::Body, body);
                        ui.add_space(14.0);
                        typography(ui, TextKind::Body, body);
                        ui.add_space(14.0);
                    } else {
                        typography(ui, TextKind::Body, body);
                    }
                },
            );
            if result.is_some_and(|r| r.action == Some(DialogAction::Confirm)) {
                s.submitted += 1;
            }
        },
        State {
            mode: 0,
            open: true,
            submitted: 0,
            seconds: 5,
        },
    );
    for (mode, label) in labels.iter().enumerate() {
        harness.state_mut().mode = mode;
        harness.state_mut().open = true;
        harness.state_mut().submitted = 0;
        harness.run_steps(4);
        let panel = egui::AreaState::load(&harness.ctx, Id::unique("confirm geometry"))
            .unwrap()
            .rect();
        assert_eq!(panel.width(), 416.0);
        assert_eq!(panel.top(), 100.0);
        assert!(harness.query_by_label("Close").is_none());
        if mode == 7 {
            harness.get_by_label("OK").click();
            harness.run_steps(3);
            harness.get_by_label("OK").click();
            harness.run_steps(3);
            assert_eq!(harness.state().submitted, 1);
        }
        if mode == 8 {
            harness.get_by_label("This modal will be destroyed after 5 second.");
            harness.state_mut().seconds = 4;
            harness.run_steps(3);
            harness.get_by_label("This modal will be destroyed after 4 second.");
        }
        let ok = if matches!(mode, 5 | 6) { "Yes" } else { "OK" };
        let button = harness.get_by_label(ok).rect();
        // Measured from the same viewport in the official Chrome demos.
        let expected_height = match mode {
            0 => 202.0,
            1 => 106.0,
            7 => 160.0,
            _ => 138.0,
        };
        assert_eq!(panel.height(), expected_height, "{label} panel");
        assert_eq!(button.bottom(), panel.bottom() - 20.0, "{label} footer");
        capture(&mut harness, "modal", label);
        if mode == 6 {
            harness.get_by_label("Yes").click();
            harness.run_steps(3);
            assert!(harness.state().open);
        }
        if matches!(mode, 7 | 8) {
            harness.state_mut().open = false;
        } else {
            let action = match mode {
                4 => "Cancel",
                5 | 6 => "No",
                _ => "OK",
            };
            harness.get_by_label(action).click();
        }
        harness.run_steps(3);
        assert!(!harness.state().open);
    }
}

/// Compare a pending array footer, injected actions, and localized defaults across both modal kinds.
#[test]
fn modal_custom_footers_and_locale_dispatch_actions() {
    use egui_antd::{Button, ConfirmOptions, modal_confirm, modal_confirm_with_footer, modal_with};
    /// Frame state for one independently opened example.
    #[derive(Default)]
    struct State {
        /// Official example variant, e.g. 0 selects footer.
        mode: usize,
        /// Host owns the open flag so it can finish an asynchronous submission.
        open: bool,
        /// Number of pending submit callbacks.
        submitted: usize,
        /// Which built-in dismissal was reported before unmounting.
        action: Option<DialogAction>,
    }
    let mut h = Harness::builder()
        .with_size([820.0, 500.0])
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, s: &mut State| {
                canvas(ui);
                let mode = s.mode;
                let title = if mode == 2 || mode == 4 {
                    "Confirm"
                } else if mode == 3 {
                    "Modal"
                } else {
                    "Title"
                };
                if ui.add(Button::primary("Open")).clicked() {
                    s.open = true;
                }
                let mut dialog = DialogOptions {
                    modal_motion: false,
                    defer_confirm_close: mode == 0,
                    ..Default::default()
                };
                let id = Id::unique(("official modal custom", mode));
                let body = |ui: &mut Ui| {
                    let count = match mode {
                        0 | 1 => 5,
                        3 => 3,
                        _ => 1,
                    };
                    for _ in 0..count {
                        typography(
                            ui,
                            TextKind::Body,
                            if mode < 2 {
                                "Some contents..."
                            } else {
                                "Bla bla ..."
                            },
                        );
                    }
                };
                let pending = s.submitted > 0;
                let mut footer = |ui: &mut Ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if mode == 0 {
                            if ui
                                .add(Button::primary("Search on Google").loading(pending))
                                .clicked()
                            {
                                ui.ctx()
                                    .open_url(egui::OpenUrl::new_tab("https://google.com"));
                                return Some(DialogAction::Confirm);
                            }
                            if ui.add(Button::primary("Submit").loading(pending)).clicked() {
                                return Some(DialogAction::Confirm);
                            }
                            if ui.add(Button::new("Return")).clicked() {
                                return Some(DialogAction::Cancel);
                            }
                        } else {
                            let ok = ui.add(Button::primary("OK")).clicked();
                            let cancel = ui.add(Button::new("Cancel")).clicked();
                            ui.add(Button::new("Custom Button"));
                            if ok {
                                return Some(DialogAction::Confirm);
                            }
                            if cancel {
                                return Some(DialogAction::Cancel);
                            }
                        }
                        None
                    })
                    .inner
                };
                let result = match mode {
                    0 | 1 => modal_with(
                        ui.ctx(),
                        id,
                        &mut s.open,
                        title,
                        dialog,
                        body,
                        Some(&mut footer),
                    ),
                    2 => {
                        let mut options = ConfirmOptions::confirm();
                        options.dialog.modal_motion = false;
                        modal_confirm_with_footer(
                            ui.ctx(),
                            id,
                            &mut s.open,
                            title,
                            options,
                            body,
                            footer,
                        )
                    }
                    _ => {
                        dialog.footer = Some(DialogFooter {
                            ok_label: "确认",
                            cancel_label: Some("取消"),
                            confirm_loading: false,
                        });
                        if mode == 3 {
                            modal_with(ui.ctx(), id, &mut s.open, title, dialog, body, None)
                        } else {
                            let mut options = ConfirmOptions::confirm();
                            options.dialog.modal_motion = false;
                            options.dialog.footer = dialog.footer;
                            modal_confirm(ui.ctx(), id, &mut s.open, title, options, body)
                        }
                    }
                };
                if let Some(action) = result.and_then(|r| r.action) {
                    s.action = Some(action);
                    if s.mode == 0 && action == DialogAction::Confirm {
                        s.submitted += 1;
                    }
                }
            },
            State::default(),
        );
    for (mode, name) in [
        "footer-pending",
        "footer-render-basic",
        "footer-render-confirm",
        "locale-basic",
        "locale-confirm",
    ]
    .iter()
    .enumerate()
    {
        h.state_mut().mode = mode;
        h.run_steps(3);
        h.get_by_label("Open").click();
        h.run_steps(4);
        match mode {
            0 => {
                h.get_by_label("Return").click();
                h.run_steps(3);
                assert!(!h.state().open);
                h.get_by_label("Open").click();
                h.run_steps(3);
                h.get_by_label("Submit").click();
                h.run_steps(3);
                h.get_by_label("Search on Google").click();
                h.run_steps(3);
                assert_eq!(h.state().submitted, 1);
                assert!(h.state().open);
            }
            1 | 2 => {
                h.get_by_label("Custom Button").click();
                h.run_steps(3);
                assert!(h.state().open);
                assert!(
                    h.get_by_label("Cancel").rect().left()
                        > h.get_by_label("Custom Button").rect().left()
                );
            }
            _ => {
                h.get_by_label("确认");
                h.get_by_label("取消");
            }
        }
        capture(&mut h, "modal", name);
        if mode == 0 {
            h.state_mut().open = false;
            h.run_steps(3);
            h.state_mut().submitted = 0;
            h.get_by_label("Open").click();
            h.run_steps(3);
            h.get_by_label("Search on Google").click();
            h.step();
            assert!(h.output().platform_output.commands.iter().any(|command|
                matches!(command, egui::OutputCommand::OpenUrl(link) if link.new_tab && link.url=="https://google.com")));
            assert_eq!(h.state().submitted, 1);
            h.state_mut().open = false;
        } else {
            let (label, expected) = match mode {
                1 => ("Cancel", DialogAction::Cancel),
                2 => ("OK", DialogAction::Confirm),
                3 => ("取消", DialogAction::Cancel),
                _ => ("确认", DialogAction::Confirm),
            };
            h.get_by_label(label).click();
            h.run_steps(3);
            assert_eq!(h.state().action, Some(expected));
        }
        h.run_steps(3);
        assert!(!h.state().open);
    }
}

/// Dragging the title changes position and clamps at the viewport edge; dragging the body leaves it in place.
#[test]
fn modal_drag_handle_stays_inside_viewport() {
    let id = Id::unique("official draggable");
    let mut h = Harness::builder().with_size([820.0, 500.0]).build_ui_state(|ui, open| {
        canvas(ui);
        modal_with(ui.ctx(), id, open, "Draggable Modal", DialogOptions {
            draggable_title: true, modal_motion: false, footer: Some(DialogFooter::default()), ..Default::default()
        }, |ui| {
            typography(ui, TextKind::Body, "Just don't learn physics at school and your life will be full of magic and miracles.");
            ui.add_space(22.0);
            typography(ui, TextKind::Body, "Day before yesterday I saw a rabbit, and yesterday a deer, and today, you.");
        }, None);
    }, true);
    h.run_steps(4);
    let panel = |h: &Harness<'_, bool>| egui::AreaState::load(&h.ctx, id).unwrap().rect();
    let drag = |h: &mut Harness<'_, bool>, from: egui::Pos2, to: egui::Pos2| {
        h.event(egui::Event::PointerMoved(from));
        h.run_steps(2);
        h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(2);
        for step in 1..=5 {
            let pos = from + (to - from) * (step as f32 / 5.0);
            h.event(egui::Event::PointerMoved(pos));
            h.run_steps(2);
        }
        h.event(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
        h.run_steps(3);
    };
    let initial = panel(&h);
    let body = h
        .get_by_label("Day before yesterday I saw a rabbit, and yesterday a deer, and today, you.")
        .rect()
        .center();
    drag(&mut h, body, body + egui::vec2(40.0, 20.0));
    assert_eq!(panel(&h), initial);
    let title = h.get_by_label("Draggable Modal").rect().center();
    drag(&mut h, title, title + egui::vec2(80.0, 40.0));
    assert!((panel(&h).min - initial.min - egui::vec2(80.0, 40.0)).length() <= 1.0);
    capture(&mut h, "modal", "drag-title");
    let title = h.get_by_label("Draggable Modal").rect().center();
    drag(&mut h, title, egui::pos2(818.0, 498.0));
    assert_eq!(panel(&h).right_bottom(), egui::pos2(820.0, 500.0));
    capture(&mut h, "modal", "drag-bounds");
    h.get_by_label("Cancel").click();
    h.run_steps(3);
    assert!(!*h.state());
}

#[path = "../gallery/demos/modal_context.rs"]
mod modal_context;

/// The host's context crosses the overlay boundary and destroy-all removes three scheduled confirmations.
#[test]
fn modal_host_controls_scoped_context_and_timed_stack() {
    let mut h = Harness::builder()
        .with_size([820.0, 500.0])
        .with_step_dt(1.0 / 60.0)
        .build_ui(|ui| {
            canvas(ui);
            modal_context::show(ui, Id::unique("modal-host-examples"));
        });
    for (label, action) in [
        ("Confirm", "Cancel"),
        ("Confirm", "OK"),
        ("Warning", "OK"),
        ("Info", "OK"),
        ("Error", "OK"),
    ] {
        h.run_steps(30);
        h.get_by_label(label).click();
        h.run_steps(24);
        h.get_by_label("Reachable: Light!");
        h.get_by_label("Unreachable: null!");
        capture(&mut h, "modal", &format!("hooks-{}", label.to_lowercase()));
        h.get_by_label(action).click();
        h.run_steps(30);
        assert!(h.query_by_label("Use Hook!").is_none());
        if label == "Confirm" {
            h.get_by_label(&format!("Confirmed: {}", action == "OK"));
        }
    }
    for _ in 0..2 {
        h.get_by_label("Open three confirmations").click();
        h.run_steps(20);
        assert_eq!(h.query_all_by_label("Click to destroy all").count(), 1);
        h.run_steps(70);
        // Accessibility only exposes the top modal on some platforms. Sample all three distinct layers instead.
        let ctx = &h.ctx;
        for i in 0..3 {
            assert!(
                egui::AreaState::load(ctx, Id::unique("modal-host-examples").with(i)).is_some()
            );
        }
        capture(&mut h, "modal", "stack-three");
        h.query_all_by_label("Click to destroy all")
            .last()
            .unwrap()
            .click();
        h.run_steps(35);
        assert!(h.query_by_label("Click to destroy all").is_none());
        capture(&mut h, "modal", "stack-destroyed");
    }
}

/// Compare the official centered gradient and section-styled modal; submit opens a second modal.
#[test]
fn modal_semantic_surfaces_support_sections_and_gradient() {
    use egui_antd::{Button, ModalStyle, modal_with};
    /// Render the official modal body in both variants for the section comparison.
    fn body(ui: &mut Ui) {
        for line in [
            "Following the Ant Design specification, we developed a React UI library antd that contains a set of high quality components and demos for building rich, interactive user interfaces.",
            "🌈 Enterprise-class UI designed for web applications.",
            "📦 A set of high-quality React components out of the box.",
            "🛡 Written in TypeScript with predictable static types.",
            "⚙️ Whole package of design resources and development tools.",
            "🌍 Internationalization support for dozens of languages.",
            "🎨 Powerful theme customization in every detail.",
        ] {
            typography(ui, TextKind::Body, line);
        }
    }
    let mut h = Harness::builder()
        .with_size([820.0, 500.0])
        .with_context_setup(configure_fonts)
        .build_ui_state(
            |ui, open: &mut [bool; 2]| {
                canvas(ui);
                ui.horizontal(|ui| {
                    if ui.add(Button::new("Open Style Modal")).clicked() {
                        open[0] = true;
                    }
                    if ui.add(Button::primary("Open Function Modal")).clicked() {
                        open[1] = true;
                    }
                });
                let sections = ModalStyle {
                    padding: Some(egui::Margin::ZERO),
                    radius: Some(14.into()),
                    border: Some(egui::Stroke::new(1.0, Color32::from_gray(204))),
                    header_padding: Some(egui::Margin::same(16)),
                    body_padding: Some(egui::Margin::same(16)),
                    footer_padding: Some(egui::Margin::symmetric(10, 16)),
                    footer_fill: Some(Color32::from_gray(250)),
                    ..Default::default()
                };
                let mut submit = false;
                modal_with(
                    ui.ctx(),
                    Id::unique("styled function modal"),
                    &mut open[1],
                    "Custom Function Modal",
                    DialogOptions {
                        modal_style: sections,
                        modal_motion: false,
                        centered: true,
                        mask_blur: true,
                        ..Default::default()
                    },
                    body,
                    Some(&mut |ui| {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let submit_button =
                                Button::primary("Submit").style(egui_antd::ButtonStyle {
                                    fill: Some(Color32::from_gray(23)),
                                    ..Default::default()
                                });
                            submit = ui.add(submit_button).clicked();
                            ui.add(Button::new("Cancel"))
                                .clicked()
                                .then_some(DialogAction::Cancel)
                        })
                        .inner
                    }),
                );
                if submit {
                    open[0] = true;
                }
                let gradient = ModalStyle {
                    padding: Some(egui::Margin::same(10)),
                    radius: Some(10.into()),
                    mask_gradient: Some([
                        Color32::from_rgba_unmultiplied(21, 21, 22, 51),
                        Color32::from_rgb(24, 24, 27),
                    ]),
                    ..Default::default()
                };
                modal_with(
                    ui.ctx(),
                    Id::unique("styled gradient modal"),
                    &mut open[0],
                    "Custom Style Modal",
                    DialogOptions {
                        modal_style: gradient,
                        modal_motion: false,
                        centered: true,
                        ..Default::default()
                    },
                    body,
                    None,
                );
            },
            [false; 2],
        );
    h.get_by_label("Open Style Modal").click();
    h.run_steps(10);
    let img = capture(&mut h, "modal", "style-object");
    assert!(img.get_pixel(4, 4)[0] > img.get_pixel(4, 490)[0] + 120);
    h.get_by_label("Close").click();
    h.run_steps(6);
    h.get_by_label("Open Function Modal").click();
    h.run_steps(18);
    let img = capture(&mut h, "modal", "style-function");
    let rect = egui::AreaState::load(&h.ctx, Id::unique("styled function modal"))
        .unwrap()
        .rect();
    let button = h.get_by_label("Submit").rect();
    assert_eq!(
        img.get_pixel((rect.left() + 24.0) as u32, button.center().y as u32)[0],
        250
    );
    assert!((rect.right() - button.right() - 11.0).abs() < 1.0);
    h.get_by_label("Submit").click();
    h.run_steps(8);
    assert_eq!(h.state(), &[true, true]);
}

/// Compare three confirmation backdrops and check that confirming is required after clicking outside.
#[test]
fn modal_confirm_mask_modes_match_pixels_and_dismissal() {
    use egui_antd::{Button, ConfirmOptions, modal_confirm};
    let mut h = Harness::builder()
        .with_step_dt(1.0 / 60.0)
        .with_size([820.0, 500.0])
        .build_ui_state(
            |ui, state: &mut (bool, usize)| {
                canvas(ui);
                let r = ui.ctx().content_rect();
                ui.painter().rect_filled(
                    egui::Rect::from_min_max(r.min, egui::pos2(32.0, r.bottom())),
                    0,
                    Color32::BLACK,
                );
                ui.horizontal(|ui| {
                    for (i, label) in ["blur", "Dimmed mask", "No mask"].into_iter().enumerate() {
                        if ui.add(Button::new(label)).clicked() {
                            *state = (true, i);
                        }
                    }
                });
                let mut options = ConfirmOptions::confirm();
                options.dialog.mask = state.1 != 2;
                options.dialog.mask_blur = state.1 == 0;
                modal_confirm(
                    ui.ctx(),
                    Id::unique("mask modes"),
                    &mut state.0,
                    "Title",
                    options,
                    |ui| typography(ui, TextKind::Body, "Some contents..."),
                );
            },
            (false, 0),
        );
    for (i, (label, slug)) in [
        ("blur", "mask-blur-confirm"),
        ("Dimmed mask", "mask-dim-confirm"),
        ("No mask", "mask-none-confirm"),
    ]
    .into_iter()
    .enumerate()
    {
        h.get_by_label(label).click();
        h.run_steps(40);
        let image = capture(&mut h, "modal", slug);
        let left = image.get_pixel(31, 450)[0];
        let right = image.get_pixel(32, 450)[0];
        match i {
            0 => assert!(left.abs_diff(right) < 35),
            1 => assert!((131..150).contains(&right) && left < 3),
            _ => assert!(right >= 253 && left < 3),
        }
        let pos = egui::pos2(60.0, 450.0);
        h.hover_at(pos);
        h.drag_at(pos);
        h.step();
        h.drop_at(pos);
        h.run_steps(12);
        assert!(h.state().0);
        h.get_by_label("Cancel").click();
        h.run_steps(35);
        assert!(!h.state().0);
    }
}
