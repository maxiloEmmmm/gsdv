use std::time::Duration;

use egui::{Color32, Frame, Id, Rect, Response, Sense, Ui, emath::RectAlign, pos2, vec2};
use egui_antd::{
    Button, ButtonColor, ButtonStyle, ButtonVariant, Feedback, IconColors, IconStyle, OfficialIcon,
    PopconfirmAction, PopconfirmIcon, PopconfirmOptions, PopupBehavior, PopupInsetShadow,
    PopupOptions, PopupTrigger, Size, SliderOptions, Status, TextKind, TourAction, TourOptions,
    TourPresentation, TourStep, divider, dropdown, paint_text, popconfirm_on,
    popover_with_behavior, slider_with, switch, tooltip_content_with, tooltip_with,
    tooltip_with_behavior, tour_presented, typography,
};

/// Track the selected anchored example. Example: choose “Colors” to open the Tooltip palette.
pub fn select_example(ui: &mut Ui, default: &str, examples: &[&str]) -> usize {
    let id = ui.make_persistent_id(("anchored examples", default));
    let mut selected = ui
        .data(|data| data.get_temp::<usize>(id))
        .unwrap_or_default();
    if let Some(index) = dropdown(ui, examples.get(selected).unwrap_or(&default), examples) {
        selected = index;
        ui.data_mut(|data| data.insert_temp(id, selected));
        ui.ctx().request_repaint();
    }
    selected
}

/// Ant Design's configured tooltip color. Example: #722ed1 supplies the Purple preset.
fn color(rgb: u32) -> Color32 {
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Draw the upstream palette and four custom colors. Example: hovering #f50 shows an orange card.
pub fn tooltip_colors(ui: &mut Ui) {
    let presets = [
        ("pink", 0xeb2f96),
        ("red", 0xf5222d),
        ("yellow", 0xfadb14),
        ("orange", 0xfa8c16),
        ("cyan", 0x13c2c2),
        ("green", 0x52c41a),
        ("blue", 0x1677ff),
        ("purple", 0x722ed1),
        ("geekblue", 0x2f54eb),
        ("magenta", 0xeb2f96),
        ("volcano", 0xfa541c),
        ("gold", 0xfaad14),
        ("lime", 0xa0d911),
    ];
    let custom = [
        ("#f50", 0xff5500),
        ("#2db7f5", 0x2db7f5),
        ("#87d068", 0x87d068),
        ("#108ee9", 0x108ee9),
    ];
    for (heading, choices) in [
        ("Presets", presets.as_slice()),
        ("Custom", custom.as_slice()),
    ] {
        divider(ui, Some(heading));
        ui.horizontal_wrapped(|ui| {
            for &(label, fill) in choices {
                let response = ui.add(Button::new(label));
                tooltip_with(
                    response,
                    "prompt text",
                    color(fill),
                    PopupOptions::default(),
                );
            }
        });
    }
}

/// Toggle whether hover has any Tooltip content. Example: Enable reveals “prompt text”.
pub fn tooltip_disabled(ui: &mut Ui) {
    let id = ui.make_persistent_id("tooltip disabled");
    let mut enabled = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let trigger = ui.add(Button::new(if enabled { "Disable" } else { "Enable" }));
    if trigger.clicked() {
        enabled = !enabled;
        ui.data_mut(|data| data.insert_temp(id, enabled));
        ui.ctx().request_repaint();
    }
    tooltip_with(
        trigger,
        if enabled { "prompt text" } else { "" },
        color(0x2e2e2e),
        PopupOptions::default(),
    );
}

/// Attach a tooltip to a custom native text response. Example: the text opens its Tooltip on hover.
pub fn tooltip_custom_anchor(ui: &mut Ui) {
    let text = typography(
        ui,
        TextKind::Body,
        "This text is inside a component with the necessary events exposed.",
    );
    egui_antd::tooltip(text, "prompt text");
}

/// Switch one visible Tooltip between anchor positions. Example: move from top-left to bottom-left.
pub fn tooltip_smooth(ui: &mut Ui) {
    let id = ui.make_persistent_id("shared tooltip");
    ui.add_space(46.0);
    let mut anchors = Vec::new();
    ui.vertical_centered(|ui| {
        for (first, placement) in [(0, RectAlign::TOP), (2, RectAlign::BOTTOM)] {
            ui.horizontal(|ui| {
                ui.add_space((ui.available_width() - 156.0).max(0.0) * 0.5);
                for index in first..first + 2 {
                    let response = ui
                        .push_id(index, |ui| ui.add(Button::primary("Button")))
                        .inner;
                    anchors.push((response, placement));
                }
            });
        }
    });
    let now = ui.input(|input| input.time);
    let old = ui.data(|data| data.get_temp::<(usize, f64)>(id));
    let hovered = anchors
        .iter()
        .position(|(anchor, _)| anchor.contains_pointer());
    if let Some((index, close)) = hovered
        .map(|index| (index, now + 0.1))
        .or_else(|| old.filter(|(_, close)| now < *close))
    {
        let mut shown = true;
        let (anchor, placement) = &anchors[index];
        tooltip_with_behavior(
            anchor.clone(),
            "Hello, Ant Design!",
            color(0x2e2e2e),
            PopupOptions {
                placement: *placement,
                ..Default::default()
            },
            PopupBehavior {
                shared_tooltip: Some(id),
                ..Default::default()
            },
            Some(&mut shown),
        );
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64((close - now).max(0.0)));
        ui.data_mut(|data| data.insert_temp(id, (index, close)));
    } else {
        // Draw a controlled close once so the shared motion starts fresh on the next entry.
        if let Some((index, _)) = old {
            let (anchor, placement) = &anchors[index];
            tooltip_with_behavior(
                anchor.clone(),
                "Hello, Ant Design!",
                color(0x2e2e2e),
                PopupOptions {
                    placement: *placement,
                    trigger: PopupTrigger::Click,
                    ..Default::default()
                },
                PopupBehavior {
                    shared_tooltip: Some(id),
                    ..Default::default()
                },
                Some(&mut false),
            );
        }
        ui.data_mut(|data| data.remove::<(usize, f64)>(id));
    }
}

