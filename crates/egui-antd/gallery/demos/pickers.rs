use egui::{Align, Color32, ScrollArea, Ui};
use egui_antd::{
    Branch, Button, CalendarLocale, CalendarMode, CalendarOptions, CalendarPresentation, Date,
    DatePanel, DatePickerOptions, InputNumberOptions, MenuPresentation, OptionItem, RemoteSelect,
    SelectMode, SelectOptions, SelectPresentation, SelectRemoteOption, SelectRequest, SelectValue,
    SliderMark, SliderOptions, TabBarExtras, TextKind, Theme, Time, TimePickerOptions,
    anchor_with_active, auto_complete, breadcrumb, calendar_with, cascader, checkbox, collapse,
    color_picker, date_picker, date_picker_input, date_picker_panel, date_range_picker, dropdown,
    input_number, input_number_with, mentions, menu, pagination, paint_text, radio, rate,
    segmented, select, select_with, slider, slider_range, slider_with, steps, switch,
    tabs_optional, time_picker, time_picker_input, time_range_picker, tree, tree_select,
    typography,
};

#[path = "color_examples.rs"]
mod color_examples;
#[path = "controls_styles_examples.rs"]
mod controls_styles_examples;
#[path = "input_official_examples.rs"]
mod input_official_examples;
#[path = "slider_examples.rs"]
mod slider_examples;

/// Select an official control example while retaining each example's own state.
pub(crate) fn show_official_controls(ui: &mut Ui, slug: &str) -> bool {
    let choices: &[&str] = match slug {
        "input" => &[
            "Overview",
            "OTP",
            "Numeric tooltip",
            "Styles",
            "Basic",
            "Size",
            "Variant",
            "Count",
            "TextArea",
            "Status",
        ],
        "input-number" => &["Overview", "Focus", "Styles"],
        "slider" => &[
            "Overview",
            "With InputNumber",
            "Endpoint icons",
            "Tooltip formatter",
            "Styles",
        ],
        "rate" => &["Overview", "Size", "Descriptions", "Disabled"],
        "checkbox" => &["Overview", "Grid", "Styles"],
        "pagination" | "radio" => &["Overview", "Styles"],
        "switch" => &["Overview", "Styles"],
        _ => return false,
    };
    let mut index = 0;
    with_state(ui, slug, 0_usize, |ui, selected| {
        segmented(ui, choices, selected);
        index = *selected;
    });
    if index == 0 {
        return false;
    }
    ui.push_id((slug, index), |ui| match (slug, index) {
        ("input", 1) => with_state(
            ui,
            "otp",
            std::array::from_fn(|_| String::new()),
            |ui, values| {
                input_official_examples::otp(ui, values);
            },
        ),
        ("input", 2) => with_state(ui, "numeric tooltip", String::new(), |ui, value| {
            input_official_examples::input_tooltip(ui, value);
        }),
        ("input", 3) => with_state(
            ui,
            "styled input",
            controls_styles_examples::StyledInputs::default(),
            controls_styles_examples::input_styles,
        ),
        ("input", 4) => with_state(
            ui,
            "basic input",
            String::new(),
            input_official_examples::basic,
        ),
        ("input", 5) => with_state(
            ui,
            "input sizes",
            std::array::from_fn(|_| String::new()),
            input_official_examples::sizes,
        ),
        ("input", 6) => with_state(
            ui,
            "input variants",
            std::array::from_fn(|_| String::new()),
            input_official_examples::variants,
        ),
        ("input", 7) => with_state(
            ui,
            "input counts",
            std::array::from_fn(|_| String::new()),
            input_official_examples::counts,
        ),
        ("input", 8) => with_state(
            ui,
            "official textarea",
            std::array::from_fn(|_| String::new()),
            input_official_examples::textarea,
        ),
        ("input", _) => with_state(
            ui,
            "input statuses",
            std::array::from_fn(|_| String::new()),
            input_official_examples::statuses,
        ),
        ("input-number", 1) => with_state(
            ui,
            "number focus",
            999.0,
            controls_styles_examples::number_focus,
        ),
        ("input-number", _) => with_state(ui, "number styles", [None; 2], |ui, values| {
            controls_styles_examples::number_styles(ui, values);
        }),
        ("slider", _) => with_state(
            ui,
            "slider example",
            slider_examples::SliderExamples::default(),
            |ui, example| {
                example.show(
                    ui,
                    [
                        "input-number",
                        "icon-slider",
                        "tip-formatter",
                        "style-class",
                    ][index - 1],
                );
            },
        ),
        ("rate", _) => with_state(
            ui,
            "rating example",
            [
                match index {
                    2 => 3.0,
                    3 => 2.0,
                    _ => 0.0,
                },
                0.0,
                0.0,
            ],
            |ui, values| {
                input_official_examples::rate(ui, ["size", "text", "disabled"][index - 1], values);
            },
        ),
        ("checkbox", 1) => with_state(
            ui,
            "checkbox grid",
            [false; 5],
            input_official_examples::checkbox_layout,
        ),
        ("checkbox", _) => with_state(ui, "checkbox styles", [false, true], |ui, values| {
            controls_styles_examples::checks(ui, values);
        }),
        ("pagination", _) => with_state(
            ui,
            "pagination styles",
            [egui_antd::PaginationState::default(); 2],
            super::content_styles_examples::pagination_styles,
        ),
        ("radio", _) => with_state(
            ui,
            "radio styles",
            0_usize,
            super::content_styles_examples::radio_styles,
        ),
        ("switch", _) => with_state(ui, "switch styles", [false, false, true], |ui, values| {
            controls_styles_examples::switches(ui, values);
        }),
        _ => {}
    });
    true
}
#[path = "nav_interaction_examples.rs"]
pub(super) mod nav_interaction_examples;
#[path = "nav_style_examples.rs"]
mod nav_style_examples;
#[path = "tabs_popup.rs"]
mod tabs_popup;

const CITIES: &[&str] = &["Beijing", "Berlin", "London", "Paris"];
const SECTIONS: &[&str] = &["Introduction", "Usage", "API reference"];
const LEVELS: &[&str] = &["Normal", "High", "Urgent"];
const FILES: &[Branch<'_>] = &[
    Branch {
        label: "Design",
        children: &[
            Branch {
                label: "Components",
                children: &[],
            },
            Branch {
                label: "Tokens",
                children: &[],
            },
        ],
    },
    Branch {
        label: "Engineering",
        children: &[
            Branch {
                label: "Documentation",
                children: &[],
            },
            Branch {
                label: "Examples",
                children: &[],
            },
        ],
    },
];

/// Render a picker, navigation, or control demo. Example: `show(ui, "switch") → true`.
pub fn show(ui: &mut Ui, slug: &str) -> bool {
    if slug != "input" && slug != "input-number" && show_official_controls(ui, slug) {
        return true;
    }
    match slug {
        "anchor" => anchor_demo(ui),
        "breadcrumb" => breadcrumb_demo(ui),
        "dropdown" => dropdown_demo(ui),
        "menu" => menu_demo(ui),
        "pagination" => pagination_demo(ui),
        "steps" => steps_demo(ui),
        "tabs" => tabs_demo(ui),
        "carousel" => carousel_demo(ui),
        "checkbox" => with_state(ui, "checkbox", false, |ui, checked| {
            checkbox(ui, "Subscribe to updates", checked);
            typography(
                ui,
                TextKind::Body,
                if *checked {
                    "Subscribed"
                } else {
                    "Not subscribed"
                },
            );
        }),
        "radio" => index_demo(ui, "Priority", LEVELS, |ui, labels, active| {
            radio(ui, labels, active);
        }),
        "switch" => with_state(ui, "switch", false, |ui, active| {
            switch(ui, "Airplane mode", active);
            typography(
                ui,
                TextKind::Body,
                if *active {
                    "Airplane mode on"
                } else {
                    "Airplane mode off"
                },
            );
        }),
        "rate" => with_state(ui, "rating", 2_usize, |ui, value| {
            rate(ui, 5, value);
            typography(ui, TextKind::Body, format!("Rating {value} of 5"));
        }),
        "segmented" => index_demo(
            ui,
            "Time span",
            &["Day", "Week", "Month"],
            |ui, labels, active| {
                segmented(ui, labels, active);
            },
        ),
        "input-number" => numeric_demo(ui),
        "slider" => slider_demo(ui),
        "color-picker" => colors_demo(ui),
        "collapse" => {
            collapse(ui, ui.scope_id().with("project"), "Project details", |ui| {
                typography(ui, TextKind::Body, "Owner Ada Chen");
                typography(ui, TextKind::Body, "Last updated today");
            });
            collapse(ui, ui.scope_id().with("billing"), "Billing", |ui| {
                typography(ui, TextKind::Body, "Annual subscription");
            });
            egui_antd::divider(ui, Some("Accordion"));
            with_state(ui, "accordion", vec!["delivery"], |ui, active| {
                let panels = [
                    egui_antd::CollapsePanel::new("delivery", "Delivery"),
                    egui_antd::CollapsePanel::new("returns", "Returns"),
                ];
                egui_antd::collapse_group(
                    ui,
                    ui.scope_id().with("group"),
                    &panels,
                    active,
                    egui_antd::CollapseOptions {
                        accordion: true,
                        style: egui_antd::CollapseStyle::Borderless,
                        ..Default::default()
                    },
                    |ui, key| {
                        let text = if key == "delivery" {
                            "Ships in two days"
                        } else {
                            "Returns within 30 days"
                        };
                        typography(ui, TextKind::Body, text);
                    },
                );
            });
            collapse_header_demo(ui);
        }
        "select" => select_demo(ui),
        "auto-complete" => autocomplete_demo(ui),
        "mentions" => mentions_demo(ui),
        "cascader" | "tree-select" | "tree" => branch_demo(ui, slug),
        "calendar" => calendar_demo(ui),
        "date-picker" => dates_demo(ui),
        "time-picker" => times_demo(ui),
        _ => return false,
    }
    true
}

/// Show Collapse header options. Example: Settings stays independent of its section.
fn collapse_header_demo(ui: &mut Ui) {
    use egui_antd::{
        CollapseArrowPlacement, CollapseHeader, CollapseIconState, CollapseOptions, CollapsePanel,
        CollapsePresentation, CollapseTrigger, IconColors, IconStyle, OfficialIcon, Size,
        collapse_group_presented,
    };

    egui_antd::divider(ui, Some("Header actions"));
    with_state(
        ui,
        "collapse header settings",
        (vec!["extra"], false, false),
        |ui, state| {
            checkbox(ui, "Arrow at end", &mut state.1);
            let clicked = std::cell::Cell::new(false);
            let settings = |ui: &mut Ui, _| {
                clicked.set(ui.add(Button::new("Settings").size(Size::Small)).clicked());
            };
            let smile = |ui: &Ui, state: CollapseIconState| {
                if let Some(icon) = OfficialIcon::find("smile", IconStyle::Outlined) {
                    icon.paint(
                        ui,
                        state.rect,
                        IconColors {
                            primary: state.color,
                            secondary: Theme::current(ui).surface,
                        },
                    );
                }
            };
            let panels = [
                CollapsePanel::new("extra", "Panel with extra action"),
                CollapsePanel::new("header", "Title or arrow"),
                CollapsePanel::new("icon", "Arrow only"),
                CollapsePanel {
                    show_arrow: false,
                    ..CollapsePanel::new("plain", "No arrow")
                },
            ];
            let headers = [
                CollapseHeader {
                    extra_width: 84.0,
                    extra: Some(&settings),
                    ..Default::default()
                },
                CollapseHeader {
                    trigger: Some(CollapseTrigger::Header),
                    title_icon: Some(&smile),
                    ..Default::default()
                },
                CollapseHeader {
                    trigger: Some(CollapseTrigger::Icon),
                    ..Default::default()
                },
            ];
            collapse_group_presented(
                ui,
                ui.scope_id().with("header variants"),
                &panels,
                &mut state.0,
                CollapseOptions::default(),
                CollapsePresentation {
                    arrow_placement: if state.1 {
                        CollapseArrowPlacement::End
                    } else {
                        CollapseArrowPlacement::Start
                    },
                    headers: &headers,
                    ..Default::default()
                },
                |ui, key| {
                    typography(ui, TextKind::Body, format!("Content for {key}"));
                },
            );
            if clicked.get() {
                state.2 = !state.2;
            }
            if state.2 {
                typography(ui, TextKind::Body, "Settings opened");
            }
        },
    );
}

/// Show a regular field and the Ant Design custom textarea example. Example: `ab` suggests `abab`.
fn autocomplete_demo(ui: &mut Ui) {
    use std::cell::Cell;

    use egui_antd::{CompletionOption, CompletionOptions, auto_complete_with};

    with_state(ui, "city", String::new(), |ui, value| {
        auto_complete(ui, "City", value, CITIES);
        typography(ui, TextKind::Body, format!("Entered city {value}"));
    });
    egui_antd::divider(ui, None);
    with_state(
        ui,
        "custom-input",
        (String::new(), String::new()),
        |ui, (value, query)| {
            let suggestions = [query.clone(), query.repeat(2), query.repeat(3)];
            let options = suggestions.each_ref().map(|text| CompletionOption {
                label: text,
                value: text,
                enabled: true,
            });
            let next_query = Cell::new(None);
            auto_complete_with(
                ui,
                "Custom input",
                value,
                if query.is_empty() { &[] } else { &options },
                CompletionOptions {
                    input: Some(&|input| {
                        input
                            .textarea_height(50.0)
                            .width(200.0)
                            .placeholder("input here")
                    }),
                    unfiltered: true,
                    on_search: Some(&|text| next_query.set(Some(text.to_owned()))),
                    ..Default::default()
                },
            );
            if let Some(next) = next_query.into_inner() {
                *query = next;
                ui.ctx().request_repaint();
            }
        },
    );
}

