#![cfg(feature = "gallery")]

use egui_antd::gallery;

use std::{env, fs, path::PathBuf};

use chrono::{Datelike, Local, Timelike};
use egui::{Color32, Id, Ui};
use egui_antd::{
    CalendarMode, CalendarOptions, CalendarPresentation, ComponentDefaults, Date,
    DateMultipleOptions, DatePickerBehavior, DatePickerOptions, DateRangeBehavior, DateRangeOrder,
    DateRangePreset, DateRangePresetValue, DateTagCount, DateTimePickerOptions,
    DateTimeRangeBehavior, DateTimeRangeOptions, DateTimeRangePreset, DateTimeRangePresetValue,
    SelectMode, TextKind, Theme, Time, TimePickerBehavior, TimePickerOptions, calendar_with,
    date_picker_multiple, date_picker_with, date_range_picker, date_range_picker_with,
    date_time_picker, date_time_range_picker, date_time_range_picker_configured, select_with,
    time_picker_with, time_range_picker, typography,
};
use egui_kittest::{
    Harness,
    kittest::{NodeT, Queryable},
};
use image::RgbaImage;

/// Distinguish a provisional date, explicit confirmation, committed value and clearing.
#[test]
fn date_picker_callbacks_distinguish_draft_confirmation_and_clear() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let date = initial.succ_opt().unwrap();
    let mut harness = temporal_harness(
        |ui, (selected, events)| {
            let changes = std::cell::RefCell::new(Vec::new());
            date_picker_with(
                ui,
                Id::unique("date callback order"),
                "Choose date",
                initial,
                selected,
                DatePickerOptions {
                    field: egui_antd::TemporalFieldOptions {
                        prefix_text: Some("Event Period"),
                        suffix_text: Some("ab"),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DatePickerBehavior {
                    need_confirm: true,
                    allow_clear: true,
                    show_today: false,
                    on_calendar_change: Some(&|date| {
                        changes.borrow_mut().push(format!("draft {date}"))
                    }),
                    on_change: Some(&|date| changes.borrow_mut().push(format!("change {date:?}"))),
                    on_ok: Some(&|date| changes.borrow_mut().push(format!("ok {date}"))),
                    on_clear: Some(&|| changes.borrow_mut().push("clear".to_owned())),
                    ..Default::default()
                },
            );
            events.extend(changes.into_inner());
        },
        (None, Vec::<String>::new()),
    );
    click(&mut harness, "Choose date");
    assert!(harness.get_by_label("Choose date").rect().width() > 200.0);
    capture(&mut harness, "date-picker", "210-affix-text");
    click(&mut harness, "16");
    assert_eq!(harness.state().0, None);
    assert_eq!(harness.state().1, ["draft 2026-11-16"]);
    click(&mut harness, "Set date");
    assert_eq!(harness.state().0, Some(date));
    assert_eq!(
        harness.state().1,
        [
            "draft 2026-11-16",
            "ok 2026-11-16",
            "change Some(2026-11-16)"
        ]
    );
    click(&mut harness, "Clear date");
    assert_eq!(harness.state().0, None);
    assert_eq!(&harness.state().1[3..], ["change None", "clear"]);
}

/// Keep the menu and anchored date chooser open until the Calendar submits a date.
#[test]
fn date_picker_commits_from_nested_dropdown() {
    use egui_antd::{
        Button, DropdownItem, DropdownOptions, DropdownSelection, DropdownTrigger, date_picker_on,
        dropdown_on,
    };

    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (menu_open, panel_open, selected)| {
            let trigger = ui.add(Button::new("Choose through menu"));
            let changes = dropdown_on(
                ui,
                &trigger,
                &[DropdownItem::new("Today"), DropdownItem::new("Tomorrow")],
                DropdownOptions {
                    trigger: DropdownTrigger::Click,
                    ..Default::default()
                },
                Some(*menu_open),
                DropdownSelection::None,
                Some(&mut |ui, menu| {
                    menu(ui);
                    let anchor = ui.add(Button::new("Customize"));
                    let requested = std::cell::Cell::new(None);
                    if date_picker_on(
                        ui,
                        Id::unique("date chooser in menu"),
                        &anchor,
                        date,
                        selected,
                        DatePickerOptions::default(),
                        DatePickerBehavior {
                            open: Some(*panel_open),
                            on_open_change: Some(&|next| requested.set(Some(next))),
                            ..Default::default()
                        },
                    )
                    .changed()
                    {
                        *panel_open = false;
                        *menu_open = false;
                    } else if let Some(next) = requested.get() {
                        *panel_open = next;
                    }
                }),
            );
            if let Some(change) = changes.open_change {
                *menu_open = change.open;
                if !change.open {
                    *panel_open = false;
                }
            }
        },
        (false, false, None),
    );
    click(&mut harness, "Choose through menu");
    click(&mut harness, "Customize");
    assert!(harness.state().0 && harness.state().1);
    capture(&mut harness, "date-picker", "208-nested-dropdown");
    click(&mut harness, "15");
    assert_eq!(*harness.state(), (false, false, Some(date)));
    assert!(harness.query_by_label("Customize").is_none());
}

/// Choose both endpoints inside a Dropdown and close its two surfaces only after committing.
#[test]
fn date_range_commits_from_nested_dropdown() {
    use egui_antd::{
        Button, DropdownItem, DropdownOptions, DropdownSelection, DropdownTrigger,
        date_range_picker_on, dropdown_on,
    };

    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let december = Date::from_ymd_opt(2026, 12, 16).unwrap();
    let mut harness = temporal_harness(
        |ui, (menu_open, panel_open, selected)| {
            let trigger = ui.add(Button::new("Choose range through menu"));
            let changes = dropdown_on(
                ui,
                &trigger,
                &[DropdownItem::new("7 days"), DropdownItem::new("30 days")],
                DropdownOptions {
                    trigger: DropdownTrigger::Click,
                    ..Default::default()
                },
                Some(*menu_open),
                DropdownSelection::None,
                Some(&mut |ui, menu| {
                    menu(ui);
                    let anchor = ui.add(Button::new("Customize range"));
                    let requested = std::cell::Cell::new(None);
                    let response = date_range_picker_on(
                        ui,
                        Id::unique("range chooser in menu"),
                        &anchor,
                        date,
                        selected,
                        DatePickerOptions::default(),
                        DateRangeBehavior {
                            open: Some(*panel_open),
                            on_open_change: Some(&|next| requested.set(Some(next))),
                            ..Default::default()
                        },
                    );
                    if response.changed() {
                        *menu_open = false;
                        *panel_open = false;
                    } else if let Some(next) = requested.get() {
                        *panel_open = next;
                    }
                }),
            );
            if let Some(change) = changes.open_change {
                *menu_open = change.open;
                if !change.open {
                    *panel_open = false;
                }
            }
        },
        (false, false, [None; 2]),
    );
    click(&mut harness, "Choose range through menu");
    click(&mut harness, "Customize range");
    click(&mut harness, "14");
    assert_eq!(*harness.state(), (true, true, [None; 2]));
    capture(&mut harness, "date-picker", "212-nested-range-dropdown");
    click(&mut harness, "2026-12-16");
    assert_eq!(
        *harness.state(),
        (false, false, [date.with_day(14), Some(december)])
    );
    assert!(harness.query_by_label("Customize range").is_none());
}

/// Position date and date-range popups above or below their controls using the chosen alignment.
#[test]
fn date_picker_and_range_place_their_popups_at_each_corner() {
    use egui::RectAlign;
    use egui_antd::{Button, date_picker_on, date_range_picker_on};
    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (side, range)| {
            ui.set_max_width(940.0);
            ui.add_space(338.0);
            let origin = ui.cursor().min;
            ui.scope_builder(
                egui::UiBuilder::new().max_rect(egui::Rect::from_min_size(
                    origin + egui::vec2(630.0, 0.0),
                    egui::vec2(250.0, 32.0),
                )),
                |ui| {
                    let anchor = ui.add(Button::new("Placement anchor"));
                    let placement = [
                        RectAlign::TOP_START,
                        RectAlign::TOP_END,
                        RectAlign::BOTTOM_START,
                        RectAlign::BOTTOM_END,
                    ][*side];
                    if *range {
                        date_range_picker_on(
                            ui,
                            Id::unique("placement range"),
                            &anchor,
                            date,
                            &mut [None; 2],
                            DatePickerOptions::default(),
                            DateRangeBehavior {
                                placement,
                                open: Some(true),
                                ..Default::default()
                            },
                        );
                    } else {
                        date_picker_on(
                            ui,
                            Id::unique("placement date"),
                            &anchor,
                            date,
                            &mut None,
                            DatePickerOptions::default(),
                            DatePickerBehavior {
                                placement,
                                open: Some(true),
                                ..Default::default()
                            },
                        );
                    }
                },
            );
        },
        (0, false),
    );
    harness.set_size(egui::vec2(1240.0, 860.0));
    for range in [false, true] {
        for (side, name) in [
            "200-placement-top-start",
            "202-placement-top-end",
            "204-placement-bottom-start",
            "206-placement-bottom-end",
        ]
        .into_iter()
        .enumerate()
        {
            *harness.state_mut() = (side, range);
            harness.run_steps(4);
            let trigger = harness.get_by_label("Placement anchor").rect();
            let heading = harness.get_by_label("Nov 2026").rect();
            if side < 2 {
                assert!(heading.bottom() < trigger.top());
            } else {
                assert!(heading.top() > trigger.bottom());
            }
            if side % 2 == 0 {
                assert!(heading.left() > trigger.left());
            } else {
                assert!(heading.left() < trigger.left());
            }
            if !range {
                capture(&mut harness, "date-picker", name);
            }
        }
    }
}

/// Verify style overrides on the field, popup and Calendar surface, then select a date.
#[test]
fn temporal_field_and_calendar_surfaces_accept_style_overrides() {
    use egui_antd::{Size, TemporalFieldOptions};

    let purple = Color32::from_rgb(114, 46, 209);
    let fill = Color32::from_rgb(230, 244, 255);
    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selected, mode, chosen)| {
            let field = TemporalFieldOptions {
                width: Some(200.0),
                size: Some(Size::Large),
                italic: true,
                border_color: Some(purple),
                affix_color: Some(purple),
                popup_stroke: Some(egui::Stroke::new(1.0, purple)),
                ..Default::default()
            };
            date_picker_with(
                ui,
                Id::unique("styled date"),
                "Styled date",
                date,
                chosen,
                DatePickerOptions {
                    field,
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
            ui.add_space(8.0);
            time_picker_with(
                ui,
                Id::unique("styled time"),
                "Styled time",
                &mut None,
                TimePickerOptions {
                    field: TemporalFieldOptions {
                        width: Some(150.0),
                        ..field
                    },
                    ..Default::default()
                },
                TimePickerBehavior::default(),
            );
            ui.add_space(12.0);
            calendar_with(
                ui,
                Id::unique("styled calendar"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    frame: Some(
                        egui::Frame::new()
                            .inner_margin(10)
                            .fill(fill)
                            .corner_radius(8),
                    ),
                    compact_width: Some(580.0),
                    ..Default::default()
                },
            );
        },
        (date, Some(date), CalendarMode::Month, None),
    );
    let field = harness.get_by_label("Styled date").rect();
    let time = harness.get_by_label("Styled time").rect();
    assert_eq!(field.width(), 200.0);
    assert_eq!(time.width(), 150.0);
    let frame = capture(&mut harness, "calendar", "70-semantic-surface");
    assert_eq!(
        frame.get_pixel(30, 140).0[..3],
        [fill.r(), fill.g(), fill.b()]
    );
    click(&mut harness, "Styled date");
    capture(&mut harness, "date-picker", "198-semantic-field");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(4);
    click(&mut harness, "Styled time");
    capture(&mut harness, "time-picker", "94-semantic-field");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(4);
    click(&mut harness, "Styled date");
    click(&mut harness, "Today");
    assert_eq!(harness.state().3, Some(Local::now().date_naive()));
}

/// Check picker affixes and time-field variants without affecting value selection.
#[test]
fn picker_affixes_and_time_variants_keep_interaction() {
    use egui_antd::{IconStyle, InputVariant, OfficialIcon, TemporalFieldOptions};

    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (date_value, time_value)| {
            let smile = OfficialIcon::find("smile", IconStyle::Outlined);
            let adorned = TemporalFieldOptions {
                prefix_icon: smile,
                suffix_icon: smile,
                ..Default::default()
            };
            date_picker_with(
                ui,
                Id::unique("date affix"),
                "Date with icons",
                date,
                date_value,
                DatePickerOptions {
                    field: adorned,
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
            ui.add_space(8.0);
            date_range_picker(
                ui,
                Id::unique("range affix"),
                ["Date range start", "Date range end"],
                date,
                &mut [None; 2],
                DatePickerOptions {
                    field: adorned,
                    ..Default::default()
                },
            );
            ui.add_space(24.0);
            for (index, variant) in [
                InputVariant::Outlined,
                InputVariant::Filled,
                InputVariant::Borderless,
                InputVariant::Underlined,
            ]
            .into_iter()
            .enumerate()
            {
                let field = TemporalFieldOptions {
                    variant: Some(variant),
                    ..adorned
                };
                let options = TimePickerOptions {
                    field,
                    show_seconds: false,
                    format: "%H:%M",
                    ..Default::default()
                };
                time_picker_with(
                    ui,
                    Id::unique(("time variant", index)),
                    [
                        "Outlined time",
                        "Filled time",
                        "Borderless time",
                        "Underlined time",
                    ][index],
                    time_value,
                    options,
                    TimePickerBehavior::default(),
                );
                ui.add_space(8.0);
                time_range_picker(
                    ui,
                    Id::unique(("time range variant", index)),
                    [
                        ["Outlined start", "Outlined end"],
                        ["Filled start", "Filled end"],
                        ["Borderless start", "Borderless end"],
                        ["Underlined start", "Underlined end"],
                    ][index],
                    &mut [None; 2],
                    options,
                );
                ui.add_space(8.0);
            }
        },
        (None, None),
    );
    let adorned = harness.get_by_label("Date with icons").rect();
    assert!(adorned.width() >= 155.0);
    capture(&mut harness, "date-picker", "196-field-affixes");
    capture(&mut harness, "time-picker", "92-field-affixes-and-variants");
    click(&mut harness, "Date with icons");
    click(&mut harness, "15");
    assert_eq!(harness.state().0, Some(date));
    click(&mut harness, "Filled time");
    click(&mut harness, "Hour 01");
    click(&mut harness, "Set time");
    assert_eq!(harness.state().1, Time::from_hms_opt(1, 0, 0));
}

/// Replace a day grid with a slider and apply the proposed date through the normal picker.
#[test]
fn date_picker_replaces_the_day_panel_with_custom_controls() {
    use egui_antd::{Button, slider};

    let january = Date::from_ymd_opt(2026, 1, 1).unwrap();
    let mut harness = temporal_harness(
        |ui, (value, selection)| {
            let draft = std::cell::Cell::new(*value);
            date_picker_with(
                ui,
                Id::unique("custom day panel"),
                "Choose date",
                january,
                selection,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    show_today: false,
                    day_panel: Some(&|ui, _, _| {
                        let mut current = draft.get();
                        let picked = egui::Frame::new()
                            .inner_margin(16)
                            .show(ui, |ui| {
                                ui.set_width(256.0);
                                typography(ui, TextKind::Title, "Choose a day");
                                ui.add_space(8.0);
                                slider(ui, "Day of year", &mut current, 0.0..=364.0);
                                ui.add_space(8.0);
                                ui.add(Button::primary("Apply")).clicked()
                            })
                            .inner;
                        draft.set(current);
                        picked.then(|| january + chrono::Days::new(current as u64))
                    }),
                    ..Default::default()
                },
            );
            *value = draft.get();
        },
        (0.0, None),
    );
    click(&mut harness, "Choose date");
    assert!(harness.query_by_label("Previous month").is_none());
    harness.get_by_label("Day of year").focus();
    harness.run_steps(3);
    harness.key_press(egui::Key::ArrowRight);
    harness.run_steps(4);
    assert_eq!(harness.state().0, 1.0);
    capture(&mut harness, "date-picker", "194-replacement-day-panel");
    click(&mut harness, "Apply");
    assert_eq!(harness.state().1, january.succ_opt());
}

/// Apply the size chosen in the Radio group to the date, month, range and week controls.
#[test]
fn date_picker_sizes_follow_the_selected_radio() {
    use egui_antd::{
        DatePanel, DatePanelPickerOptions, RadioButtonItem, RadioButtonOptions, Size,
        TemporalFieldOptions, date_picker_panel_configured, radio_buttons,
    };

    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, size| {
            ui.spacing_mut().item_spacing.y = 12.0;
            radio_buttons(
                ui,
                Id::unique("date picker sizes"),
                "Date picker sizes",
                &["Large", "Medium", "Small"].map(RadioButtonItem::new),
                size,
                RadioButtonOptions::default(),
            );
            let field = TemporalFieldOptions {
                size: Some([Size::Large, Size::Middle, Size::Small][*size]),
                ..Default::default()
            };
            let options = DatePickerOptions {
                field,
                ..Default::default()
            };
            date_picker_with(
                ui,
                Id::unique("size date"),
                "Select date",
                initial,
                &mut None,
                options,
                DatePickerBehavior::default(),
            );
            date_picker_panel_configured(
                ui,
                Id::unique("size month"),
                "Select month",
                initial,
                &mut None,
                DatePanel::Month,
                DatePanelPickerOptions {
                    field,
                    ..Default::default()
                },
            );
            date_range_picker_with(
                ui,
                Id::unique("size date range"),
                ["Start date", "End date"],
                initial,
                &mut [None; 2],
                options,
                DateRangeBehavior::default(),
            );
            date_picker_panel_configured(
                ui,
                Id::unique("size week"),
                "Select week",
                initial,
                &mut None,
                DatePanel::Week,
                DatePanelPickerOptions {
                    field,
                    ..Default::default()
                },
            );
        },
        1,
    );
    for (label, expected, image) in [
        ("Medium", 32.0, "226-size-medium"),
        ("Large", 40.0, "228-size-large"),
        ("Small", 24.0, "230-size-small"),
    ] {
        click(&mut harness, label);
        for field in ["Select date", "Select month", "Start date", "Select week"] {
            assert_eq!(
                harness.get_by_label(field).rect().height(),
                expected,
                "{label} {field}"
            );
        }
        capture(&mut harness, "date-picker", image);
    }
}

/// Preserve fixed dates and months, while allowing the enabled range endpoint to change.
#[test]
fn date_picker_matches_the_disabled_field_and_endpoint_examples() {
    use egui_antd::{DatePanel, DatePanelPickerOptions, date_picker_panel_configured};

    let fixed = Date::from_ymd_opt(2015, 6, 6);
    let start = Date::from_ymd_opt(2019, 9, 3);
    let end = Date::from_ymd_opt(2019, 11, 22);
    let mut harness = temporal_harness(
        |ui, (day, month, locked, partial, bounded)| {
            ui.spacing_mut().item_spacing.y = 12.0;
            let june = fixed.unwrap();
            date_picker_with(
                ui,
                Id::unique("disabled date"),
                "Choose date",
                june,
                day,
                DatePickerOptions {
                    enabled: false,
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
            date_picker_panel_configured(
                ui,
                Id::unique("disabled month"),
                "Choose month",
                june,
                month,
                DatePanel::Month,
                DatePanelPickerOptions {
                    enabled: false,
                    ..Default::default()
                },
            );
            date_range_picker_with(
                ui,
                Id::unique("disabled range"),
                ["Start date", "End date"],
                june,
                locked,
                DatePickerOptions {
                    enabled: false,
                    ..Default::default()
                },
                DateRangeBehavior::default(),
            );
            date_range_picker_with(
                ui,
                Id::unique("partly disabled range"),
                ["Start date", "End date"],
                start.unwrap(),
                partial,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    disabled: [false, true],
                    ..Default::default()
                },
            );
            date_picker_with(
                ui,
                Id::unique("bounded date"),
                "Bounded date",
                start.unwrap(),
                bounded,
                DatePickerOptions {
                    min: Date::from_ymd_opt(2019, 6, 1),
                    max: Date::from_ymd_opt(2020, 6, 30),
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
        },
        (fixed, fixed, [fixed; 2], [start, end], start),
    );
    for label in ["2015-06", "2019-11-22"] {
        assert!(harness.get_by_label(label).accesskit_node().is_disabled());
    }
    for node in harness.get_all_by_label("2015-06-06") {
        assert!(node.accesskit_node().is_disabled());
    }
    click(&mut harness, "2015-06");
    assert!(harness.query_by_label("June").is_none());
    click(&mut harness, "2019-11-22");
    assert!(harness.query_by_label("Sep 2019").is_none());
    capture(&mut harness, "date-picker", "224-disabled-fields");
    let start_nodes = harness.get_all_by_label("2019-09-03").collect::<Vec<_>>();
    start_nodes[0].click();
    harness.run_steps(4);
    click(&mut harness, "5");
    assert_eq!(harness.state().3, [Date::from_ymd_opt(2019, 9, 5), end]);
    assert_eq!(
        (harness.state().0, harness.state().1, harness.state().2),
        (fixed, fixed, [fixed; 2])
    );
    click(&mut harness, "2019-09-03");
    for _ in 0..3 {
        click(&mut harness, "Previous month");
    }
    assert!(
        harness
            .get_by_label("Previous month")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut harness, "15");
    assert_eq!(harness.state().4, Date::from_ymd_opt(2019, 6, 15));
}

/// Compose a selector and interchangeable time, date and period pickers.
#[test]
fn date_picker_switches_between_time_and_calendar_panels() {
    use egui_antd::{DatePanel, OptionItem, SelectOptions, SelectPresentation, date_picker_panel};

    let first = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut picker = temporal_harness(
        |ui, (kind, time, dates)| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let options =
                    ["Time", "Date", "Week", "Month", "Quarter", "Year"].map(|label| OptionItem {
                        label,
                        enabled: true,
                    });
                select_with(
                    ui,
                    Id::unique("Picker Type"),
                    "Picker Type",
                    &options,
                    SelectMode::Single(kind),
                    SelectOptions {
                        show_label: false,
                        presentation: SelectPresentation {
                            field_width: Some(108.0),
                            ..Default::default()
                        },
                        ..Default::default()
                    },
                );
                let kind = kind.unwrap_or(0);
                if kind == 0 {
                    time_picker_with(
                        ui,
                        Id::unique("switchable time"),
                        "Select time",
                        time,
                        TimePickerOptions::default(),
                        TimePickerBehavior::default(),
                    );
                } else {
                    date_picker_panel(
                        ui,
                        Id::unique(("switchable date", kind)),
                        "Select date",
                        first,
                        &mut dates[kind - 1],
                        [
                            DatePanel::Date,
                            DatePanel::Week,
                            DatePanel::Month,
                            DatePanel::Quarter,
                            DatePanel::Year,
                        ][kind - 1],
                        CalendarOptions::default(),
                    );
                }
            });
        },
        (Some(0), None, [None; 5]),
    );
    click(&mut picker, "Select time");
    click(&mut picker, "Hour 03");
    click(&mut picker, "Set time");
    assert_eq!(picker.state().1, Time::from_hms_opt(3, 0, 0));
    click(&mut picker, "Picker Type");
    click(&mut picker, "Quarter");
    click(&mut picker, "Select date");
    capture(&mut picker, "date-picker", "222-switchable-picker");
    click(&mut picker, "Q4");
    assert_eq!(picker.state().2[3], Date::from_ymd_opt(2026, 10, 1));
    click(&mut picker, "Picker Type");
    click(&mut picker, "Date");
    click(&mut picker, "Select date");
    click(&mut picker, "15");
    assert_eq!(picker.state().2[0], Some(first));
}