/// Draw the shared Popover title and the two paragraphs. Example: a focus trigger shows “Title”.
fn content(ui: &mut Ui) {
    ui.set_min_width(153.0);
    typography(ui, TextKind::Strong, "Title");
    typography(ui, TextKind::Body, "Content");
    typography(ui, TextKind::Body, "Content");
}

/// Attach the official plain tooltip to its inline text trigger.
pub fn tooltip_basic(ui: &mut Ui) {
    let anchor = typography(ui, TextKind::Body, "Tooltip will show on mouse enter.");
    egui_antd::tooltip(anchor, "prompt text");
}

/// Move a controlled Tooltip with asynchronous content. Example: the trigger moves down after two seconds.
pub fn tooltip_force_align(ui: &mut Ui) {
    let id = ui.make_persistent_id("Tooltip async content");
    let now = ui.input(|input| input.time);
    let start = ui.data_mut(|data| *data.get_temp_mut_or_insert_with(id, || now));
    if now - start >= 2.0 {
        let top = ui.next_widget_position().y;
        typography(ui, TextKind::Body, "Async content loaded.");
        ui.add_space((top + 96.0 - ui.next_widget_position().y).max(0.0));
    } else {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64(start + 2.0 - now));
    }
    let anchor = ui.add(Button::new("Trigger"));
    tooltip_with_behavior(
        anchor,
        "Tooltip stays aligned",
        color(0x2e2e2e),
        PopupOptions::default(),
        PopupBehavior::default(),
        Some(&mut true),
    );
}

/// Show the basic hover Popover or a click Popover closed by its own link.
pub fn popover_basic(ui: &mut Ui, controlled: bool) {
    let anchor = ui.add(Button::primary(if controlled {
        "Click me"
    } else {
        "Hover me"
    }));
    let id = anchor.id.with("official popover");
    let mut open = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    popover_with_behavior(
        ui,
        &anchor,
        PopupOptions {
            trigger: if controlled {
                PopupTrigger::Click
            } else {
                PopupTrigger::Hover
            },
            ..Default::default()
        },
        PopupBehavior::default(),
        controlled.then_some(&mut open),
        |ui| {
            ui.set_min_width(153.0);
            typography(ui, TextKind::Strong, "Title");
            if controlled {
                if ui
                    .add(
                        Button::new("Close")
                            .variant(ButtonVariant::Link)
                            .color(ButtonColor::Primary),
                    )
                    .clicked()
                {
                    ui.close();
                }
            } else {
                ui.spacing_mut().item_spacing.y = 0.0;
                typography(ui, TextKind::Body, "Content");
                typography(ui, TextKind::Body, "Content");
            }
        },
    );
    if controlled {
        ui.data_mut(|data| data.insert_temp(id, open));
    }
}