/// Show a fixed field and a growing textarea. Example: Enter adds a row outside suggestions.
fn mentions_demo(ui: &mut Ui) {
    use egui_antd::{CompletionOption, MentionsAutoSize, MentionsOptions, mentions_with};

    with_state(ui, "comment", String::new(), |ui, value| {
        mentions(ui, "Project comment", value, &["Ada", "Alex", "Sam"]);
        typography(ui, TextKind::Body, format!("Comment {value}"));
    });
    egui_antd::divider(ui, None);
    with_state(ui, "discussion", String::new(), |ui, value| {
        let members = [
            CompletionOption {
                label: "Alex Rivera",
                value: "alex",
                enabled: true,
            },
            CompletionOption {
                label: "Riley Chen",
                value: "riley",
                enabled: true,
            },
        ];
        mentions_with(
            ui,
            "Discussion",
            value,
            &members,
            MentionsOptions {
                auto_size: Some(MentionsAutoSize {
                    min_rows: 2,
                    max_rows: Some(6),
                }),
                ..Default::default()
            },
        );
    });
    egui_antd::divider(ui, None);
    with_state(ui, "custom mention popup", String::new(), |ui, value| {
        let members = ["afc163", "zombieJ", "yesmeck"].map(|member| CompletionOption {
            label: member,
            value: member,
            enabled: true,
        });
        mentions_with(
            ui,
            "Team mention",
            value,
            &members,
            MentionsOptions {
                popup_render: Some(&|ui, menu| {
                    egui::Frame::new()
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            typography(ui, TextKind::Strong, "Custom Header");
                        });
                    egui_antd::divider(ui, None);
                    menu(ui);
                }),
                ..Default::default()
            },
        );
    });
}

/// Demonstrate arrows, drag, dot positions and fading. Example: End moves the indicators to the right.
fn carousel_demo(ui: &mut Ui) {
    use egui_antd::{
        CarouselAutoplay, CarouselCommand, CarouselDotPlacement, CarouselEffect, CarouselOptions,
        carousel_with,
    };

    with_state(
        ui,
        "carousel-options",
        (0_usize, false, false, true, false),
        |ui, (placement, fade, autoplay, dots, wait)| {
            let mut command = None;
            ui.horizontal_wrapped(|ui| {
                segmented(ui, &["Bottom", "Top", "Start", "End"], placement);
                checkbox(ui, "Fade", fade);
                checkbox(ui, "Autoplay", autoplay);
                checkbox(ui, "Dots", dots);
                checkbox(ui, "Wait for animation", wait);
                if ui.add(Button::new("Jump to third slide")).clicked() {
                    command = Some(CarouselCommand::GoTo {
                        index: 2,
                        animate: false,
                    });
                }
            });
            with_state(ui, "slide", 0_usize, |ui, page| {
                let options = CarouselOptions {
                    arrows: true,
                    dots: *dots,
                    wait_for_animate: *wait,
                    dot_placement: [
                        CarouselDotPlacement::Bottom,
                        CarouselDotPlacement::Top,
                        CarouselDotPlacement::Start,
                        CarouselDotPlacement::End,
                    ][*placement],
                    effect: if *fade {
                        CarouselEffect::Fade
                    } else {
                        CarouselEffect::Scroll
                    },
                    draggable: true,
                    autoplay: autoplay.then_some(CarouselAutoplay {
                        dot_duration: true,
                        ..CarouselAutoplay::default()
                    }),
                    ..CarouselOptions::default()
                };
                carousel_with(
                    ui,
                    ui.scope_id().with("carousel"),
                    3,
                    page,
                    options,
                    command,
                    |ui, index| {
                        let title = ["Plan", "Build", "Ship"][index];
                        let rect = ui.max_rect();
                        ui.painter()
                            .rect_filled(rect, 0, Color32::from_rgb(54, 77, 121));
                        ui.vertical_centered(|ui| {
                            ui.add_space(64.0);
                            paint_text(ui, title, egui::FontId::proportional(18.0), Color32::WHITE);
                        });
                    },
                );
            });
        },
    );
    egui_antd::divider(ui, Some("Adaptive height"));
    with_state(ui, "adaptive-carousel", 0_usize, |ui, page| {
        carousel_with(
            ui,
            ui.scope_id().with("adaptive-height"),
            3,
            page,
            CarouselOptions {
                adaptive_height: true,
                arrows: true,
                ..CarouselOptions::default()
            },
            None,
            |ui, index| {
                let height = [84.0, 148.0, 212.0][index];
                let (rect, _) = ui.allocate_exact_size(
                    egui::vec2(ui.available_width(), height),
                    egui::Sense::hover(),
                );
                ui.painter()
                    .rect_filled(rect, 0, Color32::from_rgb(54, 77, 121));
                ui.painter().text(
                    rect.center(),
                    egui::Align2::CENTER_CENTER,
                    format!("{}", index + 1),
                    egui::FontId::proportional(18.0),
                    Color32::WHITE,
                );
            },
        );
    });
    multiple_carousel_demo(ui);
}

/// Demonstrate responsive windows and custom navigation. Example: three cards advance two at a time.
fn multiple_carousel_demo(ui: &mut Ui) {
    use egui_antd::{CarouselArrow, CarouselBreakpoint, CarouselOptions, carousel_with};

    const BREAKPOINTS: &[CarouselBreakpoint] = &[CarouselBreakpoint {
        max_width: 540.0,
        slides_to_show: 2,
        slides_to_scroll: 1,
    }];
    let colors = [
        Color32::from_rgb(54, 77, 121),
        Color32::from_rgb(70, 94, 141),
        Color32::from_rgb(88, 109, 157),
        Color32::from_rgb(41, 67, 103),
        Color32::from_rgb(58, 94, 133),
        Color32::from_rgb(82, 116, 147),
    ];
    let paint = |ui: &Ui, response: &egui::Response, direction: egui_antd::CarouselArrowState| {
        let rect = response.rect;
        let fill = if response.hovered() {
            Color32::from_rgb(36, 61, 107)
        } else {
            Color32::from_rgb(23, 39, 69)
        };
        ui.painter()
            .circle_filled(rect.center(), rect.width() * 0.5, fill);
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            if direction.direction.x > 0.0 {
                "+"
            } else {
                "−"
            },
            egui::FontId::proportional(14.0),
            Color32::WHITE,
        );
    };
    egui_antd::divider(ui, Some("Multiple slides"));
    with_state(
        ui,
        "multiple-carousel",
        (0_usize, false),
        |ui, (page, infinite)| {
            checkbox(ui, "Loop", infinite);
            carousel_with(
                ui,
                ui.scope_id().with("multiple-carousel"),
                colors.len(),
                page,
                CarouselOptions {
                    height: 120.0,
                    arrows: true,
                    draggable: true,
                    infinite: *infinite,
                    slides_to_show: 3,
                    slides_to_scroll: 2,
                    responsive: BREAKPOINTS,
                    prev_arrow: Some(CarouselArrow {
                        label: "Previous cards",
                        size: Some(28.0),
                        paint,
                    }),
                    next_arrow: Some(CarouselArrow {
                        label: "Next cards",
                        size: Some(28.0),
                        paint,
                    }),
                    ..Default::default()
                },
                None,
                |ui, index| {
                    let rect = ui.max_rect();
                    ui.painter().rect_filled(rect, 0, colors[index]);
                    ui.painter().text(
                        rect.center(),
                        egui::Align2::CENTER_CENTER,
                        (index + 1).to_string(),
                        egui::FontId::proportional(18.0),
                        Color32::WHITE,
                    );
                },
            )
            .0;
        },
    );
}

/// Show free-form color editing and named palettes in independent controls.
fn colors_demo(ui: &mut Ui) {
    use egui_antd::{
        ColorFormat, ColorPickerOptions, ColorPickerPanel, ColorPickerTrigger, ColorPreset,
        color_picker_with,
    };
    with_state(ui, "swatch", Theme::LIGHT.primary.normal, |ui, color| {
        color_picker(ui, "Accent color", color);
    });
    const BLUES: &[Color32] = &[
        Color32::from_rgb(230, 244, 255),
        Color32::from_rgb(186, 224, 255),
        Color32::from_rgb(145, 202, 255),
        Color32::from_rgb(105, 177, 255),
        Color32::from_rgb(64, 150, 255),
        Color32::from_rgb(22, 119, 255),
        Color32::from_rgb(9, 88, 217),
        Color32::from_rgb(0, 58, 140),
    ];
    const WARM: &[Color32] = &[
        Color32::from_rgb(255, 77, 79),
        Color32::from_rgb(250, 140, 22),
        Color32::from_rgb(250, 173, 20),
        Color32::from_rgb(235, 47, 150),
    ];
    let presets = [
        ColorPreset {
            label: "Primary palette",
            colors: BLUES,
            default_open: true,
        },
        ColorPreset {
            label: "Warm palette",
            colors: WARM,
            default_open: false,
        },
    ];
    with_state(
        ui,
        "preset-swatch",
        Theme::LIGHT.primary.normal,
        |ui, color| {
            color_picker_with(
                ui,
                "Preset color",
                color,
                ColorPickerOptions {
                    presets: &presets,
                    default_format: ColorFormat::Rgb,
                    disable_format: true,
                    show_text: true,
                    ..Default::default()
                },
            );
        },
    );
    with_state(
        ui,
        "gradient",
        vec![
            egui_antd::ColorStop {
                percent: 0.0,
                color: Color32::from_rgb(16, 142, 233),
            },
            egui_antd::ColorStop {
                percent: 100.0,
                color: Color32::from_rgb(135, 208, 104),
            },
        ],
        |ui, stops| {
            egui_antd::gradient_color_picker(
                ui,
                "Gradient color",
                stops,
                ColorPickerOptions {
                    show_text: true,
                    ..Default::default()
                },
            );
        },
    );
    with_state(
        ui,
        "combined-color",
        egui_antd::ColorPickerValue::Gradient(vec![
            egui_antd::ColorStop {
                percent: 0.0,
                color: Color32::from_rgb(16, 142, 233),
            },
            egui_antd::ColorStop {
                percent: 100.0,
                color: Color32::from_rgb(135, 208, 104),
            },
        ]),
        |ui, value| {
            egui_antd::color_picker_modes(
                ui,
                "Switch color mode",
                value,
                ColorPickerOptions {
                    show_text: true,
                    allow_clear: true,
                    ..Default::default()
                },
            );
        },
    );
    with_state(
        ui,
        "hover-swatch",
        Theme::LIGHT.primary.normal,
        |ui, color| {
            color_picker_with(
                ui,
                "Hover color",
                color,
                ColorPickerOptions {
                    trigger: ColorPickerTrigger::Hover,
                    ..Default::default()
                },
            );
        },
    );
    with_state(
        ui,
        "header-swatch",
        Theme::LIGHT.primary.normal,
        |ui, color| {
            color_picker_with(
                ui,
                "Color picker with heading",
                color,
                ColorPickerOptions {
                    panel_header: Some(&|ui: &mut Ui| {
                        egui_antd::paint_text(
                            ui,
                            "Color Picker",
                            egui::FontId::proportional(12.0),
                            Theme::current(ui).text,
                        );
                        ui.add_space(6.0);
                    }),
                    show_text: true,
                    ..Default::default()
                },
            );
        },
    );
    let render = |ui: &mut Ui, panel: &mut ColorPickerPanel<'_>| {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            ui.vertical(|ui| {
                ui.set_width(198.0);
                panel.presets(ui);
            });
            let (rule, _) = ui.allocate_exact_size(egui::vec2(1.0, 240.0), egui::Sense::hover());
            ui.painter().rect_filled(rule, 0, Theme::current(ui).border);
            panel.picker(ui);
        });
    };
    with_state(
        ui,
        "horizontal color picker",
        Theme::LIGHT.primary.normal,
        |ui, color| {
            color_picker_with(
                ui,
                "Color picker with split panel",
                color,
                ColorPickerOptions {
                    presets: &presets,
                    panel_width: Some(457.0),
                    panel_render: Some(&render),
                    show_text: true,
                    ..Default::default()
                },
            );
        },
    );
    with_state(
        ui,
        "official color examples",
        color_examples::ColorExamples::default(),
        |ui, examples| {
            for example in [
                "size",
                "controlled",
                "text-render",
                "disabled",
                "disabled-alpha",
                "trigger",
                "format",
                "style-class",
                "presets",
                "panel-render",
            ] {
                ui.push_id(example, |ui| examples.show(ui, example));
            }
        },
    );
}

