use std::{env, fs, path::PathBuf};

use egui::{Align, Align2, Color32, Key, Rect, Stroke, Ui, Vec2, vec2};
use egui_antd::{
    Button, CustomIcon, IconStyle, OfficialIcon, SegmentedContent, SegmentedItem, SegmentedOptions,
    SegmentedPresentation, Size, ThemeMetrics, segmented, segmented_with,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};

const PERIODS: [&str; 5] = ["Daily", "Weekly", "Monthly", "Quarterly", "Yearly"];

/// Selections and rectangles in the official Segmented examples.
#[derive(Default)]
struct State {
    /// The selected option for each independently controlled group.
    selected: [usize; 3],
    /// Whether the expanded dynamic options are available.
    loaded: bool,
    /// Horizontal or vertical group rectangles.
    tracks: Vec<Rect>,
}

/// Resolve one of the Ant Design outlined icons used by the fixtures.
fn icon(name: &str) -> OfficialIcon {
    OfficialIcon::find(name, IconStyle::Outlined).expect("segmented icon")
}

/// Build options with a leading glyph. An empty label leaves just the glyph visible.
fn glyphs<'a, const N: usize>(items: [(&'a str, &str); N]) -> [SegmentedItem<'a>; N] {
    items.map(|(label, glyph)| SegmentedItem {
        label,
        icon: Some(icon(glyph)),
        ..Default::default()
    })
}