/// Verify panel wrappers preserve navigation, confirmation, and range selection.
#[test]
fn date_picker_panel_render_wraps_live_controls() {
    let first = Date::from_ymd_opt(2026, 11, 15).unwrap();
    for is_range in [false, true] {
        let mut picker = temporal_harness(
            |ui, (date, range)| {
                let wrapper = &|ui: &mut Ui, draw: &mut dyn FnMut(&mut Ui)| {
                    egui::Frame::new()
                        .inner_margin(8)
                        .fill(Color32::from_rgb(230, 244, 255))
                        .show(ui, |ui| {
                            typography(ui, TextKind::Strong, "Choose a review date");
                            ui.add_space(6.0);
                            draw(ui);
                        });
                };
                let options = DatePickerOptions::default();
                if is_range {
                    date_range_picker_with(
                        ui,
                        Id::unique("wrapped date range"),
                        ["Start date", "End date"],
                        first,
                        range,
                        options,
                        DateRangeBehavior {
                            panel_render: Some(wrapper),
                            ..Default::default()
                        },
                    );
                } else {
                    date_picker_with(
                        ui,
                        Id::unique("wrapped single date"),
                        "Choose date",
                        first,
                        date,
                        options,
                        DatePickerBehavior {
                            panel_render: Some(wrapper),
                            need_confirm: true,
                            show_today: false,
                            ..Default::default()
                        },
                    );
                }
            },
            (None, [None; 2]),
        );
        click(
            &mut picker,
            if is_range {
                "Start date"
            } else {
                "Choose date"
            },
        );
        let title = picker.get_by_label("Choose a review date").rect();
        assert!(title.bottom() < picker.get_by_label("15").rect().top());
        click(&mut picker, "15");
        assert_eq!(picker.state().0, None);
        assert_eq!(picker.state().1, [None; 2]);
        if is_range {
            capture(&mut picker, "date-picker", "220-wrapped-range-panel");
            click(&mut picker, "2026-12-16");
            assert_eq!(
                picker.state().1,
                [
                    Some(first),
                    first.with_month(12).and_then(|date| date.succ_opt())
                ]
            );
        } else {
            capture(&mut picker, "date-picker", "218-wrapped-date-panel");
            click(&mut picker, "Set date");
            assert_eq!(picker.state().0, Some(first));
        }
        assert!(picker.query_by_label("Choose a review date").is_none());
    }
}

/// Show week numbers and emit Calendar mode changes without committing a selection.
#[test]
fn calendar_week_numbers_and_panel_change_follow_the_calendar_mode() {
    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selection, mode, changes)| {
            let change = std::cell::Cell::new(None);
            let selected = calendar_with(
                ui,
                Id::unique("calendar week numbers"),
                view,
                selection,
                mode,
                CalendarOptions {
                    show_week_numbers: true,
                    ..Default::default()
                },
                CalendarPresentation {
                    on_panel_change: Some(&|date, mode| change.set(Some((date, mode)))),
                    ..Default::default()
                },
            );
            assert!(!selected);
            if let Some(change) = change.get() {
                changes.push(change);
            }
        },
        (
            date,
            Some(date),
            CalendarMode::Month,
            Vec::<(Date, CalendarMode)>::new(),
        ),
    );
    capture(&mut harness, "calendar", "68-week-numbers");
    click(&mut harness, "Year");
    assert_eq!(harness.state().3, [(date, CalendarMode::Year)]);
    assert_eq!(harness.state().1, Some(date));
}

/// Exercise selection callbacks for a day, a repeated day, and the month and year controls.
#[test]
fn calendar_reports_selection_source_and_callback_order() {
    use egui::Role;
    use egui_antd::{AlertOptions, CalendarSelectSource, alert_with};

    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let day = initial.succ_opt().unwrap();
    let december = day.with_month(12).unwrap();
    let february = day.with_month(2).unwrap();
    let next_year = february.with_year(2027).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selected, mode, events)| {
            ui.set_width(320.0);
            let current = selected.unwrap_or(*view);
            let label = format!("You selected date: {current}");
            alert_with(ui, &label, None, AlertOptions::default(), |_| ());
            let fired = std::cell::RefCell::new(Vec::new());
            calendar_with(
                ui,
                Id::unique("Calendar selection sources"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    on_panel_change: Some(&|date, mode| {
                        fired.borrow_mut().push(format!("panel {date} {mode:?}"))
                    }),
                    on_change: Some(&|date| fired.borrow_mut().push(format!("change {date}"))),
                    on_select: Some(&|date, source| {
                        fired.borrow_mut().push(format!("select {date} {source:?}"))
                    }),
                    ..Default::default()
                },
            );
            events.extend(fired.into_inner());
        },
        (
            initial,
            Some(initial),
            CalendarMode::Month,
            Vec::<String>::new(),
        ),
    );
    click(&mut harness, "16");
    click(&mut harness, "16");
    assert_eq!(
        harness.state().3,
        [
            format!("change {day}"),
            format!("select {day} {:?}", CalendarSelectSource::Date),
            format!("select {day} {:?}", CalendarSelectSource::Date),
        ]
    );
    harness.get_by_label("You selected date: 2026-11-16");
    capture(&mut harness, "calendar", "72-selection-sources");
    click(&mut harness, "Nov");
    harness
        .get_by_role_and_label(Role::ListBoxOption, "Dec")
        .click();
    harness.run_steps(4);
    click(&mut harness, "Year");
    click(&mut harness, "February");
    click(&mut harness, "2026");
    harness
        .get_by_role_and_label(Role::ListBoxOption, "2027")
        .click();
    harness.run_steps(4);
    assert_eq!(harness.state().1, Some(next_year));
    assert_eq!(
        harness.state().3[3..],
        [
            format!("panel {december} Month"),
            format!("change {december}"),
            format!("select {december} Month"),
            format!("panel {december} Year"),
            format!("change {february}"),
            format!("select {february} Month"),
            format!("panel {next_year} Year"),
            format!("change {next_year}"),
            format!("select {next_year} Year"),
        ]
    );
}

/// Report a changed date from a custom header before displaying the new month.
#[test]
fn calendar_custom_header_reports_its_selection_source() {
    use egui_antd::{Button, CalendarSelectSource};

    let november = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let december = november.with_month(12).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selected, mode, events)| {
            let fired = std::cell::RefCell::new(Vec::new());
            calendar_with(
                ui,
                Id::unique("Calendar custom header source"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    header: Some(&|ui, date, _| {
                        if ui.add(Button::new("Next month")).clicked() {
                            *date = december;
                        }
                    }),
                    on_panel_change: Some(&|date, mode| {
                        fired.borrow_mut().push(format!("panel {date} {mode:?}"))
                    }),
                    on_change: Some(&|date| fired.borrow_mut().push(format!("change {date}"))),
                    on_select: Some(&|date, source| {
                        fired.borrow_mut().push(format!("select {date} {source:?}"))
                    }),
                    ..Default::default()
                },
            );
            events.extend(fired.into_inner());
        },
        (
            november,
            Some(november),
            CalendarMode::Month,
            Vec::<String>::new(),
        ),
    );
    click(&mut harness, "Next month");
    assert_eq!(harness.state().1, Some(december));
    assert_eq!(
        harness.state().3,
        [
            format!("panel {december} Month"),
            format!("change {december}"),
            format!("select {december} {:?}", CalendarSelectSource::Customize),
        ]
    );
}

/// Verify a controlled date popup anchored to another control. Example: accept a close request after choosing November 15.
#[test]
fn date_picker_external_trigger_controls_open_and_applies_selection() {
    use egui_antd::{Button, date_picker_on};

    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (open, accept, selection, requests)| {
            let trigger = ui.add(Button::new("Customize"));
            let requested = std::cell::Cell::new(None);
            let response = date_picker_on(
                ui,
                Id::unique("external date"),
                &trigger,
                date,
                selection,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    open: Some(*open),
                    on_open_change: Some(&|open| requested.set(Some(open))),
                    ..Default::default()
                },
            );
            if let Some(next) = requested.get() {
                requests.push(next);
                if *accept {
                    *open = next;
                }
            }
            if response.changed() {
                ui.ctx().request_repaint();
            }
        },
        (false, false, None, Vec::<bool>::new()),
    );
    click(&mut harness, "Customize");
    assert_eq!(harness.state().3, [true]);
    assert!(harness.query_by_label("15").is_none());
    harness.state_mut().1 = true;
    click(&mut harness, "Customize");
    assert_eq!(harness.state().3, [true, true]);
    capture(&mut harness, "date-picker", "190-external-date-panel");
    click(&mut harness, "15");
    assert_eq!(harness.state().2, Some(date));
    assert_eq!(harness.state().3, [true, true, false]);
    assert!(harness.query_by_label("15").is_none());
}

/// Keep an external range picker open across endpoint selection. Example: November 14–16 commits a complete range.
#[test]
fn date_range_external_trigger_keeps_both_panes_interactive() {
    use egui_antd::{Button, date_range_picker_on};
    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (open, selection)| {
            let trigger = ui.add(Button::new("Customize range"));
            let requested = std::cell::Cell::new(None);
            date_range_picker_on(
                ui,
                Id::unique("external date range"),
                &trigger,
                date,
                selection,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    open: Some(*open),
                    on_open_change: Some(&|open| requested.set(Some(open))),
                    ..Default::default()
                },
            );
            if let Some(next) = requested.get() {
                *open = next;
            }
        },
        (false, [None; 2]),
    );
    click(&mut harness, "Customize range");
    capture(&mut harness, "date-picker", "192-external-range-panel");
    click(&mut harness, "14");
    assert_eq!(harness.state().1, [None; 2]);
    assert!(harness.state().0);
    click(&mut harness, "2026-12-16");
    assert_eq!(
        harness.state().1,
        [date.with_day(14), Date::from_ymd_opt(2026, 12, 16)]
    );
    assert!(!harness.state().0);
}

/// Verify warning and error accents in both single and range date and time fields.
#[test]
fn temporal_fields_render_error_and_warning() {
    use egui_antd::{InputStatus, TemporalFieldOptions};

    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, dates: &mut [Option<Date>; 2]| {
            for (index, status) in [InputStatus::Error, InputStatus::Warning]
                .into_iter()
                .enumerate()
            {
                let fields = TemporalFieldOptions {
                    status,
                    ..Default::default()
                };
                date_picker_with(
                    ui,
                    Id::unique(("status date", index)),
                    ["Error date", "Warning date"][index],
                    date,
                    &mut dates[index],
                    DatePickerOptions {
                        field: fields,
                        ..Default::default()
                    },
                    DatePickerBehavior::default(),
                );
                ui.add_space(8.0);
                date_range_picker(
                    ui,
                    Id::unique(("status date range", index)),
                    [
                        ["Error start date", "Error end date"],
                        ["Warning start date", "Warning end date"],
                    ][index],
                    date,
                    &mut [None, None],
                    DatePickerOptions {
                        field: fields,
                        ..Default::default()
                    },
                );
                ui.add_space(8.0);
            }
            ui.add_space(16.0);
            for (index, status) in [InputStatus::Error, InputStatus::Warning]
                .into_iter()
                .enumerate()
            {
                let options = TimePickerOptions {
                    field: TemporalFieldOptions {
                        status,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                time_picker_with(
                    ui,
                    Id::unique(("status time", index)),
                    ["Error time", "Warning time"][index],
                    &mut None,
                    options,
                    TimePickerBehavior::default(),
                );
                ui.add_space(8.0);
                time_range_picker(
                    ui,
                    Id::unique(("status time range", index)),
                    [
                        ["Error start time", "Error end time"],
                        ["Warning start time", "Warning end time"],
                    ][index],
                    &mut [None, None],
                    options,
                );
                ui.add_space(8.0);
            }
        },
        [None, None],
    );
    let frame = capture(&mut harness, "date-picker", "188-validation-status");
    capture(&mut harness, "time-picker", "90-validation-status");
    for (labels, accent) in [
        (
            [
                "Error date",
                "Error start date",
                "Error time",
                "Error start time",
            ],
            Theme::LIGHT.error.normal,
        ),
        (
            [
                "Warning date",
                "Warning start date",
                "Warning time",
                "Warning start time",
            ],
            Theme::LIGHT.warning.normal,
        ),
    ] {
        for label in labels {
            let rect = harness.get_by_label(label).rect();
            let x = rect.center().x.round() as u32;
            let top = rect.top().floor().max(0.0) as u32;
            let found = (top.saturating_sub(2)..top + 3)
                .any(|y| frame.get_pixel(x, y).0[..3] == [accent.r(), accent.g(), accent.b()]);
            assert!(found, "missing validation border for {label}");
        }
    }
    click(&mut harness, "Error date");
    click(&mut harness, "15");
    assert_eq!(harness.state()[0], Some(date));
}

/// Change the provider language with a popup open and verify that explicit locales still win.
#[test]
fn calendar_and_date_picker_follow_nested_regional_scopes() {
    use egui_antd::{AntLocale, CalendarLocale, ConfigProvider, RegionalSettings};

    let date = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness_with_fonts(
        |ui, (language, view, selected, mode, nested_mode)| {
            ConfigProvider::new(Theme::LIGHT).show_regional(
                ui,
                RegionalSettings {
                    locale: Some(*language),
                    ..Default::default()
                },
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(320.0);
                            calendar_with(
                                ui,
                                Id::unique("regional calendar"),
                                view,
                                selected,
                                mode,
                                CalendarOptions::default(),
                                CalendarPresentation::default(),
                            );
                        });
                        ui.vertical(|ui| {
                            ui.set_width(320.0);
                            ConfigProvider::new(Theme::LIGHT).show_regional(
                                ui,
                                RegionalSettings {
                                    locale: Some(AntLocale::EnUs),
                                    ..Default::default()
                                },
                                |ui| {
                                    let (mut view, mut selection) = (date, Some(date));
                                    calendar_with(
                                        ui,
                                        Id::unique("nested calendar"),
                                        &mut view,
                                        &mut selection,
                                        nested_mode,
                                        CalendarOptions::default(),
                                        CalendarPresentation::default(),
                                    );
                                },
                            );
                        });
                    });
                    ui.horizontal(|ui| {
                        let (mut inherited, mut explicit) = (None, None);
                        date_picker_with(
                            ui,
                            Id::unique("regional picker"),
                            "Provider date",
                            date,
                            &mut inherited,
                            DatePickerOptions::default(),
                            DatePickerBehavior::default(),
                        );
                        date_picker_with(
                            ui,
                            Id::unique("explicit picker"),
                            "Explicit date",
                            date,
                            &mut explicit,
                            DatePickerOptions::default(),
                            DatePickerBehavior {
                                locale: CalendarLocale::EN_US,
                                ..Default::default()
                            },
                        );
                    });
                },
            );
        },
        (
            AntLocale::ZhCn,
            date,
            Some(date),
            CalendarMode::Month,
            CalendarMode::Month,
        ),
        |ctx| {
            gallery::configure_gallery_fonts(ctx);
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        },
    );
    harness.set_size(egui::vec2(740.0, 800.0));
    harness.run_steps(3);
    assert!(harness.query_by_label("2026年").is_some());
    assert!(harness.query_by_label("11月").is_some());
    assert!(harness.query_by_label("Nov").is_some());
    assert_compact_calendar_geometry(&harness, false);
    capture(&mut harness, "calendar", "64-provider-locales");
    click(&mut harness, "Provider date");
    assert!(harness.query_by_label("今天").is_some());
    capture(&mut harness, "date-picker", "182-provider-zh-cn");
    harness.state_mut().0 = AntLocale::EnUs;
    harness.run_steps(4);
    assert!(harness.query_by_label("Today").is_some());
    assert!(harness.query_by_label("今天").is_none());
    assert!(harness.query_by_label("2026年").is_none());
    capture(&mut harness, "date-picker", "184-provider-en-us");
    harness.state_mut().0 = AntLocale::ZhCn;
    harness.run_steps(3);
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    click(&mut harness, "Explicit date");
    assert!(harness.query_by_label("Today").is_some());
    assert!(harness.query_by_label("今天").is_none());
    capture(&mut harness, "date-picker", "186-explicit-en-us");
    harness.key_press(egui::Key::Escape);
    harness.run_steps(3);
    click(&mut harness, "年");
    click(&mut harness, "Year");
    assert_eq!(harness.state().3, CalendarMode::Year);
    assert_eq!(harness.state().4, CalendarMode::Year);
    assert_compact_calendar_geometry(&harness, true);
    capture(&mut harness, "calendar", "66-provider-years");
}

/// Check control and row geometry in both language scopes. Example: month mode is 321 points tall.
fn assert_compact_calendar_geometry<T>(harness: &Harness<'_, T>, year_mode: bool) {
    let (labels, expected_rows, bottom) = if year_mode {
        (["1月", "January"], [81.0, 66.0], 353.0)
    } else {
        (["1", "1"], [99.0, 238.0 / 6.0], 345.0)
    };
    let calendar_days = if year_mode {
        Vec::new()
    } else {
        harness.get_all_by_label("1").collect::<Vec<_>>()
    };
    for (index, label) in labels.into_iter().enumerate() {
        let rect = if year_mode {
            harness.get_by_label(label).rect()
        } else {
            calendar_days[index].rect()
        };
        assert!(
            (rect.top() - expected_rows[0]).abs() <= 0.1,
            "{label} top {}",
            rect.top()
        );
        assert!(
            (rect.height() - expected_rows[1]).abs() <= 0.1,
            "{label} height {}",
            rect.height()
        );
    }
    let toolbar = harness.get_by_label("2026年").rect();
    assert_eq!(toolbar.top(), 36.0);
    assert_eq!(toolbar.height(), 24.0);
    let picker_top = harness.get_by_label("Provider date").rect().top();
    assert!(
        (picker_top - bottom).abs() <= 0.1,
        "picker top {picker_top}, expected {bottom}"
    );
}

/// Check fullscreen event content and a caller-drawn header controlling the month.
#[test]
fn calendar_renders_fullscreen_events_and_custom_header() {
    let november = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let december = Date::from_ymd_opt(2026, 12, 15).unwrap();
    let mut calendar = temporal_harness(
        |ui, (view, selected, mode)| {
            typography(ui, TextKind::Title, "Calendar");
            ui.add_space(18.0);
            calendar_with(
                ui,
                Id::unique("full-calendar"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    fullscreen: true,
                    header: Some(&|ui, view, _| {
                        if ui.add(egui_antd::Button::new("Show December")).clicked() {
                            *view = december;
                        }
                    }),
                    cell: Some(&|ui, info| {
                        if !info.spill && info.date.day() == 15 {
                            egui_antd::paint_text(
                                ui,
                                "Design review",
                                egui::FontId::proportional(12.0),
                                Theme::current(ui).text,
                            );
                        }
                    }),
                    ..Default::default()
                },
            );
        },
        (november, Some(november), CalendarMode::Month),
    );
    assert_eq!(calendar.get_by_label("15").rect().height(), 116.0);
    calendar.get_by_label("Design review");
    capture(&mut calendar, "calendar", "60-fullscreen-events");
    click(&mut calendar, "Show December");
    assert_eq!(calendar.state().0, december);
    click(&mut calendar, "15");
    assert_eq!(calendar.state().1, Some(december));
}