/// Show flat navigation and a hierarchy with independent selection and expansion.
fn menu_demo(ui: &mut Ui) {
    match nav_interaction_examples::choose(
        ui,
        &[
            "Menu",
            "Sider current",
            "Semantic styles",
            "Switch mode and style",
        ],
    ) {
        1 => return nav_style_examples::menu_cases(ui, false),
        2 => return nav_style_examples::menu_cases(ui, true),
        3 => return nav_interaction_examples::menu_mode_sample(ui),
        _ => {}
    }
    use egui_antd::{
        DropdownTrigger, IconStyle, InlineMenuOptions, MenuEntry, OfficialIcon, inline_menu_with,
    };
    index_demo(
        ui,
        "Active item",
        &["Overview", "Activity", "Settings"],
        |ui, labels, active| {
            menu(ui, labels, active, true);
        },
    );
    egui_antd::divider(ui, Some("Inline menu"));
    let items = [
        MenuEntry::Item {
            key: "workspace",
            label: "Workspace",
            icon: OfficialIcon::find("appstore", IconStyle::Outlined),
            disabled: false,
            danger: false,
        },
        MenuEntry::SubMenu {
            key: "projects",
            label: "Projects",
            icon: OfficialIcon::find("folder", IconStyle::Outlined),
            disabled: false,
            children: &[
                MenuEntry::item("recent", "Recent"),
                MenuEntry::item("archived", "Archived"),
            ],
        },
    ];
    with_state(
        ui,
        "inline-menu",
        (
            std::collections::BTreeSet::from(["workspace".to_owned()]),
            std::collections::BTreeSet::new(),
            false,
            true,
            false,
            false,
        ),
        |ui, (selected, open, multiple, selectable, collapsed, click)| {
            ui.horizontal_wrapped(|ui| {
                checkbox(ui, "Multiple", multiple);
                checkbox(ui, "Selectable", selectable);
                checkbox(ui, "Collapsed", collapsed);
                if *collapsed {
                    checkbox(ui, "Open submenu on click", click);
                }
            });
            let changes = inline_menu_with(
                ui,
                ui.scope_id().with("hierarchy"),
                &items,
                selected,
                open,
                InlineMenuOptions {
                    multiple: *multiple,
                    selectable: *selectable,
                    collapsed: *collapsed,
                    collapsed_trigger: if *click {
                        DropdownTrigger::Click
                    } else {
                        DropdownTrigger::Hover
                    },
                    ..InlineMenuOptions::default()
                },
                MenuPresentation::default(),
            );
            if let Some(selection) = changes.selection {
                *selected = selection.selected_keys;
            }
            if let Some(next_open) = changes.open_keys {
                *open = next_open;
            }
        },
    );
    floating_menu_demo(ui);
    menu_presentation_demo(ui);
}

/// Demonstrate mixed palettes, hints and popup rendering. Example: Projects opens a light panel from a dark menu.
fn menu_presentation_demo(ui: &mut Ui) {
    use std::{collections::BTreeSet, time::Duration};

    use egui_antd::{
        IconColors, IconStyle, InlineMenuOptions, MenuAdornment, MenuEntry, MenuExpandContext,
        MenuItemPresentation, MenuOptions, MenuPopupContext, MenuPresentation, MenuTheme,
        MenuTooltip, OfficialIcon, inline_menu_with, menu_with,
    };

    const ENTRIES: &[MenuEntry<'static>] = &[
        MenuEntry::SubMenu {
            key: "projects",
            label: "Projects",
            icon: None,
            disabled: false,
            children: &[
                MenuEntry::item("recent", "Recent"),
                MenuEntry::DashedDivider,
                MenuEntry::item("archive", "Archive"),
            ],
        },
        MenuEntry::item("settings", "Settings"),
    ];
    let extra = |ui: &Ui, rect: egui::Rect, color| {
        ui.painter().text(
            rect.right_center(),
            egui::Align2::RIGHT_CENTER,
            "⌘R",
            egui::FontId::proportional(14.0),
            color,
        );
    };
    let item = |key: &str| match key {
        "projects" => MenuItemPresentation {
            theme: Some(MenuTheme::Light),
            popup_offset: egui::vec2(12.0, 0.0),
            ..Default::default()
        },
        "recent" => MenuItemPresentation {
            extra: Some(MenuAdornment {
                width: 20.0,
                paint: &extra,
            }),
            ..Default::default()
        },
        "settings" => MenuItemPresentation {
            tooltip_title: Some("Open settings"),
            ..Default::default()
        },
        _ => MenuItemPresentation::default(),
    };
    let expand = |ui: &Ui, state: MenuExpandContext<'_>| {
        if let Some(icon) = OfficialIcon::find(
            if state.expanded { "minus" } else { "plus" },
            IconStyle::Outlined,
        ) {
            icon.paint(ui, state.rect, IconColors::solid(state.color));
        }
    };
    let popup = |ui: &mut Ui, branch: MenuPopupContext<'_>, menu: &mut dyn FnMut(&mut Ui)| {
        typography(ui, TextKind::Strong, branch.label);
        menu(ui);
    };
    egui_antd::divider(ui, Some("Menu presentation"));
    with_state(
        ui,
        "menu-presentation",
        (false, true, BTreeSet::new()),
        |ui, (collapsed, hints, selected)| {
            checkbox(ui, "Collapse menu", collapsed);
            if *collapsed {
                checkbox(ui, "Show menu hints", hints);
            }
            let id = ui.scope_id().with("mixed-menu");
            let settings = MenuPresentation {
                theme: Some(MenuTheme::Dark),
                open_delay: Duration::from_millis(150),
                close_delay: Duration::from_millis(200),
                expand_icon_render: Some(&expand),
                tooltip: (!*hints).then_some(MenuTooltip::Hidden),
                popup_render: Some(&popup),
                item: Some(&item),
                ..Default::default()
            };
            let changes = if *collapsed {
                inline_menu_with(
                    ui,
                    id,
                    ENTRIES,
                    selected,
                    &BTreeSet::new(),
                    InlineMenuOptions {
                        collapsed: true,
                        ..Default::default()
                    },
                    settings,
                )
            } else {
                menu_with(
                    ui,
                    id,
                    ENTRIES,
                    selected,
                    MenuOptions {
                        width: Some(180.0),
                        ..Default::default()
                    },
                    settings,
                )
            };
            if let Some(selection) = changes.selection {
                *selected = selection.selected_keys;
                ui.ctx().request_repaint();
            }
        },
    );
}

/// Show regular horizontal and vertical menus. Example: Reports opens beside Projects.
fn floating_menu_demo(ui: &mut Ui) {
    use egui_antd::{DropdownTrigger, MenuEntry, MenuOptions, MenuOrientation, menu_with};

    const ENTRIES: &[MenuEntry<'static>] = &[
        MenuEntry::item("overview", "Overview"),
        MenuEntry::SubMenu {
            key: "projects",
            label: "Projects",
            icon: None,
            disabled: false,
            children: &[
                MenuEntry::item("recent", "Recent"),
                MenuEntry::SubMenu {
                    key: "reports",
                    label: "Reports",
                    icon: None,
                    disabled: false,
                    children: &[
                        MenuEntry::item("annual", "Annual report"),
                        MenuEntry::item("monthly", "Monthly report"),
                    ],
                },
            ],
        },
        MenuEntry::item("settings", "Workspace settings"),
        MenuEntry::SubMenu {
            key: "exports",
            label: "Exports",
            icon: None,
            disabled: false,
            children: &[MenuEntry::item("csv", "Export as CSV")],
        },
    ];
    egui_antd::divider(ui, Some("Floating submenus"));
    with_state(
        ui,
        "floating-menu",
        (
            false,
            std::collections::BTreeSet::from(["overview".to_owned()]),
            None::<std::collections::BTreeSet<String>>,
        ),
        |ui, (horizontal, selected, open_keys)| {
            checkbox(ui, "Horizontal menubar", horizontal);
            let mut controlled = open_keys.is_some();
            if checkbox(ui, "Control submenu keys", &mut controlled).changed() {
                *open_keys = controlled.then(|| {
                    ["projects", "exports"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                });
            }
            let changes = menu_with(
                ui,
                ui.scope_id().with(("floating-hierarchy", *horizontal)),
                ENTRIES,
                selected,
                MenuOptions {
                    orientation: if *horizontal {
                        MenuOrientation::Horizontal
                    } else {
                        MenuOrientation::Vertical
                    },
                    width: (!*horizontal).then_some(180.0),
                    open_keys: open_keys.as_ref(),
                    trigger: if controlled {
                        DropdownTrigger::Click
                    } else {
                        DropdownTrigger::Hover
                    },
                    ..Default::default()
                },
                MenuPresentation::default(),
            );
            if let Some(next) = changes.open_keys
                && let Some(open_keys) = open_keys
            {
                *open_keys = next;
                ui.ctx().request_repaint();
            }
            if let Some(next) = changes.selection {
                *selected = next.selected_keys;
                ui.ctx().request_repaint();
            }
        },
    );
}

/// Preserve the current demo value across frames. Example: `with_state(ui, "count", 0, |ui, count| ...)`.
fn with_state<T: Clone + Send + Sync + 'static>(
    ui: &mut Ui,
    key: &str,
    initial: T,
    draw: impl FnOnce(&mut Ui, &mut T),
) {
    let id = ui.scope_id().with(key);
    let mut value = ui.data(|data| data.get_temp(id)).unwrap_or(initial);
    draw(ui, &mut value);
    ui.data_mut(|data| data.insert_temp(id, value));
}

/// Show an index-based control and its selection. Example: Day changes to Week.
fn index_demo(
    ui: &mut Ui,
    status: &str,
    labels: &[&str],
    draw: impl FnOnce(&mut Ui, &[&str], &mut usize),
) {
    with_state(ui, "selection", 0_usize, |ui, selection| {
        draw(ui, labels, selection);
        typography(
            ui,
            TextKind::Body,
            format!("{status} {}", labels[*selection]),
        );
    });
}

/// Show navigation and a scrollable document. Example: selecting API reference scrolls to its section.
fn anchor_demo(ui: &mut Ui) {
    match nav_interaction_examples::choose(
        ui,
        &[
            "Anchor",
            "Custom highlight",
            "Replace history",
            "Semantic styles",
            "Target offset",
        ],
    ) {
        1 => return nav_interaction_examples::fixed_anchor(ui),
        2 => return nav_interaction_examples::replacing_anchor(ui, false),
        3 => return nav_interaction_examples::replacing_anchor(ui, true),
        4 => {
            nav_interaction_examples::offset_anchor(ui);
            return;
        }
        _ => {}
    }
    use egui_antd::{active_anchor_with_offsets, anchor_horizontal, scroll_to_anchor_with_offset};

    with_state(
        ui,
        "section",
        (Some(0_usize), false),
        |ui, (current, horizontal)| {
            checkbox(ui, "Horizontal", horizontal);
            let offsets = [None, Some(20.0), None];
            let show_document = |ui: &mut Ui, target: Option<usize>| {
                let document = ui
                .vertical(|ui| {
                    ui.spacing_mut().scroll.fade.strength = 0.0;
                    // ScrollArea applies its item spacing to top-aligned targets.
                    // Explicit gaps keep each jump aligned to its measured heading.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ScrollArea::vertical()
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .id_salt("anchor-document")
                        .max_height(210.0)
                        .animated(false)
                        .show(ui, |ui| {
                            let mut headings = [0.0; SECTIONS.len()];
                            let origin = ui.cursor().top();
                            for (index, heading) in SECTIONS.iter().enumerate() {
                                let response = typography(ui, TextKind::Title, *heading);
                                headings[index] = response.rect.top() - origin;
                                if target == Some(index) {
                                    scroll_to_anchor_with_offset(ui, &response, offsets[index].unwrap_or(0.0));
                                }
                                ui.add_space(8.0);
                                typography(ui, TextKind::Body, match index {
                                    0 => "Anchors link locations in a scrollable view.",
                                    1 => "Choose a link to navigate to the corresponding heading.",
                                    _ => "Use stable IDs for links that remain visible after edits.",
                                });
                                // Let the last heading reach the same alignment as the others.
                                ui.add_space(175.0);
                            }
                            headings
                        })
                })
                .inner;
                target.or_else(|| {
                    active_anchor_with_offsets(
                        &document.inner,
                        document.state.clamped_offset().y,
                        0.0,
                        &offsets,
                        5.0,
                    )
                })
            };
            let active = if *horizontal {
                let target = anchor_horizontal(ui, SECTIONS, *current);
                show_document(ui, target)
            } else {
                ui.horizontal_top(|ui| {
                    let target = anchor_with_active(ui, SECTIONS, *current);
                    ui.add_space(8.0);
                    show_document(ui, target)
                })
                .inner
            };
            if active != *current {
                *current = active;
                ui.ctx().request_repaint();
            }
            if let Some(active) = current {
                typography(ui, TextKind::Body, format!("Section {}", SECTIONS[*active]));
            }
        },
    );
    nested_anchor_demo(ui);
    affixed_anchor_demo(ui);
}