/// Show the basic Delete Popconfirm and publish the selected Yes or No feedback.
pub fn popconfirm_basic(ui: &mut Ui) {
    let anchor = ui.add(Button::new("Delete").color(ButtonColor::Danger));
    let id = anchor.id.with("official feedback");
    let mut feedback = ui.data_mut(|data| data.remove_temp::<Feedback>(id).unwrap_or_default());
    let action = popconfirm_on(
        ui,
        &anchor,
        "Delete the task",
        PopconfirmOptions {
            description: Some("Are you sure to delete this task?"),
            confirm_label: "Yes",
            cancel_label: Some("No"),
            ..Default::default()
        },
        PopupOptions {
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        PopupBehavior::default(),
        None,
    );
    if let Some(action) = action {
        let (status, text) = match action {
            PopconfirmAction::Confirm => (Status::Success, "Click on Yes"),
            PopconfirmAction::Cancel => (Status::Error, "Click on No"),
        };
        feedback.message(ui.ctx(), status, text);
    }
    feedback.show(ui.ctx(), id);
    ui.data_mut(|data| data.insert_temp(id, feedback));
}

/// Exercise default hover, focus and click activation. Example: click the final button to pin its card.
pub fn popover_triggers(ui: &mut Ui) {
    ui.horizontal(|ui| {
        for (label, trigger) in [
            ("Hover me", PopupTrigger::Hover),
            ("Focus me", PopupTrigger::Focus),
            ("Click me", PopupTrigger::Click),
        ] {
            let response = ui.add(Button::new(label));
            egui_antd::popover_on(
                ui,
                &response,
                PopupOptions {
                    trigger,
                    ..Default::default()
                },
                content,
            );
        }
    });
}

/// Use the same trigger for exclusive hover and click cards. Example: click replaces “Hover title”.
pub fn popover_hover_click(ui: &mut Ui) {
    let anchor = ui.add(Button::new("Hover and click"));
    let id = anchor.id.with("open state");
    let mut clicked = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    if anchor.clicked() {
        clicked = !clicked;
    }
    let hover_card = |ui: &mut Ui| {
        typography(ui, TextKind::Strong, "Hover title");
        typography(ui, TextKind::Body, "This is hover content.");
    };
    let click_card = |ui: &mut Ui| {
        typography(ui, TextKind::Strong, "Click title");
        typography(ui, TextKind::Body, "This is click content.");
        let button = Button::new("Close")
            .variant(ButtonVariant::Link)
            .color(ButtonColor::Primary);
        if ui.add(button).clicked() {
            ui.close();
        }
    };
    let options = PopupOptions {
        placement: RectAlign::BOTTOM,
        ..Default::default()
    };
    if clicked {
        popover_with_behavior(
            ui,
            &anchor,
            options,
            PopupBehavior {
                id_salt: Some(Id::unique("pressed popover")),
                ..Default::default()
            },
            Some(&mut clicked),
            click_card,
        );
    } else {
        egui_antd::popover_on(ui, &anchor, options, hover_card);
    }
    ui.data_mut(|data| data.insert_temp(id, clicked));
}

/// Configuration shared by square arrow and placement examples. Example: top-left controls are TL, Top, TR.
const PLACEMENTS: [(&str, RectAlign, usize, usize); 12] = [
    ("TL", RectAlign::TOP_START, 0, 1),
    ("Top", RectAlign::TOP, 0, 2),
    ("TR", RectAlign::TOP_END, 0, 3),
    ("LT", RectAlign::LEFT_START, 1, 0),
    ("Left", RectAlign::LEFT, 2, 0),
    ("LB", RectAlign::LEFT_END, 3, 0),
    ("RT", RectAlign::RIGHT_START, 1, 4),
    ("Right", RectAlign::RIGHT, 2, 4),
    ("RB", RectAlign::RIGHT_END, 3, 4),
    ("BL", RectAlign::BOTTOM_START, 4, 1),
    ("Bottom", RectAlign::BOTTOM, 4, 2),
    ("BR", RectAlign::BOTTOM_END, 4, 3),
];

/// Lay out all twelve placement targets around an empty center. Example: RT opens toward the right.
pub fn placements(ui: &mut Ui, arrow_controls: bool) {
    family_placements(ui, "popover", arrow_controls);
}

/// Lay out the twelve named Tooltip, Popover or Popconfirm targets. Example: Right opens to the right.
pub fn family_placements(ui: &mut Ui, component: &str, arrow_controls: bool) {
    let mut mode = 0;
    if arrow_controls {
        let id = ui.make_persistent_id("arrow placement mode");
        mode = ui
            .data(|data| data.get_temp::<usize>(id))
            .unwrap_or_default();
        egui_antd::segmented(ui, &["Show", "Hide", "Center"], &mut mode);
        ui.data_mut(|data| data.insert_temp(id, mode));
    }
    ui.add_space(78.0);
    let (_, area) = ui.allocate_space(vec2(ui.available_width(), 196.0));
    for (label, placement, row, column) in PLACEMENTS {
        let center =
            area.center_top() + vec2((column as f32 - 2.0) * 88.0, 16.0 + row as f32 * 40.0);
        let target = Rect::from_center_size(center, vec2(80.0, 32.0));
        let response = ui.put(target, Button::new(label).block(true));
        let options = PopupOptions {
            placement,
            arrow: mode != 1,
            ..Default::default()
        };
        let behavior = PopupBehavior {
            arrow_point_at_center: mode == 2,
            ..Default::default()
        };
        match component {
            "tooltip" => {
                tooltip_with_behavior(
                    response,
                    "prompt text",
                    color(0x2e2e2e),
                    options,
                    behavior,
                    None,
                );
            }
            "popconfirm" => {
                popconfirm_on(
                    ui,
                    &response,
                    "Are you sure to delete this task?",
                    PopconfirmOptions {
                        description: Some("Delete the task"),
                        confirm_label: "Yes",
                        cancel_label: Some("No"),
                        ..Default::default()
                    },
                    PopupOptions {
                        trigger: PopupTrigger::Click,
                        ..options
                    },
                    behavior,
                    None,
                );
            }
            _ => {
                popover_with_behavior(ui, &response, options, behavior, None, content);
            }
        }
    }
}

/// Route the confirmation by the switch. Example: enabled executes directly, off opens Yes and No.
pub fn popconfirm_dynamic(ui: &mut Ui) {
    let id = ui.make_persistent_id("conditional confirmation");
    let (mut direct, mut open, mut feedback) = ui.data_mut(|data| {
        data.remove_temp::<(bool, bool, Feedback)>(id)
            .unwrap_or_else(|| (true, false, Feedback::default()))
    });
    let trigger = ui.add(Button::new("Delete a task").color(ButtonColor::Danger));
    if direct && trigger.clicked() {
        feedback.message(ui.ctx(), Status::Success, "Next step.");
    }
    let action = popconfirm_on(
        ui,
        &trigger,
        "Delete the task",
        PopconfirmOptions {
            description: Some("Are you sure to delete this task?"),
            confirm_label: "Yes",
            cancel_label: Some("No"),
            disabled: direct,
            ..Default::default()
        },
        PopupOptions {
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        PopupBehavior::default(),
        Some(&mut open),
    );
    if let Some(action) = action {
        let (status, text) = match action {
            PopconfirmAction::Confirm => (Status::Success, "Next step."),
            PopconfirmAction::Cancel => (Status::Error, "Click on cancel."),
        };
        feedback.message(ui.ctx(), status, text);
    }
    ui.add_space(20.0);
    ui.horizontal_centered(|ui| {
        typography(ui, TextKind::Body, "Whether directly execute:");
        switch(ui, "Whether directly execute", &mut direct);
    });
    feedback.show(ui.ctx(), id.with("messages"));
    ui.data_mut(|data| data.insert_temp(id, (direct, open, feedback)));
}

/// Display the centered, right and top Tour steps. Example: two Next clicks reach Top.
pub fn tour_placement(ui: &mut Ui) {
    let id = ui.make_persistent_id("Tour placement");
    let mut active = ui.data(|data| data.get_temp::<usize>(id));
    let begin = ui.add(Button::primary("Begin Tour"));
    if begin.clicked() {
        active = Some(0);
    }
    let steps = [
        TourStep {
            title: "Center",
            description: "Displayed in the center of screen.",
        },
        TourStep {
            title: "Right",
            description: "On the right of target.",
        },
        TourStep {
            title: "Top",
            description: "On the top of target.",
        },
    ];
    tour_presented(
        ui.ctx(),
        id,
        &mut active,
        &steps,
        TourOptions {
            targets: &[None, Some(begin.rect), Some(begin.rect)],
            ..Default::default()
        },
        &[
            TourPresentation::default(),
            TourPresentation {
                placement: Some(RectAlign::RIGHT),
                ..Default::default()
            },
            TourPresentation {
                placement: Some(RectAlign::TOP),
                ..Default::default()
            },
        ],
    );
    ui.data_mut(|data| {
        if let Some(active) = active {
            data.insert_temp(id, active);
        } else {
            data.remove::<usize>(id);
        }
    });
}

/// Open the official three-target Tour with default paint or a per-step mask override.
pub fn tour_basic(ui: &mut Ui, custom_mask: bool) {
    let id = ui.make_persistent_id(("official Tour", custom_mask));
    let mut active = ui.data(|data| data.get_temp::<usize>(id));
    if ui.add(Button::primary("Begin Tour")).clicked() {
        active = Some(0);
    }
    divider(ui, None);
    let targets = ui
        .horizontal(|ui| {
            let upload = ui.add(Button::new("Upload"));
            let save = ui.add(Button::primary("Save"));
            let icon = OfficialIcon::find("ellipsis", IconStyle::Outlined).expect("ellipsis");
            let other = ui.add(Button::icon_only("Other Actions", icon));
            [
                Some(global_rect(&upload)),
                Some(global_rect(&save)),
                Some(global_rect(&other)),
            ]
        })
        .inner;
    let mut options = TourOptions {
        targets: &targets,
        ..Default::default()
    };
    let mut presentations = [TourPresentation::default(); 3];
    presentations[0].cover = Some(tour_cover);
    presentations[0].min_width = Some(488.0);
    if custom_mask {
        options.mask = Some(Color32::from_rgba_unmultiplied(80, 255, 255, 102));
        presentations[1].mask = Some(Some(Color32::from_rgba_unmultiplied(40, 0, 255, 102)));
        presentations[2].mask = Some(None);
    }
    tour_presented(
        ui.ctx(),
        id,
        &mut active,
        &TOUR_STEPS,
        options,
        &presentations,
    );
    ui.data_mut(|data| {
        if let Some(active) = active {
            data.insert_temp(id, active);
        } else {
            data.remove::<usize>(id);
        }
    });
}

/// Scroll a three-viewport canvas to exercise anchored overflow. Example: approaching the top flips the card below.
pub fn family_shift(ui: &mut Ui, component: &str) {
    let view = ui.available_size();
    ui.spacing_mut().scroll.fade.strength = 0.0;
    let scroll_id = ui.make_persistent_id(("open popup on a large canvas", component));
    let mut scroll = egui::ScrollArea::both()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
    let initial = ui.data_mut(|data| data.remove_temp::<bool>(scroll_id).unwrap_or(true));
    ui.data_mut(|data| data.insert_temp(scroll_id, false));
    if initial {
        scroll = scroll.scroll_offset(view);
    }
    scroll.show_viewport(ui, |ui, viewport| {
        let canvas = Rect::from_min_size(ui.max_rect().min, view * 3.0);
        ui.set_min_size(canvas.size());
        let target = Rect::from_center_size(canvas.center(), vec2(146.0, 32.0));
        // Skip the anchor only after it leaves the scroll view, which avoids keeping an orphan popup.
        if !viewport.translate(canvas.min.to_vec2()).intersects(target) {
            return;
        }
        let trigger = ui.put(target, Button::primary("Scroll The Window").block(true));
        let message = "Thanks for using antd. Have a nice day !";
        let mut open = true;
        match component {
            "tooltip" => {
                tooltip_with_behavior(
                    trigger,
                    message,
                    color(0x2e2e2e),
                    PopupOptions::default(),
                    PopupBehavior::default(),
                    Some(&mut open),
                );
            }
            "popconfirm" => {
                popconfirm_on(
                    ui,
                    &trigger,
                    message,
                    PopconfirmOptions::default(),
                    PopupOptions::default(),
                    PopupBehavior::default(),
                    Some(&mut open),
                );
            }
            _ => {
                popover_with_behavior(
                    ui,
                    &trigger,
                    PopupOptions::default(),
                    PopupBehavior::default(),
                    Some(&mut open),
                    |ui| {
                        typography(ui, TextKind::Body, message);
                    },
                );
            }
        }
    });
}

/// Open a danger confirmation with the official question-circle icon. Example: Cancel dismisses it.
pub fn popconfirm_icon(ui: &mut Ui) {
    let response = ui.add(
        Button::new("Delete")
            .color(ButtonColor::Danger)
            .variant(ButtonVariant::Outlined),
    );
    let icon = OfficialIcon::find("question-circle", IconStyle::Outlined).expect("question circle");
    popconfirm_on(
        ui,
        &response,
        "Delete the task",
        PopconfirmOptions {
            description: Some("Are you sure to delete this task?"),
            icon: PopconfirmIcon::Custom(
                icon,
                IconColors {
                    primary: Color32::RED,
                    secondary: Color32::TRANSPARENT,
                },
            ),
            ..Default::default()
        },
        PopupOptions {
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        PopupBehavior::default(),
        None,
    );
}

/// Schedule completion and keep the pending confirmation visible. Example: the promise resolves after three seconds.
pub fn popconfirm_async(ui: &mut Ui, promise: bool) {
    let id = ui.make_persistent_id(("pending confirmation", promise));
    let (mut open, mut finish) = ui
        .data(|data| data.get_temp::<(bool, Option<f64>)>(id))
        .unwrap_or_default();
    let now = ui.input(|input| input.time);
    if finish.is_some_and(|deadline| now >= deadline) {
        finish = None;
        open = false;
    }
    let title = if promise {
        "Open Popconfirm with Promise"
    } else {
        "Open Popconfirm with async logic"
    };
    let trigger = ui.add(Button::primary(title));
    let result = popconfirm_on(
        ui,
        &trigger,
        "Title",
        PopconfirmOptions {
            description: Some(title),
            confirm_loading: finish.is_some(),
            keep_open_on_confirm: true,
            ..Default::default()
        },
        PopupOptions {
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        PopupBehavior::default(),
        Some(&mut open),
    );
    match result {
        Some(PopconfirmAction::Confirm) => {
            finish = Some(now + if promise { 3.0 } else { 2.0 });
            ui.ctx().request_repaint();
        }
        Some(PopconfirmAction::Cancel) => finish = None,
        None => {}
    }
    if let Some(deadline) = finish {
        ui.ctx()
            .request_repaint_after(Duration::from_secs_f64((deadline - now).max(0.0)));
    }
    ui.data_mut(|data| data.insert_temp(id, (open, finish)));
}

/// Build the two popup-container appearances. Example: function mode uses a translucent blue fill.
fn styled_frame(function: bool, tooltip: bool) -> Frame {
    let fill = if function {
        Color32::from_rgba_unmultiplied(53, 71, 125, 204)
    } else if tooltip {
        color(0x2e2e2e)
    } else {
        color(0xeeeeee)
    };
    Frame::new()
        .fill(fill)
        .inner_margin(if function { 12 } else { 10 })
        .corner_radius(if function {
            4
        } else if tooltip {
            12
        } else {
            8
        })
        .shadow(egui::Shadow {
            offset: [0, 1],
            blur: 4,
            spread: 0,
            color: Color32::from_black_alpha(44),
        })
}

/// Draw the object and functional styles for the selected overlay. Example: "popover" sets the content ink.
pub fn semantic_styles(ui: &mut Ui, component: &str) {
    ui.horizontal(|ui| {
        for (function, label, title) in [
            (false, "Object Style", "Object text"),
            (true, "Function Style", "Function text"),
        ] {
            let anchor = ui.add(if function {
                Button::primary(label)
            } else {
                Button::new(label)
            });
            let frame = styled_frame(function, component == "tooltip");
            let inset_shadows: &[PopupInsetShadow] = match (function, component) {
                (true, _) => &[],
                (false, "tooltip") => &[PopupInsetShadow {
                    offset: egui::Vec2::ZERO,
                    blur: 8.0,
                    color: color(0xcccccc),
                }],
                (false, _) => &[
                    PopupInsetShadow {
                        offset: vec2(5.0, 5.0),
                        blur: 3.0,
                        color: Color32::WHITE,
                    },
                    PopupInsetShadow {
                        offset: vec2(-5.0, -5.0),
                        blur: 3.0,
                        color: color(0xdddddd),
                    },
                ],
            };
            let behavior = PopupBehavior {
                frame: Some(frame),
                inset_shadows,
                ..Default::default()
            };
            let options = PopupOptions {
                arrow: false,
                ..Default::default()
            };
            let ink = if function || component == "tooltip" {
                Color32::WHITE
            } else {
                color(0x262626)
            };
            if component == "tooltip" {
                tooltip_content_with(
                    anchor,
                    title,
                    frame.fill,
                    options,
                    behavior,
                    None,
                    |ui, _| {
                        paint_text(ui, title, egui::FontId::proportional(14.0), ink);
                    },
                );
            } else if component == "popover" {
                popover_with_behavior(ui, &anchor, options, behavior, None, |ui| {
                    paint_text(ui, title, egui::FontId::proportional(14.0), ink);
                });
            } else {
                let mut themed = egui_antd::Theme::current(ui);
                themed.text = ink;
                egui_antd::ConfigProvider::new(themed).show(ui, |ui| {
                    popconfirm_on(
                        ui,
                        &anchor,
                        title,
                        PopconfirmOptions {
                            description: Some(if function {
                                "Function description"
                            } else {
                                "Object description"
                            }),
                            confirm_style: if function {
                                ButtonStyle {
                                    fill: Some(Color32::from_rgba_unmultiplied(53, 71, 125, 153)),
                                    text: Some(Color32::WHITE),
                                    ..Default::default()
                                }
                            } else {
                                ButtonStyle::default()
                            },
                            cancel_style: if function {
                                ButtonStyle {
                                    fill: Some(Color32::WHITE),
                                    border: Some(Color32::from_rgba_unmultiplied(53, 71, 125, 153)),
                                    text: Some(Color32::from_rgba_unmultiplied(53, 71, 125, 204)),
                                    ..Default::default()
                                }
                            } else {
                                ButtonStyle::default()
                            },
                            ..Default::default()
                        },
                        PopupOptions {
                            trigger: PopupTrigger::Click,
                            ..options
                        },
                        behavior,
                        None,
                    );
                });
            }
        }
    });
}

/// Tour targets and the official step captions. Example: the first card highlights Upload.
const TOUR_STEPS: [TourStep<'static>; 3] = [
    TourStep {
        title: "Upload File",
        description: "Put your files here.",
    },
    TourStep {
        title: "Save",
        description: "Save your changes.",
    },
    TourStep {
        title: "Other Actions",
        description: "Click to see other actions.",
    },
];

/// Show a modeless Tour or two styles driven by its host. Example: Save remains clickable without a mask.
pub fn tour_examples(ui: &mut Ui, styled: bool) {
    let id = ui.make_persistent_id(("tour example", styled));
    let (mut active, mut use_function, mut saved) = ui
        .data(|data| data.get_temp::<(Option<usize>, bool, usize)>(id))
        .unwrap_or_default();
    ui.horizontal(|ui| {
        if ui
            .add(Button::primary(if styled {
                "Begin Tour Object"
            } else {
                "Begin non-modal Tour"
            }))
            .clicked()
        {
            active = Some(0);
            use_function = false;
        }
        if styled && ui.add(Button::primary("Begin Tour Function")).clicked() {
            active = Some(0);
            use_function = true;
        }
    });
    ui.add_space(16.0);
    divider(ui, None);
    ui.add_space(16.0);
    let targets = ui
        .horizontal(|ui| {
            let upload = ui.add(if styled {
                Button::primary("Upload")
            } else {
                Button::new("Upload")
            });
            let save = ui.add(if styled {
                Button::new("Save")
            } else {
                Button::primary("Save")
            });
            let icon = OfficialIcon::find("ellipsis", IconStyle::Outlined).expect("ellipsis");
            let other = ui.add(if styled {
                Button::new("Other Actions").variant(ButtonVariant::Dashed)
            } else {
                Button::icon_only("Other Actions", icon)
            });
            if save.clicked() {
                saved += 1;
            }
            [
                Some(global_rect(&upload)),
                Some(global_rect(&save)),
                Some(global_rect(&other)),
            ]
        })
        .inner;
    if saved > 0 {
        typography(ui, TextKind::Body, format!("Saved {saved}"));
    }
    let purple = color(0xcdc1ff);
    let frame = Frame::new()
        .fill(if use_function {
            Color32::from_rgba_unmultiplied(205, 193, 255, 204)
        } else {
            Color32::WHITE
        })
        .stroke(if use_function {
            egui::Stroke::NONE
        } else {
            egui::Stroke::new(2.0, color(0x4096ff))
        })
        .corner_radius(8)
        .inner_margin(16)
        .shadow(egui::Shadow {
            offset: [0, 4],
            blur: 12,
            spread: 0,
            color: Color32::from_black_alpha(38),
        });
    let presentation = TourPresentation {
        primary: !styled || use_function,
        panel_frame: styled.then_some(frame),
        mask_background: styled.then_some(Color32::from_black_alpha(77)),
        actions: (styled && use_function).then_some(tour_styled_buttons),
        ..Default::default()
    };
    let first = TourPresentation {
        cover: Some(if styled {
            rounded_tour_cover
        } else {
            tour_cover
        }),
        min_width: Some(488.0),
        ..presentation
    };
    tour_presented(
        ui.ctx(),
        id,
        &mut active,
        &TOUR_STEPS,
        TourOptions {
            targets: &targets,
            mask: styled.then_some(Color32::from_black_alpha(128)),
            arrow: !styled,
            ..Default::default()
        },
        &[first, presentation, presentation],
    );
    ui.data_mut(|data| data.insert_temp(id, (active, use_function, saved)));
}

/// Draw the function-style navigation actions. Example: the last primary button reads Finish.
fn tour_styled_buttons(ui: &mut Ui, index: usize, total: usize) -> Option<TourAction> {
    let purple = color(0xcdc1ff);
    if ui
        .add(
            Button::new(if index + 1 == total { "Finish" } else { "Next" })
                .size(Size::Small)
                .style(ButtonStyle {
                    border: Some(purple),
                    text: Some(purple),
                    ..Default::default()
                }),
        )
        .clicked()
    {
        return Some(TourAction::Next);
    }
    (index > 0
        && ui
            .add(
                Button::new("Previous")
                    .size(Size::Small)
                    .style(ButtonStyle {
                        fill: Some(purple),
                        text: Some(Color32::WHITE),
                        ..Default::default()
                    }),
            )
            .clicked())
    .then_some(TourAction::Previous)
}

/// Mount the official Tour illustration as an image the width of the card. Example: 488 points renders about 119 points high.
fn tour_cover(ui: &mut Ui) {
    draw_tour_cover(ui, egui::CornerRadius::ZERO);
}

/// Paint the styles example's 12-point top cover corners.
fn rounded_tour_cover(ui: &mut Ui) {
    draw_tour_cover(
        ui,
        egui::CornerRadius {
            nw: 12,
            ne: 12,
            ..Default::default()
        },
    );
}

/// Draw a proportionally scaled texture with the requested cover corners.
fn draw_tour_cover(ui: &mut Ui, radius: egui::CornerRadius) {
    let id = Id::unique("official tour cover texture");
    let texture = ui
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .or_else(|| {
            let (width, height, rgba) = tour_cover_pixels()?;
            let image =
                egui::ColorImage::from_rgba_unmultiplied([width as usize, height as usize], &rgba);
            let texture = ui
                .ctx()
                .load_texture("Tour cover", image, egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id, texture.clone()));
            Some(texture)
        });
    if let Some(texture) = texture {
        let width = ui.available_width();
        let height = width * 370.0 / 1514.0;
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        ui.painter().add(
            egui::epaint::RectShape::filled(rect, radius, Color32::WHITE).with_texture(
                texture.id(),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            ),
        );
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, true, "Tour illustration")
        });
    }
}