/// Verify compact and fullscreen Calendar tokens through dimensions, rendered colors and selection.
#[test]
fn calendar_provider_tokens_drive_compact_and_fullscreen_geometry() {
    use egui::Role;
    use egui_antd::{CalendarTokens, ComponentTokens, ConfigProvider, ThemeMetrics};

    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let palette = CalendarTokens {
        year_control_width: Some(112.0),
        mini_content_height: Some(286.0),
        full_bg: Some(Color32::from_rgb(255, 221, 221)),
        full_panel_bg: Some(Color32::from_rgb(213, 242, 225)),
        item_active_bg: Some(Color32::from_rgb(255, 210, 77)),
        ..Default::default()
    };
    for fullscreen in [false, true] {
        let mut harness = temporal_harness(
            |ui, (view, selected, mode)| {
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens {
                        calendar: Some(palette),
                        ..Default::default()
                    },
                    ComponentDefaults::default(),
                    |ui| {
                        ConfigProvider::new(Theme::LIGHT).show_with(
                            ui,
                            ThemeMetrics::NORMAL,
                            ComponentTokens {
                                calendar: Some(CalendarTokens {
                                    month_control_width: Some(94.0),
                                    ..Default::default()
                                }),
                                ..Default::default()
                            },
                            ComponentDefaults::default(),
                            |ui| {
                                calendar_with(
                                    ui,
                                    Id::unique("calendar component tokens"),
                                    view,
                                    selected,
                                    mode,
                                    CalendarOptions::default(),
                                    CalendarPresentation {
                                        fullscreen,
                                        compact_width: Some(360.0),
                                        ..Default::default()
                                    },
                                );
                            },
                        );
                    },
                );
            },
            (initial, Some(initial), CalendarMode::Month),
        );
        click(&mut harness, "16");
        assert_eq!(harness.state().1, initial.succ_opt());
        let year = harness.get_by_role_and_label(Role::ComboBox, "2026").rect();
        let month = harness.get_by_role_and_label(Role::ComboBox, "Nov").rect();
        assert_eq!(year.width(), 112.0);
        assert_eq!(month.width(), 94.0);
        let date = harness.get_by_label("16").rect();
        let (name, height, row_top, row_height) = if fullscreen {
            ("76-fullscreen-tokens", 32.0, 342.0, 116.0)
        } else {
            ("74-compact-tokens", 24.0, 188.33, 44.67)
        };
        assert_eq!(year.height(), height);
        assert!((date.top() - row_top).abs() < 0.12, "date rect {date:?}");
        assert!(
            (date.height() - row_height).abs() < 0.12,
            "date rect {date:?}"
        );
        let frame = capture(&mut harness, "calendar", name);
        assert_eq!(frame.get_pixel(30, 34).0, [255, 221, 221, 255]);
        assert_eq!(
            frame.get_pixel(30, 83).0,
            if fullscreen {
                [255, 221, 221, 255]
            } else {
                [213, 242, 225, 255]
            }
        );
        if fullscreen {
            assert_eq!(
                frame
                    .get_pixel((date.left() + 8.0) as u32, (date.top() + 12.0) as u32)
                    .0,
                [255, 210, 77, 255]
            );
        }
    }
}

/// Compare the bordered fullscreen surface and retain the date cell hit targets.
#[test]
fn calendar_fullscreen_frame_matches_semantic_styles() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selected, mode)| {
            calendar_with(
                ui,
                Id::unique("fullscreen calendar semantic styles"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    fullscreen: true,
                    frame: Some(
                        egui::Frame::new()
                            .corner_radius(10)
                            .inner_margin(10)
                            .stroke(egui::Stroke::new(2.0, Color32::from_rgb(189, 227, 195)))
                            .fill(Color32::from_rgba_unmultiplied(189, 227, 195, 77)),
                    ),
                    ..Default::default()
                },
            );
        },
        (initial, Some(initial), CalendarMode::Month),
    );
    click(&mut harness, "16");
    assert_eq!(harness.state().1, initial.succ_opt());
    let chosen = harness.get_by_label("16").rect();
    assert!((chosen.left() - (36.0 + 668.0 / 7.0)).abs() < 0.12);
    let frame = capture(&mut harness, "calendar", "78-fullscreen-semantic-surface");
    assert_eq!(frame.get_pixel(48, 24).0, [189, 227, 195, 255]);
    let colors = frame.get_pixel(48, 35).0;
    assert!(
        colors
            .into_iter()
            .zip([235, 247, 237, 255])
            .all(|(actual, expected)| actual.abs_diff(expected) <= 3),
        "fullscreen surface color {colors:?}",
    );
}

/// Match the compact card and a custom header made from the crate's own Radio and Select.
#[test]
fn calendar_card_and_custom_header_have_separate_controls() {
    use egui_antd::{
        HeadingLevel, OptionItem, RadioButtonItem, RadioButtonOptions, SelectOptions,
        SelectPresentation, Size, radio_buttons,
    };

    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    for custom in [false, true] {
        let mut harness = temporal_harness(
            |ui, (view, selected, mode)| {
                let header: egui_antd::CalendarHeader<'_> = &|ui, view, mode| {
                    egui::Frame::new().inner_margin(8).show(ui, |ui| {
                        typography(ui, TextKind::Heading(HeadingLevel::Four), "Custom header");
                        ui.add_space(9.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let mut index = usize::from(*mode == CalendarMode::Year);
                            radio_buttons(
                                ui,
                                Id::unique("custom calendar mode"),
                                "Calendar mode",
                                &[RadioButtonItem::new("Month"), RadioButtonItem::new("Year")],
                                &mut index,
                                RadioButtonOptions {
                                    size: Some(Size::Small),
                                    ..Default::default()
                                },
                            );
                            *mode = [CalendarMode::Month, CalendarMode::Year][index];
                            let start_year = view.year() - 10;
                            let years = (start_year..start_year + 20)
                                .map(|year| year.to_string())
                                .collect::<Vec<_>>();
                            let year_choices = years
                                .iter()
                                .map(|label| OptionItem {
                                    label,
                                    enabled: true,
                                })
                                .collect::<Vec<_>>();
                            let month_choices =
                                egui_antd::CalendarLocale::EN_US.short_months.map(|label| {
                                    OptionItem {
                                        label,
                                        enabled: true,
                                    }
                                });
                            let mut year = Some(10);
                            let mut month = Some(view.month0() as usize);
                            for (label, choices, selected, width) in [
                                ("Header year", year_choices.as_slice(), &mut year, 65.0),
                                ("Header month", month_choices.as_slice(), &mut month, 56.0),
                            ] {
                                select_with(
                                    ui,
                                    Id::unique(label),
                                    label,
                                    choices,
                                    SelectMode::Single(selected),
                                    SelectOptions {
                                        show_label: false,
                                        presentation: SelectPresentation {
                                            size: Some(Size::Small),
                                            field_width: Some(width),
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    },
                                );
                            }
                            if let Some(next) = view
                                .with_year(start_year + year.unwrap_or(10) as i32)
                                .and_then(|date| {
                                    date.with_month0(month.unwrap_or(date.month0() as usize) as u32)
                                })
                            {
                                *view = next;
                            }
                        });
                    });
                };
                calendar_with(
                    ui,
                    Id::unique("calendar card"),
                    view,
                    selected,
                    mode,
                    CalendarOptions::default(),
                    CalendarPresentation {
                        frame: Some(
                            egui::Frame::new()
                                .fill(Color32::WHITE)
                                .corner_radius(8)
                                .stroke(egui::Stroke::new(1.0, Color32::from_gray(240))),
                        ),
                        compact_width: Some(300.0),
                        header: custom.then_some(header),
                        ..Default::default()
                    },
                );
            },
            (initial, Some(initial), CalendarMode::Month),
        );
        if custom {
            harness.get_by_label("Custom header");
            click(&mut harness, "Year");
            click(&mut harness, "February");
            assert_eq!(harness.state().1, initial.with_month(2));
            capture(&mut harness, "calendar", "84-custom-header");
            click(&mut harness, "Header month");
            click(&mut harness, "Mar");
            assert_eq!(harness.state().1, initial.with_month(3));
        } else {
            click(&mut harness, "16");
            assert_eq!(harness.state().1, initial.succ_opt());
            let canvas = capture(&mut harness, "calendar", "82-card");
            assert_eq!(canvas.get_pixel(48, 24).0, [240, 240, 240, 255]);
            assert_eq!(canvas.get_pixel(325, 135).0, [240, 240, 240, 255]);
        }
    }
}

/// Render the notice Calendar's overflowing daily events and September summary.
#[test]
fn calendar_notice_cells_scroll_and_show_monthly_totals() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selected, mode, notice_scroll)| {
            let scroll = std::cell::Cell::new(None);
            calendar_with(
                ui,
                Id::unique("notice Calendar"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    fullscreen: true,
                    cell: Some(&|ui, info| {
                        let result = calendar_notice_content(ui, info);
                        if info.date == initial {
                            scroll.set(result);
                        }
                    }),
                    ..Default::default()
                },
            );
            *notice_scroll = scroll.get();
        },
        (initial, Some(initial), CalendarMode::Month, None),
    );
    let (scroll_bounds, offset, content_height) = harness.state().3.unwrap();
    assert!(
        content_height > scroll_bounds.height(),
        "content {content_height}, viewport {scroll_bounds:?}",
    );
    assert_eq!(offset, 0.0);
    harness.hover_at(scroll_bounds.center());
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -120.0),
        modifiers: egui::Modifiers::NONE,
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
    };
    harness.event(wheel);
    harness.run_steps(10);
    assert!(harness.state().3.unwrap().1 > 0.0);
    assert_eq!(harness.state().1, Some(initial));
    capture(&mut harness, "calendar", "86-notice-calendar");
    click(&mut harness, "Year");
    harness.get_by_label("1394");
    harness.get_by_label("Backlog number");
    click(&mut harness, "September");
    assert_eq!(harness.state().1, initial.with_month(9));
    capture(&mut harness, "calendar", "88-notice-summary");
}

/// Draw the sample notices inside the date content region. Example: November 15 scrolls six rows.
fn calendar_notice_content(
    ui: &mut Ui,
    info: egui_antd::CalendarCellInfo,
) -> Option<(egui::Rect, f32, f32)> {
    let theme = Theme::current(ui);
    if info.panel == egui_antd::DatePanel::Month {
        if info.date.month() == 9 {
            ui.vertical_centered(|ui| {
                for line in ["1394", "Backlog number"] {
                    egui_antd::paint_text(ui, line, egui::FontId::proportional(28.0), theme.text);
                }
            });
        }
        return None;
    }
    let warning = theme.warning.normal;
    let success = theme.success.normal;
    let error = theme.error.normal;
    let normal = [
        ("This is warning event.", warning),
        ("This is usual event.", success),
        ("This is error event.", error),
    ];
    let long = [
        ("This is warning event", warning),
        ("This is very long usual event......", success),
        ("This is error event 1.", error),
        ("This is error event 2.", error),
        ("This is error event 3.", error),
        ("This is error event 4.", error),
    ];
    let events = match info.date.day() {
        8 => &normal[..2],
        10 => &normal[..],
        15 => &long[..],
        _ => return None,
    };
    let width = ui.available_width();
    let height = ui.available_height();
    ui.spacing_mut().item_spacing.y = 0.0;
    ui.spacing_mut().scroll.fade.strength = 0.0;
    let scroll = ui
        .with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
            egui::ScrollArea::vertical()
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .max_height(height)
                .min_scrolled_height(0.0)
                .show(ui, |ui| {
                    for (event, color) in events {
                        let (row, response) =
                            ui.allocate_exact_size(egui::vec2(width, 22.0), egui::Sense::hover());
                        response.widget_info(|| {
                            egui::WidgetInfo::labeled(egui::Role::Label, true, *event)
                        });
                        ui.painter().circle_filled(
                            egui::pos2(row.left() + 3.0, row.center().y),
                            3.0,
                            *color,
                        );
                        let mut text = egui::text::LayoutJob::single_section(
                            (*event).into(),
                            egui::text::TextFormat::simple(
                                egui::FontId::proportional(14.0),
                                theme.text,
                            ),
                        );
                        text.wrap.max_width = (width - 14.0).max(1.0);
                        text.wrap.max_rows = 1;
                        text.wrap.break_anywhere = true;
                        let galley = ui.fonts_mut(|fonts| fonts.layout_job(text));
                        ui.painter().galley(
                            egui::pos2(row.left() + 14.0, row.center().y - galley.size().y / 2.0),
                            galley,
                            Color32::PLACEHOLDER,
                        );
                    }
                })
        })
        .inner;
    Some((
        scroll.inner_rect,
        scroll.state.clamped_offset().y,
        scroll.content_size.y,
    ))
}

/// Exercise lunar day labels, solar terms and month labels within fully replaced cells.
#[test]
fn calendar_renders_lunar_day_and_month_cells() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness_with_fonts(
        |ui, (view, selected, mode)| {
            calendar_with(
                ui,
                Id::unique("lunar calendar"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    frame: Some(
                        egui::Frame::new()
                            .fill(Color32::WHITE)
                            .inner_margin(5)
                            .corner_radius(4)
                            .stroke(egui::Stroke::new(1.0, Color32::from_gray(240))),
                    ),
                    compact_width: Some(450.0),
                    header: Some(&calendar_lunar_header),
                    full_cell: Some(&calendar_lunar_cell),
                    ..Default::default()
                },
            );
        },
        (initial, Some(initial), CalendarMode::Month),
        |ctx| {
            gallery::configure_gallery_fonts(ctx);
            ctx.add_font_provider(std::sync::Arc::new(
                egui_system_font_provider::SystemFontProvider::new(),
            ));
        },
    );
    harness.get_by_label("立冬");
    harness.get_by_label("小雪");
    click(&mut harness, "22");
    assert_eq!(harness.state().1, initial.with_day(22));
    capture(&mut harness, "calendar", "90-lunar-day");
    click(&mut harness, "年");
    harness.get_by_label("2月（腊月）");
    click(&mut harness, "February");
    assert_eq!(
        harness.state().1,
        initial.with_day(22).and_then(|date| date.with_month(2))
    );
    capture(&mut harness, "calendar", "92-lunar-year");
    click(&mut harness, "Lunar month");
    harness
        .get_by_role_and_label(egui::Role::ListBoxOption, "3月（正月）")
        .click();
    harness.run_steps(4);
    assert_eq!(harness.state().1.unwrap().month(), 3);
    click(&mut harness, "Lunar year");
    click(&mut harness, "二〇二七年（丁未羊年）");
    assert_eq!(
        harness.state().1.unwrap(),
        Date::from_ymd_opt(2027, 3, 22).unwrap()
    );
}

/// Place the lunar date controls at the end of the toolbar. Example: switch to March of 2027.
fn calendar_lunar_header(ui: &mut Ui, view: &mut Date, mode: &mut CalendarMode) {
    use egui_antd::{
        OptionItem, RadioButtonItem, RadioButtonOptions, SelectOptions, SelectPresentation, Size,
        radio_buttons,
    };
    let years = [
        "二〇二五年（乙巳蛇年）",
        "二〇二六年（丙午马年）",
        "二〇二七年（丁未羊年）",
    ]
    .map(|label| OptionItem {
        label,
        enabled: true,
    });
    let months = (1..=12).map(calendar_lunar_month_label).collect::<Vec<_>>();
    let month_options = months
        .iter()
        .map(|label| OptionItem {
            label,
            enabled: true,
        })
        .collect::<Vec<_>>();
    egui::Frame::new().inner_margin(8).show(ui, |ui| {
        ui.set_width(434.0);
        ui.allocate_ui_with_layout(
            egui::vec2(434.0, 24.0),
            egui::Layout::right_to_left(egui::Align::Center),
            |ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let mut mode_index = usize::from(*mode == CalendarMode::Year);
                radio_buttons(
                    ui,
                    Id::unique("lunar mode"),
                    "Lunar mode",
                    &[RadioButtonItem::new("月"), RadioButtonItem::new("年")],
                    &mut mode_index,
                    RadioButtonOptions {
                        size: Some(Size::Small),
                        ..Default::default()
                    },
                );
                *mode = [CalendarMode::Month, CalendarMode::Year][mode_index];
                let mut month = Some(view.month0() as usize);
                let mut year = Some((view.year() - 2025).clamp(0, 2) as usize);
                for (name, choices, value, width) in [
                    ("Lunar month", month_options.as_slice(), &mut month, 125.0),
                    ("Lunar year", years.as_slice(), &mut year, 189.0),
                ] {
                    select_with(
                        ui,
                        Id::unique(name),
                        name,
                        choices,
                        SelectMode::Single(value),
                        SelectOptions {
                            show_label: false,
                            presentation: SelectPresentation {
                                size: Some(Size::Small),
                                field_width: Some(width),
                                ..Default::default()
                            },
                            ..Default::default()
                        },
                    );
                }
                if let Some(date) =
                    view.with_year(2025 + year.unwrap_or(1) as i32)
                        .and_then(|date| {
                            date.with_month0(month.unwrap_or(date.month0() as usize) as u32)
                        })
                {
                    *view = date;
                }
            },
        );
    });
}

/// Name a month using the lunar label at the start of the 2026 sample month.
fn calendar_lunar_month_label(month: u32) -> String {
    let names = [
        "冬", "腊", "正", "二", "三", "四", "五", "六", "七", "八", "九", "十",
    ];
    format!("{month}月（{}月）", names[month as usize - 1])
}

/// Draw November 2026 sample lunar labels from the official demo's lunar data provider.
fn calendar_lunar_cell(ui: &mut Ui, info: egui_antd::CalendarCellInfo) {
    let theme = Theme::current(ui);
    let slot = ui.max_rect();
    let month = info.panel == egui_antd::DatePanel::Month;
    let area = egui::Rect::from_center_size(
        slot.center(),
        if month {
            egui::vec2(120.0, 32.0)
        } else {
            egui::vec2(40.0, 39.0)
        },
    );
    if info.selected {
        ui.painter().rect_filled(area, 4, theme.primary.normal);
    }
    if info.today {
        ui.painter().rect_stroke(
            area,
            4,
            egui::Stroke::new(1.0, theme.primary.normal),
            egui::StrokeKind::Inside,
        );
    }
    let foreground = if info.selected {
        theme.on_accent
    } else {
        theme.text
    };
    let slot = if month {
        area.size()
    } else {
        egui::vec2(40.0, 38.0)
    };
    ui.put(
        egui::Rect::from_center_size(area.center(), slot),
        |ui: &mut Ui| {
            let anchor = ui.cursor().min;
            if month {
                let label = calendar_lunar_month_label(info.date.month());
                return egui_antd::paint_text(
                    ui,
                    label,
                    egui::FontId::proportional(14.0),
                    foreground,
                );
            }
            let weekend = matches!(
                info.date.weekday(),
                chrono::Weekday::Sat | chrono::Weekday::Sun
            );
            let day_color = if info.selected || !weekend {
                foreground
            } else {
                theme.error.normal
            };
            let opacity = if info.spill { 0.4 } else { 1.0 };
            ui.painter().text(
                egui::pos2(area.center().x, anchor.y + 9.0),
                egui::Align2::CENTER_CENTER,
                info.date.day(),
                egui::FontId::proportional(14.0),
                day_color.gamma_multiply(opacity),
            );
            let november = [
                "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "立冬", "三十", "初一", "初二",
                "初三", "初四", "初五", "初六", "初七", "初八", "初九", "初十", "十一", "十二",
                "十三", "小雪", "十五", "十六", "十七", "十八", "十九", "二十", "廿一", "廿二",
            ];
            let december = [
                "廿三", "廿四", "廿五", "廿六", "廿七", "廿八", "大雪", "三十", "初一", "初二",
                "初三", "初四",
            ];
            let names: &[&str] = match info.date.month() {
                11 => &november,
                12 => &december,
                _ => &[],
            };
            let lunar = names
                .get(info.date.day0() as usize)
                .copied()
                .unwrap_or_default();
            let ink = if info.selected {
                theme.on_accent
            } else {
                Color32::from_gray(140)
            };
            let (row, response) = ui.allocate_exact_size(slot, egui::Sense::hover());
            response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, lunar));
            ui.painter().text(
                egui::pos2(area.center().x, row.top() + 29.0),
                egui::Align2::CENTER_CENTER,
                lunar,
                egui::FontId::proportional(12.0),
                ink.gamma_multiply(opacity),
            );
            response
        },
    );
}