/// Demonstrate how a nested directory sticks inside a custom scroll target.
fn affixed_anchor_demo(ui: &mut Ui) {
    use egui_antd::{
        AnchorAffixOptions, AnchorHeading, AnchorItem, active_anchor_item, anchor_items_in_scroll,
        scroll_to_anchor_with_offset,
    };

    const ITEMS: &[AnchorItem<'static>] = &[
        AnchorItem::new("overview", "#overview", "Overview"),
        AnchorItem {
            children: &[AnchorItem {
                target_offset: Some(22.0),
                ..AnchorItem::new("storage", "#storage", "Storage")
            }],
            ..AnchorItem::new("settings", "#settings", "Settings")
        },
    ];
    egui_antd::divider(ui, Some("Affixed directory"));
    with_state(
        ui,
        "affixed-anchor",
        (true, None::<&'static str>),
        |ui, (fixed, active)| {
            checkbox(ui, "Affix in scroll container", fixed);
            let size = egui::vec2(ui.available_width(), 188.0);
            let viewport = egui::Rect::from_min_size(ui.cursor().min, size);
            let options = AnchorAffixOptions {
                inline: !*fixed,
                target: Some(viewport),
                offset_top: 18.0,
                ..Default::default()
            };
            ui.spacing_mut().scroll.fade.strength = 0.0;
            let document = ScrollArea::vertical()
                .id_salt("affixed-anchor-scroll")
                .max_height(size.y)
                .animated(false)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let top = ui.cursor().top();
                    ui.add_space(72.0);
                    ui.horizontal_top(|ui| {
                        let anchor = ui
                            .vertical(|ui| {
                                ui.set_width(130.0);
                                anchor_items_in_scroll(
                                    ui,
                                    ui.scope_id().with("sticky-links"),
                                    ITEMS,
                                    *active,
                                    options,
                                )
                            })
                            .inner;
                        ui.add_space(12.0);
                        let headings = ui
                            .vertical(|ui| {
                                [ITEMS[0], ITEMS[1], ITEMS[1].children[0]].map(|item| {
                                    let heading = typography(ui, TextKind::Title, item.title);
                                    if anchor.inner.is_some_and(|link| link.href == item.href) {
                                        scroll_to_anchor_with_offset(
                                            ui,
                                            &heading,
                                            options.scroll_offset(item),
                                        );
                                    }
                                    ui.add_space(94.0);
                                    AnchorHeading {
                                        href: item.href,
                                        top: heading.rect.top() - top,
                                    }
                                })
                            })
                            .inner;
                        (anchor.inner, headings)
                    })
                    .inner
                });
            let next = document.inner.0.map(|item| item.href).or_else(|| {
                active_anchor_item(
                    ITEMS,
                    &document.inner.1,
                    document.state.clamped_offset().y,
                    options.offset_top,
                    5.0,
                )
            });
            if *active != next {
                *active = next;
                ui.ctx().request_repaint();
            }
        },
    );
}

/// Show a three-level directory with a scroll offset on Runtime.
fn nested_anchor_demo(ui: &mut Ui) {
    use egui_antd::{
        AnchorHeading, AnchorItem, active_anchor_item, anchor_items, scroll_to_anchor_with_offset,
    };

    const ITEMS: &[AnchorItem<'static>] = &[
        AnchorItem::new("overview", "#overview", "Overview"),
        AnchorItem {
            children: &[AnchorItem {
                children: &[AnchorItem {
                    target_offset: Some(20.0),
                    ..AnchorItem::new("runtime", "#runtime", "Runtime")
                }],
                ..AnchorItem::new("install", "#install", "Installation")
            }],
            ..AnchorItem::new("started", "#started", "Getting started")
        },
        AnchorItem::new("reference", "#reference", "Reference"),
    ];

    let sections = [
        &ITEMS[0],
        &ITEMS[1],
        &ITEMS[1].children[0],
        &ITEMS[1].children[0].children[0],
        &ITEMS[2],
    ];
    egui_antd::divider(ui, Some("Nested directory"));
    with_state(ui, "nested-anchor", Some("#overview"), |ui, active| {
        ui.horizontal_top(|ui| {
            let target = anchor_items(ui, ui.scope_id().with("nested-links"), ITEMS, *active);
            ui.add_space(16.0);
            let document = ui
                .vertical(|ui| {
                    ui.spacing_mut().scroll.fade.strength = 0.0;
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ScrollArea::vertical()
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                        .id_salt("nested-anchor-document")
                        .max_height(166.0)
                        .animated(false)
                        .show(ui, |ui| {
                            let mut headings = Vec::new();
                            let origin = ui.cursor().top();
                            for section in sections {
                                let heading = typography(ui, TextKind::Title, section.title);
                                headings.push(AnchorHeading {
                                    href: section.href,
                                    top: heading.rect.top() - origin,
                                });
                                if let Some(target) =
                                    target.filter(|target| target.href == section.href)
                                {
                                    scroll_to_anchor_with_offset(
                                        ui,
                                        &heading,
                                        target.target_offset.unwrap_or(0.0),
                                    );
                                }
                                ui.add_space(104.0);
                            }
                            ui.add_space(40.0);
                            headings
                        })
                })
                .inner;
            let next = target.map(|target| target.href).or_else(|| {
                active_anchor_item(
                    ITEMS,
                    &document.inner,
                    document.state.clamped_offset().y,
                    0.0,
                    5.0,
                )
            });
            if *active != next {
                *active = next;
                ui.ctx().request_repaint();
            }
        });
    });
}

/// Let the user navigate back through a sample path. Example: Home opens the root.
fn breadcrumb_demo(ui: &mut Ui) {
    let example = nav_interaction_examples::choose(
        ui,
        &["Breadcrumb", "Semantic styles", "Basic", "With parameters"],
    );
    match example {
        1 => return nav_style_examples::breadcrumb_styles(ui),
        2 | 3 => {
            nav_interaction_examples::breadcrumb_sample(ui, example == 3);
            return;
        }
        _ => {}
    }
    use egui_antd::{
        BreadcrumbDropdownProps, BreadcrumbEvent, BreadcrumbItem, BreadcrumbMenuItem,
        BreadcrumbOptions, BreadcrumbSeparator, BreadcrumbSeparatorPaint, DropdownItem,
        DropdownOptions, DropdownTrigger, IconStyle, OfficialIcon, breadcrumb_with,
    };

    let trail = ["Home", "Projects", "Design system"];
    with_state(ui, "depth", trail.len(), |ui, depth| {
        if let Some(index) = breadcrumb(ui, &trail[..*depth]) {
            *depth = index + 1;
        }
        typography(ui, TextKind::Body, format!("Viewing {}", trail[*depth - 1]));
    });
    egui_antd::divider(ui, Some("Custom separators and menu"));
    let choices = [
        BreadcrumbMenuItem {
            item: DropdownItem::new("General"),
            path: None,
        },
        BreadcrumbMenuItem {
            item: DropdownItem::new("Layout"),
            path: None,
        },
        BreadcrumbMenuItem {
            item: DropdownItem::new("Navigation"),
            path: None,
        },
    ];
    let items = [
        BreadcrumbItem::Page {
            label: "Home",
            icon: OfficialIcon::find("home", IconStyle::Outlined),
            href: Some("/"),
            clickable: true,
            menu: &[],
        },
        BreadcrumbItem::Separator(":"),
        BreadcrumbItem::Dropdown {
            label: "Components",
            icon: None,
            destination: None,
            items: &choices,
            dropdown: BreadcrumbDropdownProps {
                popup: DropdownOptions {
                    trigger: DropdownTrigger::Click,
                    arrow: true,
                    placement: egui::RectAlign::BOTTOM_START,
                    ..Default::default()
                },
                ..Default::default()
            },
        },
        BreadcrumbItem::PaintedSeparator(BreadcrumbSeparator {
            width: 10.0,
            paint: &|ui, paint: BreadcrumbSeparatorPaint| {
                let center = paint.rect.center();
                ui.painter().line(
                    vec![
                        center + egui::vec2(-2.0, -4.0),
                        center + egui::vec2(2.0, 0.0),
                        center + egui::vec2(-2.0, 4.0),
                    ],
                    egui::Stroke::new(1.0, paint.color),
                );
            },
        }),
        BreadcrumbItem::page("Breadcrumb"),
    ];
    with_state(ui, "breadcrumb-command", String::new(), |ui, target| {
        match breadcrumb_with(
            ui,
            &items,
            BreadcrumbOptions {
                separator: "",
                ..BreadcrumbOptions::default()
            },
            |_| None,
        ) {
            Some(BreadcrumbEvent::Page {
                href: Some(href), ..
            }) => *target = href.to_owned(),
            Some(BreadcrumbEvent::Dropdown { changes, .. }) => {
                if let Some(action) = changes.item {
                    *target = choices[action].item.label.to_owned();
                }
            }
            _ => {}
        }
        if !target.is_empty() {
            typography(ui, TextKind::Body, format!("Destination {target}"));
        }
    });
    routed_breadcrumb_demo(ui);
    grouped_breadcrumb_demo(ui);
}

/// Show custom links and relative menu paths. Example: the Audit menu extends the user's route.
fn routed_breadcrumb_demo(ui: &mut Ui) {
    use egui_antd::{
        BreadcrumbContent, BreadcrumbDestination, BreadcrumbEvent, BreadcrumbItem,
        BreadcrumbMenuItem, BreadcrumbOptions, BreadcrumbRender, BreadcrumbRenderTarget,
        breadcrumb_with,
    };

    let items = [
        BreadcrumbItem::route("Users", "/users"),
        BreadcrumbItem::Menu {
            label: "User :id",
            icon: None,
            destination: Some(BreadcrumbDestination::Path("/:id")),
            items: &[
                BreadcrumbMenuItem::relative("Overview", "/overview"),
                BreadcrumbMenuItem::relative("Audit", "/audit"),
            ],
        },
        BreadcrumbItem::route("Details", "/details"),
    ];
    egui_antd::divider(ui, Some("Custom route titles"));
    with_state(ui, "breadcrumb-route", String::new(), |ui, destination| {
        let event = breadcrumb_with(
            ui,
            &items,
            BreadcrumbOptions {
                params: &[("id", "7")],
                ..Default::default()
            },
            |item| match item.index {
                0 => Some(BreadcrumbRender {
                    label: "Users".into(),
                    target: BreadcrumbRenderTarget::Link(
                        format!("/{}", item.paths.join("/")).into(),
                    ),
                    content: None,
                }),
                1 => Some(BreadcrumbRender {
                    label: format!("User {}", item.params[0].1).into(),
                    target: BreadcrumbRenderTarget::Link(
                        format!("/{}", item.paths.join("/")).into(),
                    ),
                    content: Some(BreadcrumbContent {
                        width: 56.0,
                        paint: Box::new(|ui, paint| {
                            ui.painter().circle_filled(
                                paint.rect.left_center() + egui::vec2(3.0, 0.0),
                                3.0,
                                Theme::current(ui).primary.normal,
                            );
                            ui.painter().text(
                                paint.rect.left_center() + egui::vec2(10.0, 0.0),
                                egui::Align2::LEFT_CENTER,
                                paint.label,
                                egui::FontId::proportional(14.0),
                                paint.color,
                            );
                        }),
                    }),
                }),
                _ => Some(BreadcrumbRender {
                    label: "Details".into(),
                    target: BreadcrumbRenderTarget::Text,
                    content: None,
                }),
            },
        );
        if let Some(BreadcrumbEvent::Route { href, .. } | BreadcrumbEvent::MenuLink { href, .. }) =
            event
        {
            *destination = href;
            ui.ctx().request_repaint();
        }
        if !destination.is_empty() {
            typography(ui, TextKind::Body, destination.as_str());
        }
    });
}

/// Open the user route's grouped menu. Example: Reports → Activity → Audit log.
fn grouped_breadcrumb_demo(ui: &mut Ui) {
    use egui_antd::{
        BreadcrumbDestination, BreadcrumbEvent, BreadcrumbItem, BreadcrumbOptions,
        DropdownMenuOptions, DropdownOptions, DropdownTrigger, MenuEntry, breadcrumb_with,
    };
    use std::collections::BTreeSet;

    const ENTRIES: &[MenuEntry<'static>] = &[MenuEntry::Group {
        label: "Account actions",
        children: &[MenuEntry::SubMenu {
            key: "reports",
            label: "Reports",
            icon: None,
            disabled: false,
            children: &[MenuEntry::SubMenu {
                key: "activity",
                label: "Activity",
                icon: None,
                disabled: false,
                children: &[
                    MenuEntry::Item {
                        key: "locked",
                        label: "Locked audit",
                        icon: None,
                        disabled: true,
                        danger: false,
                    },
                    MenuEntry::item("audit", "Audit log"),
                    MenuEntry::item("refresh", "Refresh"),
                ],
            }],
        }],
    }];
    egui_antd::divider(ui, Some("Grouped route menu"));
    with_state(
        ui,
        "breadcrumb-grouped-route",
        (false, BTreeSet::new(), String::new()),
        |ui, (open, selected, destination)| {
            let trail = [
                BreadcrumbItem::route("Accounts", "/users"),
                BreadcrumbItem::MenuTree {
                    label: "Account :id",
                    icon: None,
                    destination: Some(BreadcrumbDestination::Path("/:id")),
                    entries: ENTRIES,
                    paths: &[("audit", "/audit")],
                    dropdown: DropdownMenuOptions {
                        popup: DropdownOptions {
                            trigger: DropdownTrigger::Click,
                            placement: egui::RectAlign::BOTTOM,
                            destroy_on_hidden: true,
                            ..Default::default()
                        },
                        open: Some(*open),
                        selectable: true,
                        selected_keys: Some(selected),
                        ..Default::default()
                    },
                },
                BreadcrumbItem::page("Summary"),
            ];
            let event = breadcrumb_with(
                ui,
                &trail,
                BreadcrumbOptions {
                    params: &[("id", "7")],
                    ..Default::default()
                },
                |_| None,
            );
            if let Some(event) = event {
                match event {
                    BreadcrumbEvent::MenuTree {
                        changes,
                        action_href,
                        title_href,
                        ..
                    } => {
                        if let Some(change) = changes.open_change {
                            *open = change.open;
                        }
                        if let Some(href) =
                            action_href.or_else(|| title_href.map(|href| href.into_owned()))
                        {
                            *destination = href;
                        }
                        if let Some(selection) = changes.selection {
                            *selected = selection.selected_keys;
                        }
                    }
                    BreadcrumbEvent::Route { href, .. } => *destination = href,
                    _ => {}
                }
                ui.ctx().request_repaint();
            }
            if !destination.is_empty() {
                typography(ui, TextKind::Body, destination.as_str());
            }
        },
    );
}

