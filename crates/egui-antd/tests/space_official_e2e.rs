use std::{env, fs, path::PathBuf};

use egui::{Align, Color32, FontId, Id, Key, Rect, RectAlign, Sense, Ui, vec2};
use egui_antd::{
    Button, ButtonColor, ButtonVariant, CardOptions, CascaderValue, ComponentDefaults, Date,
    DateRangeBehavior, DividerOptions, DropdownItem, DropdownOptions, DropdownSelection, FlexItem,
    FlexOptions, IconStyle, Input, OfficialIcon, OptionItem, PopconfirmOptions, SelectMode,
    SelectOptions, SelectPresentation, Size, SpaceCompactOptions, TextKind, Theme,
    TimePickerBehavior, TreeSelectValue, Upload, UploadAction, UploadView, UploadViewOptions,
    card_with, color_picker, date_picker, divider_with, dropdown_on, paint_text, popconfirm_with,
    radio, select_with, slider, space_compact, space_with, space_with_baselines, tooltip,
    typography,
};
use egui_kittest::{Harness, kittest::Queryable};

/// Data shared by each Space fixture. Example: selecting Jiangsu retains the text of its neighboring input.
struct State {
    /// Preset gap row selection.
    gap: usize,
    /// Numeric gap value chosen with the slider.
    points: f64,
    /// An editable adjacent input.
    address: String,
    /// A selected province.
    province: Option<usize>,
    /// The date selected in the joined calendar.
    date: Option<Date>,
    /// Endpoints of the calendar range.
    date_range: [Option<Date>; 2],
    /// The time selected beside the address cascader.
    time: Option<egui_antd::Time>,
    /// Endpoints of the time range.
    time_range: [Option<egui_antd::Time>; 2],
    /// The selected region in the address cascader.
    region: Vec<usize>,
    /// The selected department in the tree.
    department: Vec<usize>,
    /// Selection in the multiple-province row.
    provinces: Vec<usize>,
    /// The numeric value beside the currency add-on.
    amount: f64,
    /// Values in the additional compact numeric inputs.
    amounts: [Option<f64>; 2],
    /// The value in the Select/Input/InputNumber group.
    quantity: f64,
    /// Number fields in the search row of the compact demo.
    searches: [String; 3],
    /// User ID and repository text in the compact sample.
    compact_text: [String; 6],
    /// Selection in the paired selectors.
    paired: [Option<usize>; 2],
    /// Selection in the three-control numeric group.
    selected_option: Option<usize>,
    /// Range condition, Between or Except.
    condition: Option<usize>,
    /// Account action before the completion field.
    account: Option<usize>,
    /// Completion text after choosing an account action.
    completion: String,
    /// Independent endpoints of the compact range followed by a search action.
    search_range: [Option<Date>; 2],
    /// Color picker selection.
    color: Color32,
    /// Width and alignment samples for visual assertions.
    rects: Vec<Rect>,
    /// Number of accepted confirmation actions.
    confirmed: usize,
    /// Number of upload requests handed to the host.
    upload: usize,
    /// Latest menu item activated in a compact strip.
    menu: Option<usize>,
    /// Toggle the wrap fixture across its exact line-fit threshold.
    narrow: bool,
}