/// Draw an event across cell gutters while retaining individual date hit targets.
#[test]
fn calendar_event_bars_span_adjacent_days() {
    let january = Date::from_ymd_opt(2026, 1, 1).unwrap();
    let mut harness = temporal_harness(
        |ui, (view, selected, mode)| {
            calendar_with(
                ui,
                Id::unique("Calendar event range"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation {
                    fullscreen: true,
                    allow_cell_overflow: true,
                    cell: Some(&|ui, info| {
                        if info.panel != egui_antd::DatePanel::Date || info.spill {
                            return;
                        }
                        let theme = Theme::current(ui);
                        let day = info.date.day();
                        for (start, end, name, color) in [
                            (8, 10, "Release window", theme.primary.normal),
                            (14, 14, "Design review", theme.success.normal),
                            (21, 24, "Maintenance", theme.warning.normal),
                            (30, 31, "Bug fix", theme.error.normal),
                        ] {
                            if !(start..=end).contains(&day) {
                                continue;
                            }
                            let content = ui.max_rect();
                            let left = if day == start {
                                content.left()
                            } else {
                                content.left() - 12.0
                            };
                            let right = if day == end {
                                content.right()
                            } else {
                                content.right() + 12.0
                            };
                            let bar = egui::Rect::from_min_max(
                                egui::pos2(left, content.top() + 4.0),
                                egui::pos2(right, content.top() + 24.0),
                            );
                            let start_radius = if day == start { 10 } else { 0 };
                            let end_radius = if day == end { 10 } else { 0 };
                            ui.painter().rect_filled(
                                bar,
                                egui::CornerRadius {
                                    nw: start_radius,
                                    sw: start_radius,
                                    ne: end_radius,
                                    se: end_radius,
                                },
                                color,
                            );
                            if day == start {
                                ui.painter().with_clip_rect(bar).text(
                                    egui::pos2(left + 8.0, bar.center().y),
                                    egui::Align2::LEFT_CENTER,
                                    name,
                                    egui::FontId::proportional(12.0),
                                    theme.on_accent,
                                );
                            }
                        }
                    }),
                    ..Default::default()
                },
            );
        },
        (january, Some(january), CalendarMode::Month),
    );
    click(&mut harness, "9");
    assert_eq!(harness.state().1, january.with_day(9));
    let middle = harness.get_by_label("9").rect();
    let frame = capture(&mut harness, "calendar", "80-event-range");
    // Sample below the leading segment's text so glyph antialiasing does not alter the fill.
    let y = (middle.top() + 48.0) as u32;
    let color = [22, 119, 255, 255];
    assert!(
        ((middle.left() as u32 - 4)..(middle.right() as u32 + 4))
            .all(|x| frame.get_pixel(x, y).0 == color)
    );
}

/// Exercise appended and replacement cells while preserving disabled and selected semantics.
#[test]
fn calendar_compact_cells_keep_selection_and_keyboard_navigation() {
    let first = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let second = first.with_day(12).unwrap();
    let mut calendar = temporal_harness(
        |ui, (appended, replaced)| {
            typography(ui, TextKind::Title, "Calendar");
            ui.add_space(18.0);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 20.0;
                for (index, (view, selected, mode)) in [appended, replaced].into_iter().enumerate()
                {
                    let badge = |ui: &mut Ui, info: egui_antd::CalendarCellInfo| {
                        if !info.spill && matches!(info.date.day(), 15 | 16) {
                            egui_antd::paint_text(
                                ui,
                                "Review",
                                egui::FontId::proportional(10.0),
                                Theme::current(ui).primary.active,
                            );
                        }
                    };
                    let replacement = |ui: &mut Ui, info: egui_antd::CalendarCellInfo| {
                        let theme = Theme::current(ui);
                        ui.painter().rect_filled(
                            ui.max_rect(),
                            4,
                            if info.selected {
                                theme.primary.normal
                            } else {
                                theme.primary.background
                            },
                        );
                        let label = if info.panel == egui_antd::DatePanel::Month {
                            info.date.format("%b").to_string()
                        } else {
                            format!("D{}", info.date.day())
                        };
                        egui_antd::paint_text(
                            ui,
                            label,
                            egui::FontId::proportional(12.0),
                            if info.selected {
                                theme.on_accent
                            } else {
                                theme.primary.active
                            },
                        );
                    };
                    ui.vertical(|ui| {
                        calendar_with(
                            ui,
                            Id::unique(("compact-cells", index)),
                            view,
                            selected,
                            mode,
                            CalendarOptions {
                                disabled_date: Some(&|date| date.day() == 13),
                                ..Default::default()
                            },
                            CalendarPresentation {
                                cell: Some(&badge),
                                full_cell: (index == 1).then_some(&replacement),
                                ..Default::default()
                            },
                        );
                    });
                }
            });
        },
        (
            (first, Some(first), CalendarMode::Month),
            (second, Some(second), CalendarMode::Month),
        ),
    );
    let reviews = calendar.get_all_by_label("Review").collect::<Vec<_>>();
    assert_eq!(reviews.len(), 2);
    let left_days = calendar.get_all_by_label("15").collect::<Vec<_>>();
    assert_eq!(left_days[0].accesskit_node().is_selected(), Some(true));
    let locked = calendar.get_all_by_label("13").collect::<Vec<_>>();
    assert!(
        locked
            .iter()
            .all(|cell| cell.accesskit_node().is_disabled())
    );
    calendar.get_by_label("D14");
    capture(&mut calendar, "calendar", "62-compact-custom-cells");
    calendar.get_all_by_label("Review").last().unwrap().click();
    calendar.run_steps(4);
    assert_eq!(calendar.state().0.1, first.with_day(16));
    calendar.get_all_by_label("12").last().unwrap().focus();
    calendar.run_steps(3);
    calendar.key_press(egui::Key::ArrowRight);
    calendar.run_steps(3);
    assert!(calendar.get_all_by_label("14").last().unwrap().is_focused());
    calendar.key_press(egui::Key::Enter);
    calendar.run_steps(4);
    assert_eq!(calendar.state().1.1, second.with_day(14));
    calendar.state_mut().1.2 = CalendarMode::Year;
    calendar.run_steps(4);
    calendar.get_by_label("Feb");
    click(&mut calendar, "February");
    assert_eq!(calendar.state().1.1, Date::from_ymd_opt(2026, 2, 14));
}

/// Check the local-day outline and date navigation. Example: November 27 has a 24-point blue outline.
#[test]
fn today_is_outlined_and_can_be_committed() {
    let today = Local::now().date_naive();
    let mut calendar = temporal_harness(
        |ui, (view, selected, mode)| {
            typography(ui, TextKind::Title, "Calendar");
            ui.add_space(18.0);
            calendar_with(
                ui,
                Id::unique("today-calendar"),
                view,
                selected,
                mode,
                CalendarOptions::default(),
                CalendarPresentation::default(),
            );
        },
        (
            today,
            today.with_day(if today.day() == 15 { 16 } else { 15 }),
            CalendarMode::Month,
        ),
    );
    let name = today.day().to_string();
    let cell = calendar.get_by_label(&name);
    assert_eq!(
        cell.accesskit_node().aria_current(),
        Some(egui::accesskit::AriaCurrent::Date)
    );
    let center = cell.rect().center();
    let frame = capture(&mut calendar, "calendar", "50-today");
    assert_eq!(
        frame.get_pixel(center.x as u32, (center.y - 11.5) as u32).0,
        Theme::LIGHT.primary.normal.to_array()
    );

    let mut picker = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_picker_with(
                ui,
                Id::unique("today-picker"),
                "Choose date",
                today,
                selected,
                DatePickerOptions::default(),
                DatePickerBehavior::default(),
            );
        },
        None,
    );
    click(&mut picker, "Choose date");
    let cell = picker.get_by_label(&name);
    assert_eq!(cell.rect().size(), egui::vec2(36.0, 36.0));
    assert_eq!(
        cell.accesskit_node().aria_current(),
        Some(egui::accesskit::AriaCurrent::Date)
    );
    capture(&mut picker, "date-picker", "80-today");
    click(&mut picker, "Next year");
    assert!(picker.query_by_label("Today").is_some());
    assert_ne!(
        picker.get_by_label(&name).accesskit_node().aria_current(),
        Some(egui::accesskit::AriaCurrent::Date)
    );
    click(&mut picker, "Today");
    assert_eq!(*picker.state(), Some(today));
    assert!(picker.query_by_label("Today").is_none());
}

/// Jump from a day panel to another year and month before committing a date by keyboard.
#[test]
fn date_picker_heading_jumps_through_year_and_month() {
    let date = |year, month, day| Date::from_ymd_opt(year, month, day).unwrap();
    let mut picker = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_picker_with(
                ui,
                Id::unique("date-jump"),
                "Select date",
                date(2026, 11, 1),
                selected,
                DatePickerOptions {
                    min: Some(date(2024, 6, 1)),
                    max: Some(date(2028, 3, 1)),
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
        },
        None,
    );
    click(&mut picker, "Select date");
    click(&mut picker, "Choose month");
    assert!(picker.query_by_label("Today").is_none());
    click(&mut picker, "Choose year");
    assert!(picker.get_by_label("2023").accesskit_node().is_disabled());
    assert!(
        picker
            .get_by_label("Previous decade")
            .accesskit_node()
            .is_disabled()
    );
    capture(&mut picker, "date-picker", "132-header-year-jump");
    click(&mut picker, "Choose decade");
    assert!(
        picker
            .get_by_label("2010-2019")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        picker
            .get_by_label("Next century")
            .accesskit_node()
            .is_disabled()
    );
    picker.hover_at(egui::pos2(680.0, 530.0));
    picker.run_steps(3);
    capture(&mut picker, "date-picker", "154-header-decade-jump");
    click(&mut picker, "2020-2029");
    assert_eq!(*picker.state(), None);
    click(&mut picker, "2027");
    assert_eq!(*picker.state(), None);
    assert!(picker.query_by_label("February").is_some());
    picker.hover_at(egui::pos2(680.0, 530.0));
    picker.run_steps(2);
    capture(&mut picker, "date-picker", "134-header-month-jump");
    click(&mut picker, "February");
    assert_eq!(*picker.state(), None);
    assert!(picker.query_by_label("Feb 2027").is_some());
    picker.get_by_label("14").focus();
    picker.run_steps(3);
    picker.key_press(egui::Key::ArrowRight);
    picker.run_steps(3);
    assert!(picker.get_by_label("15").is_focused());
    picker.key_press(egui::Key::Enter);
    picker.run_steps(4);
    assert_eq!(*picker.state(), Some(date(2027, 2, 15)));
    click(&mut picker, "2027-02-15");
    click(&mut picker, "Choose year");
    picker.key_press(egui::Key::Escape);
    picker.run_steps(4);
    assert_eq!(*picker.state(), Some(date(2027, 2, 15)));
    click(&mut picker, "2027-02-15");
    assert!(picker.query_by_label("Feb 2027").is_some());
}

/// Exercise adjacent day navigation and exact range ends. Example: selecting December 1 from November commits December 1.
#[test]
fn date_picker_allows_adjacent_dates_and_restricts_navigation() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let min = Date::from_ymd_opt(2026, 11, 10).unwrap();
    let max = Date::from_ymd_opt(2026, 12, 2).unwrap();
    let mut picker = temporal_harness(
        |ui, selected| {
            date_picker_with(
                ui,
                Id::unique("limited-picker"),
                "Choose date",
                initial,
                selected,
                DatePickerOptions {
                    min: Some(min),
                    max: Some(max),
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
        },
        None,
    );
    click(&mut picker, "Choose date");
    for unavailable in ["Previous month", "Previous year", "Next year", "2026-12-03"] {
        assert!(
            picker
                .get_by_label(unavailable)
                .accesskit_node()
                .is_disabled()
        );
    }
    click(&mut picker, "2026-12-01");
    assert_eq!(*picker.state(), Date::from_ymd_opt(2026, 12, 1));
    click(&mut picker, "2026-12-01");
    assert!(
        picker
            .get_by_label("Next month")
            .accesskit_node()
            .is_disabled()
    );
    assert!(!picker.get_by_label("2").accesskit_node().is_disabled());
}

/// Confirm a draft, respect unavailable dates and render the custom footer.
#[test]
fn date_picker_confirms_a_draft_and_draws_custom_footer() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut date = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_picker_with(
                ui,
                Id::unique("configured-picker"),
                "Choose date",
                initial,
                selected,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    disabled_date: Some(&|date| date.day() == 13),
                    need_confirm: true,
                    show_today: false,
                    allow_clear: true,
                    show_week_numbers: true,
                    extra_footer: Some(&|ui| {
                        typography(ui, TextKind::Secondary, "Choose a working date");
                    }),
                    ..Default::default()
                },
            );
        },
        None,
    );
    click(&mut date, "Choose date");
    assert!(date.get_by_label("13").accesskit_node().is_disabled());
    assert!(date.get_by_label("Set date").accesskit_node().is_disabled());
    assert!(date.query_by_label("Today").is_none());
    date.get_by_label("Choose a working date");
    click(&mut date, "15");
    assert_eq!(*date.state(), None);
    capture(&mut date, "date-picker", "100-confirm-and-footer");
    click(&mut date, "Set date");
    assert_eq!(*date.state(), Some(initial));
    click(&mut date, "Clear date");
    assert_eq!(*date.state(), None);
}

/// Commit the date and time as one value. Example: November 15 at 09:30 becomes one selection.
#[test]
fn date_time_picker_confirms_the_combined_value() {
    let day = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut picker = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_picker(
                ui,
                Id::unique("date-time-picker"),
                "Choose date and time",
                day,
                selected,
                DateTimePickerOptions {
                    calendar: DatePickerBehavior {
                        show_today: false,
                        ..Default::default()
                    },
                    disabled_time: Some(&|date, time| date.day() == 15 && time.hour() < 9),
                    default_open_time: Time::from_hms_opt(9, 15, 0).unwrap(),
                    time: TimePickerOptions {
                        show_seconds: false,
                        minute_step: 15,
                        ..Default::default()
                    },
                    format: "%Y-%m-%d %H:%M",
                    ..Default::default()
                },
            );
        },
        None,
    );
    click(&mut picker, "Choose date and time");
    assert!(
        picker
            .get_by_label("Set date and time")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut picker, "15");
    assert!(
        picker
            .get_by_label("Hour 08")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut picker, "Minute 30");
    assert_eq!(*picker.state(), None);
    capture(&mut picker, "date-picker", "104-date-and-time");
    click(&mut picker, "Set date and time");
    assert_eq!(*picker.state(), day.and_hms_opt(9, 30, 0));
}

/// Drive both OK actions and reject an end before the start on the same day.
#[test]
fn date_time_range_submits_after_both_confirmations() {
    let first = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let second = first.succ_opt().unwrap();
    let default_time = Time::from_hms_opt(9, 0, 0).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker(
                ui,
                Id::unique("date-time-range-picker"),
                ["Start date", "End date"],
                first,
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        calendar: DatePickerBehavior {
                            allow_clear: true,
                            ..Default::default()
                        },
                        time: TimePickerOptions {
                            show_seconds: false,
                            minute_step: 15,
                            ..Default::default()
                        },
                        default_open_time: default_time,
                        format: "%Y-%m-%d %H:%M",
                        ..Default::default()
                    },
                    disabled_time: Some(&|index, date, other| {
                        index == 1 && other.is_some() && date.hour() < 9
                    }),
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    click(&mut range, "15");
    click(&mut range, "Minute 30");
    let confirm = range.get_by_label("Set start date and time").rect();
    assert_eq!(*range.state(), [None; 2]);
    capture(&mut range, "date-picker", "106-date-time-range-start");
    click(&mut range, "Set start date and time");
    assert_eq!(*range.state(), [None; 2]);
    assert!(range.get_by_label("End date").is_focused());
    assert_eq!(range.get_by_label("Set end date and time").rect(), confirm);
    capture(&mut range, "date-picker", "108-date-time-range-end");
    click(&mut range, "15");
    assert!(
        range
            .get_by_label("Minute 15")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        range
            .get_by_label("Set end date and time")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut range, "16");
    click(&mut range, "Minute 30");
    click(&mut range, "Set end date and time");
    let joined = [first.and_hms_opt(9, 30, 0), second.and_hms_opt(9, 30, 0)];
    assert_eq!(*range.state(), joined);
    click(&mut range, "2026-11-15 09:30");
    click(&mut range, "14");
    click(&mut range, "Set start date and time");
    range.key_press(egui::Key::Escape);
    range.run_steps(4);
    assert_eq!(*range.state(), joined);
    assert!(range.query_by_label("Set end date and time").is_none());
    click(&mut range, "Clear date and time range");
    assert_eq!(*range.state(), [None; 2]);
}

/// Verify combined field events for editing the calendar, clock, and clear action.
#[test]
fn date_time_picker_reports_timestamp_drafts_and_confirmation() {
    let first = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, (value, events)| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let fired = std::cell::RefCell::new(Vec::new());
            date_time_picker(
                ui,
                Id::unique("date time callbacks"),
                "Choose date and time",
                first,
                value,
                DateTimePickerOptions {
                    calendar: DatePickerBehavior {
                        allow_clear: true,
                        ..Default::default()
                    },
                    time: TimePickerOptions {
                        minute_step: 15,
                        show_seconds: false,
                        ..Default::default()
                    },
                    default_open_time: Time::from_hms_opt(9, 0, 0).unwrap(),
                    format: "%Y-%m-%d %H:%M",
                    on_calendar_change: Some(&|value| {
                        fired.borrow_mut().push(format!("draft {value:?}"))
                    }),
                    on_ok: Some(&|value| fired.borrow_mut().push(format!("ok {value:?}"))),
                    on_change: Some(&|value| fired.borrow_mut().push(format!("change {value:?}"))),
                    on_clear: Some(&|| fired.borrow_mut().push("clear".into())),
                    ..Default::default()
                },
            );
            events.extend(fired.into_inner());
        },
        (None, Vec::<String>::new()),
    );
    click(&mut harness, "Choose date and time");
    click(&mut harness, "16");
    click(&mut harness, "Minute 30");
    assert_eq!(harness.state().0, None);
    capture(&mut harness, "date-picker", "216-date-time-callbacks");
    click(&mut harness, "Set date and time");
    assert_eq!(
        harness.state().0,
        first.succ_opt().unwrap().and_hms_opt(9, 30, 0)
    );
    click(&mut harness, "Clear date and time");
    assert_eq!(harness.state().0, None);
    assert_eq!(
        harness.state().1,
        [
            "draft Some(2026-11-16T09:00:00)",
            "draft Some(2026-11-16T09:30:00)",
            "ok 2026-11-16T09:30:00",
            "change Some(2026-11-16T09:30:00)",
            "draft None",
            "change None",
            "clear",
        ],
    );
}

/// Compare the draft, OK, commit and clear event order for both range editors.
#[test]
fn temporal_ranges_report_drafts_and_each_confirmation() {
    use egui_antd::{TimeRangeBehavior, time_range_picker_configured};

    let first = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut date = temporal_harness(
        |ui, (values, events)| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let fired = std::cell::RefCell::new(Vec::new());
            date_time_range_picker_configured(
                ui,
                Id::unique("date-time range callbacks"),
                ["Start date", "End date"],
                first,
                values,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        calendar: DatePickerBehavior {
                            allow_clear: true,
                            ..Default::default()
                        },
                        time: TimePickerOptions {
                            minute_step: 15,
                            show_seconds: false,
                            ..Default::default()
                        },
                        default_open_time: Time::from_hms_opt(9, 0, 0).unwrap(),
                        format: "%Y-%m-%d %H:%M",
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    on_calendar_change: Some(&|range, endpoint| {
                        fired
                            .borrow_mut()
                            .push(format!("draft {endpoint:?} {range:?}"))
                    }),
                    on_ok: Some(&|range| fired.borrow_mut().push(format!("ok {range:?}"))),
                    on_change: Some(&|range| fired.borrow_mut().push(format!("change {range:?}"))),
                    on_clear: Some(&|| fired.borrow_mut().push("clear".into())),
                    ..Default::default()
                },
            );
            events.extend(fired.into_inner());
        },
        ([None; 2], Vec::<String>::new()),
    );
    click(&mut date, "Start date");
    click(&mut date, "15");
    click(&mut date, "Minute 30");
    click(&mut date, "Set start date and time");
    assert_eq!(date.state().0, [None; 2]);
    click(&mut date, "16");
    click(&mut date, "Minute 15");
    capture(&mut date, "date-picker", "214-range-callbacks");
    click(&mut date, "Set end date and time");
    click(&mut date, "Clear date and time range");
    assert_eq!(date.state().0, [None; 2]);
    assert_eq!(
        date.state().1,
        [
            "draft Start [Some(2026-11-15T09:00:00), None]",
            "draft Start [Some(2026-11-15T09:30:00), None]",
            "ok [Some(2026-11-15T09:30:00), None]",
            "draft End [Some(2026-11-15T09:30:00), Some(2026-11-16T09:00:00)]",
            "draft End [Some(2026-11-15T09:30:00), Some(2026-11-16T09:15:00)]",
            "ok [Some(2026-11-15T09:30:00), Some(2026-11-16T09:15:00)]",
            "change [Some(2026-11-15T09:30:00), Some(2026-11-16T09:15:00)]",
            "draft Start [None, None]",
            "change [None, None]",
            "clear",
        ],
    );

    let mut time = temporal_harness(
        |ui, (values, events)| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            let fired = std::cell::RefCell::new(Vec::new());
            time_range_picker_configured(
                ui,
                Id::unique("time range callbacks"),
                ["Start time", "End time"],
                values,
                TimePickerOptions {
                    format: "%H:%M",
                    minute_step: 15,
                    show_seconds: false,
                    ..Default::default()
                },
                TimeRangeBehavior {
                    on_calendar_change: Some(&|range, endpoint| {
                        fired
                            .borrow_mut()
                            .push(format!("draft {endpoint:?} {range:?}"))
                    }),
                    on_ok: Some(&|range| fired.borrow_mut().push(format!("ok {range:?}"))),
                    on_change: Some(&|range| fired.borrow_mut().push(format!("change {range:?}"))),
                    on_clear: Some(&|| fired.borrow_mut().push("clear".into())),
                    ..Default::default()
                },
            );
            events.extend(fired.into_inner());
        },
        ([None; 2], Vec::<String>::new()),
    );
    click(&mut time, "Start time");
    click(&mut time, "Hour 01");
    click(&mut time, "Minute 15");
    click(&mut time, "Set time");
    assert_eq!(time.state().0, [None; 2]);
    click(&mut time, "Hour 02");
    click(&mut time, "Minute 30");
    capture(&mut time, "time-picker", "96-range-callbacks");
    click(&mut time, "Set time");
    click(&mut time, "Clear time range");
    assert_eq!(time.state().0, [None; 2]);
    assert_eq!(
        time.state().1,
        [
            "draft Start [Some(01:00:00), None]",
            "draft Start [Some(01:15:00), None]",
            "ok [Some(01:15:00), None]",
            "draft End [Some(01:15:00), Some(02:15:00)]",
            "draft End [Some(01:15:00), Some(02:30:00)]",
            "ok [Some(01:15:00), Some(02:30:00)]",
            "change [Some(01:15:00), Some(02:30:00)]",
            "draft Start [None, None]",
            "change [None, None]",
            "clear",
        ],
    );
}

/// Preview both preset values and dates while preserving time selection, then commit on click.
#[test]
fn date_time_range_presets_preview_both_ends_without_editing_the_draft() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = Date::from_ymd_opt(2026, 11, 18).unwrap();
    let times = [start.and_hms_opt(9, 0, 0), end.and_hms_opt(15, 0, 0)];
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker_configured(
                ui,
                Id::unique("datetime-presets"),
                ["Start date", "End date"],
                start,
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        time: TimePickerOptions {
                            show_seconds: false,
                            minute_step: 15,
                            ..Default::default()
                        },
                        default_open_time: Time::from_hms_opt(9, 0, 0).unwrap(),
                        format: "%Y-%m-%d %H:%M",
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    presets: &[DateTimeRangePreset {
                        label: "Review window",
                        value: DateTimeRangePresetValue::Dynamic(&|| times),
                    }],
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "End date");
    range.get_by_label("Review window").hover();
    range.run_steps(4);
    assert_eq!(
        range.get_by_label("Start date").accesskit_node().value(),
        Some("2026-11-15 09:00".to_owned())
    );
    assert_eq!(
        range.get_by_label("End date").accesskit_node().value(),
        Some("2026-11-18 15:00".to_owned())
    );
    assert_ne!(
        range.get_by_label("Hour 09").accesskit_node().is_selected(),
        Some(true)
    );
    assert!(
        range
            .get_by_label("Set end date and time")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(*range.state(), [None; 2]);
    let middle = range.get_by_label("16").rect().center();
    let frame = capture(&mut range, "date-picker", "114-date-time-presets");
    assert_eq!(
        frame.get_pixel(middle.x as u32 - 10, middle.y as u32).0,
        Theme::LIGHT.primary.background.to_array()
    );
    range.hover_at(egui::pos2(680.0, 570.0));
    range.run_steps(4);
    assert_eq!(
        range.get_by_label("End date").accesskit_node().value(),
        None
    );
    click(&mut range, "Review window");
    assert_eq!(*range.state(), times);
    assert!(range.query_by_label("Review window").is_none());
}