/// Show regular steps and provide controls for the error and vertical examples.
fn steps_demo(ui: &mut Ui) {
    if nav_interaction_examples::choose(ui, &["Steps", "Semantic styles"]) == 1 {
        return nav_style_examples::steps_styles(ui);
    }
    use egui_antd::{
        StepItem, StepStatus, StepsOptions, StepsOrientation, StepsTitlePlacement, StepsType,
        StepsVariant, steps_with,
    };

    with_state(
        ui,
        "step",
        (0_usize, false, false, 0_usize, false, 60.0_f64, false),
        |ui, (active, vertical, error, kind, outlined, percent, title_below)| {
            let labels = ["Account", "Review", "Confirm"];
            steps(ui, &labels, active);
            typography(
                ui,
                TextKind::Body,
                format!("Current step {}", labels[*active]),
            );
            egui_antd::divider(ui, Some("Details and status"));
            ui.horizontal_wrapped(|ui| {
                checkbox(ui, "Vertical", vertical);
                checkbox(ui, "Error", error);
                checkbox(ui, "Outlined", outlined);
                if *kind == 0 && !*vertical {
                    checkbox(ui, "Title below icon", title_below);
                }
                segmented(
                    ui,
                    &["Default", "Dot", "Inline", "Navigation", "Panel"],
                    kind,
                );
            });
            if *kind == 0 && !*error {
                slider(ui, "Step progress", percent, 0.0..=100.0);
            }
            let items = [
                StepItem {
                    content: Some("Enter your account details."),
                    ..StepItem::new("Account")
                },
                StepItem {
                    subtitle: Some("Optional"),
                    content: Some("Check the information you entered."),
                    ..StepItem::new("Review")
                },
                StepItem {
                    content: Some("Verify your email to continue."),
                    disabled: true,
                    ..StepItem::new("Confirm")
                },
            ];
            if let Some(next) = steps_with(
                ui,
                &items,
                *active,
                StepsOptions {
                    clickable: true,
                    orientation: if *vertical {
                        StepsOrientation::Vertical
                    } else {
                        StepsOrientation::Horizontal
                    },
                    title_placement: if *title_below {
                        StepsTitlePlacement::Vertical
                    } else {
                        StepsTitlePlacement::Horizontal
                    },
                    status: if *error {
                        StepStatus::Error
                    } else {
                        StepStatus::Process
                    },
                    kind: [
                        StepsType::Default,
                        StepsType::Dot,
                        StepsType::Inline,
                        StepsType::Navigation,
                        StepsType::Panel,
                    ][*kind],
                    variant: if *outlined {
                        StepsVariant::Outlined
                    } else {
                        StepsVariant::Filled
                    },
                    percent: (*kind == 0 && !*error).then_some(*percent as f32),
                    ..StepsOptions::default()
                },
                None,
            ) {
                *active = next;
            }
        },
    );
    egui_antd::divider(ui, Some("Limited visible steps"));
    with_state(ui, "limited-steps", 3_usize, |ui, active| {
        let items = [
            "Start", "Review", "Details", "Verify", "Access", "Confirm", "Finish",
        ]
        .map(StepItem::new);
        if let Some(next) = steps_with(
            ui,
            &items,
            *active,
            StepsOptions {
                max_count: Some(5),
                clickable: true,
                ..StepsOptions::default()
            },
            None,
        ) {
            *active = next;
        }
        ui.horizontal(|ui| {
            if ui
                .add(Button::new("Previous step").enabled(*active > 0))
                .clicked()
            {
                *active -= 1;
            }
            if ui
                .add(Button::new("Next step").enabled(*active + 1 < items.len()))
                .clicked()
            {
                *active += 1;
            }
        });
    });
}

/// Show the selected action from a click-open menu. Example: Edit becomes the last action.
fn dropdown_demo(ui: &mut Ui) {
    match nav_interaction_examples::choose(
        ui,
        &[
            "Dropdown",
            "Linked items",
            "Text selection",
            "Semantic styles",
        ],
    ) {
        1 => return nav_interaction_examples::dropdown_items(ui),
        2 => return nav_interaction_examples::dropdown_selection(ui),
        3 => return nav_interaction_examples::dropdown_styles(ui),
        _ => {}
    }
    use egui_antd::{
        DropdownItem, DropdownOptions, DropdownSelection, DropdownTrigger, dropdown_on,
    };

    let actions = ["Edit", "Duplicate", "Archive"];
    with_state(ui, "action", None::<usize>, |ui, current| {
        if let Some(action) = dropdown(ui, "Actions", &actions) {
            *current = Some(action);
        }
        typography(
            ui,
            TextKind::Body,
            current.map_or_else(
                || "No action selected".into(),
                |index| format!("Last action {}", actions[index]),
            ),
        );
    });
    ui.horizontal_wrapped(|ui| {
        let hover = ui.add(Button::new("Hover actions"));
        let mut archive = DropdownItem::new("Archive");
        archive.enabled = false;
        let mut delete = DropdownItem::new("Delete");
        delete.danger = true;
        dropdown_on(
            ui,
            &hover,
            &[DropdownItem::new("Duplicate"), archive, delete],
            DropdownOptions {
                placement: egui::RectAlign::RIGHT,
                arrow: true,
                ..DropdownOptions::default()
            },
            None,
            DropdownSelection::None,
            None,
        )
        .item;
        let context = ui.add(Button::new("Right click for actions"));
        dropdown_on(
            ui,
            &context,
            &[DropdownItem::new("Duplicate"), archive, delete],
            DropdownOptions {
                trigger: DropdownTrigger::ContextMenu,
                ..DropdownOptions::default()
            },
            None,
            DropdownSelection::None,
            None,
        )
        .item;
    });
    with_state(
        ui,
        "controlled-dropdown",
        (false, std::collections::BTreeSet::from([0_usize])),
        |ui, (open, selected)| {
            let trigger = ui.add(Button::new("Select actions"));
            let changes = dropdown_on(
                ui,
                &trigger,
                &[DropdownItem::new("Edit"), DropdownItem::new("Copy")],
                DropdownOptions {
                    triggers: Some(&[DropdownTrigger::Hover, DropdownTrigger::Click]),
                    ..Default::default()
                },
                Some(*open),
                DropdownSelection::Multiple(selected),
                None,
            );
            if let Some(change) = changes.open_change {
                *open = change.open;
                ui.ctx().request_repaint();
            }
            if let Some(values) = changes.selected {
                *selected = values;
                ui.ctx().request_repaint();
            }
        },
    );
    let custom = ui.add(Button::new("Custom popup"));
    dropdown_on(
        ui,
        &custom,
        &[DropdownItem::new("Edit"), DropdownItem::new("Copy")],
        DropdownOptions::default(),
        None,
        DropdownSelection::None,
        Some(&mut |ui, menu| {
            menu(ui);
            let width = ui.min_size().x;
            let (separator, _) =
                ui.allocate_exact_size(egui::vec2(width, 1.0), egui::Sense::hover());
            ui.painter().hline(
                separator.x_range(),
                separator.center().y,
                egui::Stroke::new(1.0, Theme::current(ui).hover_fill),
            );
            egui::Frame::new().inner_margin(4).show(ui, |ui| {
                if ui.add(Button::primary("Done")).clicked() {
                    ui.close();
                }
            });
        }),
    );
    cascading_dropdown_demo(ui);
    split_dropdown_demo(ui);
}

/// Show grouped actions and a floating submenu. Example: Reports opens a list of export formats.
fn cascading_dropdown_demo(ui: &mut Ui) {
    use egui_antd::{
        DropdownMenuOptions, DropdownOptions, DropdownTrigger, MenuEntry, dropdown_menu,
    };

    let items = [
        MenuEntry::Group {
            label: "Documents",
            children: &[
                MenuEntry::item("copy", "Copy link"),
                MenuEntry::item("download", "Download"),
            ],
        },
        MenuEntry::SubMenu {
            key: "reports",
            label: "Reports",
            icon: None,
            disabled: false,
            children: &[
                MenuEntry::item("pdf", "Export as PDF"),
                MenuEntry::item("csv", "Export as CSV"),
            ],
        },
        MenuEntry::SubMenu {
            key: "sharing",
            label: "Sharing",
            icon: None,
            disabled: false,
            children: &[MenuEntry::item("invite", "Invite someone")],
        },
        MenuEntry::SubMenu {
            key: "archive",
            label: "Archive",
            icon: None,
            disabled: true,
            children: &[MenuEntry::item("archive-copy", "Archive a copy")],
        },
    ];
    with_state(
        ui,
        "cascading-dropdown",
        (None::<String>, None::<std::collections::BTreeSet<String>>),
        |ui, (selected, open_keys)| {
            let mut controlled = open_keys.is_some();
            if checkbox(ui, "Control dropdown submenu keys", &mut controlled).changed() {
                *open_keys = controlled.then(|| {
                    ["reports", "sharing"]
                        .into_iter()
                        .map(str::to_owned)
                        .collect()
                });
            }
            let gesture = if controlled {
                DropdownTrigger::Click
            } else {
                DropdownTrigger::Hover
            };
            let trigger = ui.add(Button::new("Cascading menu"));
            let changes = dropdown_menu(
                ui,
                &trigger,
                &items,
                DropdownMenuOptions {
                    popup: DropdownOptions {
                        trigger: gesture,
                        ..Default::default()
                    },
                    submenu_trigger: gesture,
                    open_keys: open_keys.as_ref(),
                    ..Default::default()
                },
            );
            if let Some(next) = changes.open_keys
                && let Some(open_keys) = open_keys
            {
                *open_keys = next;
                ui.ctx().request_repaint();
            }
            if let Some(click) = changes.click {
                *selected = Some(
                    click
                        .key_path
                        .into_iter()
                        .rev()
                        .collect::<Vec<_>>()
                        .join(" / "),
                );
                ui.ctx().request_repaint();
            }
            if let Some(path) = selected {
                typography(ui, TextKind::Body, path.as_str());
            }
        },
    );
}

/// Exercise the two parts of the split action. Example: Submit loads while its menu remains available.
fn split_dropdown_demo(ui: &mut Ui) {
    use egui_antd::{
        ButtonColor, ButtonVariant, DropdownItem, DropdownSplitOptions, IconStyle, OfficialIcon,
        Size, dropdown_split,
    };

    let items = [
        DropdownItem::new("Save a copy"),
        DropdownItem {
            enabled: false,
            ..DropdownItem::new("Archive")
        },
        DropdownItem {
            danger: true,
            ..DropdownItem::new("Delete")
        },
    ];
    with_state(
        ui,
        "split-dropdown",
        (0.0_f64, "No split action selected".to_owned()),
        |ui, (loading_until, status)| {
            let now = ui.input(|input| input.time);
            let loading = now < *loading_until;
            ui.horizontal_wrapped(|ui| {
                for (label, options) in [
                    ("Save", DropdownSplitOptions::default()),
                    (
                        "Submit",
                        DropdownSplitOptions {
                            size: Some(Size::Small),
                            color: ButtonColor::Primary,
                            variant: ButtonVariant::Solid,
                            loading,
                            ..Default::default()
                        },
                    ),
                    (
                        "Danger",
                        DropdownSplitOptions {
                            color: ButtonColor::Danger,
                            icon: OfficialIcon::find("down", IconStyle::Outlined),
                            ..Default::default()
                        },
                    ),
                    (
                        "Unavailable",
                        DropdownSplitOptions {
                            disabled: true,
                            ..Default::default()
                        },
                    ),
                ] {
                    let (primary, selection) = dropdown_split(ui, label, &items, options);
                    if primary.clicked() {
                        *status = format!("Main action: {label}");
                        if label == "Submit" {
                            *loading_until = now + 6.0;
                        }
                        ui.ctx().request_repaint();
                    }
                    if let Some(index) = selection {
                        *status = format!("{label} menu: {}", items[index].label);
                        ui.ctx().request_repaint();
                    }
                }
            });
            typography(ui, TextKind::Body, status.as_str());
        },
    );
}

