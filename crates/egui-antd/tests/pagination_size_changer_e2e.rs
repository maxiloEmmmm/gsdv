use std::{cell::RefCell, env, fs, path::Path};

use egui::{Align, Color32, Id, Key, Modifiers, Role, Ui};
use egui_antd::{
    Button, ComponentDefaults, ComponentTokens, ConfigProvider, IconStyle, InputNumberFieldOptions,
    OfficialIcon, PaginationChangeInfo, PaginationOptions, PaginationSizeChanger, PaginationState,
    SelectOptions, SelectPresentation, Size, Theme, ThemeMetrics, input_number_field,
    pagination_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

/// Verify the Ant Design 6.7.2 breakpoint and custom InputNumber and jump button behavior.
/// Example: ArrowUp changes the size from 10 to 11, then the custom button commits page 7.
#[test]
fn pagination_responsive_and_replacement_controls() {
    let changes = RefCell::new(Vec::new());
    let size_changer = |ui: &mut Ui, current: usize, size: Size, enabled: bool| {
        let mut value = current as f64;
        input_number_field(
            ui,
            "Page Size",
            &mut value,
            1.0..=500.0,
            InputNumberFieldOptions {
                size: Some(size),
                width: 100.0,
                hide_label: true,
                ..Default::default()
            },
        );
        enabled.then_some(value as usize)
    };
    let jump = |ui: &mut Ui, size: Size, enabled: bool| {
        let icon = OfficialIcon::find("arrow-right", IconStyle::Outlined).expect("arrow icon");
        ui.add(
            Button::icon_only("Commit jump", icon)
                .size(size)
                .enabled(enabled),
        )
        .clicked()
    };
    let mut harness = Harness::builder()
        .with_size([575.0, 320.0])
        .with_theme(egui::Theme::Light)
        .with_context_setup(configure_reference_font)
        .with_render_cursor(false)
        .build_ui_state(
            |ui, state: &mut PaginationState| {
                paint_white(ui);
                let on_change = |page, size, info: Option<PaginationChangeInfo>| {
                    changes
                        .borrow_mut()
                        .push((page, size, info.map(|info| info.recommend_page)));
                };
                pagination_with(
                    ui,
                    Id::unique("responsive custom pager"),
                    500,
                    state,
                    PaginationOptions {
                        responsive: true,
                        show_size_changer: Some(true),
                        size_changer_render: Some(&size_changer),
                        quick_jump_render: Some(&jump),
                        on_change: Some(&on_change),
                        ..Default::default()
                    },
                );
                ui.add_space(20.0);
                pagination_with(
                    ui,
                    Id::unique("explicit size pager"),
                    40,
                    &mut PaginationState::default(),
                    PaginationOptions {
                        responsive: true,
                        size: Some(Size::Small),
                        ..Default::default()
                    },
                );
                ui.add_space(20.0);
                ConfigProvider::new(Theme::LIGHT).show_configured(
                    ui,
                    ThemeMetrics::current(ui),
                    ComponentTokens::default(),
                    ComponentDefaults {
                        size: Some(Size::Large),
                        ..Default::default()
                    },
                    |ui| {
                        pagination_with(
                            ui,
                            Id::unique("inherited size pager"),
                            40,
                            &mut PaginationState::default(),
                            PaginationOptions {
                                responsive: true,
                                ..Default::default()
                            },
                        );
                    },
                );
            },
            PaginationState {
                current: 3,
                page_size: 10,
            },
        );
    harness.run_steps(4);
    assert_page_heights(&harness);
    assert!(harness.query_by_label("Page Size").is_none());
    assert!(harness.query_by_label("Jump to page").is_none());
    assert!(harness.query_by_label("Commit jump").is_none());
    capture(&mut harness, "92-responsive-custom-pagination");
    harness.set_size(egui::vec2(576.0, 320.0));
    harness.run_steps(4);
    assert!(harness.query_by_label("Page Size").is_none());
    harness.set_size(egui::vec2(577.0, 320.0));
    harness.run_steps(4);
    harness.get_by_label("Page Size");
    harness.set_size(egui::vec2(900.0, 320.0));
    harness.run_steps(4);
    assert_page_heights(&harness);
    assert!(
        harness
            .query_by_role_and_label(Role::ComboBox, "Page size")
            .is_none()
    );
    harness.get_by_label("Page Size").click();
    harness.run_steps(3);
    harness.key_press(Key::ArrowUp);
    harness.run_steps(4);
    assert_eq!(harness.state().page_size, 11);
    assert_eq!(*changes.borrow(), [(3, 11, Some(2))]);
    let input = harness.get_by_label("Jump to page");
    input.click();
    harness.run_steps(3);
    harness.event(egui::Event::Text("7".to_owned()));
    harness.run_steps(4);
    harness
        .get_all_by_role_and_label(Role::Button, "1")
        .nth(1)
        .unwrap()
        .click();
    harness.run_steps(4);
    assert_eq!(harness.state().current, 3);
    harness.get_by_label("Commit jump").click();
    harness.run_steps(4);
    assert_eq!(harness.state().current, 7);
    assert_eq!(changes.borrow().last().copied(), Some((7, 11, None)));
    capture(&mut harness, "94-wide-custom-pagination");
}

/// The responsive class has no style in 6.7.2, while explicit and inherited sizes use their tokens.
/// Example: at 575 points the three Previous controls are 32, 24 and 40 points high.
fn assert_page_heights(harness: &Harness<'_, PaginationState>) {
    let measured = harness
        .get_all_by_label("Previous page")
        .map(|node| node.rect().height())
        .collect::<Vec<_>>();
    assert_eq!(measured, [32.0, 24.0, 40.0]);
}

/// Use the same proportional font as Chrome's Ant Design page on macOS.
/// Example: page numbers use the system font at 14 points.
fn configure_reference_font(ctx: &egui::Context) {
    if cfg!(target_os = "macos")
        && let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf")
    {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        let font = egui::FontData::from_owned(bytes).tweak(egui::FontTweak {
            coords: egui::epaint::text::VariationCoords::new([(b"opsz", 17.0)]),
            ..Default::default()
        });
        fonts
            .font_data
            .insert(name.clone(), std::sync::Arc::new(font));
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, name);
        ctx.set_fonts(fonts);
    }
}