/// Submit timestamps when leaving an optional blank endpoint with Tab or by clicking outside.
#[test]
fn date_time_range_retains_an_allowed_empty_endpoint() {
    let day = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let time = Time::from_hms_opt(9, 0, 0).unwrap();
    for optional in [0, 1] {
        let mut range = temporal_harness(
            |ui, selected| {
                typography(ui, TextKind::Title, "DatePicker");
                ui.add_space(18.0);
                date_time_range_picker_configured(
                    ui,
                    Id::unique("datetime-empty"),
                    ["Start date", "End date"],
                    day,
                    selected,
                    DateTimeRangeOptions {
                        picker: DateTimePickerOptions {
                            default_open_time: time,
                            time: TimePickerOptions {
                                show_seconds: false,
                                minute_step: 15,
                                ..Default::default()
                            },
                            format: "%Y-%m-%d %H:%M",
                            ..DateTimeRangeOptions::default().picker
                        },
                        ..Default::default()
                    },
                    DateTimeRangeBehavior {
                        allow_empty: [optional == 0, optional == 1],
                        ..Default::default()
                    },
                );
            },
            [None; 2],
        );
        let required = 1 - optional;
        click(&mut range, ["Start date", "End date"][required]);
        click(&mut range, "15");
        click(
            &mut range,
            ["Set start date and time", "Set end date and time"][required],
        );
        assert_eq!(*range.state(), [None; 2]);
        if optional == 0 {
            range.key_press(egui::Key::Tab);
            range.run_steps(4);
        } else {
            click_blank(&mut range);
            capture(&mut range, "date-picker", "116-date-time-open-end");
        }
        let mut expected = [None; 2];
        expected[required] = Some(day.and_time(time));
        assert_eq!(*range.state(), expected);
        assert!(range.query_by_label("15").is_none());
    }
}

/// Keep the popup visible until the caller accepts a close request.
#[test]
fn date_time_range_respects_controlled_open() {
    use std::cell::Cell;
    let day = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let requested_open = Cell::new(None);
    let mut range = temporal_harness(
        |ui, (days, open)| {
            date_time_range_picker_configured(
                ui,
                Id::unique("datetime-controlled"),
                ["Start date", "End date"],
                day,
                days,
                DateTimeRangeOptions::default(),
                DateTimeRangeBehavior {
                    open: Some(*open),
                    on_open_change: Some(&|open| requested_open.set(Some(open))),
                    ..Default::default()
                },
            );
        },
        ([None; 2], true),
    );
    assert!(range.query_by_label("Set start date and time").is_some());
    click(&mut range, "15");
    range.key_press(egui::Key::Escape);
    range.run_steps(4);
    assert_eq!(requested_open.get(), Some(false));
    assert!(
        range
            .get_by_label("Set start date and time")
            .accesskit_node()
            .is_disabled()
    );
    range.state_mut().1 = false;
    range.run_steps(4);
    assert!(range.query_by_label("Set start date and time").is_none());
    click(&mut range, "End date");
    assert_eq!(requested_open.get(), Some(true));
    assert!(range.query_by_label("Set start date and time").is_none());
    range.state_mut().1 = true;
    range.run_steps(4);
    assert!(range.query_by_label("Set end date and time").is_some());
}

/// Toggle several dates, remove a tag, and commit the draft on outside click.
#[test]
fn date_multiple_toggles_removes_and_clears_days() {
    let month = Date::from_ymd_opt(2026, 11, 1).unwrap();
    let days = [1, 3, 5].map(|day| month.with_day(day).unwrap());
    let mut multiple = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_picker_multiple(
                ui,
                Id::unique("multiple-date-picker"),
                "Select date",
                month,
                selected,
                DateMultipleOptions {
                    max_tag_count: DateTagCount::Responsive,
                    ..Default::default()
                },
            );
        },
        days.to_vec(),
    );
    click(&mut multiple, "Select date");
    click(&mut multiple, "7");
    capture(&mut multiple, "date-picker", "110-multiple-date");
    assert_eq!(multiple.state(), &days);
    click(&mut multiple, "7");
    assert!(multiple.query_by_label("Remove 2026-11-07").is_none());
    click(&mut multiple, "7");
    click(&mut multiple, "Remove 2026-11-01");
    assert_eq!(multiple.state(), &days);
    click_blank(&mut multiple);
    assert_eq!(
        multiple.state(),
        &[days[1], days[2], month.with_day(7).unwrap()]
    );
    click(&mut multiple, "Select date");
    click(&mut multiple, "8");
    multiple.key_press(egui::Key::Escape);
    multiple.run_steps(4);
    assert!(multiple.query_by_label("Remove 2026-11-08").is_none());
    click(&mut multiple, "Clear dates");
    assert!(multiple.state().is_empty());
}

/// Check overflow summary at a fixed width and ensure OK can confirm changes.
#[test]
fn date_multiple_responsive_count_and_explicit_confirmation() {
    let month = Date::from_ymd_opt(2026, 11, 1).unwrap();
    let days = [1, 3, 5].map(|day| month.with_day(day).unwrap());
    let mut multiple = temporal_harness(
        |ui, selected| {
            let rect = egui::Rect::from_min_size(ui.cursor().min, egui::vec2(235.0, 110.0));
            ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                date_picker_multiple(
                    ui,
                    Id::unique("multiple-date-count"),
                    "Select date",
                    month,
                    selected,
                    DateMultipleOptions {
                        calendar: DatePickerBehavior {
                            need_confirm: true,
                            ..Default::default()
                        },
                        max_tag_count: DateTagCount::Responsive,
                        ..Default::default()
                    },
                );
            });
        },
        days.to_vec(),
    );
    assert!(multiple.query_by_label("Remove 2026-11-01").is_some());
    assert!(multiple.query_by_label("Remove 2026-11-03").is_none());
    click(&mut multiple, "Select date");
    click(&mut multiple, "8");
    assert_eq!(multiple.state(), &days);
    click(&mut multiple, "Set dates");
    assert_eq!(
        multiple.state(),
        &[days[0], days[1], days[2], month.with_day(8).unwrap()]
    );
}

/// Toggle whole weeks, months, quarters and years using their own calendar panels.
#[test]
fn date_multiple_selects_week_month_quarter_and_year_periods() {
    use egui_antd::DatePanel;
    let date = |year, month, day| Date::from_ymd_opt(year, month, day).unwrap();
    let month = date(2026, 11, 1);
    for (panel, first, second, expected) in [
        (DatePanel::Week, "Week 47", "Week 48", date(2026, 11, 22)),
        (DatePanel::Month, "June", "November", date(2026, 11, 1)),
        (DatePanel::Quarter, "Q2", "Q4", date(2026, 10, 1)),
        (DatePanel::Year, "2025", "2027", date(2027, 1, 1)),
    ] {
        let mut multiple = temporal_harness(
            |ui, selected| {
                typography(ui, TextKind::Title, "DatePicker");
                ui.add_space(18.0);
                date_picker_multiple(
                    ui,
                    Id::unique("multiple-periods"),
                    "Select periods",
                    month,
                    selected,
                    DateMultipleOptions {
                        panel,
                        ..Default::default()
                    },
                );
            },
            Vec::new(),
        );
        click(&mut multiple, "Select periods");
        click(&mut multiple, first);
        click(&mut multiple, second);
        if panel == DatePanel::Month {
            capture(&mut multiple, "date-picker", "112-multiple-months");
        }
        click(&mut multiple, first);
        click_blank(&mut multiple);
        assert_eq!(multiple.state(), &[expected], "{panel:?}");
    }
}

/// Restore independent range defaults when reopening either field or confirming the start.
#[test]
fn date_range_default_picker_months_reset_on_endpoint_switch() {
    let date = |year, month, day| Date::from_ymd_opt(year, month, day).unwrap();
    let start = date(2026, 2, 15);
    let end = date(2027, 8, 20);
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker_with(
                ui,
                Id::unique("range-default-picker-months"),
                ["Start date", "End date"],
                date(2026, 11, 1),
                selected,
                DatePickerOptions {
                    min: Some(date(2024, 6, 1)),
                    max: Some(date(2028, 3, 1)),
                    ..Default::default()
                },
                DateRangeBehavior {
                    default_picker_months: [Some(start), Some(end)],
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    range.get_by_label("Feb 2026");
    range.get_by_label("Mar 2026");
    capture(&mut range, "date-picker", "140-range-default-start");
    click(&mut range, "Next month");
    range.get_by_label("Apr 2026");
    click_blank(&mut range);
    click(&mut range, "End date");
    range.get_by_label("Aug 2027");
    click_blank(&mut range);
    click(&mut range, "Start date");
    range.get_by_label("Feb 2026");
    click(&mut range, "15");
    assert_eq!(*range.state(), [None; 2]);
    assert!(range.get_by_label("End date").is_focused());
    range.get_by_label("Aug 2027");
    range.get_by_label("Sep 2027");
    capture(&mut range, "date-picker", "142-range-default-end");
    click(&mut range, "20");
    assert_eq!(*range.state(), [Some(start), Some(end)]);
    click(&mut range, "2026-02-15");
    click(&mut range, "2027-08-20");
    range.get_by_label("Aug 2027");
    click(&mut range, "2026-02-15");
    range.get_by_label("Feb 2026");
    assert_eq!(*range.state(), [Some(start), Some(end)]);
}

/// Apply independent month and clock defaults when confirming the first timestamp.
#[test]
fn date_time_range_default_picker_months_reset_on_endpoint_switch() {
    let date = |year, month, day| Date::from_ymd_opt(year, month, day).unwrap();
    let start = date(2026, 2, 15);
    let end = date(2027, 8, 20);
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker_configured(
                ui,
                Id::unique("datetime-default-picker-months"),
                ["Start date", "End date"],
                date(2026, 11, 1),
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        date: DatePickerOptions {
                            min: Some(date(2024, 6, 1)),
                            max: Some(date(2028, 3, 1)),
                            ..Default::default()
                        },
                        time: TimePickerOptions {
                            show_seconds: false,
                            minute_step: 15,
                            ..Default::default()
                        },
                        format: "%Y-%m-%d %H:%M",
                        ..Default::default()
                    },
                    default_open_times: Some([
                        Time::from_hms_opt(9, 0, 0).unwrap(),
                        Time::from_hms_opt(10, 0, 0).unwrap(),
                    ]),
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    default_picker_months: [Some(start), Some(end)],
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    range.get_by_label("Feb 2026");
    capture(&mut range, "date-picker", "144-datetime-default-start");
    click(&mut range, "15");
    click(&mut range, "Set start date and time");
    assert_eq!(*range.state(), [None; 2]);
    assert!(range.get_by_label("End date").is_focused());
    range.get_by_label("Aug 2027");
    capture(&mut range, "date-picker", "146-datetime-default-end");
    click(&mut range, "20");
    click(&mut range, "Set end date and time");
    assert_eq!(
        *range.state(),
        [start.and_hms_opt(9, 0, 0), end.and_hms_opt(10, 0, 0)]
    );
    click(&mut range, "2027-08-20 10:00");
    range.get_by_label("Aug 2027");
    click(&mut range, "2026-02-15 09:00");
    range.get_by_label("Feb 2026");
}

/// Jump from the right title into a single period grid and return to a two-month range.
#[test]
fn date_range_heading_jumps_from_either_month_without_committing() {
    let date = |year, month, day| Date::from_ymd_opt(year, month, day).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker_with(
                ui,
                Id::unique("range-jump"),
                ["Start date", "End date"],
                date(2026, 11, 1),
                selected,
                DatePickerOptions {
                    min: Some(date(2024, 6, 1)),
                    max: Some(date(2028, 3, 1)),
                    ..Default::default()
                },
                DateRangeBehavior::default(),
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    let years = range.get_all_by_label("Choose year").collect::<Vec<_>>();
    assert_eq!(years.len(), 2);
    years[1].click();
    range.run_steps(4);
    assert!(range.query_by_label("Nov 2026").is_none());
    assert!(range.get_by_label("2023").accesskit_node().is_disabled());
    capture(&mut range, "date-picker", "136-range-header-year");
    click(&mut range, "Choose decade");
    assert!(
        range
            .get_by_label("2030-2039")
            .accesskit_node()
            .is_disabled()
    );
    range.hover_at(egui::pos2(680.0, 530.0));
    range.run_steps(3);
    capture(&mut range, "date-picker", "156-range-header-decade");
    click(&mut range, "2020-2029");
    assert_eq!(*range.state(), [None; 2]);
    click(&mut range, "2027");
    assert!(range.query_by_label("2027-11-01").is_some());
    range.hover_at(egui::pos2(680.0, 530.0));
    range.run_steps(3);
    capture(&mut range, "date-picker", "138-range-header-month");
    click(&mut range, "February");
    assert!(range.query_by_label("Feb 2027").is_some());
    assert!(range.query_by_label("Mar 2027").is_some());
    assert!(range.query_by_label("2027-02-01").is_some());
    assert_eq!(*range.state(), [None; 2]);
    click(&mut range, "15");
    assert_eq!(*range.state(), [None; 2]);
    click(&mut range, "20");
    assert_eq!(
        *range.state(),
        [Some(date(2027, 2, 15)), Some(date(2027, 2, 20))]
    );

    click(&mut range, "2027-02-15");
    let months = range.get_all_by_label("Choose month").collect::<Vec<_>>();
    months[0].click();
    range.run_steps(4);
    assert!(range.query_by_label("February").is_some());
    range.key_press(egui::Key::Escape);
    range.run_steps(4);
    assert!(range.query_by_label("February").is_none());
    assert_eq!(
        *range.state(),
        [Some(date(2027, 2, 15)), Some(date(2027, 2, 20))]
    );
}

/// Render a custom date marker in each mode before selecting a day.
#[test]
fn date_picker_custom_cells_keep_navigation_and_selection() {
    use egui_antd::{DateCellInfo, DateCellMode};

    let start = Date::from_ymd_opt(2026, 11, 1).unwrap();
    let mut picker = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let render = |ui: &mut Ui, info: DateCellInfo<'_>| {
                assert_eq!(info.endpoint, None);
                let marked = match info.mode {
                    DateCellMode::Day => info.date.day() == 15 && !info.spill,
                    DateCellMode::Month => info.date.month() == 11,
                    DateCellMode::Year => info.date.year() == 2026,
                    DateCellMode::Decade => info.date.year() == 2020,
                };
                paint_custom_date_label(ui, info, marked);
            };
            date_picker_with(
                ui,
                Id::unique("custom-date-cells"),
                "Select date",
                start,
                selected,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    cell_render: Some(&render),
                    ..Default::default()
                },
            );
        },
        None,
    );
    click(&mut picker, "Select date");
    let day = picker.get_by_label("15").rect();
    let shot = capture(&mut picker, "date-picker", "158-custom-date-cell");
    assert_date_marker(&shot, day);
    click(&mut picker, "Choose year");
    let year = picker.get_by_label("2026").rect();
    let shot = capture(&mut picker, "date-picker", "160-custom-date-year-cell");
    assert_date_marker(&shot, year);
    click(&mut picker, "Choose decade");
    let decade = picker.get_by_label("2020-2029").rect();
    let shot = capture(&mut picker, "date-picker", "162-custom-date-decade-cell");
    assert_date_marker(&shot, decade);
    click(&mut picker, "2020-2029");
    click(&mut picker, "2026");
    let month = picker.get_by_label("November").rect();
    let shot = capture(&mut picker, "date-picker", "164-custom-date-month-cell");
    assert_date_marker(&shot, month);
    click(&mut picker, "November");
    assert_eq!(*picker.state(), None);
    click(&mut picker, "15");
    assert_eq!(*picker.state(), start.with_day(15));
}

/// Render the active endpoint in both panes, then commit the two chosen dates.
#[test]
fn date_range_custom_cells_follow_active_endpoint() {
    use egui_antd::{DateCellInfo, DateCellMode, DateRangeEndpoint};

    let start = Date::from_ymd_opt(2026, 11, 1).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let render = |ui: &mut Ui, info: DateCellInfo<'_>| {
                let marked = info.mode == DateCellMode::Day
                    && info.endpoint == Some(DateRangeEndpoint::End)
                    && info.date.day() == 20
                    && !info.spill;
                paint_custom_date_label(ui, info, marked);
            };
            date_range_picker_with(
                ui,
                Id::unique("custom-range-cells"),
                ["Start date", "End date"],
                start,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    cell_render: Some(&render),
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    click(&mut range, "15");
    range.hover_at(egui::pos2(680.0, 530.0));
    range.run_steps(3);
    let left = range.get_by_label("20").rect();
    let right = range.get_by_label("2026-12-20").rect();
    let shot = capture(&mut range, "date-picker", "166-range-custom-date-cells");
    assert_date_marker(&shot, left);
    assert_date_marker(&shot, right);
    assert_eq!(*range.state(), [None; 2]);
    click(&mut range, "20");
    assert_eq!(*range.state(), [start.with_day(15), start.with_day(20)]);
}

/// Requests leave a controlled view in place until the host applies them.
#[test]
fn date_picker_controlled_panel_accepts_and_rejects_navigation() {
    use egui_antd::DatePanelMode;

    let november = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let december = Date::from_ymd_opt(2026, 12, 15).unwrap();
    let mut picker = temporal_harness(
        |ui, (selected, date, mode, requests)| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let notify = |view, mode| requests.borrow_mut().push((view, mode));
            date_picker_with(
                ui,
                Id::unique("controlled-date-panel"),
                "Select date",
                november,
                selected,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    picker_value: Some(*date),
                    mode: Some(*mode),
                    on_panel_change: Some(&notify),
                    ..Default::default()
                },
            );
        },
        (
            None,
            november,
            DatePanelMode::Day,
            std::cell::RefCell::<Vec<_>>::default(),
        ),
    );
    click(&mut picker, "Select date");
    click(&mut picker, "Next month");
    assert_eq!(
        &*picker.state().3.borrow(),
        &[(december, DatePanelMode::Day)]
    );
    assert!(picker.query_by_label("Dec 2026").is_none());
    picker.get_by_label("Nov 2026");
    picker.state_mut().1 = december;
    picker.run_steps(4);
    picker.get_by_label("Dec 2026");
    click(&mut picker, "Choose month");
    assert_eq!(
        picker.state().3.borrow().last(),
        Some(&(december, DatePanelMode::Month))
    );
    picker.get_by_label("Dec 2026");
    picker.state_mut().2 = DatePanelMode::Month;
    picker.run_steps(4);
    click(&mut picker, "February");
    let february = Date::from_ymd_opt(2026, 2, 15).unwrap();
    assert_eq!(
        picker.state().3.borrow().last(),
        Some(&(february, DatePanelMode::Day))
    );
    picker.get_by_label("February");
    assert_eq!(picker.state().0, None);
    capture(&mut picker, "date-picker", "168-controlled-date-month");
    picker.state_mut().1 = february;
    picker.state_mut().2 = DatePanelMode::Day;
    picker.run_steps(4);
    click(&mut picker, "15");
    assert_eq!(picker.state().0, february.with_day(15));
}

/// A range renders separate host-provided views and reports only the active endpoint.
#[test]
fn date_range_controlled_panels_follow_the_active_endpoint() {
    use egui_antd::{DatePanelMode, DateRangeEndpoint};

    let start = Date::from_ymd_opt(2026, 11, 1).unwrap();
    let end = Date::from_ymd_opt(2027, 2, 1).unwrap();
    let mut range = temporal_harness(
        |ui, (selected, dates, modes, requests)| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let notify = |endpoint, date, mode| requests.borrow_mut().push((endpoint, date, mode));
            date_range_picker_with(
                ui,
                Id::unique("controlled-range-panels"),
                ["Start date", "End date"],
                start,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    picker_value: dates.map(Some),
                    mode: modes.map(Some),
                    on_panel_change: Some(&notify),
                    ..Default::default()
                },
            );
        },
        (
            [None; 2],
            [start, end],
            [DatePanelMode::Day, DatePanelMode::Month],
            std::cell::RefCell::<Vec<_>>::default(),
        ),
    );
    click(&mut range, "Start date");
    range.get_by_label("Nov 2026");
    range.get_by_label("Dec 2026");
    click(&mut range, "15");
    range.get_by_label("February");
    assert_eq!(range.state().0, [None; 2]);
    click(&mut range, "March");
    let march = Date::from_ymd_opt(2027, 3, 1).unwrap();
    assert_eq!(
        &*range.state().3.borrow(),
        &[(DateRangeEndpoint::End, march, DatePanelMode::Day)]
    );
    assert!(range.query_by_label("Mar 2027").is_none());
    range.get_by_label("February");
    assert_eq!(range.state().0, [None; 2]);
    range.state_mut().1[1] = march;
    range.state_mut().2[1] = DatePanelMode::Day;
    range.run_steps(4);
    range.get_by_label("Mar 2027");
    range.get_by_label("Apr 2027");
    range.hover_at(egui::pos2(680.0, 530.0));
    range.run_steps(3);
    capture(&mut range, "date-picker", "170-controlled-range-end");
    click(&mut range, "20");
    assert_eq!(range.state().0, [start.with_day(15), march.with_day(20)]);
}

/// Preserve the native date label color and add a green dot when requested.
fn paint_custom_date_label(ui: &mut Ui, info: egui_antd::DateCellInfo<'_>, marked: bool) {
    let rect = ui.max_rect();
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        info.label,
        egui::FontId::proportional(14.0),
        info.color,
    );
    if marked {
        ui.painter().circle_filled(
            rect.center_bottom() - egui::vec2(0.0, 3.0),
            2.0,
            Theme::current(ui).success.normal,
        );
    }
}

/// Require the custom marker inside the lower half of the original date target.
fn assert_date_marker(frame: &RgbaImage, rect: egui::Rect) {
    let x = rect.center().x as u32;
    assert!((4..=11).any(
        |offset| frame.get_pixel(x, rect.center().y as u32 + offset).0
            == Theme::LIGHT.success.normal.to_array()
    ));
}