/// Select a region and show a disabled option. Example: Europe updates the selection.
fn select_demo(ui: &mut Ui) {
    let options = [
        OptionItem {
            label: "Asia Pacific",
            enabled: true,
        },
        OptionItem {
            label: "Europe",
            enabled: true,
        },
        OptionItem {
            label: "North America",
            enabled: false,
        },
    ];
    with_state(ui, "region", None::<usize>, |ui, current| {
        select(
            ui,
            ui.scope_id().with("region"),
            "Region",
            &options,
            current,
        );
        typography(
            ui,
            TextKind::Body,
            current.map_or_else(
                || "No region selected".into(),
                |index| format!("Selected {}", options[index].label),
            ),
        );
    });
    egui_antd::divider(ui, None);
    typography(ui, TextKind::Strong, "Search and clear");
    let cities = CITIES
        .iter()
        .map(|label| OptionItem {
            label,
            enabled: true,
        })
        .collect::<Vec<_>>();
    with_state(ui, "search-city", None::<usize>, |ui, current| {
        select_with(
            ui,
            ui.scope_id().with("city-option"),
            "City chooser",
            &cities,
            SelectMode::Single(current),
            SelectOptions {
                show_search: true,
                allow_clear: true,
                placeholder: "Find a city",
                ..Default::default()
            },
        );
        typography(
            ui,
            TextKind::Body,
            current.and_then(|index| cities.get(index)).map_or_else(
                || "No city selected".to_owned(),
                |city| format!("Selected city {}", city.label),
            ),
        );
    });
    egui_antd::divider(ui, None);
    typography(
        ui,
        TextKind::Strong,
        "Multiple values with a two-option limit",
    );
    let team = [
        OptionItem {
            label: "Ada Swift",
            enabled: true,
        },
        OptionItem {
            label: "Cole Reed",
            enabled: true,
        },
        OptionItem {
            label: "Mia Blake",
            enabled: true,
        },
    ];
    with_state(ui, "team", vec![0], |ui, selected| {
        select_with(
            ui,
            ui.scope_id().with("team-option"),
            "Team members",
            &team,
            SelectMode::Multiple(selected),
            SelectOptions {
                show_search: true,
                allow_clear: true,
                max_count: Some(2),
                placeholder: "Invite colleagues",
                ..Default::default()
            },
        );
    });
    egui_antd::divider(ui, None);
    with_state(ui, "tags", vec!["Design".to_owned()], |ui, values| {
        select_with(
            ui,
            ui.scope_id().with("tags-option"),
            "Tags",
            &[
                OptionItem {
                    label: "Design",
                    enabled: true,
                },
                OptionItem {
                    label: "Engineering",
                    enabled: true,
                },
            ],
            SelectMode::Tags(values),
            SelectOptions {
                presentation: SelectPresentation {
                    token_separators: &[",", ";"],
                    ..Default::default()
                },
                allow_clear: true,
                ..Default::default()
            },
        );
    });
    egui_antd::divider(ui, None);
    remote_demo(ui);
    egui_antd::divider(ui, Some("Option and selection renderers"));
    select_render_demo(ui);
    egui_antd::divider(ui, Some("Custom dropdown"));
    select_popup_demo(ui);
    egui_antd::divider(ui, Some("Hide selected options"));
    select_hide_selected_demo(ui);
}

/// Keep chosen items as removable tags and hide them from the menu. Example: Apples disappears after selection.
fn select_hide_selected_demo(ui: &mut Ui) {
    use egui_antd::SelectPresentation;

    let options = ["Apples", "Nails", "Bananas", "Helicopters"].map(|label| OptionItem {
        label,
        enabled: true,
    });
    with_state(ui, "hide-selected", Vec::new(), |ui, selected| {
        select_with(
            ui,
            ui.scope_id().with("hide-selected"),
            "Available items",
            &options,
            SelectMode::Multiple(selected),
            SelectOptions {
                presentation: SelectPresentation {
                    field_width: Some(320.0),
                    hide_selected: true,
                    ..Default::default()
                },
                placeholder: "Inserted are removed",
                show_search: true,
                ..Default::default()
            },
        );
    });
}

/// Add an option from inside a virtualized dropdown. Example: typing `sam` adds `sam` to the menu.
fn select_popup_demo(ui: &mut Ui) {
    use std::cell::{Cell, RefCell};

    use egui_antd::{
        ButtonVariant, IconPlacement, IconStyle, Input, OfficialIcon, SelectPresentation,
    };

    with_state(
        ui,
        "select-popup",
        (
            vec![String::from("jack"), String::from("lucy")],
            None,
            String::new(),
            0,
        ),
        |ui, (items, choice, text, next_index)| {
            let choices = items
                .iter()
                .map(|label| OptionItem {
                    label,
                    enabled: true,
                })
                .collect::<Vec<_>>();
            let text = RefCell::new(text);
            let added = Cell::new(None);
            egui_antd::select_with(
                ui,
                ui.scope_id().with("popup-select"),
                "Custom dropdown",
                &choices,
                egui_antd::SelectMode::Single(choice),
                SelectOptions {
                    presentation: SelectPresentation {
                        field_width: Some(300.0),
                        popup_render: Some(&|ui, list| {
                            list(ui);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            egui_antd::divider_with(
                                ui,
                                egui_antd::DividerOptions {
                                    size: egui_antd::Size::Small,
                                    ..Default::default()
                                },
                            );
                            egui::Frame::new()
                                .inner_margin(egui::Margin {
                                    left: 8,
                                    right: 8,
                                    top: 0,
                                    bottom: 4,
                                })
                                .show(ui, |ui| {
                                    ui.spacing_mut().item_spacing.x = 8.0;
                                    ui.horizontal(|ui| {
                                        let mut text = text.borrow_mut();
                                        let input = ui
                                            .add(
                                                Input::new(&mut text)
                                                    .placeholder("Please enter item")
                                                    .width(
                                                        (ui.available_width() - 114.0).max(40.0),
                                                    ),
                                            )
                                            .accessible_name("Please enter item");
                                        let mut button =
                                            Button::new("Add item").variant(ButtonVariant::Text);
                                        if let Some(plus) =
                                            OfficialIcon::find("plus", IconStyle::Outlined)
                                        {
                                            button = button.icon(plus, IconPlacement::Start);
                                        }
                                        if ui.add(button).clicked() {
                                            added.set(Some(std::mem::take(&mut **text)));
                                            input.request_focus();
                                        }
                                    });
                                });
                        }),
                        ..Default::default()
                    },
                    placeholder: "custom dropdown render",
                    ..Default::default()
                },
            );
            if let Some(name) = added.into_inner() {
                if name.is_empty() {
                    items.push(format!("New item {next_index}"));
                    *next_index += 1;
                } else {
                    items.push(name);
                }
                ui.ctx().request_repaint();
            }
        },
    );
}