/// Render the Segmented examples with the Ant Design painter.
fn scene(demo: &'static str) -> Harness<'static, State> {
    let mut state = State::default();
    if demo == "shape" {
        state.selected[0] = 1;
    }
    let calendar = (demo == "with-icon").then(|| CustomIcon::from_svg(
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><rect x="3" y="4" width="18" height="18" rx="2"/><path d="M16 2v4M8 2v4M3 10h18"/></svg>"#,
        Color32::BLACK,
    ).expect("calendar svg"));
    let portrait = (demo == "custom").then(|| {
        CustomIcon::from_svg(include_str!("fixtures/segmented-user.svg"), Color32::BLACK)
            .expect("official Segmented portrait")
    });
    Harness::builder()
        .with_size([740.0, 320.0])
        .with_theme(egui::Theme::Light)
        .with_step_dt(0.025)
        .with_render_cursor(false)
        .build_ui_state(
            move |ui, state| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                ui.spacing_mut().item_spacing.y = 8.0;
                state.tracks.clear();
                match demo {
                    "dynamic" => {
                        let periods = if state.loaded {
                            &PERIODS[..]
                        } else {
                            &PERIODS[..3]
                        };
                        segmented(ui, periods, &mut state.selected[0]);
                        if ui
                            .add(Button::primary("Load more options").enabled(!state.loaded))
                            .clicked()
                        {
                            state.loaded = true;
                        }
                    }
                    "disabled" => {
                        let places = ["Map", "Transit", "Satellite"].map(SegmentedItem::new);
                        segmented_with(
                            ui,
                            &places,
                            &mut state.selected[0],
                            SegmentedOptions {
                                disabled: true,
                                ..Default::default()
                            },
                            SegmentedPresentation::default(),
                        );
                        let items = PERIODS.map(|label| SegmentedItem {
                            label,
                            disabled: matches!(label, "Weekly" | "Quarterly"),
                            ..Default::default()
                        });
                        segmented_with(
                            ui,
                            &items,
                            &mut state.selected[1],
                            SegmentedOptions::default(),
                            SegmentedPresentation::default(),
                        );
                    }
                    "size" => {
                        let items = PERIODS.map(SegmentedItem::new);
                        for (index, size) in [Size::Large, Size::Middle, Size::Small]
                            .into_iter()
                            .enumerate()
                        {
                            state.tracks.push(
                                segmented_with(
                                    ui,
                                    &items,
                                    &mut state.selected[index],
                                    SegmentedOptions {
                                        size: Some(size),
                                        ..Default::default()
                                    },
                                    SegmentedPresentation::default(),
                                )
                                .rect,
                            );
                        }
                    }
                    "shape" => {
                        segmented(ui, &["small", "medium", "large"], &mut state.selected[0]);
                        let size = [Size::Small, Size::Middle, Size::Large][state.selected[0]];
                        let items = glyphs([("", "sun"), ("", "moon")]);
                        state.tracks.push(
                            segmented_with(
                                ui,
                                &items,
                                &mut state.selected[1],
                                SegmentedOptions {
                                    size: Some(size),
                                    round: true,
                                    ..Default::default()
                                },
                                SegmentedPresentation::default(),
                            )
                            .rect,
                        );
                    }
                    "with-icon" => {
                        let items = glyphs([
                            ("List", "bars"),
                            ("Kanban", "appstore"),
                            ("Calendar", "calendar"),
                        ]);
                        let draw_calendar = |ui: &Ui, rect: Rect, ink| {
                            let font = ThemeMetrics::current(ui).font(Size::Middle);
                            let text = ui.painter().layout_no_wrap(
                                "Calendar".to_owned(),
                                font.clone(),
                                ink,
                            );
                            let left = rect.left() + 1.0;
                            let icon_rect = Rect::from_min_size(
                                egui::pos2(left, rect.center().y - 7.0),
                                vec2(14.0, 14.0),
                            );
                            calendar.as_ref().expect("calendar").paint(ui, icon_rect);
                            ui.painter().galley(
                                egui::pos2(left + 20.0, rect.center().y - text.size().y / 2.0),
                                text,
                                ink,
                            );
                        };
                        let content = |index| {
                            (index == 2).then_some(SegmentedContent {
                                size: vec2(78.0, 28.0),
                                paint: &draw_calendar,
                            })
                        };
                        segmented_with(
                            ui,
                            &items,
                            &mut state.selected[0],
                            SegmentedOptions::default(),
                            SegmentedPresentation {
                                content: Some(&content),
                                ..Default::default()
                            },
                        );
                    }
                    "icon-only" => {
                        segmented_with(
                            ui,
                            &glyphs([("", "bars"), ("", "appstore")]),
                            &mut state.selected[0],
                            SegmentedOptions::default(),
                            SegmentedPresentation::default(),
                        );
                    }
                    "with-name" => {
                        ui.push_id("group", |ui| {
                            segmented(ui, &PERIODS, &mut state.selected[0])
                        });
                    }
                    "style-class" => {
                        let items = glyphs([
                            ("Boost", "rocket"),
                            ("Stream", "thunderbolt"),
                            ("Cloud", "cloud"),
                        ]);
                        for (index, width) in [260.0, 100.0].into_iter().enumerate() {
                            let vertical = index == 1;
                            ui.add_space(if vertical { 8.0 } else { 0.0 });
                            ui.allocate_ui_with_layout(
                                vec2(width, 0.0),
                                egui::Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(width);
                                    state.tracks.push(
                                        segmented_with(
                                            ui,
                                            &items,
                                            &mut state.selected[index],
                                            SegmentedOptions {
                                                vertical,
                                                block: true,
                                                ..Default::default()
                                            },
                                            SegmentedPresentation {
                                                padding: Some(4.0),
                                                border: if vertical {
                                                    Stroke::new(
                                                        1.0,
                                                        Color32::from_rgb(119, 190, 240),
                                                    )
                                                } else {
                                                    Stroke::NONE
                                                },
                                                icon_color: vertical
                                                    .then_some(Color32::from_rgb(119, 190, 240)),
                                                align_start: vertical,
                                                ..Default::default()
                                            },
                                        )
                                        .rect,
                                    );
                                },
                            );
                        }
                    }
                    "custom" => rich_segments(ui, state, portrait.as_ref().expect("portrait")),
                    _ => unreachable!(),
                }
            },
            state,
        )
}