/// Set the platform UI font when available. Example: native and Chromium both use SFNS on macOS.
fn configure_fonts(ctx: &egui::Context) {
    if let Ok(bytes) = fs::read("/System/Library/Fonts/SFNS.ttf") {
        let mut fonts = egui::FontDefinitions::default();
        let name = "Ant Design platform UI".to_owned();
        let font = egui::FontData::from_owned(bytes).tweak(egui::epaint::text::FontTweak {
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

/// Create a browser-sized Space sample. Example: compact buttons use separate wrapped strips.
fn scene(demo: &'static str) -> Harness<'static, State> {
    Harness::builder()
        .with_size([
            740.0,
            match demo {
                "compact" => 840.0,
                "gap-in-line" => 480.0,
                _ => 380.0,
            },
        ])
        .with_step_dt(0.025)
        .with_theme(egui::Theme::Light)
        .with_render_cursor(false)
        .with_context_setup(configure_fonts)
        .build_ui_state(
            move |ui, state: &mut State| {
                ui.painter()
                    .rect_filled(ui.ctx().content_rect(), 0, Color32::WHITE);
                state.rects.clear();
                match demo {
                    "base" => basic(ui, state),
                    "vertical" => vertical(ui, state),
                    "size" => sizes(ui, state),
                    "align" => aligned(ui, state),
                    "wrap" => wrapped(ui, state),
                    "separator" => separators(ui, state),
                    "compact" => compact(ui, state),
                    "compact-buttons" => compact_buttons(ui, state),
                    "compact-button-vertical" => compact_vertical(ui, state),
                    "style-class" => styles(ui, state),
                    "compact-nested" => compact_nested(ui, state),
                    "gap-in-line" => gap_in_line(ui, state),
                    "component-token" => addon_token(ui),
                    _ => unreachable!("unknown Space example"),
                }
            },
            State {
                gap: 0,
                points: 0.0,
                address: "Xihu District, Hangzhou".to_owned(),
                province: Some(0),
                date: None,
                date_range: [None; 2],
                time: None,
                time_range: [None; 2],
                region: Vec::new(),
                department: vec![0, 0],
                provinces: vec![0],
                amount: 12.0,
                amounts: [None; 2],
                quantity: 12.0,
                searches: ["0571", "26888888", "+1"].map(str::to_owned),
                compact_text: [
                    "0571",
                    "26888888",
                    "git@github.com:ant-design/ant-design.git",
                    "",
                    "",
                    "",
                ]
                .map(str::to_owned),
                paired: [Some(0), Some(1)],
                selected_option: Some(0),
                condition: Some(0),
                account: Some(0),
                completion: String::new(),
                search_range: [None; 2],
                color: Color32::from_rgb(22, 119, 255),
                rects: Vec::new(),
                confirmed: 0,
                upload: 0,
                menu: None,
                narrow: false,
            },
        )
}

/// Render inline text, button, upload and popconfirm. Example: Yes increments the confirmation count.
fn basic(ui: &mut Ui, state: &mut State) {
    space_with(ui, 4, row(8.0), None, |index, ui| match index {
        0 => {
            typography(ui, TextKind::Body, "Space");
        }
        1 => {
            ui.add(Button::primary("Button"));
        }
        2 => {
            let upload = Upload {
                id: Id::unique("space upload"),
                files: &[],
                enabled: true,
                options: Default::default(),
            };
            let action = upload
                .show_with(
                    ui,
                    UploadView::Button {
                        label: "Click to Upload",
                    },
                    UploadViewOptions::default(),
                )
                .action;
            state.upload += usize::from(matches!(action, Some(UploadAction::Browse)));
        }
        _ => {
            state.confirmed += usize::from(popconfirm_with(
                ui,
                "Confirm",
                "Are you sure delete this task?",
                PopconfirmOptions {
                    confirm_label: "Yes",
                    cancel_label: Some("No"),
                    ..Default::default()
                },
            ));
        }
    });
}

/// Stack small cards with a 16 point gutter. Example: card two starts after card one and the gutter.
fn vertical(ui: &mut Ui, state: &mut State) {
    space_with(
        ui,
        3,
        FlexOptions {
            vertical: true,
            stretch: true,
            gap: vec2(16.0, 16.0),
            ..Default::default()
        },
        None,
        |_, ui| {
            let width = ui.available_width();
            let card = card_with(
                ui,
                "Card",
                CardOptions {
                    small: true,
                    width: Some(width),
                    ..Default::default()
                },
                |ui| {
                    ui.spacing_mut().item_spacing.y = 14.0;
                    for _ in 0..2 {
                        typography(ui, TextKind::Body, "Card content");
                    }
                },
            );
            state.rects.push(card.response.rect);
        },
    );
}

/// Change the gap by selecting an Ant size or the numeric slider. Example: large uses 24 points.
fn sizes(ui: &mut Ui, state: &mut State) {
    radio(
        ui,
        &["small", "medium", "large", "customize"],
        &mut state.gap,
    );
    ui.add_space(16.0);
    if state.gap == 3 {
        slider(ui, "Custom gap", &mut state.points, 0.0..=100.0);
        ui.add_space(12.0);
    }
    let gap = [8.0, 16.0, 24.0, state.points as f32][state.gap];
    space_with(ui, 4, row(gap), None, |index, ui| {
        let button = match index {
            0 => Button::primary("Primary"),
            1 => Button::new("Default"),
            2 => Button::new("Dashed").variant(ButtonVariant::Dashed),
            _ => Button::new("Link")
                .color(ButtonColor::Primary)
                .variant(ButtonVariant::Link),
        };
        state.rects.push(ui.add(button).rect);
    });
}

/// Paint all five cross-axis alignment modes. Example: end places the label at the foot of the tall block.
fn aligned(ui: &mut Ui, state: &mut State) {
    let boxes = ["center", "start", "end", "baseline", "stretch"];
    space_with(
        ui,
        boxes.len(),
        FlexOptions {
            wrap: true,
            align: Align::Min,
            gap: vec2(8.0, 8.0),
            ..Default::default()
        },
        None,
        |index, ui| {
            egui::Frame::new()
                .stroke(egui::Stroke::new(1.0, Theme::LIGHT.primary.normal))
                .inner_margin(4)
                .show(ui, |ui| {
                    let label = boxes[index];
                    let mut draw = |child: usize, ui: &mut Ui| match child {
                        0 => {
                            state.rects.push(typography(ui, TextKind::Body, label).rect);
                        }
                        1 => {
                            state.rects.push(ui.add(Button::primary("Primary")).rect);
                        }
                        _ => {
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(64.0, 70.0), Sense::hover());
                            ui.painter().rect_filled(rect, 0, Color32::from_gray(234));
                            ui.painter().text(
                                rect.center(),
                                egui::Align2::CENTER_CENTER,
                                "Block",
                                FontId::proportional(14.0),
                                Theme::LIGHT.text,
                            );
                            state.rects.push(rect);
                        }
                    };
                    ui.set_width(211.0);
                    let items = [
                        FlexItem::fixed(vec2(51.0, 22.0)),
                        FlexItem::fixed(vec2(80.0, 32.0)),
                        FlexItem::fixed(vec2(64.0, 70.0)),
                    ];
                    if index == 3 {
                        space_with_baselines(
                            ui,
                            row(8.0),
                            &items,
                            &[Some(16.0), Some(21.0), Some(40.0)],
                            |ui, child| draw(child, ui),
                        );
                    } else {
                        let mut options = row(8.0);
                        options.align = match index {
                            1 | 4 => Align::Min,
                            2 => Align::Max,
                            _ => Align::Center,
                        };
                        options.stretch = index == 4;
                        egui_antd::flex_items(
                            ui,
                            egui_antd::FlexItemsOptions {
                                flex: options,
                                ..Default::default()
                            },
                            &items,
                            |ui, child| draw(child, ui),
                        );
                    }
                });
        },
    );
}

/// Draw twenty equal buttons. Example: a narrower viewport moves additional items to the next line.
fn wrapped(ui: &mut Ui, state: &mut State) {
    space_with(
        ui,
        20,
        FlexOptions {
            wrap: true,
            gap: vec2(8.0, 16.0),
            ..row(8.0)
        },
        None,
        |_, ui| {
            state.rects.push(ui.add(Button::new("Button")).rect);
        },
    );
}

/// Insert a divider only between links. Example: three links create two divider cells.
fn separators(ui: &mut Ui, state: &mut State) {
    let mut separator = |ui: &mut Ui| {
        divider_with(
            ui,
            DividerOptions {
                vertical: true,
                ..Default::default()
            },
        );
    };
    space_with(ui, 3, row(8.0), Some(&mut separator), |_, ui| {
        state.rects.push(
            paint_text(
                ui,
                "Link",
                FontId::proportional(14.0),
                Theme::LIGHT.primary.normal,
            )
            .rect,
        );
    });
}

/// Join the official demo's mixed key control families. Example: a picker commits without altering its neighboring input.
fn compact(ui: &mut Ui, state: &mut State) {
    use egui_antd::{
        Branch, CascaderOptions, DatePickerOptions, DateRangeOrder, InputNumberFieldOptions,
        SpaceAddonOptions, TimePickerOptions, TreeSelectOptions, cascader_with,
        date_range_picker_with, input_number_field, space_addon, time_picker, time_range_picker,
        tree_select_with,
    };

    const REGIONS: &[Branch<'static>] = &[Branch {
        label: "Zhejiang",
        children: &[Branch {
            label: "Hangzhou",
            children: &[Branch {
                label: "West Lake",
                children: &[],
            }],
        }],
    }];
    const DEPARTMENTS: &[Branch<'static>] = &[Branch {
        label: "parent 1",
        children: &[
            Branch {
                label: "leaf1",
                children: &[],
            },
            Branch {
                label: "leaf2",
                children: &[],
            },
        ],
    }];
    let month = Date::from_ymd_opt(2026, 11, 1).unwrap();
    let choices = ["Zhejiang", "Jiangsu"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    space_with(
        ui,
        9,
        FlexOptions {
            vertical: true,
            gap: vec2(8.0, 8.0),
            ..Default::default()
        },
        None,
        |row, ui| {
            space_compact(
                ui,
                if row == 7 { 3 } else { 2 },
                SpaceCompactOptions {
                    block: true,
                    size: (row == 0).then_some(Size::Small),
                    ..Default::default()
                },
                |index, ui| {
                    let response = match (row, index) {
                        (0, 0) | (1, 1) | (2, 0) | (3, 0) => ui
                            .add(Input::new(&mut state.address).width(240.0))
                            .accessible_name("Street address"),
                        (0, 1) => ui.add(Button::primary("Submit")),
                        (1, _) => select_with(
                            ui,
                            Id::unique("province"),
                            "Province",
                            &choices,
                            SelectMode::Single(&mut state.province),
                            SelectOptions {
                                show_label: false,
                                presentation: SelectPresentation {
                                    field_width: Some(120.0),
                                    ..Default::default()
                                },
                                allow_clear: true,
                                ..Default::default()
                            },
                        ),
                        (2, _) => date_picker(
                            ui,
                            Id::unique("delivery"),
                            "Delivery date",
                            Date::from_ymd_opt(2026, 11, 1).unwrap(),
                            &mut state.date,
                        ),
                        (3, _) => color_picker(ui, "Color", &mut state.color),
                        (4, 0) => select_with(
                            ui,
                            Id::unique("province multiple"),
                            "Provinces",
                            &choices,
                            SelectMode::Multiple(&mut state.provinces),
                            SelectOptions {
                                show_label: false,
                                presentation: SelectPresentation {
                                    field_width: Some(240.0),
                                    ..Default::default()
                                },
                                allow_clear: true,
                                ..Default::default()
                            },
                        ),
                        (5, 0) => date_range_picker_with(
                            ui,
                            Id::unique("delivery range"),
                            ["Start date", "End date"],
                            month,
                            &mut state.date_range,
                            DatePickerOptions::default(),
                            DateRangeBehavior {
                                order: DateRangeOrder::AutoSort,
                                ..Default::default()
                            },
                        ),
                        (6, 0) => time_picker(
                            ui,
                            Id::unique("delivery time"),
                            "Delivery time",
                            &mut state.time,
                        ),
                        (6, _) => cascader_with(
                            ui,
                            Id::unique("delivery area"),
                            "Delivery area",
                            REGIONS,
                            CascaderValue::Path(&mut state.region),
                            CascaderOptions::default(),
                        ),
                        (7, 0) => time_range_picker(
                            ui,
                            Id::unique("time range"),
                            ["Start time", "End time"],
                            &mut state.time_range,
                            TimePickerOptions::default(),
                        ),
                        (7, 1) => tree_select_with(
                            ui,
                            Id::unique("department"),
                            "Department",
                            DEPARTMENTS,
                            TreeSelectValue::One(&mut state.department),
                            TreeSelectOptions {
                                show_search: true,
                                ..Default::default()
                            },
                        ),
                        (7, _) => ui.add(Button::primary("Submit")),
                        (8, 0) => space_addon(ui, "$", SpaceAddonOptions::default()),
                        (8, _) => input_number_field(
                            ui,
                            "Amount",
                            &mut state.amount,
                            0.0..=100.0,
                            InputNumberFieldOptions {
                                hide_label: true,
                                ..Default::default()
                            },
                        ),
                        _ => ui
                            .add(Input::new(&mut state.address).width(240.0))
                            .accessible_name("Street address"),
                    };
                    state.rects.push(response.rect);
                },
            );
        },
    );
    ui.add_space(4.0);
    additional_compact_rows(ui, state, month);
}

/// Select through joined controls while preserving neighboring fields. Example: choosing a second province leaves the street address intact.
#[test]
fn space_official_compact_mixed_input_interactions() {
    let mut ui = scene("compact");
    ui.run_steps(5);
    ui.get_by_role_and_label(egui::Role::ComboBox, "Provinces")
        .click();
    ui.run_steps(5);
    ui.get_by_label("Jiangsu").click();
    ui.run_steps(5);
    assert_eq!(ui.state().provinces, [0, 1]);
    assert_eq!(ui.state().address, "Xihu District, Hangzhou");
    ui.key_press(Key::Escape);
    ui.run_steps(4);

    ui.get_by_role_and_label(egui::Role::ComboBox, "Department")
        .click();
    ui.run_steps(5);
    ui.get_by_label("Search Department").type_text("leaf2");
    ui.run_steps(5);
    ui.key_press(Key::Enter);
    ui.run_steps(5);
    assert_eq!(ui.state().department, [0, 1]);
    assert_eq!(ui.state().time_range, [None; 2]);
    capture(&mut ui, "official-compact-mixed-selection");

    let amount = ui.get_by_label("Amount");
    amount.click();
    ui.run_steps(4);
    ui.key_press(Key::ArrowUp);
    ui.run_steps(5);
    assert_eq!(ui.state().amount, 13.0);
    assert_eq!(ui.state().quantity, 12.0);

    ui.get_by_label("Email").click();
    ui.run_steps(4);
    ui.get_by_label("Email").type_text("text");
    ui.run_steps(5);
    ui.get_by_label("text 2").click();
    ui.run_steps(4);
    assert_eq!(ui.state().completion, "text 2");
    assert_eq!(ui.state().account, Some(0));
    capture(&mut ui, "official-compact-mixed-editing");

    ui.get_by_label("Start date").click();
    ui.run_steps(5);
    for day in ["15", "2026-12-20"] {
        ui.get_by_label(day).click();
        ui.run_steps(5);
    }
    assert_eq!(
        ui.state().date_range,
        [
            Date::from_ymd_opt(2026, 11, 15),
            Date::from_ymd_opt(2026, 12, 20)
        ]
    );
    assert_eq!(ui.state().search_range, [None; 2]);
    capture(&mut ui, "official-compact-date-range");

    ui.get_by_label("Start time").click();
    ui.run_steps(5);
    for hour in ["Hour 01", "Hour 02"] {
        ui.get_by_label(hour).click();
        ui.run_steps(4);
        ui.get_by_label("Set time").click();
        ui.run_steps(5);
    }
    assert_eq!(
        ui.state()
            .time_range
            .map(|value| value.map(|time| time.format("%H").to_string())),
        [Some("01".to_owned()), Some("02".to_owned())],
    );
    assert_eq!(ui.state().department, [0, 1]);
    capture(&mut ui, "official-compact-time-range");
}

/// Draw the remaining Compact combinations using the same bordered slot model.
/// Example: the clearable phone search and its neighbors keep separate text.
fn additional_compact_rows(ui: &mut Ui, state: &mut State, month: Date) {
    use egui_antd::{
        CompletionOption, CompletionOptions, SearchOptions, SpaceAddonOptions, auto_complete_with,
        date_range_picker, input_number_field, input_number_optional, input_search_with,
        space_addon,
    };

    let options = ["Option1", "Option2"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    let account = ["Sign Up", "Sign In"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    let choices = ["text 1", "text 2"].map(|value| CompletionOption {
        label: value,
        value,
        enabled: true,
    });
    space_with(
        ui,
        11,
        FlexOptions {
            vertical: true,
            gap: vec2(8.0, 8.0),
            ..Default::default()
        },
        None,
        |row, ui| {
            let count = [2, 2, 2, 3, 3, 2, 4, 2, 5, 3, 3][row];
            space_compact(
                ui,
                count,
                SpaceCompactOptions {
                    block: true,
                    ..Default::default()
                },
                |column, ui| {
                    let id = ui.auto_id_with("Space example");
                    let input = |ui: &mut Ui, text: &mut String, name, width| {
                        ui.add(Input::new(text).width(width)).accessible_name(name);
                    };
                    match (row, column) {
                        (0, _) => input(
                            ui,
                            &mut state.compact_text[column],
                            ["Area code", "Local number"][column],
                            [108.0, 162.0][column],
                        ),
                        (1, 0) => input(ui, &mut state.address, "Address to submit", 240.0),
                        (1, _) => {
                            ui.add(Button::primary("Submit address"));
                        }
                        (2, 0) => input(ui, &mut state.compact_text[2], "Repository", 330.0),
                        (2, _) => {
                            let response =
                                ui.add(Button::icon_only("Copy repository", icon("copy")));
                            if response.clicked() {
                                ui.ctx().copy_text(state.compact_text[2].clone());
                            }
                            tooltip(response, "copy git url");
                        }
                        (3, _) => {
                            input_search_with(
                                ui,
                                ["Search area code", "Search phone", "Search country code"][column],
                                &mut state.searches[column],
                                SearchOptions {
                                    submit_label: [
                                        "Find area code",
                                        "Find phone",
                                        "Find country code",
                                    ][column],
                                    clear_label: (column == 1).then_some("Clear phone"),
                                    width: [88.0, 162.0, 68.0][column],
                                    ..Default::default()
                                },
                            );
                        }
                        (4, 0) | (5, _) => {
                            select_with(
                                ui,
                                id,
                                "Option",
                                &options,
                                SelectMode::Single(if row == 4 {
                                    &mut state.selected_option
                                } else {
                                    &mut state.paired[column]
                                }),
                                SelectOptions {
                                    show_label: false,
                                    presentation: SelectPresentation {
                                        field_width: Some(104.0),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                            );
                        }
                        (4, 1) => input(ui, &mut state.address, "Numeric row notes", 180.0),
                        (4, _) => {
                            input_number_field(
                                ui,
                                "Quantity",
                                &mut state.quantity,
                                0.0..=100.0,
                                egui_antd::InputNumberFieldOptions {
                                    hide_label: true,
                                    ..Default::default()
                                },
                            );
                        }
                        (6, 0) => {
                            let conditions = ["Between", "Except"].map(|label| OptionItem {
                                label,
                                enabled: true,
                            });
                            select_with(
                                ui,
                                id,
                                "Quantity condition",
                                &conditions,
                                SelectMode::Single(&mut state.condition),
                                SelectOptions {
                                    show_label: false,
                                    presentation: SelectPresentation {
                                        field_width: Some(114.0),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                            );
                        }
                        (6, 2) => {
                            ui.add(
                                Input::new(&mut String::new())
                                    .width(40.0)
                                    .enabled(false)
                                    .placeholder("~"),
                            );
                        }
                        (6, _) => {
                            let name = if column == 1 { "Minimum" } else { "Maximum" };
                            ui.add(
                                Input::new(
                                    &mut state.compact_text[if column == 1 { 4 } else { 5 }],
                                )
                                .placeholder(name)
                                .width(100.0),
                            )
                            .accessible_name(name);
                        }
                        (7, 0) => {
                            select_with(
                                ui,
                                id,
                                "Account action",
                                &account,
                                SelectMode::Single(&mut state.account),
                                SelectOptions {
                                    show_label: false,
                                    presentation: SelectPresentation {
                                        field_width: Some(101.0),
                                        ..Default::default()
                                    },
                                    ..Default::default()
                                },
                            );
                        }
                        (7, 1) => {
                            auto_complete_with(
                                ui,
                                "Email",
                                &mut state.completion,
                                &choices,
                                CompletionOptions {
                                    placeholder: "Email",
                                    input: Some(&|input| input.width(210.0)),
                                    ..Default::default()
                                },
                            );
                        }
                        (8, 1 | 4) | (10, 2) => {
                            space_addon(ui, "$", SpaceAddonOptions::default());
                        }
                        (8, 0) | (9, 1) | (10, 1) => {
                            ui.add(Input::new(&mut state.address).width(115.0))
                                .accessible_name("Input here");
                        }
                        (8, _) => {
                            input_number_optional(
                                ui,
                                "Another input",
                                &mut state.amounts[column - 2],
                                0.0..=100.0,
                                egui_antd::InputNumberFieldOptions {
                                    hide_label: true,
                                    placeholder: "another input",
                                    ..Default::default()
                                },
                            );
                        }
                        (9, 0) => {
                            date_range_picker(
                                ui,
                                id,
                                ["Search start date", "Search end date"],
                                month,
                                &mut state.search_range,
                                Default::default(),
                            );
                        }
                        (9, 2) => {
                            ui.add(Button::primary("Search"));
                        }
                        (10, 0) => {
                            ui.add(Button::primary("Button"));
                        }
                        _ => unreachable!(),
                    }
                },
            );
        },
    );
}

/// Render neighboring button triggers, including a Dropdown and disabled Tooltip. Example: More opens Report.
fn compact_buttons(ui: &mut Ui, state: &mut State) {
    let icons = [
        "like",
        "comment",
        "star",
        "heart",
        "share-alt",
        "download",
        "ellipsis",
    ];
    let labels = [
        "Like", "Comment", "Star", "Heart", "Share", "Download", "More",
    ];
    space_compact(
        ui,
        icons.len(),
        SpaceCompactOptions {
            block: true,
            ..Default::default()
        },
        |index, ui| {
            let button = ui.add(Button::icon_only(labels[index], icon(icons[index])));
            if index == icons.len() - 1 {
                let items = [
                    ("Report", "warning"),
                    ("Mail", "mail"),
                    ("Mobile", "mobile"),
                ]
                .map(|(label, glyph)| DropdownItem {
                    icon: Some(icon(glyph)),
                    ..DropdownItem::new(label)
                });
                if let Some(item) = dropdown_on(
                    ui,
                    &button,
                    &items,
                    DropdownOptions {
                        trigger: egui_antd::DropdownTrigger::Click,
                        placement: RectAlign::BOTTOM_END,
                        ..Default::default()
                    },
                    None,
                    DropdownSelection::None,
                    None,
                )
                .item
                {
                    state.menu = Some(item);
                }
            } else {
                tooltip(button.clone(), labels[index]);
            }
            state.rects.push(button.rect);
        },
    );
    ui.add_space(14.0);
    space_compact(ui, 6, SpaceCompactOptions::default(), |index, ui| {
        let button = if index < 4 {
            Button::primary(format!("Button {}", index + 1))
        } else {
            Button::icon_only(
                if index == 4 {
                    "Disabled download"
                } else {
                    "Download again"
                },
                icon("download"),
            )
            .color(ButtonColor::Primary)
            .variant(ButtonVariant::Solid)
            .enabled(index != 4)
        };
        let response = ui.add(button);
        if index >= 4 {
            tooltip(response.clone(), "Tooltip");
        }
        state.rects.push(response.rect);
    });
    ui.add_space(14.0);
    space_compact(ui, 7, SpaceCompactOptions::default(), |index, ui| {
        let button = match index {
            0..=2 => Button::new(format!("Button {}", index + 1)),
            3..=4 => Button::icon_only(
                if index == 3 {
                    "Mixed disabled download"
                } else {
                    "Mixed download"
                },
                icon("download"),
            )
            .enabled(index != 3),
            5 => Button::primary("Button 4"),
            _ => Button::icon_only("Mixed More", icon("ellipsis"))
                .color(ButtonColor::Primary)
                .variant(ButtonVariant::Solid),
        };
        let response = ui.add(button);
        if index == 6 {
            let items = ["1st item", "2nd item", "3rd item"].map(DropdownItem::new);
            if let Some(item) = dropdown_on(
                ui,
                &response,
                &items,
                DropdownOptions {
                    trigger: egui_antd::DropdownTrigger::Click,
                    placement: RectAlign::BOTTOM_END,
                    ..Default::default()
                },
                None,
                DropdownSelection::None,
                None,
            )
            .item
            {
                state.menu = Some(item + 3);
            }
        } else if matches!(index, 3 | 4) {
            tooltip(response.clone(), "Tooltip");
        }
        state.rects.push(response.rect);
    });
}

/// Stack four groups with distinct button treatments. Example: the second column uses dashed borders.
fn compact_vertical(ui: &mut Ui, state: &mut State) {
    space_with(ui, 4, row(8.0), None, |column, ui| {
        space_compact(
            ui,
            3,
            SpaceCompactOptions {
                vertical: true,
                ..Default::default()
            },
            |index, ui| {
                let label = format!("Button {}", index + 1);
                let button = match column {
                    1 => Button::new(label).variant(ButtonVariant::Dashed),
                    2 => Button::primary(label),
                    _ => Button::new(label),
                };
                state.rects.push(ui.add(button).rect);
            },
        );
    });
}

/// Customize Space wrapper, item, and separator paint with native contents. Example: the first row has red bullets.
fn styles(ui: &mut Ui, state: &mut State) {
    use egui_antd::{SpacePartStyle, SpaceStyles};

    let mut separator = |ui: &mut Ui| {
        let mut format = egui::text::TextFormat::simple(FontId::proportional(14.0), Color32::RED);
        format.coords.push("wght", 700.0);
        let galley = ui.fonts_mut(|fonts| {
            fonts.layout_job(egui::text::LayoutJob::simple_format("•".to_owned(), format))
        });
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, Color32::RED);
    };
    SpaceStyles::show(
        ui,
        3,
        row(8.0),
        |_| SpaceStyles {
            root: SpacePartStyle {
                id_salt: Some(egui::IdSalt::new("demo-space-root")),
                padding: egui::Margin::same(8),
                border: egui::Stroke::new(2.0, Color32::GRAY),
                dashed_border: true,
                ..Default::default()
            },
            item: SpacePartStyle {
                fill: Color32::from_gray(240),
                padding: egui::Margin::same(4),
                ..Default::default()
            },
            separator: SpacePartStyle::default(),
        },
        Some(&mut separator),
        |index, ui| {
            state.rects.push(
                ui.add(Button::new(format!("Styled Button {}", index + 1)))
                    .rect,
            );
        },
    );
    ui.add_space(10.0);
    SpaceStyles::show(
        ui,
        3,
        row(24.0),
        |options| SpaceStyles {
            root: SpacePartStyle {
                fill: if options.gap.x == 24.0 {
                    Color32::from_rgb(230, 247, 255)
                } else {
                    Color32::from_rgb(255, 247, 230)
                },
                id_salt: Some(egui::IdSalt::new(if options.vertical {
                    "demo-space-root--vertical"
                } else {
                    "demo-space-root--horizontal"
                })),
                padding: egui::Margin::same(8),
                ..Default::default()
            },
            ..Default::default()
        },
        None,
        |index, ui| {
            state.rects.push(
                ui.add(Button::new(format!("Large Space Button {}", index + 1)))
                    .rect,
            );
        },
    );
}

/// Build a centered Space row with one uniform gap. Example: the small token yields an eight-point gap.
fn row(gap: f32) -> FlexOptions {
    FlexOptions {
        align: Align::Center,
        gap: vec2(gap, gap),
        ..Default::default()
    }
}

/// Render three nested Compact strips. Example: the province after InputNumber can change independently.
fn compact_nested(ui: &mut Ui, state: &mut State) {
    use egui_antd::{
        Branch, CascaderOptions, InputNumberFieldOptions, SearchOptions, cascader_with,
        input_number_field, input_search_with, time_picker_with,
    };

    const REGIONS: &[Branch<'static>] = &[
        Branch {
            label: "Zhejiang",
            children: &[Branch {
                label: "Hangzhou",
                children: &[Branch {
                    label: "West Lake",
                    children: &[],
                }],
            }],
        },
        Branch {
            label: "Jiangsu",
            children: &[Branch {
                label: "Nanjing",
                children: &[Branch {
                    label: "Zhong Hua Men",
                    children: &[],
                }],
            }],
        },
    ];
    let block = SpaceCompactOptions {
        block: true,
        ..Default::default()
    };
    let nested = SpaceCompactOptions::default();
    let choices = ["Opt1", "Opt2"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    space_with(
        ui,
        3,
        FlexOptions {
            vertical: true,
            gap: vec2(16.0, 16.0),
            ..Default::default()
        },
        None,
        |row, ui| match row {
            0 => {
                space_compact(ui, 3, block, |column, ui| {
                    if column == 1 {
                        state.rects.push(ui.add(Button::primary("Separator")).rect);
                        return;
                    }
                    space_compact(ui, 2, nested, |pair, ui| {
                        space_compact(ui, 2, nested, |index, ui| {
                            let response = match (column, pair, index) {
                                (0, 0, 0) => ui
                                    .add(
                                        Input::new(&mut state.address)
                                            .width(90.0)
                                            .placeholder("Typing..."),
                                    )
                                    .accessible_name("Typing"),
                                (0, 0, _) => {
                                    ui.add(Button::icon_only("Find typed text", icon("search")))
                                }
                                (0, 1, 0) => input_number_field(
                                    ui,
                                    "Nested quantity",
                                    &mut state.quantity,
                                    f64::NEG_INFINITY..=f64::INFINITY,
                                    InputNumberFieldOptions {
                                        hide_label: true,
                                        ..Default::default()
                                    },
                                ),
                                (0, 1, _) => select_with(
                                    ui,
                                    Id::unique("nested option"),
                                    "Nested option",
                                    &choices,
                                    SelectMode::Single(&mut state.selected_option),
                                    SelectOptions {
                                        show_label: false,
                                        presentation: SelectPresentation {
                                            field_width: Some(73.0),
                                            ..Default::default()
                                        },
                                        ..Default::default()
                                    },
                                ),
                                (2, 0, 0) => {
                                    let result = ui.scope(|ui| {
                                        input_search_with(
                                            ui,
                                            "Nested search",
                                            &mut state.searches[0],
                                            SearchOptions {
                                                placeholder: "Search",
                                                width: 79.0,
                                                submit_label: "Find nested text",
                                                ..Default::default()
                                            },
                                        );
                                    });
                                    result.response
                                }
                                (2, 0, _) => ui.add(Button::primary("Submit")),
                                (2, 1, 0) => ui
                                    .add(Input::new(&mut state.compact_text[0]).width(133.0))
                                    .accessible_name("Website"),
                                (2, _, _) => {
                                    let response =
                                        ui.add(Button::icon_only("Copy website", icon("copy")));
                                    if response.clicked() {
                                        ui.ctx().copy_text(state.compact_text[0].clone());
                                    }
                                    response
                                }
                                _ => unreachable!(),
                            };
                            state.rects.push(response.rect);
                        });
                    });
                });
            }
            1 => {
                space_compact(ui, 4, block, |column, ui| match column {
                    0 => {
                        space_compact(ui, 2, nested, |index, ui| {
                            if index == 0 {
                                time_picker_with(
                                    ui,
                                    Id::unique("nested time"),
                                    "Nested time",
                                    &mut state.time,
                                    Default::default(),
                                    TimePickerBehavior::default(),
                                );
                            } else {
                                ui.add(Button::primary("Submit"));
                            }
                        });
                    }
                    3 => {
                        space_compact(ui, 2, nested, |index, ui| {
                            if index == 0 {
                                cascader_with(
                                    ui,
                                    Id::unique("nested address"),
                                    "Nested address",
                                    REGIONS,
                                    CascaderValue::Path(&mut state.region),
                                    CascaderOptions {
                                        placeholder: Some("Select Address"),
                                        ..Default::default()
                                    },
                                );
                            } else {
                                ui.add(Button::primary("Submit"));
                            }
                        });
                    }
                    _ => {
                        ui.add(Button::primary("~"));
                    }
                });
            }
            _ => {
                space_compact(ui, 4, nested, |index, ui| {
                    let color = if index < 2 {
                        ButtonColor::Default
                    } else {
                        ButtonColor::Danger
                    };
                    ui.add(
                        Button::new(format!("Button {}", index + 1))
                            .color(color)
                            .variant(ButtonVariant::Solid),
                    );
                });
            }
        },
    );
}

/// Change the exact space remaining on each line. Example: 307 points wraps two 150-point items.
fn gap_in_line(ui: &mut Ui, state: &mut State) {
    egui_antd::switch(ui, "Single column", &mut state.narrow);
    let width = if state.narrow { 307.0 } else { 310.0 };
    ui.allocate_ui_with_layout(vec2(width, 0.0), egui::Layout::top_down(Align::Min), |ui| {
        let background = ui.painter().add(egui::Shape::Noop);
        let frame = space_with(
            ui,
            4,
            FlexOptions {
                wrap: true,
                gap: vec2(8.0, 8.0),
                ..Default::default()
            },
            None,
            |_, ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(150.0, 100.0), Sense::hover());
                ui.painter().rect_filled(rect, 0.0, Color32::RED);
                state.rects.push(rect);
            },
        );
        ui.painter().set(
            background,
            egui::Shape::rect_filled(
                Rect::from_min_size(frame.rect.min, vec2(width, frame.rect.height())),
                0.0,
                Color32::BLUE,
            ),
        );
    });
}

/// Scope the official blue Addon text to one component. Example: the adjacent primary button keeps white text.
fn addon_token(ui: &mut Ui) {
    use egui_antd::{
        ComponentTokens, ConfigProvider, SpaceAddonOptions, ThemeMetrics, space_addon,
    };

    ConfigProvider::new(Theme::LIGHT).show_with(
        ui,
        ThemeMetrics::current(ui),
        ComponentTokens {
            space_addon_text: Some(Color32::BLUE),
            ..Default::default()
        },
        ComponentDefaults::default(),
        |ui| {
            space_compact(ui, 2, SpaceCompactOptions::default(), |index, ui| {
                if index == 0 {
                    space_addon(ui, "Addon", SpaceAddonOptions::default());
                } else {
                    ui.add(Button::primary("Button"));
                }
            });
        },
    );
}

/// Find one official outlined glyph. Example: "download" paints the matching button icon.
fn icon(name: &str) -> OfficialIcon {
    OfficialIcon::find(name, IconStyle::Outlined).expect("official demo icon")
}

/// Save the verified frame outside source control. Example: the vertical demo records the stacked cards.
fn capture(ui: &mut Harness<'_, State>, name: &str) {
    let frame = ui.render().expect("render Space");
    if let Some(root) = env::var_os("EGUI_ANTD_CAPTURE_DIR") {
        let file = PathBuf::from(root)
            .join("space")
            .join(format!("{name}.png"));
        let pending = file.with_extension("png.part");
        fs::create_dir_all(file.parent().unwrap()).expect("create capture folder");
        frame
            .save_with_format(&pending, image::ImageFormat::Png)
            .expect("write capture");
        fs::rename(pending, file).expect("publish capture");
    }
}

/// Confirm that baseline and wrapping preserve popup and upload input at the normal Space entry point.
#[test]
fn space_official_basic_composition_and_vertical_cards() {
    let mut ui = scene("base");
    ui.run_steps(3);
    capture(&mut ui, "official-base");
    ui.get_by_label("Confirm").click();
    ui.run_steps(5);
    ui.get_by_label("Are you sure delete this task?");
    capture(&mut ui, "official-base-confirm");
    ui.get_by_label("Yes").click();
    ui.run_steps(6);
    assert_eq!(ui.state().confirmed, 1);
    ui.get_by_label("Click to Upload").click();
    ui.run_steps(4);
    assert_eq!(ui.state().upload, 1);

    let mut ui = scene("vertical");
    ui.run_steps(3);
    assert_eq!(ui.state().rects.len(), 3);
    for two in ui.state().rects.windows(2) {
        assert_eq!(two[0].width(), two[1].width());
        assert!(
            (two[1].top() - two[0].bottom() - 16.0).abs() < 0.1,
            "{two:?}"
        );
    }
    capture(&mut ui, "official-vertical");
}

/// Verify changes to presets, custom spacing, balanced alignment, separators and twenty-item wrapping.
#[test]
fn space_official_spacing_and_alignment() {
    let mut ui = scene("size");
    ui.run_steps(3);
    for (name, points) in [("small", 8.0), ("medium", 16.0), ("large", 24.0)] {
        ui.get_by_label(name).click();
        ui.run_steps(4);
        let [first, second, ..] = ui.state().rects[..] else {
            panic!("Space buttons")
        };
        assert_eq!(second.left() - first.right(), points);
    }
    capture(&mut ui, "official-size");
    ui.get_by_label("customize").click();
    ui.run_steps(4);
    ui.get_by_label("Custom gap").focus();
    ui.run_steps(2);
    ui.key_press(Key::End);
    ui.run_steps(3);
    assert_eq!(ui.state().points, 100.0);
    capture(&mut ui, "official-size-custom");

    let mut ui = scene("align");
    ui.run_steps(3);
    let rect = &ui.state().rects;
    assert_eq!(rect.len(), 15);
    assert!((rect[0].center().y - rect[2].center().y).abs() <= 0.5);
    assert_eq!(rect[3].top(), rect[5].top());
    assert_eq!(rect[6].bottom(), rect[8].bottom());
    capture(&mut ui, "official-align");

    let mut ui = scene("wrap");
    ui.set_size(vec2(380.0, 380.0));
    ui.run_steps(4);
    let boxes = &ui.state().rects;
    assert_eq!(boxes.len(), 20);
    let next = boxes
        .iter()
        .position(|rect| rect.top() > boxes[0].top())
        .expect("wrapped row");
    assert_eq!(boxes[next].top() - boxes[0].bottom(), 16.0);
    assert_eq!(boxes[1].left() - boxes[0].right(), 8.0);
    capture(&mut ui, "official-wrap");

    let mut ui = scene("separator");
    ui.run_steps(3);
    let links = &ui.state().rects;
    assert_eq!(links[1].left() - links[0].right(), 33.0);
    assert_eq!(links[2].left() - links[1].right(), 33.0);
    capture(&mut ui, "official-separator");

    let mut ui = scene("style-class");
    ui.run_steps(3);
    assert_eq!(
        ui.state().rects[4].left() - ui.state().rects[3].right(),
        24.0
    );
    capture(&mut ui, "official-style-class");
}

/// Prove compact grouping preserves field and menu events along shared edges.
#[test]
fn space_official_compact_controls_and_vertical_buttons() {
    let mut ui = scene("compact");
    ui.run_steps(4);
    let boxes = &ui.state().rects;
    assert_eq!(boxes[0].height(), 24.0);
    assert_eq!(boxes[1].height(), 24.0);
    for two in boxes[..8].chunks_exact(2) {
        assert!(
            (two[0].right() - two[1].left() - 1.0).abs() < 0.1,
            "{two:?}"
        );
    }
    assert_eq!(boxes[8].top(), boxes[9].top());
    assert_eq!(boxes[17].top(), boxes[18].top());
    capture(&mut ui, "official-compact");
    ui.get_by_label("Province").click();
    ui.run_steps(5);
    ui.get_by_label("Jiangsu").click();
    ui.run_steps(5);
    assert_eq!(ui.state().province, Some(1));
    assert_eq!(ui.state().address, "Xihu District, Hangzhou");
    ui.get_by_label("Delivery date").click();
    ui.run_steps(5);
    capture(&mut ui, "official-compact-popup");
    ui.key_press(Key::Escape);
    ui.run_steps(5);
    ui.get_by_label("Delivery area").click();
    ui.run_steps(5);
    ui.get_by_label("Zhejiang").click();
    ui.run_steps(4);
    ui.get_by_label("Hangzhou").click();
    ui.run_steps(4);
    ui.get_by_label("West Lake").click();
    ui.run_steps(4);
    assert_eq!(ui.state().region, [0, 0, 0]);
    capture(&mut ui, "official-compact-cascader-selected");
    ui.get_by_label("Search phone").hover();
    ui.run_steps(4);
    ui.get_by_label("Clear phone").click();
    ui.run_steps(4);
    assert_eq!(ui.state().searches, ["0571", "", "+1"]);
    capture(&mut ui, "official-compact-search-cleared");

    let mut ui = scene("compact-buttons");
    ui.run_steps(4);
    capture(&mut ui, "official-compact-buttons");
    ui.get_by_label("More").click();
    ui.run_steps(5);
    ui.get_by_label("Report");
    capture(&mut ui, "official-compact-buttons-menu");
    ui.get_by_label("Report").click();
    ui.run_steps(5);
    assert_eq!(ui.state().menu, Some(0));
    ui.get_by_label("Mixed More").click();
    ui.run_steps(5);
    capture(&mut ui, "official-compact-buttons-mixed-menu");
    ui.get_by_label("2nd item").click();
    ui.run_steps(5);
    assert_eq!(ui.state().menu, Some(4));

    let mut ui = scene("compact-button-vertical");
    ui.run_steps(4);
    for group in ui.state().rects.chunks_exact(3) {
        assert_eq!(group[0].bottom() - group[1].top(), 1.0);
        assert_eq!(group[1].bottom() - group[2].top(), 1.0);
    }
    capture(&mut ui, "official-compact-button-vertical");
}

/// Verify connected edges, popup selection, exact line fit and scoped Addon colors.
#[test]
fn space_debug_nested_and_wrap_thresholds() {
    let mut ui = scene("compact-nested");
    ui.state_mut().address.clear();
    ui.state_mut().searches[0].clear();
    ui.state_mut().compact_text[0] = "mysite".to_owned();
    ui.run_steps(5);
    let rects = &ui.state().rects;
    assert_eq!(rects.len(), 9);
    for pair in rects.windows(2) {
        assert!(
            (pair[0].right() - pair[1].left() - 1.0).abs() < 0.1,
            "{pair:?}"
        );
        assert_eq!(pair[0].top(), pair[1].top(), "{pair:?}");
    }
    capture(&mut ui, "official-compact-nested");
    ui.get_by_label("Nested option").click();
    ui.run_steps(5);
    ui.get_by_label("Opt2").click();
    ui.run_steps(5);
    assert_eq!(ui.state().selected_option, Some(1));
    assert_eq!(ui.state().quantity, 12.0);
    ui.get_by_label("Nested address").click();
    ui.run_steps(5);
    for option in ["Jiangsu", "Nanjing", "Zhong Hua Men"] {
        ui.get_by_label(option).click();
        ui.run_steps(5);
    }
    assert_eq!(ui.state().region, [1, 0, 0]);
    capture(&mut ui, "official-compact-nested-selected");

    let mut ui = scene("gap-in-line");
    ui.run_steps(5);
    let rects = &ui.state().rects;
    assert_eq!(rects[0].top(), rects[1].top());
    assert_eq!(rects[1].left() - rects[0].right(), 8.0);
    assert_eq!(rects[2].top() - rects[0].bottom(), 8.0);
    capture(&mut ui, "official-gap-in-line");
    ui.get_by_label("Single column").click();
    ui.run_steps(5);
    assert!(ui.state().narrow);
    for pair in ui.state().rects.windows(2) {
        assert_eq!(pair[0].left(), pair[1].left());
        assert_eq!(pair[1].top() - pair[0].bottom(), 8.0);
    }
    capture(&mut ui, "official-gap-in-line-single");

    let mut ui = scene("component-token");
    ui.run_steps(5);
    let frame = ui.render().expect("render themed Addon");
    assert!(frame.pixels().any(|pixel| pixel.0 == [0, 0, 255, 255]));
    capture(&mut ui, "official-component-token");
}