/// Decode the source illustration once when the Tour is first opened. Example: the bundled image decodes to 976 × 238.
fn tour_cover_pixels() -> Option<(u32, u32, Vec<u8>)> {
    #[cfg(test)]
    {
        let image = image::load_from_memory(include_bytes!("../assets/tour/cover.png"))
            .ok()?
            .into_rgba8();
        Some((image.width(), image.height(), image.into_raw()))
    }
    #[cfg(all(not(test), feature = "gallery", not(target_arch = "wasm32")))]
    {
        eframe::icon_data::from_png_bytes(include_bytes!("../assets/tour/cover.png"))
            .ok()
            .map(|image| (image.width, image.height, image.rgba))
    }
    #[cfg(all(not(test), any(not(feature = "gallery"), target_arch = "wasm32")))]
    {
        None
    }
}

/// Let pointer and keyboard interaction change the active highlight geometry. Example: focus horizontal offset to use two independent axes.
pub fn tour_gap(ui: &mut Ui) {
    let id = ui.make_persistent_id("adjust tour gap");
    let (mut active, mut radius, mut joint, mut x, mut y, mut combined) = ui
        .data(|data| data.get_temp::<(Option<usize>, f64, f64, f64, f64, bool)>(id))
        .unwrap_or((None, 8.0, 2.0, 2.0, 2.0, false));
    let region = ui
        .scope(|ui| {
            ui.set_min_width(ui.available_width());
            if ui.add(Button::primary("Begin Tour")).clicked() {
                active = Some(0);
            }
            ui.add_space(12.0);
            gap_slider(ui, "Radius", &mut radius, 100.0);
            if gap_slider(ui, "Offset", &mut joint, 50.0).has_focus() {
                combined = true;
            }
            let horizontal = gap_slider(ui, "Horizontal offset", &mut x, 50.0);
            let vertical = gap_slider(ui, "Vertical offset", &mut y, 50.0);
            if horizontal.has_focus() || vertical.has_focus() {
                combined = false;
            }
        })
        .response;
    tour_presented(
        ui.ctx(),
        id,
        &mut active,
        &TOUR_STEPS[..1],
        TourOptions {
            targets: &[Some(global_rect(&region))],
            gap: if combined {
                vec2(joint as f32, joint as f32)
            } else {
                vec2(x as f32, y as f32)
            },
            highlight_radius: radius as f32,
            ..Default::default()
        },
        &[TourPresentation {
            cover: Some(tour_cover),
            min_width: Some(488.0),
            ..Default::default()
        }],
    );
    ui.data_mut(|data| data.insert_temp(id, (active, radius, joint, x, y, combined)));
}

/// Place the label in the first quarter and the rail in the next half. Example: 648 points yields a 324-point slider.
fn gap_slider(ui: &mut Ui, label: &str, value: &mut f64, max: f64) -> Response {
    let width = ui.available_width();
    let (_, row) = ui.allocate_space(vec2(width, 40.0));
    let mut content = ui.new_child(egui::UiBuilder::new().max_rect(row));
    typography(&mut content, TextKind::Body, label);
    let rail = Rect::from_min_max(row.left_top() + vec2(width * 0.25, 4.0), row.right_bottom());
    let mut control = ui.new_child(egui::UiBuilder::new().max_rect(rail));
    slider_with(
        &mut control,
        label,
        value,
        0.0..=max,
        SliderOptions {
            length: Some(width * 0.5),
            ..Default::default()
        },
    )
}

/// Convert a child response to viewport coordinates. Example: a scrolled target still anchors accurately.
fn global_rect(response: &Response) -> Rect {
    response
        .ctx
        .layer_transform_to_global(response.layer_id)
        .map_or(response.rect, |transform| transform * response.rect)
}