/// Render avatars and a stacked season caption inside selectable options.
fn rich_segments(ui: &mut Ui, state: &mut State, portrait: &CustomIcon) {
    let names = ["User 1", "User 2", "User 3"];
    let users = [
        SegmentedItem {
            label: names[0],
            tooltip: Some("hello user1"),
            ..Default::default()
        },
        SegmentedItem {
            label: names[1],
            tooltip: Some("hello user2"),
            ..Default::default()
        },
        SegmentedItem {
            label: names[2],
            tooltip: Some("hello user3"),
            ..Default::default()
        },
    ];
    let avatar = |ui: &Ui, rect: Rect, ink, index: usize| {
        let font = ThemeMetrics::current(ui).font(Size::Middle);
        let center = egui::pos2(rect.center().x, rect.top() + 20.0);
        let fill = [
            Color32::from_rgb(245, 198, 147),
            Color32::from_rgb(245, 106, 0),
            Color32::from_rgb(135, 208, 104),
        ][index];
        if index == 0 {
            portrait.paint(ui, Rect::from_center_size(center, vec2(32.0, 32.0)));
        } else if index == 1 {
            ui.painter().circle_filled(center, 16.0, fill);
            ui.painter().text(
                center,
                Align2::CENTER_CENTER,
                "K",
                font.clone(),
                Color32::WHITE,
            );
        } else {
            ui.painter().circle_filled(center, 16.0, fill);
            icon("user").paint(
                ui,
                Rect::from_center_size(center, vec2(16.0, 16.0)),
                egui_antd::IconColors {
                    primary: Color32::WHITE,
                    secondary: fill,
                },
            );
        }
        ui.painter().text(
            egui::pos2(rect.center().x, rect.bottom() - 4.0),
            Align2::CENTER_BOTTOM,
            names[index],
            font,
            ink,
        );
    };
    let user1 = |ui: &Ui, rect, color| avatar(ui, rect, color, 0);
    let user2 = |ui: &Ui, rect, color| avatar(ui, rect, color, 1);
    let user3 = |ui: &Ui, rect, color| avatar(ui, rect, color, 2);
    let user_paints: [&dyn Fn(&Ui, Rect, Color32); 3] = [&user1, &user2, &user3];
    let backgrounds = [
        Color32::from_rgb(250, 173, 20),
        Color32::from_rgb(235, 47, 150),
        Color32::from_rgb(47, 84, 235),
    ];
    let content = |index: usize| {
        Some(SegmentedContent {
            size: vec2(52.0, 62.0),
            paint: user_paints[index],
        })
    };
    state.tracks.push(
        segmented_with(
            ui,
            &users,
            &mut state.selected[0],
            SegmentedOptions::default(),
            SegmentedPresentation {
                content: Some(&content),
                tooltip_background: Some(&|index| Some(backgrounds[index])),
                ..Default::default()
            },
        )
        .rect,
    );

    let seasons = [
        "Spring\nJan-Mar",
        "Summer\nApr-Jun",
        "Autumn\nJul-Sept",
        "Winter\nOct-Dec",
    ];
    let items = seasons.map(SegmentedItem::new);
    let season = |ui: &Ui, rect: Rect, color, index: usize| {
        let font = ThemeMetrics::current(ui).font(Size::Middle);
        for (line, text) in seasons[index].lines().enumerate() {
            ui.painter().text(
                egui::pos2(rect.center().x, rect.top() + 13.0 + line as f32 * 23.0),
                Align2::CENTER_CENTER,
                text,
                font.clone(),
                color,
            );
        }
    };
    let spring = |ui: &Ui, rect, color| season(ui, rect, color, 0);
    let summer = |ui: &Ui, rect, color| season(ui, rect, color, 1);
    let autumn = |ui: &Ui, rect, color| season(ui, rect, color, 2);
    let winter = |ui: &Ui, rect, color| season(ui, rect, color, 3);
    let season_paints: [&dyn Fn(&Ui, Rect, Color32); 4] = [&spring, &summer, &autumn, &winter];
    let content = |index: usize| {
        Some(SegmentedContent {
            size: Vec2::new(61.0, 56.0),
            paint: season_paints[index],
        })
    };
    state.tracks.push(
        segmented_with(
            ui,
            &items,
            &mut state.selected[1],
            SegmentedOptions::default(),
            SegmentedPresentation {
                content: Some(&content),
                ..Default::default()
            },
        )
        .rect,
    );
}