/// Use a shared two-month popup to preview, commit and clear an ordered range.
#[test]
fn date_range_previews_and_commits_across_two_months() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = Date::from_ymd_opt(2026, 12, 3).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker(
                ui,
                Id::unique("date-range"),
                ["Start date", "End date"],
                start,
                selected,
                DatePickerOptions {
                    min: Date::from_ymd_opt(2026, 11, 10),
                    max: Date::from_ymd_opt(2026, 12, 20),
                    format: "%d/%m/%Y",
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    range.get_by_label("Nov 2026");
    range.get_by_label("Dec 2026");
    assert!(
        range
            .get_by_label("Previous month")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        range
            .get_by_label("Next month")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut range, "15");
    assert_eq!(*range.state(), [Some(start), None]);
    assert!(range.get_by_label("End date").is_focused());
    assert!(range.get_by_label("14").accesskit_node().is_disabled());
    let target = range.get_by_label("2026-12-03").rect();
    let intermediate = range.get_by_label("2026-12-02").rect();
    range.hover_at(target.center());
    range.run_steps(4);
    assert_eq!(*range.state(), [Some(start), None]);
    let frame = capture(&mut range, "date-picker", "90-range-preview");
    let y = intermediate.center().y as u32 + 8;
    let x = intermediate.center().x as u32;
    assert_eq!(
        frame.get_pixel(x, y).0,
        Theme::LIGHT.primary.background.to_array()
    );
    // The hovered end has a square inner corner and leaves the following half-cell white.
    assert_eq!(
        frame.get_pixel((target.center().x - 11.0) as u32, y - 19).0,
        Theme::LIGHT.primary.normal.to_array()
    );
    assert_eq!(
        frame.get_pixel((target.center().x + 14.0) as u32, y).0,
        Color32::WHITE.to_array()
    );
    click(&mut range, "2026-12-03");
    assert_eq!(*range.state(), [Some(start), Some(end)]);
    assert!(range.query_by_label("Dec 2026").is_none());
    click(&mut range, "15/11/2026");
    range.hover_at(egui::pos2(690.0, 528.0));
    range.run_steps(4);
    let frame = capture(&mut range, "date-picker", "92-range-selected");
    assert_eq!(
        frame.get_pixel(x, y).0,
        Theme::LIGHT.primary.background.to_array()
    );
    let endpoint = range.get_by_label("15").rect();
    assert_eq!(
        frame
            .get_pixel(
                endpoint.center().x as u32,
                (endpoint.center().y + 8.0) as u32
            )
            .0,
        Theme::LIGHT.primary.normal.to_array()
    );
    range.key_press(egui::Key::Escape);
    range.run_steps(3);
    assert!(range.query_by_label("Dec 2026").is_none());
    click(&mut range, "Clear date range");
    assert_eq!(*range.state(), [None, None]);
}

/// Paint a short range separator with its own accessible text. Example: November 15 to November 20.
fn paint_range_separator(ui: &mut Ui) {
    egui_antd::paint_text(
        ui,
        "to",
        egui::FontId::proportional(14.0),
        Theme::current(ui).primary.normal,
    );
}

/// Select dates by clicking a custom separator. Example: November 15–20 becomes November 16–21.
#[test]
fn date_range_custom_separator_opens_and_clears() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = start.with_day(20).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker_with(
                ui,
                Id::unique("custom-separator-date-range"),
                ["Start date", "End date"],
                start,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    separator: Some(&paint_range_separator),
                    ..Default::default()
                },
            );
        },
        [Some(start), Some(end)],
    );
    let separator = range.get_by_label("to").rect();
    assert!(range.get_by_label("2026-11-15").rect().max.x < separator.min.x);
    assert!(separator.max.x < range.get_by_label("2026-11-20").rect().min.x);
    click_separator(&mut range);
    assert!(range.get_by_label("2026-11-15").is_focused());
    let frame = capture(&mut range, "date-picker", "148-custom-separator");
    // A blue glyph in the gap verifies the callback reached the rendered frame.
    assert!((separator.min.y as u32..separator.max.y as u32).any(|y| {
        (separator.min.x as u32..separator.max.x as u32).any(|x| {
            let [red, _, blue, _] = frame.get_pixel(x, y).0;
            blue.saturating_sub(red) > 80
        })
    }));
    click(&mut range, "16");
    assert!(range.get_by_label("2026-11-20").is_focused());
    click_separator(&mut range);
    assert!(range.get_by_label("2026-11-20").is_focused());
    click(&mut range, "21");
    assert_eq!(*range.state(), [start.with_day(16), end.with_day(21)]);
    click(&mut range, "Clear date range");
    assert_eq!(*range.state(), [None; 2]);
}

/// Skip a disabled start when the separator is clicked. Example: update only November 20 at 10:00.
#[test]
fn date_time_range_custom_separator_skips_disabled_start() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let locked = start.and_hms_opt(9, 0, 0);
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker_configured(
                ui,
                Id::unique("custom-separator-date-time-range"),
                ["Start date", "End date"],
                start,
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        calendar: DatePickerBehavior {
                            allow_clear: true,
                            ..Default::default()
                        },
                        default_open_time: Time::from_hms_opt(9, 0, 0).unwrap(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    separator: Some(&paint_range_separator),
                    disabled: [true, false],
                    input_read_only: true,
                    ..Default::default()
                },
            );
        },
        [locked, None],
    );
    assert!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .is_disabled()
    );
    click_separator(&mut range);
    assert!(range.get_by_label("End date").is_focused());
    assert_eq!(range.get_by_label("End date").rect().width(), 161.0);
    let first = range.get_by_label("15").rect().center();
    let intermediate = range.get_by_label("16").rect().center();
    let last = range.get_by_label("20").rect().center();
    range.hover_at(last);
    range.run_steps(4);
    assert_eq!(*range.state(), [locked, None]);
    assert_eq!(
        range
            .get_by_label("End date")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-11-20 09:00:00")
    );
    assert!(
        range
            .get_by_label("Set end date and time")
            .accesskit_node()
            .is_disabled()
    );
    let hovered = capture(&mut range, "date-picker", "152-date-time-range-hover");
    for (point, color) in [
        (first, Theme::LIGHT.primary.normal),
        (intermediate, Theme::LIGHT.primary.background),
        (last, Theme::LIGHT.primary.normal),
    ] {
        assert_eq!(
            hovered.get_pixel(point.x as u32, (point.y + 9.0) as u32).0,
            color.to_array()
        );
    }
    range.hover_at(egui::pos2(700.0, 500.0));
    range.run_steps(4);
    assert_eq!(
        range.get_by_label("End date").accesskit_node().value(),
        None
    );
    click(&mut range, "20");
    range.hover_at(egui::pos2(700.0, 500.0));
    range.run_steps(4);
    let selected = capture(&mut range, "date-picker", "150-date-time-custom-separator");
    assert_eq!(
        selected
            .get_pixel(intermediate.x as u32, (intermediate.y + 9.0) as u32)
            .0,
        Theme::LIGHT.primary.background.to_array()
    );
    click(&mut range, "Hour 10");
    click(&mut range, "Set end date and time");
    assert_eq!(
        *range.state(),
        [locked, start.with_day(20).unwrap().and_hms_opt(10, 0, 0)]
    );
    click(&mut range, "Clear date and time range");
    assert_eq!(*range.state(), [locked, None]);
}

/// Send a pointer click at the visible separator. Example: click the center of “to”.
fn click_separator<T>(range: &mut Harness<'_, T>) {
    let point = range.get_by_label("to").rect().center();
    range.hover_at(point);
    for pressed in [true, false] {
        range.event(egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        range.run_steps(2);
    }
}

/// Preview a single-date shortcut, then resolve its current value and submit without OK.
#[test]
fn date_picker_single_presets_preview_and_commit() {
    use egui_antd::{DatePreset, DatePresetValue};
    use std::cell::Cell;

    let day = |day| Date::from_ymd_opt(2026, 11, day).unwrap();
    let dynamic = Cell::new(day(18));
    let calls = Cell::new(0);
    let mut picker = temporal_harness(
        |ui, (selected, commits)| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let last_week = || {
                calls.set(calls.get() + 1);
                dynamic.get()
            };
            let presets = [
                DatePreset {
                    label: "Yesterday",
                    value: DatePresetValue::Date(day(24)),
                },
                DatePreset {
                    label: "Last Week",
                    value: DatePresetValue::Dynamic(&last_week),
                },
                DatePreset {
                    label: "Last Month",
                    value: DatePresetValue::Date(Date::from_ymd_opt(2026, 10, 25).unwrap()),
                },
                DatePreset {
                    label: "Disabled date",
                    value: DatePresetValue::Date(day(10)),
                },
            ];
            if date_picker_with(
                ui,
                Id::unique("single-date-presets"),
                "Select date",
                day(25),
                selected,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    disabled_date: Some(&|date| date == day(10)),
                    need_confirm: true,
                    allow_clear: true,
                    presets: &presets,
                    ..Default::default()
                },
            )
            .changed()
            {
                *commits += 1;
            }
        },
        (Some(day(25)), 0),
    );
    click(&mut picker, "2026-11-25");
    assert_eq!(calls.get(), 0);
    let preset = picker.get_by_label("Last Week").rect();
    let calendar = picker.get_by_label("18").rect();
    assert!(preset.right() < calendar.left());
    picker.hover_at(preset.center());
    picker.run_steps(4);
    picker.get_by_label("2026-11-18");
    assert_eq!(*picker.state(), (Some(day(25)), 0));
    assert_eq!(calls.get(), 1);
    capture(&mut picker, "date-picker", "178-single-presets-hover");
    picker.hover_at(egui::pos2(700.0, 560.0));
    picker.run_steps(4);
    picker.get_by_label("2026-11-25");
    click(&mut picker, "Disabled date");
    assert_eq!(*picker.state(), (Some(day(25)), 0));
    picker.get_by_label("Set date");
    picker.hover_at(preset.center());
    picker.run_steps(4);
    assert_eq!(calls.get(), 2);
    dynamic.set(day(19));
    click(&mut picker, "Last Week");
    assert_eq!(*picker.state(), (Some(day(19)), 1));
    assert_eq!(calls.get(), 3);
    assert!(picker.query_by_label("Last Week").is_none());
    picker.hover_at(egui::pos2(700.0, 560.0));
    picker.run_steps(4);
    capture(&mut picker, "date-picker", "180-single-presets-selected");
    click(&mut picker, "2026-11-19");
    click(&mut picker, "Yesterday");
    assert_eq!(*picker.state(), (Some(day(24)), 2));
}

/// Activate a dynamic preset and commit a one-sided range according to the caller's options.
#[test]
fn date_range_previews_presets_and_supports_an_open_end() {
    let november = |day| Date::from_ymd_opt(2026, 11, day);
    let december = |day| Date::from_ymd_opt(2026, 12, day);
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let preset = || [november(20), november(25)];
            let presets = [
                DateRangePreset {
                    label: "Review week",
                    value: DateRangePresetValue::Dynamic(&preset),
                },
                DateRangePreset {
                    label: "Out of bounds",
                    value: DateRangePresetValue::Dates([november(1), november(8)]),
                },
            ];
            date_range_picker_with(
                ui,
                Id::unique("preset-date-range"),
                ["Start date", "Till now"],
                november(15).unwrap(),
                selected,
                DatePickerOptions {
                    min: november(10),
                    max: december(20),
                    format: "%d/%m/%Y",
                    ..Default::default()
                },
                DateRangeBehavior {
                    allow_empty: [false, true],
                    disabled_date: Some(&|date, from| {
                        from.is_some_and(|from| (date - from).num_days().abs() > 6)
                    }),
                    presets: &presets,
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    assert!(
        range
            .get_by_label("Out of bounds")
            .accesskit_node()
            .is_disabled()
    );
    let preset = range.get_by_label("Review week").rect().center();
    range.hover_at(preset);
    range.run_steps(4);
    assert_eq!(*range.state(), [None; 2]);
    capture(&mut range, "date-picker", "102-range-presets");
    click(&mut range, "Review week");
    assert_eq!(*range.state(), [november(20), november(25)]);
    click(&mut range, "Clear date range");
    click(&mut range, "Start date");
    click(&mut range, "15");
    assert!(range.get_by_label("22").accesskit_node().is_disabled());
    click_blank(&mut range);
    assert_eq!(*range.state(), [november(15), None]);
}

/// Leave an optional end empty and later fill it without replacing the committed start.
#[test]
fn date_range_can_commit_a_start_without_an_end() {
    let initial = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut harness = temporal_harness(
        |ui, selected| {
            date_range_picker_with(
                ui,
                Id::unique("open ended date range"),
                ["Start Date", "Till Now"],
                initial,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    allow_empty: [false, true],
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut harness, "Start Date");
    click(&mut harness, "15");
    click_blank(&mut harness);
    assert_eq!(*harness.state(), [Some(initial), None]);
    harness.get_by_label("Till Now");
    capture(&mut harness, "date-picker", "232-open-date-end");
    click(&mut harness, "Till Now");
    click(&mut harness, "2026-12-16");
    click_blank(&mut harness);
    assert_eq!(
        *harness.state(),
        [Some(initial), Date::from_ymd_opt(2026, 12, 16)]
    );
}

/// Reject a calendar cell and a preset outside the same six-month selection window.
#[test]
fn date_range_rejects_dates_outside_six_months() {
    let start = Date::from_ymd_opt(2026, 6, 15).unwrap();
    let last_month = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let last_day = last_month.with_day(30).unwrap();
    let outside = last_day.succ_opt().unwrap();
    let mut harness = temporal_harness(
        |ui, range| {
            let six_month_limit = |candidate: Date, from: Option<Date>| {
                let month_index = |date: Date| date.year() * 12 + date.month0() as i32;
                from.is_some_and(|start| (month_index(candidate) - month_index(start)).abs() > 5)
            };
            date_range_picker_with(
                ui,
                Id::unique("six month range"),
                ["Start date", "End date"],
                start,
                range,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    default_picker_months: [None, Some(last_month)],
                    disabled_date: Some(&six_month_limit),
                    presets: &[DateRangePreset {
                        label: "Seven months",
                        value: DateRangePresetValue::Dates([Some(start), Some(outside)]),
                    }],
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut harness, "Start date");
    assert!(
        harness
            .get_by_label("Seven months")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut harness, "Seven months");
    assert_eq!(*harness.state(), [None; 2]);
    click(&mut harness, "15");
    assert!(
        harness
            .get_by_label("2026-12-01")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut harness, "2026-12-01");
    assert_eq!(*harness.state(), [None; 2]);
    click(&mut harness, "30");
    assert_eq!(*harness.state(), [Some(start), Some(last_day)]);
}

/// Keep crossed edits local until submission, then sort both dates in the controlled value.
#[test]
fn date_range_sorts_crossed_endpoints_on_submit() {
    let november = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let december = |day| Date::from_ymd_opt(2026, 12, day);
    let original = [Some(november), december(3)];
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker_with(
                ui,
                Id::unique("ordered-date-range"),
                ["Start date", "End date"],
                november,
                selected,
                DatePickerOptions {
                    min: Date::from_ymd_opt(2026, 11, 10),
                    max: december(20),
                    format: "%d/%m/%Y",
                    ..Default::default()
                },
                DateRangeBehavior {
                    order: DateRangeOrder::default(),
                    ..Default::default()
                },
            );
        },
        original,
    );
    click(&mut range, "15/11/2026");
    let candidate = range.get_by_label("2026-12-10");
    assert!(!candidate.accesskit_node().is_disabled());
    range.hover_at(candidate.rect().center());
    range.run_steps(4);
    capture(&mut range, "date-picker", "94-range-cross-preview");
    click(&mut range, "2026-12-10");
    assert_eq!(*range.state(), original);
    assert!(range.get_by_label("03/12/2026").is_focused());
    range.get_by_label("10/12/2026");
    range.hover_at(egui::pos2(690.0, 528.0));
    range.run_steps(4);
    capture(&mut range, "date-picker", "96-range-cross-result");
    click(&mut range, "2026-12-08");
    let ordered = [december(8), december(10)];
    assert_eq!(*range.state(), ordered);
    assert!(range.query_by_label("Dec 2026").is_none());
    capture(&mut range, "date-picker", "98-range-cross-confirmed");

    click(&mut range, "08/12/2026");
    click(&mut range, "2026-12-12");
    range.key_press(egui::Key::Escape);
    range.run_steps(4);
    assert_eq!(*range.state(), ordered);
    assert!(range.query_by_label("Dec 2026").is_none());
    range.get_by_label("08/12/2026");

    click(&mut range, "08/12/2026");
    click(&mut range, "2026-12-12");
    click_blank(&mut range);
    assert_eq!(*range.state(), [december(10), december(12)]);
    assert!(range.query_by_label("Dec 2026").is_none());
}

/// Keep crossed dates and timestamps in field order when automatic sorting is disabled.
#[test]
fn date_and_date_time_range_can_preserve_field_order() {
    let start = Date::from_ymd_opt(2026, 11, 18).unwrap();
    let end = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut date = temporal_harness(
        |ui, selected| {
            date_range_picker_with(
                ui,
                Id::unique("preserved-date-range"),
                ["Start", "End"],
                start,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    order: DateRangeOrder::Preserve,
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut date, "Start");
    click(&mut date, "18");
    click(&mut date, "15");
    assert_eq!(*date.state(), [Some(start), Some(end)]);
    let mut timestamp = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker_configured(
                ui,
                Id::unique("preserved-timestamp-range"),
                ["Start date", "End date"],
                start,
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        time: TimePickerOptions {
                            show_seconds: false,
                            minute_step: 15,
                            ..Default::default()
                        },
                        default_open_time: Time::from_hms_opt(9, 0, 0).unwrap(),
                        format: "%Y-%m-%d %H:%M",
                        ..DateTimeRangeOptions::default().picker
                    },
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    order: DateRangeOrder::Preserve,
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut timestamp, "Start date");
    click(&mut timestamp, "18");
    click(&mut timestamp, "Set start date and time");
    click(&mut timestamp, "15");
    click(&mut timestamp, "Set end date and time");
    assert_eq!(
        *timestamp.state(),
        [start.and_hms_opt(9, 0, 0), end.and_hms_opt(9, 0, 0)]
    );
    capture(
        &mut timestamp,
        "date-picker",
        "120-date-time-order-disabled",
    );
}

/// Dismiss a popup with a pointer click outside its surface.
fn click_blank<T>(harness: &mut Harness<'_, T>) {
    let outside = egui::pos2(680.0, 570.0);
    for pressed in [true, false] {
        harness.event(egui::Event::PointerButton {
            pos: outside,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        harness.run_steps(2);
    }
}

/// Confirm the empty field's opening value and keep the disabled field inert.
#[test]
fn time_picker_opens_at_midnight_and_blocks_a_disabled_value() {
    let midnight = Time::MIN;
    let disabled = Time::from_hms_opt(12, 8, 23);
    let mut harness = temporal_harness(
        |ui, (value, locked)| {
            time_picker_with(
                ui,
                Id::unique("basic time example"),
                "Select time",
                value,
                TimePickerOptions::default(),
                TimePickerBehavior {
                    default_open_value: Some(midnight),
                    ..Default::default()
                },
            );
            ui.add_space(8.0);
            time_picker_with(
                ui,
                Id::unique("disabled time example"),
                "Disabled time",
                locked,
                TimePickerOptions {
                    enabled: false,
                    ..Default::default()
                },
                TimePickerBehavior::default(),
            );
        },
        (None, disabled),
    );
    let locked = harness.get_by_label("12:08:23");
    assert!(locked.accesskit_node().is_disabled());
    locked.click();
    harness.run_steps(4);
    assert!(harness.query_by_label("Set time").is_none());
    capture(&mut harness, "time-picker", "104-disabled-field");
    click(&mut harness, "Select time");
    assert!(
        !harness
            .get_by_label("Set time")
            .accesskit_node()
            .is_disabled()
    );
    assert_eq!(harness.state().0, None);
    capture(&mut harness, "time-picker", "102-default-open-time");
    click(&mut harness, "Set time");
    assert_eq!(harness.state().0, Some(midnight));
    assert_eq!(harness.state().1, disabled);
}

/// Exercise the 15-minute and 10-second steps and the hour and minute format.
#[test]
fn time_picker_respects_the_official_interval_and_format_examples() {
    let noon = Time::from_hms_opt(12, 8, 0);
    let mut time = temporal_harness(
        |ui, (interval, compact)| {
            time_picker_with(
                ui,
                Id::unique("interval example"),
                "Select time",
                interval,
                TimePickerOptions {
                    minute_step: 15,
                    second_step: 10,
                    ..Default::default()
                },
                TimePickerBehavior::default(),
            );
            ui.add_space(40.0);
            time_picker_with(
                ui,
                Id::unique("hour and minute example"),
                "Choose time",
                compact,
                TimePickerOptions {
                    format: "%H:%M",
                    show_seconds: false,
                    ..Default::default()
                },
                TimePickerBehavior::default(),
            );
        },
        (None, noon),
    );
    click(&mut time, "Select time");
    click(&mut time, "Hour 03");
    click(&mut time, "Minute 30");
    click(&mut time, "Second 20");
    assert!(time.query_by_label("Minute 20").is_none());
    assert!(time.query_by_label("Second 15").is_none());
    assert_eq!(time.state().0, None);
    capture(&mut time, "time-picker", "98-interval-options");
    click(&mut time, "Set time");
    assert_eq!(time.state().0, Time::from_hms_opt(3, 30, 20));
    click(&mut time, "12:08");
    assert!(time.query_by_label("Second 00").is_none());
    time.get_by_label("Minute 08");
    capture(&mut time, "time-picker", "100-hour-and-minute");
    click(&mut time, "Minute 10");
    click(&mut time, "Set time");
    assert_eq!(time.state().1, Time::from_hms_opt(12, 10, 0));
}

/// Exercise unselected confirmation, local Now, and disabled options. Example: a 03:30 minimum disables 02:00.
#[test]
fn time_picker_disables_invalid_rows_and_offers_current_time() {
    let mut time = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("now-picker"),
                "Choose time",
                selected,
                TimePickerOptions {
                    format: "%H:%M",
                    show_seconds: false,
                    ..Default::default()
                },
                TimePickerBehavior::default(),
            );
        },
        None,
    );
    click(&mut time, "Choose time");
    assert!(time.get_by_label("Set time").accesskit_node().is_disabled());
    let hour = time.get_by_label("Hour 00").rect();
    assert_eq!(hour.size(), egui::vec2(56.0, 28.0));
    capture(&mut time, "time-picker", "50-now");
    let before = Local::now()
        .time()
        .with_second(0)
        .and_then(|time| time.with_nanosecond(0));
    click(&mut time, "Now");
    let after = Local::now()
        .time()
        .with_second(0)
        .and_then(|time| time.with_nanosecond(0));
    assert!([before, after].contains(time.state()));

    let mut bounded = temporal_harness(
        |ui, selected| {
            time_picker_with(
                ui,
                Id::unique("bounded-time"),
                "Choose shift",
                selected,
                TimePickerOptions {
                    minute_step: 15,
                    second_step: 10,
                    min: Time::from_hms_opt(3, 30, 10),
                    max: Time::from_hms_opt(3, 45, 15),
                    ..Default::default()
                },
                TimePickerBehavior::default(),
            );
        },
        None,
    );
    click(&mut bounded, "Choose shift");
    assert!(
        bounded
            .get_by_label("Hour 02")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut bounded, "Hour 03");
    assert!(
        bounded
            .get_by_label("Minute 15")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut bounded, "Minute 30");
    assert!(
        bounded
            .get_by_label("Second 00")
            .accesskit_node()
            .is_disabled()
    );
    assert!(
        bounded
            .get_by_label("Set time")
            .accesskit_node()
            .is_disabled()
    );
    click(&mut bounded, "Second 10");
    click(&mut bounded, "Set time");
    assert_eq!(*bounded.state(), Time::from_hms_opt(3, 30, 10));
}

/// Compare format-based widths and the first time row to the Arial Chrome fixture.
#[cfg(target_os = "macos")]
#[test]
fn time_picker_matches_chrome_intrinsic_geometry() {
    use egui_antd::{Size, TemporalFieldOptions};
    use std::sync::Arc;

    let arial = fs::read("/System/Library/Fonts/Supplemental/Arial.ttf").expect("load Arial");
    let mut time = temporal_harness_with_fonts(
        |ui, (show_panel, sizes)| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            if *show_panel {
                time_picker_with(
                    ui,
                    Id::unique("time-geometry-capture"),
                    "Select time",
                    &mut Time::from_hms_opt(9, 0, 0),
                    TimePickerOptions {
                        format: "%-I:%M:%S %p",
                        ..Default::default()
                    },
                    TimePickerBehavior {
                        use_12_hours: true,
                        ..Default::default()
                    },
                );
                return;
            }
            sizes.clear();
            for (format, use_12_hours) in [
                ("%H:%M", false),
                ("%H:%M:%S", false),
                ("%-I:%M %p", true),
                ("%-I:%M:%S %p", true),
                ("%I:%M:%S %p", true),
            ] {
                for label in [
                    "Select time",
                    "A very long placeholder that must never resize this field",
                ] {
                    ui.horizontal(|ui| {
                        for size in [Size::Small, Size::Middle, Size::Large] {
                            let response = time_picker_with(
                                ui,
                                Id::unique((format, label, sizes.len())),
                                label,
                                &mut None,
                                TimePickerOptions {
                                    format,
                                    field: TemporalFieldOptions {
                                        size: Some(size),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                                TimePickerBehavior {
                                    use_12_hours,
                                    ..Default::default()
                                },
                            );
                            sizes.push(response.rect.width());
                        }
                    });
                }
            }
        },
        (false, Vec::new()),
        move |ctx| {
            let mut fonts = egui::FontDefinitions::default();
            fonts
                .font_data
                .insert("Arial".into(), Arc::new(egui::FontData::from_owned(arial)));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "Arial".into());
            ctx.set_fonts(fonts);
        },
    );
    let widths = &time.state().1;
    for (index, expected) in [
        [110.0, 118.0, 128.0],
        [110.0, 118.0, 128.0],
        [110.0, 118.0, 128.0],
        [117.0, 125.0, 136.0],
        [124.0, 132.0, 144.0],
    ]
    .into_iter()
    .enumerate()
    {
        let measured = &widths[index * 6..index * 6 + 6];
        assert_eq!(measured[..3], measured[3..]);
        for (&actual, expected) in measured.iter().zip(expected) {
            assert!(
                (actual - expected).abs() <= 1.0,
                "format {index}: {actual} vs {expected}"
            );
        }
    }
    time.state_mut().0 = true;
    time.run_steps(4);
    let trigger = time.get_by_label("9:00:00 AM").rect();
    click(&mut time, "9:00:00 AM");
    let hour = time.get_by_label("Hour 09").rect();
    assert_eq!(hour.top() - trigger.bottom(), 12.0);
    assert_eq!(hour.height(), 28.0);
    capture(&mut time, "time-picker", "84-font-geometry");
}

/// Focus and activate a read-only field, then dismiss via the custom footer. Example: 09:00 to 10:15.
#[test]
fn time_picker_read_only_and_extra_footer_are_interactive() {
    let initial = Time::from_hms_opt(9, 0, 0);
    let mut time = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("read-only-single-time"),
                "Choose time",
                selected,
                TimePickerOptions {
                    format: "%H:%M",
                    show_seconds: false,
                    minute_step: 15,
                    ..Default::default()
                },
                TimePickerBehavior {
                    input_read_only: true,
                    allow_clear: true,
                    extra_footer: Some(&|ui| {
                        if ui
                            .add(egui_antd::Button::primary("Close").size(egui_antd::Size::Small))
                            .clicked()
                        {
                            ui.close();
                        }
                    }),
                    ..Default::default()
                },
            );
        },
        initial,
    );
    time.key_press(egui::Key::Tab);
    time.run_steps(4);
    let input = time.get_by_label("Choose time");
    assert!(input.is_focused());
    assert!(input.accesskit_node().is_read_only());
    assert!(time.query_by_label("Hour 10").is_none());
    time.key_press(egui::Key::Enter);
    time.run_steps(4);
    time.get_by_label("Hour 10");
    time.event(egui::Event::Text("23:45".to_owned()));
    time.event(egui::Event::Paste("20:15".to_owned()));
    time.run_steps(4);
    assert_eq!(*time.state(), initial);
    assert_eq!(
        time.get_by_label("Choose time")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("09:00")
    );
    let footer = time.get_by_label("Close").rect();
    let confirmation = time.get_by_label("Set time").rect();
    assert!(footer.bottom() < confirmation.top());
    capture(&mut time, "time-picker", "78-read-only-extra-footer");
    let target = time.get_by_label("Hour 10").rect().center();
    time.hover_at(target);
    time.run_steps(4);
    assert_eq!(*time.state(), initial);
    assert_eq!(
        time.get_by_label("Choose time")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("10:00")
    );
    capture(&mut time, "time-picker", "80-hover-preview");
    time.hover_at(egui::pos2(700.0, 500.0));
    time.run_steps(4);
    assert_eq!(
        time.get_by_label("Choose time")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("09:00")
    );
    click(&mut time, "Hour 10");
    click(&mut time, "Choose time");
    time.get_by_label("Close");
    click(&mut time, "Close");
    assert_eq!(*time.state(), initial);
    assert!(time.query_by_label("Hour 10").is_none());
    click(&mut time, "Choose time");
    click(&mut time, "Hour 10");
    click(&mut time, "Minute 15");
    click(&mut time, "Set time");
    assert_eq!(*time.state(), Time::from_hms_opt(10, 15, 0));
    assert!(time.query_by_label("Close").is_none());
    click(&mut time, "Choose time");
    time.key_press(egui::Key::Escape);
    time.run_steps(4);
    assert!(time.query_by_label("Close").is_none());
    click(&mut time, "Clear time");
    assert_eq!(*time.state(), None);
}

/// Keep the selected value visible when the caller disables hovering previews.
#[test]
fn time_picker_can_disable_hover_preview() {
    let mut time = temporal_harness(
        |ui, selected| {
            time_picker_with(
                ui,
                Id::unique("time-no-hover-preview"),
                "Choose time",
                selected,
                TimePickerOptions {
                    show_seconds: false,
                    format: "%H:%M",
                    ..Default::default()
                },
                TimePickerBehavior {
                    input_read_only: true,
                    preview_on_hover: false,
                    ..Default::default()
                },
            );
        },
        Time::from_hms_opt(9, 0, 0),
    );
    click(&mut time, "Choose time");
    let target = time.get_by_label("Hour 10").rect().center();
    time.hover_at(target);
    time.run_steps(4);
    assert_eq!(
        time.get_by_label("Choose time")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("09:00")
    );
}

/// Draw marked time rows and keep selection on the underlying values. Example: 09:00 AM → 09:15:15 PM.
#[test]
fn time_picker_renders_custom_cells_with_original_interaction() {
    use egui_antd::TimeCellValue;

    let initial = Time::from_hms_opt(9, 0, 0);
    let mut time = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("time-custom-cells"),
                "Choose time",
                selected,
                TimePickerOptions {
                    format: "%-I:%M:%S %p",
                    minute_step: 15,
                    second_step: 15,
                    ..Default::default()
                },
                TimePickerBehavior {
                    use_12_hours: true,
                    disabled_time: Some(&|time| time.second() == 30),
                    cell_render: Some(&|ui, info| {
                        let theme = Theme::current(ui);
                        let rect = ui.max_rect();
                        if matches!(
                            info.value,
                            TimeCellValue::Hour(9)
                                | TimeCellValue::Minute(15)
                                | TimeCellValue::Second(30)
                                | TimeCellValue::Meridiem(true)
                        ) {
                            ui.painter().circle_filled(
                                rect.left_center() + egui::vec2(6.0, 0.0),
                                3.0,
                                if info.enabled {
                                    theme.success.normal
                                } else {
                                    theme.muted
                                },
                            );
                        }
                        ui.painter().text(
                            rect.center(),
                            egui::Align2::CENTER_CENTER,
                            info.label,
                            egui::FontId::proportional(14.0),
                            if info.enabled {
                                theme.text
                            } else {
                                theme.muted
                            },
                        );
                    }),
                    ..Default::default()
                },
            );
        },
        initial,
    );
    click(&mut time, "9:00:00 AM");
    let hour = time.get_by_label("Hour 09");
    assert!(hour.accesskit_node().is_selected().unwrap_or(false));
    assert!(
        time.get_by_label("Second 30")
            .accesskit_node()
            .is_disabled()
    );
    let minute = time.get_by_label("Minute 15").rect();
    let frame = capture(&mut time, "time-picker", "82-custom-time-cells");
    assert_eq!(
        frame
            .get_pixel((minute.left() + 10.0) as u32, minute.center().y as u32)
            .0,
        Theme::LIGHT.success.normal.to_array()
    );
    click(&mut time, "Second 30");
    assert_eq!(*time.state(), initial);
    click(&mut time, "Minute 15");
    click(&mut time, "Second 15");
    click(&mut time, "PM");
    click(&mut time, "Set time");
    assert_eq!(*time.state(), Time::from_hms_opt(21, 15, 15));
}