/// Show custom content with caller-controlled disclosure. Example: pressing Escape requests closure.
fn select_render_demo(ui: &mut Ui) {
    use std::cell::Cell;

    use egui_antd::{
        SelectLabelRender, SelectOptionRender, SelectPresentation, Size, ThemeMetrics,
    };

    let render_choices = [
        OptionItem {
            label: "Product design",
            enabled: true,
        },
        OptionItem {
            label: "Frontend",
            enabled: true,
        },
        OptionItem {
            label: "Quality engineering",
            enabled: true,
        },
    ];
    with_state(
        ui,
        "select-render",
        (Some(0), vec![1], false),
        |ui, (value, tags, open)| {
            let theme = Theme::current(ui);
            let font = ThemeMetrics::current(ui).font(Size::Middle);
            let render_row =
                |painter: &egui::Painter, rect: egui::Rect, row: SelectOptionRender<'_>| {
                    let center = rect.left_center() + egui::vec2(4.0, 0.0);
                    painter.circle_filled(center, 4.0, theme.primary.normal);
                    painter.text(
                        center + egui::vec2(10.0, 0.0),
                        egui::Align2::LEFT_CENTER,
                        row.option.label,
                        font.clone(),
                        theme.text,
                    );
                };
            let render_label =
                |painter: &egui::Painter, rect: egui::Rect, value: SelectLabelRender<'_>| {
                    painter.text(
                        rect.left_center(),
                        egui::Align2::LEFT_CENTER,
                        value.option.label,
                        font.clone(),
                        theme.primary.normal,
                    );
                };
            let requested = Cell::new(*open);
            egui_antd::select_with(
                ui,
                ui.scope_id().with("custom-option"),
                "Project lead",
                &render_choices,
                egui_antd::SelectMode::Single(value),
                egui_antd::SelectOptions {
                    presentation: SelectPresentation {
                        open: Some(*open),
                        on_open_change: Some(&|value| requested.set(value)),
                        option_render: Some(&render_row),
                        label_render: Some(&render_label),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            *open = requested.get();
            egui_antd::select_with(
                ui,
                ui.scope_id().with("custom-tag"),
                "Reviewers",
                &render_choices,
                egui_antd::SelectMode::Multiple(tags),
                egui_antd::SelectOptions {
                    presentation: SelectPresentation {
                        tag_render: Some(&render_label),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        },
    );
}

/// Gallery harness for returning deterministic results out of order.
#[derive(Clone, Default)]
struct RemoteDemo {
    /// State owned by the selector alongside its caller.
    picker: RemoteSelect,
    /// Chosen values with persistent backend IDs.
    chosen: Vec<SelectValue>,
    /// Fake requests and frames left before the response arrives.
    pending: Vec<(usize, SelectRequest)>,
    /// Count of stale responses rejected by the selector.
    discarded: usize,
}

/// Demonstrate a data source whose earlier request may arrive after the most recent query.
fn remote_demo(ui: &mut Ui) {
    with_state(ui, "remote-select", RemoteDemo::default(), |ui, demo| {
        demo.pending.retain_mut(|(frames, request)| {
            if *frames > 0 {
                *frames -= 1;
                return true;
            }
            let options = [("1", "Luke Skywalker"), ("2", "Leia Organa")]
                .into_iter()
                .filter(|(_, label)| label.to_lowercase().contains(&request.query.to_lowercase()))
                .map(|(id, label)| SelectRemoteOption {
                    value: SelectValue {
                        value: id.to_owned(),
                        label: label.to_owned(),
                    },
                    enabled: true,
                })
                .collect();
            if !demo.picker.resolve(request.id, Ok(options)) {
                demo.discarded += 1;
            }
            false
        });
        select_with(
            ui,
            ui.scope_id().with("people"),
            "Remote people",
            &[],
            SelectMode::Remote {
                remote: &mut demo.picker,
                selected: &mut demo.chosen,
            },
            SelectOptions {
                placeholder: "Find a person",
                allow_clear: true,
                ..Default::default()
            },
        );
        if let Some(request) = demo.picker.take_request() {
            let delay = if request.query.len() == 1 { 16 } else { 2 };
            demo.pending.push((delay, request));
        }
        if !demo.pending.is_empty() {
            ui.ctx().request_repaint();
        }
        if demo.discarded > 0 {
            typography(
                ui,
                TextKind::Body,
                format!("Earlier responses ignored {}", demo.discarded),
            );
        }
    });
}

/// Show fractional steps and client-controlled values with live bounds.
fn numeric_demo(ui: &mut Ui) {
    with_state(ui, "quantity", 8.0, |ui, value| {
        input_number(ui, "Quantity", value, 1.0..=20.0);
        typography(ui, TextKind::Body, format!("{value:.0} items"));
    });
    egui_antd::divider(ui, None);
    typography(ui, TextKind::Strong, "Step 0.25 and precision 2");
    with_state(ui, "fraction", 1.0, |ui, value| {
        input_number_with(
            ui,
            "Fractional quantity",
            value,
            5.0..=0.0,
            InputNumberOptions {
                step: 0.25,
                precision: Some(2),
                ..Default::default()
            },
        );
        typography(ui, TextKind::Body, format!("{value:.2} kg"));
    });
    egui_antd::divider(ui, None);
    typography(
        ui,
        TextKind::Strong,
        "Controlled value with changing bounds",
    );
    with_state(
        ui,
        "quantity-range",
        (99.0, false),
        |ui, (value, narrowed)| {
            if ui
                .add(Button::new(if *narrowed {
                    "Restore bounds"
                } else {
                    "Narrow bounds"
                }))
                .clicked()
            {
                *narrowed = !*narrowed;
            }
            let maximum = if *narrowed { 10.0 } else { 100.0 };
            input_number(ui, "Controlled quantity", value, 1.0..=maximum);
            typography(
                ui,
                TextKind::Body,
                format!("Controlled value {value:.0}, maximum {maximum:.0}"),
            );
        },
    );
}

/// Demonstrate a percentage, a draggable range, and vertical marks. Example: `20–60% → 60–90%`.
fn slider_demo(ui: &mut Ui) {
    const MARKS: &[SliderMark<'_>] = &[
        SliderMark {
            value: 0.0,
            label: "0%",
        },
        SliderMark {
            value: 25.0,
            label: "25%",
        },
        SliderMark {
            value: 50.0,
            label: "50%",
        },
        SliderMark {
            value: 75.0,
            label: "75%",
        },
        SliderMark {
            value: 100.0,
            label: "100%",
        },
    ];

    with_state(ui, "volume", 40.0, |ui, value| {
        slider(ui, "Volume", value, 0.0..=100.0);
        typography(ui, TextKind::Body, format!("Volume {value:.0}%"));
    });
    egui_antd::divider(ui, None);
    with_state(ui, "volume-range", [20.0, 60.0], |ui, values| {
        slider_range(
            ui,
            ["Minimum volume", "Maximum volume"],
            values,
            0.0..=100.0,
            SliderOptions {
                step: Some(5.0),
                marks: MARKS,
                ..Default::default()
            },
        );
        typography(
            ui,
            TextKind::Body,
            format!("Volume range {:.0}–{:.0}%", values[0], values[1]),
        );
    });
    egui_antd::divider(ui, None);
    with_state(ui, "vertical-level", 50.0, |ui, value| {
        slider_with(
            ui,
            "Preset level",
            value,
            0.0..=100.0,
            SliderOptions {
                step: None,
                marks: MARKS,
                vertical: true,
                ..Default::default()
            },
        );
        typography(ui, TextKind::Body, format!("Preset level {value:.0}%"));
    });
    egui_antd::divider(ui, None);
    with_state(ui, "draggable-track", [20.0, 50.0], |ui, values| {
        slider_range(
            ui,
            ["Track start", "Track end"],
            values,
            0.0..=100.0,
            SliderOptions {
                draggable_track: true,
                ..Default::default()
            },
        );
        typography(
            ui,
            TextKind::Body,
            format!("Draggable track {:.0}–{:.0}%", values[0], values[1]),
        );
    });
    egui_antd::divider(ui, None);
    with_state(ui, "disabled-handle", [25.0, 65.0], |ui, values| {
        slider_range(
            ui,
            ["Fixed start", "Editable end"],
            values,
            0.0..=100.0,
            SliderOptions {
                disabled_handles: [true, false],
                tooltip_formatter: Some(&|value| Some(format!("{value:.0}% capacity"))),
                ..Default::default()
            },
        );
        typography(
            ui,
            TextKind::Body,
            format!("Fixed range {:.0}–{:.0}%", values[0], values[1]),
        );
    });
    egui_antd::divider(ui, Some("Editable handles"));
    with_state(ui, "editable-handles", vec![20.0, 80.0], |ui, values| {
        egui_antd::slider_points(
            ui,
            "Capacity",
            values,
            0.0..=100.0,
            egui_antd::SliderPointsOptions {
                editable: true,
                min_count: 1,
                max_count: Some(5),
                ..Default::default()
            },
        );
    });
}

/// Show basic selection and an ordered range with a custom date display format.
fn dates_demo(ui: &mut Ui) {
    with_state(ui, "date", None, |ui, selected| {
        date_picker(
            ui,
            ui.scope_id().with("due-date"),
            "Choose date",
            initial_date(),
            selected,
        );
        show_date_status(ui, *selected);
    });
    date_presets_demo(ui);
    egui_antd::divider(ui, None);
    typography(ui, TextKind::Strong, "Date range");
    with_state(ui, "date-range", [None; 2], |ui, range| {
        date_range_picker(
            ui,
            ui.scope_id().with("booking"),
            ["Start date", "End date"],
            initial_date(),
            range,
            DatePickerOptions {
                format: "%d/%m/%Y",
                min: Date::from_ymd_opt(2026, 11, 10),
                max: Date::from_ymd_opt(2026, 11, 25),
                ..Default::default()
            },
        );
        if let [Some(start), Some(end)] = *range {
            typography(
                ui,
                TextKind::Body,
                format!(
                    "Booking {} to {}",
                    start.format("%d/%m/%Y"),
                    end.format("%d/%m/%Y")
                ),
            );
        }
    });
    egui_antd::divider(ui, None);
    with_state(ui, "typed-date", None, |ui, selected| {
        date_picker_input(
            ui,
            ui.scope_id().with("date-input"),
            "Type a date",
            initial_date(),
            selected,
            DatePickerOptions {
                format: "%d/%m/%Y",
                min: Date::from_ymd_opt(2026, 11, 1),
                ..Default::default()
            },
            &["%Y-%m-%d", "%d-%m-%Y"],
        );
        if let Some(date) = selected {
            typography(ui, TextKind::Body, format!("Typed date committed {date}"));
        }
    });
    egui_antd::divider(ui, None);
    with_state(ui, "periods", [None; 4], |ui, periods| {
        ui.horizontal_wrapped(|ui| {
            for (index, (label, panel)) in [
                ("Choose week", DatePanel::Week),
                ("Choose month", DatePanel::Month),
                ("Choose quarter", DatePanel::Quarter),
                ("Choose year", DatePanel::Year),
            ]
            .into_iter()
            .enumerate()
            {
                date_picker_panel(
                    ui,
                    ui.scope_id().with(index),
                    label,
                    initial_date(),
                    &mut periods[index],
                    panel,
                    CalendarOptions::default(),
                );
            }
        });
    });
    egui_antd::divider(ui, Some("Sort selected endpoints"));
    with_state(
        ui,
        "sorted-date-range",
        [
            Date::from_ymd_opt(2026, 11, 15),
            Date::from_ymd_opt(2026, 12, 3),
        ],
        |ui, range| {
            egui_antd::date_range_picker_with(
                ui,
                ui.scope_id().with("sorted-booking"),
                ["Flexible start date", "Flexible end date"],
                initial_date(),
                range,
                DatePickerOptions::default(),
                egui_antd::DateRangeBehavior {
                    order: egui_antd::DateRangeOrder::AutoSort,
                    ..Default::default()
                },
            );
        },
    );
    egui_antd::divider(ui, Some("Date and time range"));
    with_state(ui, "date-time-range", [None; 2], |ui, range| {
        let options = egui_antd::DateTimeRangeOptions::default();
        let start = initial_date().and_hms_opt(9, 0, 0);
        let end = initial_date()
            .checked_add_days(chrono::Days::new(3))
            .and_then(|date| date.and_hms_opt(15, 0, 0));
        egui_antd::date_time_range_picker_configured(
            ui,
            ui.scope_id().with("date-and-time-range"),
            ["Start date and time", "End date and time (optional)"],
            initial_date(),
            range,
            egui_antd::DateTimeRangeOptions {
                picker: egui_antd::DateTimePickerOptions {
                    time: TimePickerOptions {
                        show_seconds: false,
                        minute_step: 15,
                        ..Default::default()
                    },
                    default_open_time: Time::from_hms_opt(9, 0, 0).unwrap_or_default(),
                    format: "%Y-%m-%d %H:%M",
                    ..options.picker
                },
                ..options
            },
            egui_antd::DateTimeRangeBehavior {
                allow_empty: [false, true],
                presets: &[egui_antd::DateTimeRangePreset {
                    label: "Review window",
                    value: egui_antd::DateTimeRangePresetValue::Dates([start, end]),
                }],
                ..Default::default()
            },
        );
    });
    egui_antd::divider(ui, Some("Multiple dates"));
    let dates = [15, 17, 19]
        .into_iter()
        .filter_map(|day| Date::from_ymd_opt(2026, 11, day))
        .collect::<Vec<_>>();
    with_state(ui, "multiple-dates", dates, |ui, selected| {
        egui_antd::date_picker_multiple(
            ui,
            ui.scope_id().with("multiple-dates"),
            "Select date",
            initial_date(),
            selected,
            egui_antd::DateMultipleOptions {
                max_tag_count: egui_antd::DateTagCount::Responsive,
                ..Default::default()
            },
        );
    });
}

/// Try fixed and dynamically resolved date shortcuts. Example: Last Week uses today's date.
fn date_presets_demo(ui: &mut Ui) {
    use egui_antd::{DatePickerBehavior, DatePreset, DatePresetValue, date_picker_with};

    egui_antd::divider(ui, Some("Date presets"));
    with_state(ui, "single-date-presets", None, |ui, selected| {
        let today = chrono::Local::now().date_naive();
        let last_week = || chrono::Local::now().date_naive() - chrono::Days::new(7);
        let presets = [
            DatePreset {
                label: "Yesterday",
                value: DatePresetValue::Date(today - chrono::Days::new(1)),
            },
            DatePreset {
                label: "Last Week",
                value: DatePresetValue::Dynamic(&last_week),
            },
            DatePreset {
                label: "Last Month",
                value: DatePresetValue::Date(today - chrono::Months::new(1)),
            },
        ];
        date_picker_with(
            ui,
            ui.scope_id().with("date-presets"),
            "Choose a preset date",
            today,
            selected,
            DatePickerOptions::default(),
            DatePickerBehavior {
                presets: &presets,
                allow_clear: true,
                ..Default::default()
            },
        );
    });
}

/// Show a bounded Calendar with selectable locale, week numbers and month or year view.
fn calendar_demo(ui: &mut Ui) {
    with_state(
        ui,
        "calendar",
        (initial_date(), None, CalendarMode::Month, false),
        |ui, (view, selected, mode, chinese)| {
            if ui
                .add(Button::new(if *chinese {
                    "Use English"
                } else {
                    "简体中文"
                }))
                .clicked()
            {
                *chinese = !*chinese;
            }
            let locale = if *chinese {
                CalendarLocale::ZH_CN
            } else {
                CalendarLocale::EN_US
            };
            let disable = |date: Date| chrono::Datelike::day(&date) == 13;
            calendar_with(
                ui,
                ui.scope_id().with("calendar-grid"),
                view,
                selected,
                mode,
                CalendarOptions {
                    locale,
                    valid_range: Date::from_ymd_opt(2026, 11, 10)
                        .zip(Date::from_ymd_opt(2027, 2, 15)),
                    disabled_date: Some(&disable),
                    show_week_numbers: true,
                },
                CalendarPresentation::default(),
            );
            show_date_status(ui, *selected);
        },
    );
}

/// Show the basic time input and an ordered range with explicit seconds and stepped time values.
fn times_demo(ui: &mut Ui) {
    with_state(ui, "time", None::<Time>, |ui, selected| {
        time_picker(
            ui,
            ui.scope_id().with("start-time"),
            "Choose time",
            selected,
        );
        typography(
            ui,
            TextKind::Body,
            selected.map_or_else(
                || "No time selected".into(),
                |value| format!("Selected {}", value.format("%H:%M")),
            ),
        );
    });
    egui_antd::divider(ui, None);
    typography(ui, TextKind::Strong, "Time range");
    with_state(ui, "time-range", [None; 2], |ui, range| {
        time_range_picker(
            ui,
            ui.scope_id().with("shift"),
            ["Shift start", "Shift end"],
            range,
            TimePickerOptions {
                minute_step: 15,
                second_step: 10,
                ..Default::default()
            },
        );
        if let [Some(start), Some(end)] = *range {
            typography(
                ui,
                TextKind::Body,
                format!(
                    "Shift {} to {}",
                    start.format("%H:%M:%S"),
                    end.format("%H:%M:%S")
                ),
            );
        }
    });
    egui_antd::divider(ui, None);
    with_state(ui, "typed-time", None, |ui, selected| {
        time_picker_input(
            ui,
            ui.scope_id().with("time-input"),
            "Type a time",
            selected,
            TimePickerOptions::default(),
            &["%H:%M", "%I:%M%p"],
        );
        if let Some(time) = selected {
            typography(
                ui,
                TextKind::Body,
                format!("Typed time committed {}", time.format("%H:%M:%S")),
            );
        }
    });
}

/// Open a pagination example. Example: Simple shows an editable page and the total.
fn pagination_demo(ui: &mut Ui) {
    use egui_antd::{
        PaginationMode, PaginationOptions, PaginationSizeChanger, PaginationState,
        SelectPresentation, Size, pagination_with,
    };

    with_state(ui, "pagination-example", 0_usize, |ui, example| {
        segmented(
            ui,
            &[
                "Basic paging",
                "Size and quick jump",
                "Simple paging",
                "Compact with total",
                "Small with confirmation",
                "Formatted total",
                "Page size selector",
            ],
            example,
        );
        if *example == 0 {
            with_state(ui, "page", (1_usize, 9_usize), |ui, (page, count)| {
                pagination(ui, *count, page);
                typography(ui, TextKind::Body, format!("Page {page} of {count}"));
                if ui.add(Button::new("Shrink pages")).clicked() {
                    *count = 1;
                }
                if ui.add(Button::new("Remove all pages")).clicked() {
                    *count = 0;
                }
            });
            return;
        }
        let simple = *example == 2;
        let compact = *example == 3;
        let confirm = *example == 4;
        let formatted = *example == 5;
        let size_changer = *example == 6;
        let key = match *example {
            2 => "simple-page",
            3 => "compact-page",
            4 => "confirm-page",
            5 => "formatted-total",
            6 => "configured-size-changer",
            _ => "page-options",
        };
        with_state(ui, key, PaginationState::default(), |ui, state| {
            pagination_with(
                ui,
                ui.scope_id().with(key),
                if size_changer { 45 } else { 120 },
                state,
                PaginationOptions {
                    mode: if simple {
                        PaginationMode::Simple
                    } else {
                        PaginationMode::Normal
                    },
                    show_quick_jumper: !simple && !compact && !formatted && !size_changer,
                    size: confirm.then_some(Size::Small),
                    quick_jump_button: confirm.then_some("Go"),
                    show_size_changer: (compact || confirm).then_some(false),
                    size_changer: size_changer.then_some(PaginationSizeChanger {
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
                        ..Default::default()
                    }),
                    show_less_items: compact,
                    show_total: compact,
                    format_total: if formatted {
                        Some(&|total, [start, end]| format!("Records {start} to {end} of {total}"))
                    } else {
                        None
                    },
                    ..PaginationOptions::default()
                },
            );
        });
    });
}

/// Show a tab strip whose available panels may change at runtime.
fn tabs_demo(ui: &mut Ui) {
    let example = nav_interaction_examples::choose(
        ui,
        &[
            "Tabs",
            "Centered",
            "Icons",
            "Sticky tab bar",
            "Semantic styles",
            "Placement",
        ],
    );
    if example == 5 {
        return nav_interaction_examples::tabs_placement_sample(ui);
    }
    if example != 0 {
        return nav_style_examples::tabs_case(ui, example);
    }
    let labels = ["Summary", "Activity", "Settings"];
    with_state(ui, "tab", (0_usize, labels.len()), |ui, (active, count)| {
        if tabs_optional(ui, &labels[..*count], active, |ui, tab| {
            typography(
                ui,
                TextKind::Body,
                ["Project summary", "Recent activity", "Project settings"][tab],
            );
        })
        .is_none()
        {
            typography(ui, TextKind::Body, "No panels available");
        }
        if ui.add(Button::new("Keep summary only")).clicked() {
            *count = 1;
        }
        if ui.add(Button::new("Remove all tabs")).clicked() {
            *count = 0;
        }
    });
    egui_antd::divider(ui, Some("Overflow"));
    ui.vertical(|ui| {
        ui.set_max_width(300.0);
        let labels = [
            "Overview",
            "Team activity",
            "Project settings",
            "Documents",
            "Reports",
        ];
        with_state(ui, "overflow-demo", 0_usize, |ui, active| {
            tabs_optional(ui, &labels, active, |ui, index| {
                typography(ui, TextKind::Body, format!("{} panel", labels[index]));
            });
        });
    });
    egui_antd::divider(ui, Some("Editable card"));
    editable_tabs_demo(ui);
    egui_antd::divider(ui, Some("Tab placement"));
    tab_placement_demo(ui);
    egui_antd::divider(ui, Some("Tab bar actions"));
    tab_extras_demo(ui);
    egui_antd::divider(ui, Some("Search hidden tabs"));
    tabs_popup::searchable_tabs(ui);
    egui_antd::divider(ui, Some("Drag to reorder"));
    tabs_popup::reorderable_tabs(ui);
}

/// Give a controlled tab bar independently toggleable actions on both sides.
fn tab_extras_demo(ui: &mut Ui) {
    use egui_antd::{TabBarExtras, TabBarSlot, TabEvent, TabItem, TabsOptions, tabs_with};

    with_state(
        ui,
        "tab-extras",
        ("summary", true, true, ""),
        |ui, (active, leading, trailing, action)| {
            ui.horizontal(|ui| {
                checkbox(ui, "Leading action", leading);
                checkbox(ui, "Trailing action", trailing);
            });
            let items = [
                TabItem::new("summary", "Summary"),
                TabItem::new("activity", "Activity"),
                TabItem::new("settings", "Settings"),
            ];
            let mut command = *action;
            let mut refresh = |ui: &mut Ui| {
                if ui.add(Button::new("Refresh")).clicked() {
                    command = "Refreshed";
                }
            };
            let mut exported = false;
            let mut export = |ui: &mut Ui| {
                exported = ui.add(Button::new("Export")).clicked();
            };
            let (_, event) = tabs_with(
                ui,
                &items,
                Some(active),
                TabsOptions::default(),
                TabBarExtras {
                    leading: leading.then_some(TabBarSlot {
                        size: egui::vec2(92.0, 32.0),
                        content: &mut refresh,
                    }),
                    trailing: trailing.then_some(TabBarSlot {
                        size: egui::vec2(74.0, 32.0),
                        content: &mut export,
                    }),
                },
                |ui, key| {
                    if let Some(item) = items.iter().find(|item| item.key == key) {
                        typography(ui, TextKind::Body, item.label);
                    }
                },
            );
            if let Some(TabEvent::Select(key)) = event {
                *active = key;
            }
            *action = if exported { "Exported" } else { command };
            if !action.is_empty() {
                typography(ui, TextKind::Body, *action);
            }
        },
    );
}

/// Switch the tab strip among all four panel edges.
fn tab_placement_demo(ui: &mut Ui) {
    use egui_antd::{TabEvent, TabItem, TabPlacement, TabsOptions, tabs_with};

    with_state(
        ui,
        "tab-placement",
        (2_usize, "first"),
        |ui, (location, active)| {
            segmented(ui, &["Top", "Bottom", "Start", "End"], location);
            let items = [
                TabItem::new("first", "Tab 1"),
                TabItem::new("second", "Tab 2"),
                TabItem::new("third", "Tab 3"),
            ];
            let (_, event) = tabs_with(
                ui,
                &items,
                Some(active),
                TabsOptions {
                    placement: [
                        TabPlacement::Top,
                        TabPlacement::Bottom,
                        TabPlacement::Start,
                        TabPlacement::End,
                    ][*location],
                    ..Default::default()
                },
                TabBarExtras::default(),
                |ui, key| {
                    let label = match key {
                        "first" => "Tab 1",
                        "second" => "Tab 2",
                        _ => "Tab 3",
                    };
                    typography(ui, TextKind::Body, format!("Content of {label}"));
                },
            );
            if let Some(TabEvent::Select(key)) = event {
                *active = key;
            }
        },
    );
}

/// Demonstrate caller-owned add and removal. Example: removing an active tab activates its predecessor.
fn editable_tabs_demo(ui: &mut Ui) {
    use egui_antd::{TabEvent, TabItem, TabKind, TabsOptions, tabs_with};

    with_state(
        ui,
        "editable-tabs",
        (vec![0_usize, 1, 2], Some(0_usize), 3_usize, false),
        |ui, (keys, active, next, custom_add)| {
            let mut add = false;
            ui.horizontal(|ui| {
                checkbox(ui, "Custom add button", custom_add);
                if *custom_add {
                    add = ui.add(Button::new("Add tab")).clicked();
                }
            });
            let ids: Vec<_> = keys.iter().map(ToString::to_string).collect();
            let labels: Vec<_> = keys.iter().map(|key| format!("Tab {}", key + 1)).collect();
            let items: Vec<_> = keys
                .iter()
                .enumerate()
                .map(|(index, key)| TabItem {
                    closable: *key != 2,
                    ..TabItem::new(&ids[index], &labels[index])
                })
                .collect();
            let current = active.map(|key| key.to_string());
            let (_, event) = tabs_with(
                ui,
                &items,
                current.as_deref(),
                TabsOptions {
                    kind: TabKind::EditableCard,
                    hide_add: *custom_add,
                    ..TabsOptions::default()
                },
                TabBarExtras::default(),
                |ui, key| {
                    if let Some(index) = ids.iter().position(|id| id == key) {
                        typography(ui, TextKind::Body, format!("Content of {}", labels[index]));
                    }
                },
            );
            match event {
                Some(TabEvent::Select(key)) => {
                    *active = key.parse().ok();
                }
                Some(TabEvent::Remove(key)) => {
                    if let Some(index) = ids.iter().position(|id| id == key) {
                        let removed = keys.remove(index);
                        if *active == Some(removed) {
                            *active = keys.get(index.saturating_sub(1)).copied();
                        }
                    }
                }
                Some(TabEvent::Add) => add = true,
                None => {}
            }
            if add {
                keys.push(*next);
                *active = Some(*next);
                *next += 1;
            }
        },
    );
}

/// Render a nested chooser and its path. Example: Design / Components.
fn branch_demo(ui: &mut Ui, slug: &str) {
    with_state(ui, "path", Vec::new(), |ui, path| {
        let id = ui.scope_id().with("folders");
        match slug {
            "cascader" => {
                cascader(ui, id, "Choose a path", FILES, path);
            }
            "tree-select" => {
                tree_select(ui, id, "Choose a folder", FILES, path);
            }
            _ => {
                tree(ui, id, FILES, path);
            }
        }
        ui.add_space(4.0);
        ui.with_layout(egui::Layout::top_down(Align::Min), |ui| {
            let value = path
                .first()
                .and_then(|root| FILES.get(*root))
                .zip(path.get(1));
            typography(
                ui,
                TextKind::Body,
                match value {
                    Some((branch, leaf)) => format!(
                        "Selected {} / {}",
                        branch.label, branch.children[*leaf].label
                    ),
                    None => "No folder selected".into(),
                },
            );
        });
    });
    if slug == "cascader" {
        egui_antd::divider(ui, Some("Multiple selection"));
        with_state(
            ui,
            "cascade-multiple",
            std::collections::BTreeSet::new(),
            |ui, checked| {
                egui_antd::cascader_with(
                    ui,
                    ui.scope_id().with("cascade-multiple"),
                    "Choose several paths",
                    FILES,
                    egui_antd::CascaderValue::Checked(checked),
                    egui_antd::CascaderOptions {
                        allow_clear: true,
                        show_search: true,
                        node_enabled: Some(&|path| path != [0, 1]),
                        ..Default::default()
                    },
                );
            },
        );
        egui_antd::divider(ui, Some("Inline panel"));
        with_state(ui, "inline-cascader", Vec::new(), |ui, path| {
            let cities = [Branch {
                label: "Hangzhou",
                children: &[Branch {
                    label: "West Lake",
                    children: &[],
                }],
            }];
            let regions = [
                Branch {
                    label: "Zhejiang",
                    children: &cities,
                },
                Branch {
                    label: "Jiangsu",
                    children: &[],
                },
            ];
            egui_antd::cascader_with(
                ui,
                ui.scope_id().with("inline-cascader"),
                "Travel destinations",
                &regions,
                egui_antd::CascaderValue::Path(path),
                egui_antd::CascaderOptions {
                    panel: true,
                    ..Default::default()
                },
            );
        });
    }
    if slug == "tree" {
        egui_antd::divider(ui, Some("Linked checkboxes"));
        with_state(
            ui,
            "tree-checkable",
            std::collections::BTreeSet::new(),
            |ui, checked| {
                egui_antd::tree_checkable(
                    ui,
                    ui.scope_id().with("tree-checkable"),
                    FILES,
                    checked,
                    egui_antd::TreeCheckConfig {
                        node_state: Some(&|path| {
                            if path == [0, 1] {
                                egui_antd::TreeNodeCheckState::CheckboxDisabled
                            } else {
                                egui_antd::TreeNodeCheckState::Enabled
                            }
                        }),
                        ..Default::default()
                    },
                );
            },
        );
    }
    if slug == "tree-select" {
        with_state(
            ui,
            "checked-folders",
            std::collections::BTreeSet::new(),
            |ui, checked| {
                egui_antd::tree_select_checkable(
                    ui,
                    ui.scope_id().with("checked-folders"),
                    "Checkable folders",
                    FILES,
                    checked,
                    egui_antd::TreeSelectCheckOptions {
                        placeholder: "Choose folders",
                        strategy: egui_antd::TreeCheckedStrategy::ShowParent,
                        allow_clear: true,
                        ..Default::default()
                    },
                );
            },
        );
        for (key, label, strictly) in [
            ("linked-disabled", "Linked folder checks", false),
            ("strict-disabled", "Independent folder checks", true),
        ] {
            with_state(
                ui,
                key,
                std::collections::BTreeSet::from([vec![0, 1]]),
                |ui, checked| {
                    egui_antd::tree_select_checkable_with(
                        ui,
                        ui.scope_id().with(key),
                        label,
                        FILES,
                        checked,
                        egui_antd::TreeSelectCheckOptions {
                            strategy: egui_antd::TreeCheckedStrategy::ShowParent,
                            allow_clear: true,
                            ..Default::default()
                        },
                        egui_antd::TreeCheckConfig {
                            check_strictly: strictly,
                            node_state: Some(&|path| match path {
                                [0, 1] => egui_antd::TreeNodeCheckState::Disabled,
                                [1, 1] => egui_antd::TreeNodeCheckState::CheckboxDisabled,
                                _ => egui_antd::TreeNodeCheckState::Enabled,
                            }),
                        },
                    );
                },
            );
        }
    }
}

/// Use a stable month for gallery captures. Example: November 2026.
fn initial_date() -> Date {
    Date::from_ymd_opt(2026, 11, 1).expect("valid gallery date")
}

/// Show the date chosen by the current demo. Example: Selected 2026-11-15.
fn show_date_status(ui: &mut Ui, value: Option<Date>) {
    typography(
        ui,
        TextKind::Body,
        value.map_or_else(
            || "No date selected".into(),
            |date| format!("Selected {date}"),
        ),
    );
}