/// Verify strict thresholds, searchable defaults and keyboard selection with caller callbacks.
/// Example: selecting 20 records clamps page four to page three and recommends page two.
#[test]
fn pagination_reuses_configured_searchable_select() {
    let events = RefCell::new(Vec::new());
    let mut harness = Harness::builder()
        .with_size([760.0, 535.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, pages| {
                paint_white(ui);
                for (index, (state, total)) in
                    pages.iter_mut().zip([51, 20, 21, 500, 45, 8]).enumerate()
                {
                    let top = ui.cursor().top();
                    let configured = index == 4;
                    let on_size_changed =
                        |current, size| events.borrow_mut().push(("size", current, size, None));
                    let on_page_changed =
                        |current, size, info: Option<egui_antd::PaginationChangeInfo>| {
                            events.borrow_mut().push((
                                "page",
                                current,
                                size,
                                info.map(|info| info.recommend_page),
                            ));
                        };
                    let on_select_changed =
                        |size| events.borrow_mut().push(("select", 0, size, None));
                    let size_changer = match index {
                        4 => Some(PaginationSizeChanger {
                            label: "Records per page",
                            select: SelectOptions {
                                show_search: true,
                                presentation: SelectPresentation {
                                    not_found: "No page sizes match",
                                    popup_width: Some(160.0),
                                    ..Default::default()
                                },
                                ..Default::default()
                            },
                            on_change: Some(&on_select_changed),
                            ..Default::default()
                        }),
                        5 => Some(PaginationSizeChanger {
                            label: "Read-only page size filter",
                            select: SelectOptions {
                                show_search: false,
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                        _ => None,
                    };
                    pagination_with(
                        ui,
                        Id::unique(("size-changer-boundary", index)),
                        total,
                        state,
                        PaginationOptions {
                            total_boundary_show_size_changer: matches!(index, 1 | 2).then_some(20),
                            show_size_changer: (index == 3).then_some(false),
                            size_changer,
                            page_size_options: if configured { &[30, 10, 20] } else { &[] },
                            on_show_size_change: Some(&on_size_changed)
                                .filter(|_| configured)
                                .map(|callback| callback as &dyn Fn(usize, usize)),
                            on_change: if configured {
                                Some(&on_page_changed)
                            } else {
                                None
                            },
                            ..Default::default()
                        },
                    );
                    ui.add_space(58.0 - (ui.cursor().top() - top));
                }
            },
            [1, 1, 1, 1, 4, 1].map(|current| PaginationState {
                current,
                page_size: 10,
            }),
        );
    harness.run_steps(5);
    assert_eq!(
        harness
            .get_all_by_role_and_label(Role::ComboBox, "Page size")
            .count(),
        2
    );
    assert!(harness.query_by_value("Page size").is_none());
    assert!(harness.query_by_value("Records per page").is_none());
    capture(&mut harness, "85-size-changer-boundary");

    harness
        .get_all_by_role_and_label(Role::ComboBox, "Page size")
        .next()
        .unwrap()
        .click();
    harness.run_steps(4);
    assert!(harness.get_by_label("Search Page size").is_focused());
    harness.key_press(Key::Escape);
    harness.run_steps(4);
    harness.get_by_label("Read-only page size filter").click();
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Search Read-only page size filter")
            .is_none()
    );
    harness.key_press(Key::Escape);
    harness.run_steps(4);

    harness.get_by_label("Records per page").focus();
    harness.run_steps(2);
    harness.key_press(Key::ArrowDown);
    harness.run_steps(4);
    let rows = ["30 / page", "10 / page", "20 / page"].map(|label| {
        harness
            .get_by_role_and_label(Role::ListBoxOption, label)
            .rect()
    });
    assert!(rows[0].top() < rows[1].top() && rows[1].top() < rows[2].top());
    assert!((rows[0].width() + 8.0 - 160.0).abs() <= 1.0);
    harness
        .get_by_label("Search Records per page")
        .type_text("zz");
    harness.run_steps(4);
    harness.get_by_value("No page sizes match");
    capture(&mut harness, "87-size-changer-empty");
    harness.key_press_modifiers(Modifiers::COMMAND, Key::A);
    harness
        .get_by_label("Search Records per page")
        .type_text("20");
    harness.run_steps(4);
    assert!(
        harness
            .query_by_role_and_label(Role::ListBoxOption, "30 / page")
            .is_none()
    );
    harness.key_press(Key::Enter);
    harness.run_steps(4);
    assert_eq!(
        harness.state()[4],
        PaginationState {
            current: 3,
            page_size: 20
        }
    );
    assert_eq!(
        events.take(),
        [
            ("size", 4, 20, None),
            ("page", 3, 20, Some(2)),
            ("select", 0, 20, None),
        ]
    );
    assert!(harness.get_by_label("Records per page").is_focused());
    harness.remove_cursor();
    harness.run_steps(3);
    capture(&mut harness, "89-size-changer-selected");
}

/// Interact with a wrapped pager in a narrow container and suppress an explicitly disabled Select.
/// Example: after wrapping, 30 / page remains selectable on the second line.
#[test]
fn pagination_size_changer_remains_operable_when_pager_wraps() {
    let mut harness = Harness::builder()
        .with_size([680.0, 430.0])
        .with_theme(egui::Theme::Light)
        .build_ui_state(
            |ui, state| {
                paint_white(ui);
                ui.set_max_width(212.0);
                pagination_with(
                    ui,
                    Id::unique("narrow-size-changer"),
                    120,
                    state,
                    PaginationOptions {
                        align: Align::Max,
                        page_size_options: &[30, 50],
                        ..Default::default()
                    },
                );
                let mut disabled = *state;
                pagination_with(
                    ui,
                    Id::unique("disabled-size-changer"),
                    35,
                    &mut disabled,
                    PaginationOptions {
                        size_changer: Some(PaginationSizeChanger {
                            label: "Disabled page size",
                            select: SelectOptions {
                                enabled: false,
                                ..Default::default()
                            },
                            ..Default::default()
                        }),
                        ..Default::default()
                    },
                );
            },
            PaginationState {
                current: 8,
                page_size: 10,
            },
        );
    harness.run_steps(4);
    let selector = harness.get_by_label("Page size").rect();
    let previous = harness
        .get_all_by_label("Previous page")
        .next()
        .unwrap()
        .rect();
    assert!(selector.top() > previous.top());
    assert!(selector.right() <= 220.0);
    let disabled = harness.get_by_label("Disabled page size");
    assert!(disabled.accesskit_node().is_disabled());
    disabled.click();
    harness.run_steps(4);
    assert!(
        harness
            .query_by_label("Search Disabled page size")
            .is_none()
    );
    harness.get_by_label("Page size").click();
    harness.run_steps(5);
    let sizes = ["10 / page", "30 / page", "50 / page"].map(|label| {
        harness
            .get_by_role_and_label(Role::ListBoxOption, label)
            .rect()
    });
    assert!(sizes[0].top() < sizes[1].top() && sizes[1].top() < sizes[2].top());
    capture(&mut harness, "91-narrow-size-changer");
    harness
        .get_by_role_and_label(Role::ListBoxOption, "30 / page")
        .click();
    harness.run_steps(4);
    assert_eq!(
        *harness.state(),
        PaginationState {
            current: 4,
            page_size: 30
        }
    );
}

/// Paint the white Gallery surface. Example: 220 points use the same fill across both rows.
fn paint_white(ui: &Ui) {
    ui.painter()
        .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
}

/// Save WGPU output when capture is enabled. Example: 85-size-changer-boundary shows all thresholds.
fn capture<T>(harness: &mut Harness<'_, T>, name: &str) {
    let image = harness.render().expect("render pagination");
    if let Some(path) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let output = Path::new(&path).join("pagination");
        fs::create_dir_all(&output).expect("create pagination screenshot directory");
        image
            .save(output.join(format!("{name}.png")))
            .expect("save pagination screenshot");
    }
}