/// Check Ant Design's three 12-hour formats and verify that all use the same PM conversion.
#[test]
fn time_picker_formats_twelve_hour_values_in_all_official_variants() {
    let mut harness = temporal_harness(
        |ui, values| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                for (index, (format, seconds)) in [
                    ("%H:%M:%S", true),
                    ("%-I:%M:%S %p", true),
                    ("%-I:%M %P", false),
                ]
                .into_iter()
                .enumerate()
                {
                    time_picker_with(
                        ui,
                        Id::unique(("12 hour format", index)),
                        "Select time",
                        &mut values[index],
                        TimePickerOptions {
                            format,
                            show_seconds: seconds,
                            ..Default::default()
                        },
                        TimePickerBehavior {
                            use_12_hours: true,
                            ..Default::default()
                        },
                    );
                }
            });
        },
        [Time::from_hms_opt(9, 8, 23); 3],
    );
    for (before, after, expected_seconds) in [
        ("09:08:23 AM", "09:08:23 PM", 23),
        ("9:08:23 AM", "9:08:23 PM", 23),
        ("9:08 am", "9:08 pm", 0),
    ] {
        click(&mut harness, before);
        click(&mut harness, "PM");
        click(&mut harness, "Set time");
        assert!(
            harness
                .state()
                .contains(&Time::from_hms_opt(21, 8, expected_seconds))
        );
        harness.get_by_label(after);
    }
    capture(&mut harness, "time-picker", "106-twelve-hour-formats");
}

/// Convert AM to PM in a twelve-hour picker and commit the selection without confirmation.
#[test]
fn time_picker_selects_meridiem_and_commits_without_ok() {
    let mut time = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("twelve-hours"),
                "Choose time",
                selected,
                TimePickerOptions {
                    show_seconds: false,
                    ..Default::default()
                },
                TimePickerBehavior {
                    use_12_hours: true,
                    need_confirm: false,
                    show_now: false,
                    allow_clear: true,
                    ..Default::default()
                },
            );
        },
        Time::from_hms_opt(9, 0, 0),
    );
    click(&mut time, "9:00 am");
    assert!(time.query_by_label("Second 00").is_none());
    assert!(time.query_by_label("Set time").is_none());
    assert!(time.query_by_label("Now").is_none());
    click(&mut time, "PM");
    assert_eq!(*time.state(), Time::from_hms_opt(21, 0, 0));
    time.get_by_label("9:00 pm");
    capture(&mut time, "time-picker", "70-twelve-hours");
    time.key_press(egui::Key::Escape);
    time.run_steps(3);
    click(&mut time, "Clear time");
    assert_eq!(*time.state(), None);
}

/// Recalculate visible time rows after changing an hour. Example: 09:00 is hidden and 09:15 is allowed.
#[test]
fn time_picker_hides_disabled_hours_and_minutes() {
    let mut time = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("restricted-time"),
                "Choose time",
                selected,
                TimePickerOptions {
                    minute_step: 15,
                    show_seconds: false,
                    format: "%H:%M",
                    ..Default::default()
                },
                TimePickerBehavior {
                    disabled_time: Some(&|time| {
                        time.hour() < 9 || time.hour() == 9 && time.minute() == 0
                    }),
                    hide_disabled_options: true,
                    show_now: false,
                    ..Default::default()
                },
            );
        },
        None,
    );
    click(&mut time, "Choose time");
    assert!(time.query_by_label("Hour 08").is_none());
    click(&mut time, "Hour 09");
    assert!(time.query_by_label("Minute 00").is_none());
    assert!(time.get_by_label("Set time").accesskit_node().is_disabled());
    click(&mut time, "Minute 15");
    capture(&mut time, "time-picker", "72-hidden-disabled-rows");
    click(&mut time, "Set time");
    assert_eq!(*time.state(), Time::from_hms_opt(9, 15, 0));
}

/// Scroll a time column and select its nearest enabled option after scrolling settles.
#[test]
fn time_picker_changes_on_scroll_and_accepts_arrow_keys() {
    let mut time = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("wheel-time"),
                "Choose time",
                selected,
                TimePickerOptions {
                    show_seconds: false,
                    format: "%H:%M",
                    ..Default::default()
                },
                TimePickerBehavior {
                    change_on_scroll: true,
                    need_confirm: false,
                    show_now: false,
                    ..Default::default()
                },
            );
        },
        Time::from_hms_opt(0, 0, 0),
    );
    click(&mut time, "00:00");
    let first = time.get_by_label("Hour 00").rect();
    time.hover_at(first.center());
    time.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, -84.0),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: egui::Modifiers::NONE,
    });
    time.run_steps(2);
    assert_eq!(*time.state(), Time::from_hms_opt(0, 0, 0));
    time.run_steps(80);
    assert_eq!(*time.state(), Time::from_hms_opt(3, 0, 0));
    click(&mut time, "Hour 03");
    time.run_steps(3);
    time.key_press(egui::Key::ArrowDown);
    time.run_steps(3);
    assert!(time.get_by_label("Hour 04").is_focused());
    assert_eq!(*time.state(), Time::from_hms_opt(3, 0, 0));
    time.key_press(egui::Key::Enter);
    time.run_steps(3);
    assert_eq!(*time.state(), Time::from_hms_opt(4, 0, 0));
    capture(&mut time, "time-picker", "74-scroll-and-keyboard");
}

/// Exercise controlled single-time popup requests and committed selection callbacks.
#[test]
fn time_picker_reports_controlled_open_change_and_clear() {
    use std::cell::RefCell;
    let initial = Time::from_hms_opt(9, 0, 0);
    let chosen = Time::from_hms_opt(10, 15, 0);
    let mut picker = temporal_harness(
        |ui, (value, open, changes)| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_picker_with(
                ui,
                Id::unique("controlled-time"),
                "Select time",
                value,
                TimePickerOptions {
                    format: "%H:%M",
                    show_seconds: false,
                    minute_step: 15,
                    ..Default::default()
                },
                TimePickerBehavior {
                    open: Some(*open),
                    input_read_only: true,
                    allow_clear: true,
                    on_open_change: Some(&|open| changes.borrow_mut().push(format!("open:{open}"))),
                    on_change: Some(&|time| changes.borrow_mut().push(format!("change:{time:?}"))),
                    on_clear: Some(&|| changes.borrow_mut().push("clear".into())),
                    ..Default::default()
                },
            );
        },
        (initial, false, RefCell::<Vec<String>>::default()),
    );
    picker.key_press(egui::Key::Tab);
    picker.run_steps(3);
    assert!(picker.get_by_label("Select time").is_focused());
    picker.key_press(egui::Key::Enter);
    picker.run_steps(3);
    assert_eq!(&*picker.state().2.borrow(), &["open:true"]);
    assert!(picker.query_by_label("Set time").is_none());
    picker.state_mut().1 = true;
    picker.run_steps(4);
    capture(&mut picker, "time-picker", "86-controlled-single");
    click_blank(&mut picker);
    assert_eq!(picker.state().2.borrow().last().unwrap(), "open:false");
    picker.get_by_label("Set time");
    click(&mut picker, "Hour 10");
    click(&mut picker, "Minute 15");
    assert_eq!(picker.state().0, initial);
    click(&mut picker, "Set time");
    assert_eq!(picker.state().0, chosen);
    assert!(picker.get_by_label("Select time").is_focused());
    assert_eq!(
        &picker.state().2.borrow()[2..],
        &["change:Some(10:15:00)", "open:false"]
    );
    click(&mut picker, "Clear time");
    assert_eq!(picker.state().0, None);
    assert_eq!(
        &picker.state().2.borrow()[4..],
        &["change:None", "open:false", "clear"]
    );
    picker.get_by_label("Set time");
    picker.state_mut().1 = false;
    picker.run_steps(4);
    assert!(picker.query_by_label("Set time").is_none());
}

/// Keep a partial time range locally while reporting only complete values and explicit clears.
#[test]
fn time_range_reports_controlled_open_complete_change_and_clear() {
    use egui_antd::{TimeRangeBehavior, time_range_picker_configured};
    use std::cell::RefCell;
    let start = Time::from_hms_opt(1, 0, 0);
    let end = Time::from_hms_opt(2, 15, 0);
    let mut picker = temporal_harness(
        |ui, (value, open, changes)| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_range_picker_configured(
                ui,
                Id::unique("controlled-time-range"),
                ["Start time", "End time"],
                value,
                TimePickerOptions {
                    format: "%H:%M",
                    show_seconds: false,
                    minute_step: 15,
                    ..Default::default()
                },
                TimeRangeBehavior {
                    open: Some(*open),
                    input_read_only: true,
                    on_open_change: Some(&|open| changes.borrow_mut().push(format!("open:{open}"))),
                    on_change: Some(&|time| changes.borrow_mut().push(format!("change:{time:?}"))),
                    on_clear: Some(&|| changes.borrow_mut().push("clear".into())),
                    ..Default::default()
                },
            );
        },
        ([None; 2], false, RefCell::<Vec<String>>::default()),
    );
    click(&mut picker, "Start time");
    assert_eq!(&*picker.state().2.borrow(), &["open:true"]);
    assert!(picker.query_by_label("Set time").is_none());
    picker.state_mut().1 = true;
    picker.run_steps(4);
    click(&mut picker, "Hour 01");
    click(&mut picker, "Set time");
    assert_eq!(picker.state().0, [None; 2]);
    assert!(picker.get_by_label("End time").is_focused());
    assert_eq!(&*picker.state().2.borrow(), &["open:true"]);
    capture(&mut picker, "time-picker", "88-controlled-range-end");
    click(&mut picker, "Hour 02");
    click(&mut picker, "Minute 15");
    click(&mut picker, "Set time");
    assert_eq!(picker.state().0, [start, end]);
    assert_eq!(
        &picker.state().2.borrow()[1..],
        &["change:[Some(01:00:00), Some(02:15:00)]", "open:false"]
    );
    picker.get_by_label("Set time");
    click(&mut picker, "Clear time range");
    assert_eq!(picker.state().0, [None; 2]);
    assert_eq!(
        &picker.state().2.borrow()[3..],
        &["change:[None, None]", "open:false", "clear"]
    );
    picker.state_mut().1 = false;
    picker.run_steps(4);
    assert!(picker.query_by_label("Set time").is_none());
}