/// Save the real rendered state for side-by-side review.
fn capture(ui: &mut Harness<'_, State>, name: &str) {
    let frame = ui.render().expect("render Segmented");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let file = PathBuf::from(root)
            .join("segmented")
            .join(format!("official-{name}.png"));
        fs::create_dir_all(file.parent().unwrap()).expect("create Segmented directory");
        let pending = file.with_extension("png.part");
        frame
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("save Segmented");
        fs::rename(pending, file).expect("publish Segmented");
    }
}

/// Verify appended options, disabled groups and keyboard selection in named scopes.
#[test]
fn segmented_official_dynamic_disabled_and_name() {
    let mut ui = scene("dynamic");
    ui.run_steps(4);
    assert!(ui.query_by_label("Yearly").is_none());
    capture(&mut ui, "dynamic");
    ui.get_by_label("Load more options").click();
    ui.run_steps(5);
    ui.get_by_label("Yearly").click();
    ui.run_steps(14);
    assert_eq!(ui.state().selected[0], 4);
    assert!(
        ui.get_by_label("Load more options")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut ui, "dynamic-loaded");

    let mut ui = scene("disabled");
    ui.run_steps(4);
    assert!(ui.get_by_label("Transit").accesskit_node().is_disabled());
    assert!(ui.get_by_label("Weekly").accesskit_node().is_disabled());
    ui.get_by_label("Daily").focus();
    ui.run_steps(4);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(14);
    assert_eq!(ui.state().selected, [0, 2, 0]);
    capture(&mut ui, "disabled");

    let mut ui = scene("with-name");
    ui.run_steps(4);
    ui.key_press(Key::Tab);
    ui.run_steps(4);
    ui.key_press(Key::ArrowRight);
    ui.run_steps(14);
    assert_eq!(ui.state().selected[0], 1);
    capture(&mut ui, "with-name");
}

/// Verify official sizes, round shapes, icon destinations and configurable visual parts.
#[test]
fn segmented_official_sizes_shape_and_icons() {
    let mut ui = scene("size");
    ui.run_steps(4);
    assert_eq!(
        ui.state()
            .tracks
            .iter()
            .map(|rect| rect.height())
            .collect::<Vec<_>>(),
        [40.0, 32.0, 24.0]
    );
    capture(&mut ui, "size");

    let mut ui = scene("shape");
    ui.run_steps(4);
    capture(&mut ui, "shape");
    ui.get_by_label("large").click();
    ui.run_steps(5);
    ui.get_by_label("moon").click();
    ui.run_steps(14);
    assert_eq!(ui.state().tracks[0].height(), 40.0);
    assert_eq!(&ui.state().selected[..2], &[2, 1]);
    capture(&mut ui, "shape-large");

    for (demo, item, selected) in [("with-icon", "Calendar", 2), ("icon-only", "appstore", 1)] {
        let mut ui = scene(demo);
        ui.run_steps(4);
        capture(&mut ui, demo);
        ui.get_by_label(item).click();
        ui.run_steps(14);
        assert_eq!(ui.state().selected[0], selected);
        capture(&mut ui, &format!("{demo}-selected"));
    }

    let mut ui = scene("style-class");
    ui.run_steps(4);
    assert_eq!(
        ui.state()
            .tracks
            .iter()
            .map(|rect| rect.width())
            .collect::<Vec<_>>(),
        [260.0, 100.0]
    );
    capture(&mut ui, "style-class");
}

/// Verify that rich labels take their explicit bounds and retain normal interaction.
#[test]
fn segmented_official_rich_labels_and_tooltip() {
    let mut ui = scene("custom");
    ui.run_steps(5);
    assert_eq!(ui.state().tracks[0].height(), 66.0);
    assert_eq!(ui.state().tracks[1].height(), 60.0);
    capture(&mut ui, "custom");
    ui.get_by_label("User 2").click();
    ui.run_steps(16);
    assert_eq!(ui.state().selected[0], 1);
    ui.get_by_label("User 2").hover();
    ui.run_steps(20);
    ui.get_by_label("hello user2");
    capture(&mut ui, "custom-tooltip");
}