/// Confirm both times from the shared panel and discard a cancelled draft.
#[test]
fn time_range_confirms_each_endpoint_with_one_panel() {
    let start = Time::from_hms_opt(1, 15, 10).unwrap();
    let end = Time::from_hms_opt(2, 0, 20).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_range_picker(
                ui,
                Id::unique("time-range"),
                ["Shift start", "Shift end"],
                selected,
                TimePickerOptions {
                    minute_step: 15,
                    second_step: 10,
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Shift start");
    assert!(range.query_by_label("Now").is_none());
    let first = range.get_by_label("Set time").rect();
    for option in ["Hour 01", "Minute 15", "Second 10"] {
        click(&mut range, option);
    }
    click(&mut range, "Set time");
    assert_eq!(*range.state(), [Some(start), None]);
    assert_eq!(range.get_by_label("Set time").rect(), first);
    assert!(range.get_by_label("Shift end").is_focused());
    assert!(range.get_by_label("Hour 00").accesskit_node().is_disabled());
    capture(&mut range, "time-picker", "60-range-start-confirmed");
    click(&mut range, "Hour 02");
    range.key_press(egui::Key::Escape);
    range.run_steps(4);
    assert_eq!(*range.state(), [Some(start), None]);
    click(&mut range, "Shift end");
    assert!(
        range
            .get_by_label("Set time")
            .accesskit_node()
            .is_disabled()
    );
    for option in ["Hour 02", "Second 20"] {
        click(&mut range, option);
    }
    click(&mut range, "Set time");
    assert_eq!(*range.state(), [Some(start), Some(end)]);
    assert!(range.query_by_label("Set time").is_none());
    capture(&mut range, "time-picker", "62-range-selected");
    click(&mut range, "Clear time range");
    assert_eq!(*range.state(), [None, None]);
}

/// Keep the disabled end when rejecting a reversed start, selecting a valid start, or clearing.
#[test]
fn time_range_read_only_keeps_disabled_endpoint_fixed() {
    use egui_antd::{TimeRangeBehavior, time_range_picker_configured};
    let start = Time::from_hms_opt(9, 0, 0);
    let locked = Time::from_hms_opt(10, 0, 0);
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "TimePicker");
            ui.add_space(18.0);
            time_range_picker_configured(
                ui,
                Id::unique("read-only-time-range"),
                ["Start time", "End time"],
                selected,
                TimePickerOptions {
                    format: "%H:%M",
                    show_seconds: false,
                    minute_step: 15,
                    ..Default::default()
                },
                TimeRangeBehavior {
                    input_read_only: true,
                    disabled: [false, true],
                    ..Default::default()
                },
            );
        },
        [start, locked],
    );
    assert!(
        range
            .get_by_label("End time")
            .accesskit_node()
            .is_disabled()
    );
    range.key_press(egui::Key::Tab);
    range.run_steps(4);
    assert!(range.get_by_label("Start time").is_focused());
    assert!(
        range
            .get_by_label("Start time")
            .accesskit_node()
            .is_read_only()
    );
    range.event(egui::Event::Text("0800".to_owned()));
    range.event(egui::Event::Paste("08:00".to_owned()));
    range.run_steps(4);
    assert_eq!(
        range
            .get_by_label("Start time")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("09:00")
    );
    range.hover_at(range.get_by_label("Start time").rect().center());
    range.run_steps(3);
    capture(&mut range, "time-picker", "76-time-range-read-only");
    assert!(!range.get_by_label("Hour 11").accesskit_node().is_disabled());
    click(&mut range, "Hour 11");
    click(&mut range, "Set time");
    assert_eq!(*range.state(), [start, locked]);
    assert!(range.query_by_label("Set time").is_none());
    click(&mut range, "Start time");
    range.get_by_label("Hour 08").scroll_to_me();
    range.run_steps(4);
    click(&mut range, "Hour 08");
    click(&mut range, "Set time");
    assert_eq!(*range.state(), [Time::from_hms_opt(8, 0, 0), locked]);
    click(&mut range, "Clear time range");
    assert_eq!(*range.state(), [None, locked]);
    assert!(range.query_by_label("Clear time range").is_none());
}

/// Verify picker field defaults and a local override, including real rendered borders.
#[test]
fn temporal_pickers_inherit_provider_size_and_variants() {
    use egui_antd::{
        ComponentDefaults, ComponentTokens, ConfigProvider, InputVariant, Size,
        TemporalFieldOptions, ThemeMetrics,
    };
    let day = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let mut picker = temporal_harness(
        |ui, (date, range, time)| {
            for (name, defaults, overrides) in [
                (
                    "Inherited",
                    ComponentDefaults {
                        size: Some(Size::Small),
                        input_variant: Some(InputVariant::Filled),
                        ..Default::default()
                    },
                    TemporalFieldOptions {
                        size: Some(Size::Large),
                        variant: Some(InputVariant::Borderless),
                        ..Default::default()
                    },
                ),
                (
                    "Underlined",
                    ComponentDefaults {
                        size: Some(Size::Large),
                        input_variant: Some(InputVariant::Underlined),
                        ..Default::default()
                    },
                    TemporalFieldOptions::default(),
                ),
                (
                    "Default",
                    ComponentDefaults::default(),
                    TemporalFieldOptions::default(),
                ),
            ] {
                ConfigProvider::new(Theme::LIGHT).show_with(
                    ui,
                    ThemeMetrics::NORMAL,
                    ComponentTokens::default(),
                    defaults,
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 8.0;
                        date_picker_with(
                            ui,
                            Id::unique((name, "date")),
                            &format!("{name} date"),
                            day,
                            date,
                            DatePickerOptions {
                                field: overrides,
                                ..Default::default()
                            },
                            DatePickerBehavior::default(),
                        );
                        date_range_picker(
                            ui,
                            Id::unique((name, "range")),
                            [&format!("{name} start"), &format!("{name} end")],
                            day,
                            range,
                            DatePickerOptions::default(),
                        );
                        time_picker_with(
                            ui,
                            Id::unique((name, "time")),
                            &format!("{name} time"),
                            time,
                            TimePickerOptions::default(),
                            TimePickerBehavior::default(),
                        );
                    },
                );
                ui.add_space(16.0);
            }
        },
        (None, [None; 2], None),
    );
    for (name, heights) in [
        ("Inherited", [34.0, 24.0, 24.0]),
        ("Underlined", [40.0; 3]),
        ("Default", [32.0; 3]),
    ] {
        for (part, height) in ["date", "start", "time"].into_iter().zip(heights) {
            let bounds = picker.get_by_label(&format!("{name} {part}")).rect();
            assert_eq!(bounds.height(), height);
        }
    }
    let filled = picker.get_by_label("Inherited time").rect();
    let underlined = picker.get_by_label("Underlined date").rect();
    let outlined = picker.get_by_label("Default date").rect();
    let borderless = picker.get_by_label("Inherited date").rect();
    let frame = capture(&mut picker, "date-picker", "118-provider-variants");
    let pixel = |rect: egui::Rect, y| frame.get_pixel(rect.center().x as u32, y).0;
    assert_eq!(
        pixel(filled, filled.top() as u32 + 4),
        Theme::LIGHT.disabled_fill.to_array()
    );
    assert_eq!(
        pixel(underlined, underlined.bottom() as u32 - 1),
        Theme::LIGHT.border.to_array()
    );
    assert_eq!(
        pixel(underlined, underlined.top() as u32),
        Color32::WHITE.to_array()
    );
    assert_eq!(
        pixel(outlined, outlined.top() as u32),
        Theme::LIGHT.border.to_array()
    );
    assert_eq!(
        pixel(borderless, borderless.bottom() as u32 - 1),
        Color32::WHITE.to_array()
    );
    click(&mut picker, "Underlined date");
    click(&mut picker, "15");
    assert_eq!(picker.state().0, Some(day));
    click(&mut picker, "Inherited time");
    click(&mut picker, "Hour 01");
    click(&mut picker, "Set time");
    assert_eq!(picker.state().2, Time::from_hms_opt(1, 0, 0));
}

/// Display Buddhist years while navigating and submitting Gregorian dates.
#[test]
fn buddhist_era_date_picker_displays_and_navigates() {
    use egui_antd::DateEra;
    let initial = Date::from_ymd_opt(2024, 1, 1).unwrap();
    let mut picker = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_picker_with(
                ui,
                Id::unique("buddhist-date"),
                "Select date",
                initial,
                selected,
                DatePickerOptions {
                    era: DateEra::Buddhist,
                    ..Default::default()
                },
                DatePickerBehavior::default(),
            );
        },
        Some(initial),
    );
    click(&mut picker, "2567-01-01");
    picker.get_by_label("Jan 2567");
    capture(&mut picker, "date-picker", "172-buddhist-date");
    click(&mut picker, "Choose year");
    picker.get_by_label("2567");
    capture(&mut picker, "date-picker", "174-buddhist-year");
    click(&mut picker, "2567");
    click(&mut picker, "February");
    picker.get_by_label("Feb 2567");
    click(&mut picker, "29");
    assert_eq!(*picker.state(), Date::from_ymd_opt(2024, 2, 29));
    picker.get_by_label("2567-02-29");

    let mut timestamp = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_picker(
                ui,
                Id::unique("buddhist-date-time"),
                "Select date and time",
                initial,
                selected,
                DateTimePickerOptions {
                    date: DatePickerOptions {
                        era: DateEra::Buddhist,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        },
        initial.and_hms_opt(0, 0, 0),
    );
    click(&mut timestamp, "2567-01-01 00:00:00");
    timestamp.get_by_label("Jan 2567");
    capture(&mut timestamp, "date-picker", "176-buddhist-datetime");
}

/// Decode a Buddhist leap day with the original Gregorian constraints and clock time.
#[test]
fn buddhist_era_parses_date_and_datetime_masks() {
    use egui_antd::{DateEra, date_picker_masked, date_time_picker_masked};
    let leap = Date::from_ymd_opt(2024, 2, 29).unwrap();
    let mut picker = temporal_harness(
        |ui, (date, timestamp)| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            let options = DatePickerOptions {
                era: DateEra::Buddhist,
                min: leap.with_day(1),
                max: Some(leap),
                ..Default::default()
            };
            date_picker_masked(
                ui,
                Id::unique("masked-buddhist-date"),
                "Select date",
                leap,
                date,
                options,
                DatePickerBehavior::default(),
            );
            date_time_picker_masked(
                ui,
                Id::unique("masked-buddhist-datetime"),
                "Select date and time",
                leap,
                timestamp,
                DateTimePickerOptions {
                    date: options,
                    ..Default::default()
                },
            );
        },
        (None, None),
    );
    click(&mut picker, "Select date");
    picker.event(egui::Event::Paste("2566-02-29".to_owned()));
    picker.run_steps(3);
    picker.key_press(egui::Key::Enter);
    picker.run_steps(3);
    assert_eq!(picker.state().0, None);
    click(&mut picker, "Select date");
    picker.event(egui::Event::Paste("2567-02-29".to_owned()));
    picker.run_steps(3);
    picker.key_press(egui::Key::Enter);
    picker.run_steps(3);
    assert_eq!(picker.state().0, Some(leap));
    click(&mut picker, "Select date and time");
    picker.event(egui::Event::Paste("2567-02-29 09:15:30".to_owned()));
    picker.run_steps(3);
    picker.key_press(egui::Key::Enter);
    picker.run_steps(3);
    assert_eq!(picker.state().1, leap.and_hms_opt(9, 15, 30));
}

/// Type by sections, keep the last valid candidate, and restore the confirmed value on Escape.
#[test]
fn temporal_masks_support_segment_keyboard_and_calendar() {
    use egui_antd::{date_picker_masked, date_time_picker_masked};
    let day = Date::from_ymd_opt(2026, 2, 28).unwrap();
    let mut mask = temporal_harness(
        |ui, (date, timestamp)| {
            date_picker_masked(
                ui,
                Id::unique("masked-date"),
                "Select date",
                day,
                date,
                DatePickerOptions::default(),
                DatePickerBehavior {
                    allow_clear: true,
                    ..Default::default()
                },
            );
            ui.add_space(12.0);
            date_time_picker_masked(
                ui,
                Id::unique("masked-date-time"),
                "Select date and time",
                day,
                timestamp,
                DateTimePickerOptions::default(),
            );
        },
        (None, None),
    );
    click(&mut mask, "Select date");
    mask.key_press(egui::Key::ArrowLeft);
    mask.key_press(egui::Key::ArrowLeft);
    mask.run_steps(2);
    mask.event(egui::Event::Text("20260231".to_owned()));
    mask.run_steps(4);
    assert_eq!(
        mask.get_by_label("Select date")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-02-31")
    );
    assert_eq!(mask.state().0, None);
    let preview = mask.get_by_label("3").rect().center();
    let frame = capture(&mut mask, "date-picker", "122-input-mask");
    assert_eq!(
        frame
            .get_pixel(preview.x as u32 - 8, preview.y as u32 - 6)
            .0,
        Theme::LIGHT.primary.normal.to_array()
    );
    mask.key_press(egui::Key::Tab);
    mask.run_steps(4);
    assert_eq!(mask.state().0, day.with_day(3));
    click(&mut mask, "Select date and time");
    for _ in 0..6 {
        mask.key_press(egui::Key::ArrowLeft);
    }
    mask.run_steps(4);
    mask.event(egui::Event::Text("20260228091530".to_owned()));
    mask.run_steps(3);
    mask.key_press(egui::Key::ArrowUp);
    mask.run_steps(3);
    mask.key_press(egui::Key::Enter);
    mask.run_steps(4);
    assert_eq!(mask.state().1, day.and_hms_opt(9, 15, 31));
    click(&mut mask, "Select date");
    mask.key_press(egui::Key::Backspace);
    mask.run_steps(3);
    mask.key_press(egui::Key::Escape);
    mask.run_steps(4);
    assert_eq!(mask.state().0, day.with_day(3));
    click(&mut mask, "Select date");
    click(&mut mask, "25");
    assert_eq!(mask.state().0, day.with_day(25));
    click(&mut mask, "Clear");
    assert_eq!(mask.state().0, None);
}

/// Open the read-only range with Tab, constrain selection to the locked end, and clear only the start.
#[test]
fn date_range_read_only_keeps_disabled_endpoint_fixed() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = start.with_day(20).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker_with(
                ui,
                Id::unique("read-only-date-range"),
                ["Start date", "End date"],
                start,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    input_read_only: true,
                    masked_input: true,
                    disabled: [false, true],
                    ..Default::default()
                },
            );
        },
        [Some(start), Some(end)],
    );
    let locked = range.get_by_label("End date");
    assert!(locked.accesskit_node().is_disabled());
    let point = locked.rect().center();
    for pressed in [true, false] {
        range.event(egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        });
        range.run_steps(2);
    }
    assert!(range.query_by_label("Nov 2026").is_none());
    range.key_press(egui::Key::Tab);
    range.run_steps(4);
    assert!(range.get_by_label("Start date").is_focused());
    assert!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .is_read_only()
    );
    assert!(range.get_by_label("21").accesskit_node().is_disabled());
    range.event(egui::Event::Text("20261119".to_owned()));
    range.event(egui::Event::Paste("2026-11-19".to_owned()));
    range.run_steps(4);
    assert_eq!(*range.state(), [Some(start), Some(end)]);
    assert_eq!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-11-15")
    );
    capture(&mut range, "date-picker", "128-read-only-disabled-endpoint");
    click(&mut range, "18");
    assert_eq!(*range.state(), [start.with_day(18), Some(end)]);
    assert!(range.query_by_label("Nov 2026").is_none());
    click(&mut range, "Clear date range");
    assert_eq!(*range.state(), [None, Some(end)]);
    assert!(range.query_by_label("Clear date range").is_none());
}

/// Keep a fixed timestamp, constrain the day, and accept either clock time on the bound date.
#[test]
fn date_time_range_read_only_keeps_disabled_endpoint_fixed() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = start.with_day(20).unwrap();
    let locked = end.and_hms_opt(10, 0, 0);
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker_configured(
                ui,
                Id::unique("read-only-datetime-range"),
                ["Start date", "End date"],
                start,
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        time: TimePickerOptions {
                            show_seconds: false,
                            minute_step: 15,
                            ..Default::default()
                        },
                        format: "%Y-%m-%d %H:%M",
                        ..DateTimeRangeOptions::default().picker
                    },
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    disabled: [false, true],
                    input_read_only: true,
                    masked_input: true,
                    ..Default::default()
                },
            );
        },
        [start.and_hms_opt(9, 0, 0), locked],
    );
    assert!(
        range
            .get_by_label("End date")
            .accesskit_node()
            .is_disabled()
    );
    range.key_press(egui::Key::Tab);
    range.run_steps(4);
    assert!(range.get_by_label("Start date").is_focused());
    assert!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .is_read_only()
    );
    range.event(egui::Event::Text("202611190930".to_owned()));
    range.event(egui::Event::Paste("2026-11-19 09:30".to_owned()));
    range.run_steps(4);
    assert_eq!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-11-15 09:00")
    );
    assert!(range.get_by_label("21").accesskit_node().is_disabled());
    click(&mut range, "20");
    assert!(range.query_by_label("Set end date and time").is_none());
    assert!(!range.get_by_label("Hour 11").accesskit_node().is_disabled());
    capture(
        &mut range,
        "date-picker",
        "130-date-time-read-only-locked-end",
    );
    click(&mut range, "Hour 11");
    click(&mut range, "Set start date and time");
    assert_eq!(*range.state(), [end.and_hms_opt(11, 0, 0), locked]);
    click(&mut range, "Clear date and time range");
    assert_eq!(*range.state(), [None, locked]);
    assert!(range.query_by_label("Clear date and time range").is_none());
}

/// Edit both masked date endpoints, switch focus with Tab, and discard a later edit with Escape.
#[test]
fn range_mask_date_confirms_both_endpoints() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = Date::from_ymd_opt(2026, 11, 20).unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_range_picker_with(
                ui,
                Id::unique("masked-range"),
                ["Start date", "End date"],
                start,
                selected,
                DatePickerOptions::default(),
                DateRangeBehavior {
                    masked_input: true,
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start date");
    type_range_mask(&mut range, "20261115");
    assert_eq!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-11-15")
    );
    assert_eq!(*range.state(), [None; 2]);
    range.key_press(egui::Key::Tab);
    range.run_steps(4);
    assert!(range.get_by_label("End date").is_focused());
    type_range_mask(&mut range, "20261120");
    capture(&mut range, "date-picker", "124-range-input-mask");
    range.key_press(egui::Key::Enter);
    range.run_steps(4);
    let committed = [Some(start), Some(end)];
    assert_eq!(*range.state(), committed);

    click(&mut range, "Start date");
    type_range_mask(&mut range, "20261118");
    range.key_press(egui::Key::Escape);
    range.run_steps(4);
    assert_eq!(*range.state(), committed);
    assert_eq!(
        range
            .get_by_label("Start date")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-11-15")
    );
    click(&mut range, "Clear date range");
    assert_eq!(*range.state(), [None; 2]);
}

/// Share the timestamp draft between the masked input and the calendar and clock panel.
#[test]
fn range_mask_date_time_previews_and_confirms() {
    let start = Date::from_ymd_opt(2026, 11, 15).unwrap();
    let end = start.succ_opt().unwrap();
    let mut range = temporal_harness(
        |ui, selected| {
            typography(ui, TextKind::Title, "DatePicker");
            ui.add_space(18.0);
            date_time_range_picker_configured(
                ui,
                Id::unique("masked-time-range"),
                ["Start time", "End time"],
                start,
                selected,
                DateTimeRangeOptions {
                    picker: DateTimePickerOptions {
                        time: TimePickerOptions {
                            show_seconds: false,
                            minute_step: 15,
                            ..Default::default()
                        },
                        format: "%Y-%m-%d %H:%M",
                        ..DateTimeRangeOptions::default().picker
                    },
                    ..Default::default()
                },
                DateTimeRangeBehavior {
                    masked_input: true,
                    ..Default::default()
                },
            );
        },
        [None; 2],
    );
    click(&mut range, "Start time");
    type_range_mask(&mut range, "202611150915");
    assert!(
        !range
            .get_by_label("Set start date and time")
            .accesskit_node()
            .is_disabled()
    );
    range.key_press(egui::Key::Enter);
    range.run_steps(4);
    assert!(range.get_by_label("End time").is_focused());
    assert_eq!(*range.state(), [None; 2]);
    type_range_mask(&mut range, "202611160930");
    assert_eq!(
        range
            .get_by_label("End time")
            .accesskit_node()
            .value()
            .as_deref(),
        Some("2026-11-16 09:30")
    );
    capture(&mut range, "date-picker", "126-date-time-range-input-mask");
    click(&mut range, "Set end date and time");
    assert_eq!(
        *range.state(),
        [start.and_hms_opt(9, 15, 0), end.and_hms_opt(9, 30, 0)]
    );
}

/// Move to the first mask segment and type one batch of digits.
fn type_range_mask<T>(range: &mut Harness<'_, T>, text: &str) {
    for _ in 0..6 {
        range.key_press(egui::Key::ArrowLeft);
    }
    range.run_steps(3);
    range.event(egui::Event::Text(text.to_owned()));
    range.run_steps(4);
}

/// Build the same white canvas and inset as the browser fixture.
fn temporal_harness<'a, T>(content: impl FnMut(&mut Ui, &mut T) + 'a, state: T) -> Harness<'a, T> {
    temporal_harness_with_fonts(content, state, gallery::configure_gallery_fonts)
}

/// Build a temporal canvas with the same font as its browser fixture.
fn temporal_harness_with_fonts<'a, T>(
    mut content: impl FnMut(&mut Ui, &mut T) + 'a,
    state: T,
    setup: impl FnOnce(&egui::Context) + 'static,
) -> Harness<'a, T> {
    Harness::builder()
        .with_size([740.0, 610.0])
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(setup)
        .build_ui_state(
            move |ui, state| {
                let viewport = ui.ctx().content_rect();
                ui.set_clip_rect(viewport);
                ui.painter().rect_filled(viewport, 0, Color32::WHITE);
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(viewport.shrink(24.0)),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        content(ui, state);
                    },
                );
            },
            state,
        )
}

/// Activate a control through the harness and settle the popup layout. Example: click the Today link.
fn click<T>(harness: &mut Harness<'_, T>, label: &str) {
    harness.get_by_label(label).click();
    harness.run_steps(4);
}

/// Render the current texture and publish it to the component directory when configured.
fn capture<T>(harness: &mut Harness<'_, T>, component: &str, name: &str) -> RgbaImage {
    let frame = harness.render().expect("render temporal picker");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let folder = PathBuf::from(root).join(component);
        fs::create_dir_all(&folder).expect("create component folder");
        let path = folder.join(format!("{name}.png"));
        let temporary = path.with_extension("png.part");
        frame
            .save_with_format(&temporary, image::ImageFormat::Png)
            .expect("save temporal frame");
        fs::rename(temporary, path).expect("publish temporal frame");
    }
    frame
}
