use egui::{
    Align, Align2, Color32, ColorImage, FontId, Frame, Id, Sense, Stroke, StrokeKind,
    TextureHandle, Ui, emath::RectAlign, vec2,
};
use egui_antd::{
    AlertLoopOptions, AlertOptions, BadgeContent, BadgeOptions, BadgeStatus, Button,
    ComponentDefaults, DialogAction, DialogFooter, DialogOptions, DrawerPlacement, Feedback, Icon,
    ListyViewport, NoticePlacement, NotificationOptions, PopconfirmOptions, PopupBehavior,
    PopupOptions, PopupTrigger, ProgressOptions, ProgressStatus, ProgressStyle, QrCode, Size,
    Status, TagOptions, TagPresentation, TagVariant, TextKind, Theme, TourOptions, TourStep, affix,
    alert, alert_controlled, alert_loop_banner, alert_with, avatar, badge, badge_on, badge_with,
    border_beam, card, checkable_tag, descriptions, divider, drawer, empty, grid, icon, image,
    layout, modal, modal_with, popconfirm, popconfirm_with, popover, popover_on, progress, result,
    space, spin, statistic, tag, tag_with, timeline, tooltip, tooltip_with, tour_with, typography,
    watermark,
};

#[path = "anchored_examples.rs"]
mod anchored_examples;
#[path = "avatar_official.rs"]
mod avatar_official;
#[path = "border_beam_examples.rs"]
mod border_beam_examples;
#[path = "divider_examples.rs"]
mod divider_examples;
#[path = "flex_examples.rs"]
mod flex_examples;
#[path = "float_examples.rs"]
mod float_examples;
#[path = "loading_extras.rs"]
mod loading_extras;
#[path = "modal_context.rs"]
mod modal_context;
#[path = "progress_extras.rs"]
mod progress_extras;
#[path = "result_extras.rs"]
mod result_extras;
#[path = "splitter_examples.rs"]
mod splitter_examples;

/// Transient interaction values for the layout, display and feedback demos.
#[derive(Clone)]
struct DemoState {
    /// Whether the current demo's dialog is open.
    open: bool,
    /// Whether the current demo item was dismissed.
    dismissed: bool,
    /// State of the flex layout or animation toggle.
    alternate: bool,
    /// Number of times the example action was triggered.
    count: usize,
    /// Fraction shown by the progress bar or splitter.
    fraction: f32,
    /// Current height of the resizable drawer example.
    drawer_size: f32,
    /// Current guided tour step.
    tour_step: Option<usize>,
    /// Queued overlays for message and notification demos.
    feedback: Feedback,
}

impl Default for DemoState {
    /// Start each demo in its resting state. Example: the splitter opens at 45%.
    fn default() -> Self {
        Self {
            open: false,
            dismissed: false,
            alternate: false,
            count: 0,
            fraction: 0.45,
            drawer_size: 220.0,
            tour_step: None,
            feedback: Feedback::default(),
        }
    }
}

/// Render the demo named by its Ant Design component slug. Example: `show(ui, "drawer") == true`.
pub fn show(ui: &mut Ui, slug: &str) -> bool {
    let id = ui.scope_id().with(("visual-demo", slug));
    let mut state = ui
        .data(|data| data.get_temp::<DemoState>(id))
        .unwrap_or_default();
    if feedback_examples(ui, slug, id) {
        return true;
    }
    match slug {
        "affix" => affix_demo(ui, id, &mut state),
        "alert" => alert_demo(ui, id, &mut state),
        "avatar" => {
            avatar_demo(ui);
            avatar_official::basic(ui);
            avatar_official::responsive(ui);
        }
        "badge" => badge_demo(ui, &mut state),
        "border-beam" => {
            border_beam_demo(ui, &mut state);
            ui.add_space(24.0);
            border_beam_examples::show(ui, id);
        }
        "card" => card_demo(ui, id, &mut state),
        "descriptions" => descriptions_demo(ui, id),
        "divider" => {
            divider_demo(ui);
            ui.add_space(24.0);
            divider_examples::show(ui);
        }
        "drawer" => dialog_demo(ui, id, &mut state, true),
        "empty" => empty_demo(ui, &mut state),
        "flex" => {
            flex_demo(ui, &mut state);
            ui.add_space(24.0);
            flex_examples::show(ui, id);
        }
        "float-button" => float_button_demo(ui, id),
        "grid" => grid_demo(ui),
        "icon" => icon_demo(ui),
        "image" => image_demo(ui, id, &mut state),
        "layout" => layout_demo(ui),
        "list" => list_demo(ui, id, &mut state),
        "listy" => listy_demo(ui, id),
        "masonry" => masonry_demo(ui),
        "message" => feedback_demo(ui, id, &mut state, false),
        "modal" => dialog_demo(ui, id, &mut state, false),
        "notification" => feedback_demo(ui, id, &mut state, true),
        "popconfirm" => popconfirm_demo(ui, &mut state),
        "popover" => popover_demo(ui),
        "progress" => progress_demo(ui, &mut state),
        "qr-code" => qr_code_demo(ui, id, &mut state),
        "result" => result_demo(ui, &mut state),
        "skeleton" => skeleton_demo(ui, &mut state),
        "space" => space_demo(ui),
        "spin" => spin_demo(ui, &mut state),
        "splitter" => {
            splitter_demo(ui, &mut state);
            ui.add_space(24.0);
            splitter_examples::show(ui, id);
        }
        "statistic" => statistic_demo(ui, id, &mut state),
        "tag" => tag_demo(ui, &mut state),
        "timeline" => timeline_demo(ui, &mut state),
        "tooltip" => tooltip_demo(ui),
        "tour" => tour_demo(ui, id, &mut state),
        "typography" => typography_demo(ui),
        "watermark" => watermark_demo(ui, id, &mut state),
        _ => return false,
    }
    ui.data_mut(|data| data.insert_temp(id, state));
    true
}

/// Let the gallery switch from its overview to individual official feedback examples.
fn feedback_examples(ui: &mut Ui, slug: &str, id: Id) -> bool {
    let names: &[&str] = match slug {
        "progress" => &[
            "Overview",
            "line",
            "line-mini",
            "circle",
            "circle-mini",
            "steps",
            "size",
            "style-class",
        ],
        "result" => &[
            "Overview",
            "info",
            "warning",
            "error",
            "success",
            "customIcon",
            "style-class",
        ],
        "skeleton" => &["Overview", "basic", "complex", "list", "style-class"],
        "spin" => &["Overview", "basic", "custom-indicator", "style-class"],
        _ => return false,
    };
    let key = id.with("official feedback example");
    let mut selected = ui.data(|data| data.get_temp::<usize>(key)).unwrap_or(0);
    egui_antd::segmented(ui, names, &mut selected);
    ui.data_mut(|data| data.insert_temp(key, selected));
    if selected == 0 {
        return false;
    }
    ui.push_id(selected, |ui| {
        let example = names[selected];
        match slug {
            "progress" => {
                progress_extras::show(ui, example);
            }
            "result" => {
                result_extras::show(ui, example);
            }
            "spin" => {
                loading_extras::spin(ui, example);
            }
            _ => {
                let loaded_key = key.with("list loading");
                let mut loaded = ui
                    .data(|data| data.get_temp::<bool>(loaded_key))
                    .unwrap_or(false);
                loading_extras::skeleton(ui, example, &mut loaded);
                ui.data_mut(|data| data.insert_temp(loaded_key, loaded));
            }
        }
    });
    true
}

/// Show an action that remains in place while a list is scrolled. Example: click "Pinned action".
fn affix_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use super::pickers::nav_interaction_examples;
    let example = nav_interaction_examples::choose(
        ui,
        &["Affix", "On change", "Scroll target", "Dynamic offsets"],
    );
    if example == 3 {
        nav_interaction_examples::affix_basic(ui);
        return;
    }
    if example != 0 {
        let (affixed, changes) = nav_interaction_examples::affix_sample(ui, example == 2);
        if example == 1 && changes > 0 {
            typography(
                ui,
                TextKind::Body,
                if affixed { "Affixed" } else { "In flow" },
            );
        }
        return;
    }
    let clicked = affix(ui.ctx(), id.with("view"), Align2::RIGHT_BOTTOM, |ui| {
        ui.add(Button::primary("Pinned action")).clicked()
    })
    .inner;
    state.count += usize::from(clicked);
    typography(
        ui,
        TextKind::Body,
        format!("Pinned activations: {}", state.count),
    );
    let scroll_size = vec2(ui.available_width().min(300.0), 170.0);
    let target = egui::Rect::from_min_size(ui.cursor().min, scroll_size);
    ui.spacing_mut().scroll.fade.strength = 0.0;
    egui::ScrollArea::vertical()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .id_salt(id.with("scroll"))
        .max_height(scroll_size.y)
        .show(ui, |ui| {
            ui.set_min_width(scroll_size.x);
            for row in 1..=18 {
                if row == 4 {
                    egui_antd::affix_in_scroll(
                        ui,
                        id.with("within scroll"),
                        vec2(154.0, 32.0),
                        egui_antd::AffixOptions {
                            target: Some(target),
                            offset_top: Some(8.0),
                            ..Default::default()
                        },
                        |ui| ui.add(Button::primary("Scroll with me")),
                    );
                }
                typography(ui, TextKind::Body, format!("Project record {row:02}"));
            }
        });
}

/// Show the feedback palettes and a dismissible warning. Example: click "Dismiss alert".
fn alert_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{AlertVariant, IconStyle, OfficialIcon};
    alert(
        ui,
        Status::Success,
        "Published",
        "This project is visible to its team.",
        false,
    );
    alert(
        ui,
        Status::Info,
        "Scheduled",
        "The next sync runs at 14:00.",
        false,
    );
    let mut warning_open = !state.dismissed;
    let warning = alert_controlled(
        ui,
        id.with("warning"),
        &mut warning_open,
        "Storage almost full",
        Some("10% of the current quota remains."),
        AlertOptions {
            status: Status::Warning,
            show_icon: true,
            dismiss_label: Some("Dismiss alert"),
            ..Default::default()
        },
        |_| (),
    );
    state.dismissed = !warning_open;
    if warning.after_close {
        state.count += 1;
    }
    if state.dismissed && state.count > 0 {
        typography(ui, TextKind::Body, "Warning dismissed");
        if ui
            .add(Button::new("Show warning again").size(Size::Small))
            .clicked()
        {
            state.dismissed = false;
            state.count = 0;
        }
    }
    if alert_with(
        ui,
        "Sync failed",
        Some("The document could not be synchronized."),
        AlertOptions {
            status: Status::Error,
            show_icon: true,
            ..Default::default()
        },
        |ui| {
            ui.add(Button::new("Retry sync").size(Size::Small))
                .clicked()
        },
    )
    .inner
    {
        state.alternate = true;
    }
    if state.alternate {
        alert_with(
            ui,
            "Retry requested",
            None,
            AlertOptions {
                status: Status::Info,
                banner: true,
                show_icon: true,
                ..Default::default()
            },
            |_| (),
        );
    }
    alert_loop_banner(
        ui,
        id.with("maintenance loop"),
        "Scheduled maintenance starts at 18:00. Your workspace stays available.",
        AlertLoopOptions::default(),
    );
    alert_with(
        ui,
        "Info Text",
        None,
        AlertOptions {
            variant: AlertVariant::Filled,
            show_icon: true,
            icon: OfficialIcon::find("info-circle", IconStyle::Outlined),
            dismiss_label: Some("Pinned alert"),
            dismiss_disabled: true,
            ..Default::default()
        },
        |_| (),
    );
}

/// Present three avatar diameters. Example: initials AL at 40 points.
fn avatar_demo(ui: &mut Ui) {
    use egui_antd::{
        AvatarGroupOptions, AvatarItem, AvatarOptions, AvatarShape, AvatarSize, avatar_group,
        avatar_with,
    };

    ui.horizontal(|ui| {
        avatar(ui, "AL", 24.0);
        avatar(ui, "MS", 32.0);
        avatar(ui, "JV", 40.0);
    });
    let id = ui.scope_id().with("avatar-examples");
    let texture = ui
        .data(|data| data.get_temp::<TextureHandle>(id.with("picture")))
        .unwrap_or_else(|| {
            let texture = ui.ctx().load_texture(
                "avatar-landscape",
                landscape(),
                egui::TextureOptions::LINEAR,
            );
            ui.data_mut(|data| data.insert_temp(id.with("picture"), texture.clone()));
            texture
        });
    ui.horizontal(|ui| {
        avatar_with(
            ui,
            AvatarItem {
                label: "Mountain lake photo",
                image: Some(texture.id()),
                ..Default::default()
            },
            AvatarOptions {
                shape: AvatarShape::Square,
                ..Default::default()
            },
        );
        avatar_with(
            ui,
            AvatarItem {
                label: "ABC",
                image: Some(egui::TextureId::User(404)),
                ..Default::default()
            },
            AvatarOptions::default(),
        );
    });
    typography(ui, TextKind::Body, "Project team");
    let members = [
        AvatarItem {
            label: "K",
            background: Some(Color32::from_rgb(245, 106, 0)),
            ..Default::default()
        },
        AvatarItem {
            label: "A",
            background: Some(Color32::from_rgb(135, 208, 104)),
            ..Default::default()
        },
        AvatarItem {
            label: "L",
            background: Some(Color32::from_rgb(22, 119, 255)),
            ..Default::default()
        },
        AvatarItem {
            label: "M",
            background: Some(Color32::from_rgb(114, 46, 209)),
            ..Default::default()
        },
    ];
    avatar_group(
        ui,
        id.with("team"),
        &members,
        AvatarGroupOptions {
            avatar: AvatarOptions {
                size: AvatarSize::Responsive(&[(0.0, 24.0), (576.0, 32.0), (768.0, 40.0)]),
                ..Default::default()
            },
            max: Some(2),
            responsive_max: &[(0.0, 1), (768.0, 3)],
            overflow_background: Some(Color32::from_rgb(253, 227, 207)),
            overflow_color: Some(Color32::from_rgb(245, 106, 0)),
            popover: PopupOptions {
                trigger: PopupTrigger::Click,
                ..Default::default()
            },
        },
    );
}

/// Update the count displayed beside the inbox. Example: click "Add unread" to reach 9.
fn badge_demo(ui: &mut Ui, state: &mut DemoState) {
    let anchor = ui.add(Button::new("Workspace activity"));
    badge_on(
        ui,
        &anchor,
        BadgeContent::Count(if state.dismissed { 0 } else { 28 + state.count }),
        BadgeOptions::default(),
    );
    badge(ui, "Inbox", state.count + 8);
    badge(ui, "All activity", 146);
    badge_with(
        ui,
        "Errors",
        BadgeContent::Count(0),
        BadgeOptions {
            show_zero: true,
            size: Size::Small,
            ..Default::default()
        },
    );
    badge_with(
        ui,
        "Queued",
        BadgeContent::Count(19),
        BadgeOptions {
            overflow_count: 10,
            ..Default::default()
        },
    );
    badge_with(
        ui,
        "Syncing",
        BadgeContent::Status(BadgeStatus::Processing),
        BadgeOptions::default(),
    );
    let label = ui.add(Button::new("Deployments"));
    badge_on(
        ui,
        &label,
        BadgeContent::Text("NEW"),
        BadgeOptions {
            color: Some(Color32::from_rgb(114, 46, 209)),
            ..Default::default()
        },
    );
    egui_antd::badge_ribbon(ui, "New", None, egui_antd::RibbonPlacement::End, |ui| {
        egui_antd::card_with(
            ui,
            "Project updates",
            egui_antd::CardOptions {
                width: Some(250.0),
                ..Default::default()
            },
            |ui| typography(ui, TextKind::Body, "The latest revision is ready"),
        );
    });
    ui.horizontal_wrapped(|ui| {
        if ui.add(Button::new("Add unread")).clicked() {
            state.count += 1;
        }
        if ui.add(Button::new("Remove unread")).clicked() {
            state.count = state.count.saturating_sub(1);
        }
        let label = if state.dismissed {
            "Show activity count"
        } else {
            "Hide activity count"
        };
        if ui.add(Button::new(label)).clicked() {
            state.dismissed = !state.dismissed;
        }
    });
    ui.horizontal_wrapped(|ui| {
        for (label, preset) in PRESET_COLORS {
            badge_with(
                ui,
                label,
                BadgeContent::Dot,
                BadgeOptions {
                    preset: Some(preset),
                    ..Default::default()
                },
            );
        }
    });
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        let anchor = ui.add(Button::new("Scheduled deployment"));
        egui_antd::badge_node_on(
            ui,
            &anchor,
            "Scheduled",
            vec2(16.0, 16.0),
            BadgeOptions {
                offset: vec2(-6.0, 3.0),
                title: Some("Deploys at 09:30"),
                ..Default::default()
            },
            |painter, rect| {
                let color = Color32::from_rgb(245, 34, 45);
                let center = rect.center();
                painter.circle_filled(center, 8.0, Color32::WHITE);
                painter.circle_stroke(center, 7.0, Stroke::new(1.5, color));
                painter.line_segment([center - vec2(0.0, 4.0), center], Stroke::new(1.5, color));
                painter.line_segment([center, center + vec2(3.5, 0.0)], Stroke::new(1.5, color));
            },
        );
    });
}

/// Named colors shown on the Ant Tag and Badge example pages.
const PRESET_COLORS: [(&str, egui_antd::PresetColor); 13] = {
    use egui_antd::PresetColor::*;
    [
        ("blue", Blue),
        ("purple", Purple),
        ("cyan", Cyan),
        ("green", Green),
        ("magenta", Magenta),
        ("pink", Pink),
        ("red", Red),
        ("orange", Orange),
        ("yellow", Yellow),
        ("volcano", Volcano),
        ("geekblue", Geekblue),
        ("lime", Lime),
        ("gold", Gold),
    ]
};

/// Show the official Empty illustration with a Create action and the simple tray.
fn empty_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{EmptyIllustration, empty_with};

    if empty_with(
        ui,
        Some("No projects match your filters"),
        EmptyIllustration::Default,
        |_, _| {},
        Some(|ui: &mut Ui| ui.add(Button::primary("Create project")).clicked()),
    )
    .unwrap_or(false)
    {
        state.open = true;
    }
    if state.open {
        typography(ui, TextKind::Body, "Project created");
    }
    ui.add_space(24.0);
    empty(ui, "No projects");
}

/// Show the moving border on a card. Example: click "Toggle animation".
fn border_beam_demo(ui: &mut Ui, state: &mut DemoState) {
    use std::time::Duration;

    use egui_antd::{
        BorderBeamColor, BorderBeamItem, BorderBeamOptions, BorderBeamStop, border_beam_with,
        segmented,
    };

    border_beam(ui, state.alternate, |ui| {
        ui.set_min_width(230.0);
        ui.set_min_height(64.0);
        typography(ui, TextKind::Strong, "Quarterly report");
        typography(ui, TextKind::Body, "Last updated this morning");
    });
    if ui.add(Button::new("Toggle animation")).clicked() {
        state.alternate = !state.alternate;
    }
    typography(
        ui,
        TextKind::Body,
        if state.alternate {
            "Animation running"
        } else {
            "Animation paused"
        },
    );
    segmented(ui, &["One beam", "Three beams"], &mut state.count);
    border_beam_with(
        ui,
        ui.scope_id().with("multiple beams"),
        BorderBeamOptions {
            count: if state.count == 0 { 1 } else { 3 },
            animated: state.alternate,
            ..Default::default()
        },
        |ui| {
            ui.set_min_size(vec2(320.0, 56.0));
            typography(ui, TextKind::Strong, "Multiple beams");
            typography(ui, TextKind::Body, "Evenly spaced around the border");
        },
    );
    let ocean = [
        BorderBeamStop {
            percent: 0.0,
            color: Color32::from_rgb(22, 119, 255),
        },
        BorderBeamStop {
            percent: 52.0,
            color: Color32::from_rgb(54, 207, 201),
        },
        BorderBeamStop {
            percent: 100.0,
            color: Color32::from_rgb(149, 222, 100),
        },
    ];
    let items = [
        BorderBeamItem {
            color: Some(BorderBeamColor::Gradient(&ocean)),
            size: Some(72.0),
            ..Default::default()
        },
        BorderBeamItem {
            color: Some(BorderBeamColor::Solid(Color32::from_rgb(250, 84, 28))),
            line_width: Some(4.0),
            outset: Some(5.0),
            size: Some(96.0),
        },
    ];
    border_beam_with(
        ui,
        ui.scope_id().with("configured beams"),
        BorderBeamOptions {
            beam: BorderBeamItem {
                line_width: Some(3.0),
                ..Default::default()
            },
            items: Some(&items),
            duration: Duration::from_secs(3),
            animated: state.alternate,
            corners: Some(egui::CornerRadius {
                nw: 16,
                ne: 16,
                sw: 0,
                se: 0,
            }),
            ..Default::default()
        },
        |ui| {
            ui.set_min_size(vec2(320.0, 56.0));
            typography(ui, TextKind::Strong, "Configured beams");
            typography(
                ui,
                TextKind::Body,
                "Gradient, line width, length and outset",
            );
        },
    );
    border_beam_with(
        ui,
        ui.scope_id().with("hover beam"),
        BorderBeamOptions {
            show_on_hover: true,
            ..Default::default()
        },
        |ui| {
            ui.set_min_width(334.0);
            typography(ui, TextKind::Strong, "Hover over the card");
            typography(ui, TextKind::Body, "The border beam appears on hover.");
        },
    );
}

/// Draw two card densities and a covered example with actions and controlled loading.
fn card_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{
        CardAction, CardActivation, CardCover, CardOptions, CardPresentation, IconStyle,
        OfficialIcon, card_presented,
    };

    let tabs_id = id.with("tabs-example");
    if ui
        .data(|data| data.get_temp::<bool>(tabs_id))
        .unwrap_or_default()
    {
        if ui.add(Button::new("Show card overview")).clicked() {
            ui.data_mut(|data| data.insert_temp(tabs_id, false));
        }
        card_tabs_demo(ui, tabs_id);
        return;
    }
    if state.open {
        if ui.add(Button::new("Show card overview")).clicked() {
            state.open = false;
        }
        card_meta_grid_demo(ui, id);
        return;
    }

    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(16.0, 16.0);
        for (small, title) in [(false, "Default size card"), (true, "Small size card")] {
            egui_antd::card_with(
                ui,
                title,
                egui_antd::CardOptions {
                    small,
                    width: Some(300.0),
                    hoverable: true,
                    ..Default::default()
                },
                |ui| {
                    for line in ["First line", "Second line", "Third line"] {
                        typography(ui, TextKind::Body, line);
                    }
                },
            );
        }
    });
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(Button::new(if state.alternate {
                "Show card content"
            } else {
                "Show card loading"
            }))
            .clicked()
        {
            state.alternate = !state.alternate;
        }
        if ui.add(Button::new("Show Meta and Grid")).clicked() {
            state.open = true;
        }
        if ui.add(Button::new("Show Card Tabs")).clicked() {
            ui.data_mut(|data| data.insert_temp(tabs_id, true));
            ui.ctx().request_repaint();
        }
    });
    let texture = ui
        .data(|data| data.get_temp::<TextureHandle>(id.with("cover")))
        .unwrap_or_else(|| {
            let cover =
                ui.ctx()
                    .load_texture("card cover", landscape(), egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id.with("cover"), cover.clone()));
            cover
        });
    let extra = CardAction {
        label: "More",
        icon: None,
        enabled: true,
    };
    let edit = CardAction {
        label: "Edit project",
        icon: OfficialIcon::find("edit", IconStyle::Outlined),
        enabled: true,
    };
    let settings = CardAction {
        label: "Project settings",
        icon: OfficialIcon::find("setting", IconStyle::Outlined),
        enabled: true,
    };
    let result = card_presented(
        ui,
        "North Studio",
        CardOptions {
            width: Some(300.0),
            ..Default::default()
        },
        CardPresentation {
            extra: Some(extra),
            cover: Some(CardCover {
                texture: texture.id(),
                label: "Lake at dawn",
                height: 120.0,
            }),
            actions: &[edit, settings],
            loading: state.alternate,
            ..Default::default()
        },
        |ui| typography(ui, TextKind::Body, "Workspace description"),
    );
    if let Some(action) = result.activation {
        state.count = match action {
            CardActivation::Extra => 1,
            CardActivation::Action(index) => 2 + index,
        };
    }
    if let Some(status) =
        ["", "More selected", "Edit selected", "Settings selected"].get(state.count)
        && !status.is_empty()
    {
        typography(ui, TextKind::Body, status);
    }
}

/// Display keyed Card panels. Example: App switches to Project while More stays in the tab bar.
fn card_tabs_demo(ui: &mut Ui, id: Id) {
    use egui_antd::{CardTabs, TabBarExtras, TabBarSlot, TabEvent, TabItem, card_with_tabs};

    let primary = [TabItem::new("tab1", "Tab 1"), TabItem::new("tab2", "Tab 2")];
    let secondary = [
        TabItem::new("article", "Article"),
        TabItem::new("app", "App"),
        TabItem::new("project", "Project"),
    ];
    let mut active = ui
        .data(|data| data.get_temp::<[&'static str; 2]>(id))
        .unwrap_or(["tab1", "app"]);
    for (index, (title, items)) in [("Card title", &primary[..]), ("", &secondary[..])]
        .into_iter()
        .enumerate()
    {
        let more_id = id.with("more");
        let mut more = |ui: &mut Ui| {
            if ui
                .add(Button::new("More").variant(egui_antd::ButtonVariant::Link))
                .clicked()
            {
                ui.data_mut(|data| data.insert_temp(more_id, true));
            }
        };
        let tabs = CardTabs {
            id: id.with(index),
            items,
            active_key: Some(active[index]),
            size: (index == 1).then_some(Size::Middle),
            extras: TabBarExtras {
                trailing: (index == 1).then_some(TabBarSlot {
                    size: vec2(60.0, 32.0),
                    content: &mut more,
                }),
                ..Default::default()
            },
        };
        let (_, event) = card_with_tabs(
            ui,
            title,
            Default::default(),
            Default::default(),
            tabs,
            |ui, key| {
                let text = match key {
                    "tab1" => "First tab content",
                    "tab2" => "Second tab content",
                    "article" => "Article content",
                    "app" => "Application content",
                    _ => "Project content",
                };
                typography(ui, TextKind::Body, text);
            },
        );
        if let Some(TabEvent::Select(key)) = event {
            active[index] = key;
            ui.ctx().request_repaint();
        }
    }
    ui.data_mut(|data| data.insert_temp(id, active));
    if ui
        .data(|data| data.get_temp::<bool>(id.with("more")))
        .unwrap_or_default()
    {
        typography(ui, TextKind::Body, "More selected");
    }
}

/// Demonstrate Card.Meta with a cover and Card.Grid with four columns and one flat cell.
fn card_meta_grid_demo(ui: &mut Ui, id: Id) {
    use egui_antd::{
        AvatarItem, CardCover, CardGridCell, CardOptions, CardPresentation, card_grid, card_meta,
        card_presented,
    };

    let texture = ui
        .data(|data| data.get_temp::<TextureHandle>(id.with("cover")))
        .unwrap_or_else(|| {
            let cover =
                ui.ctx()
                    .load_texture("card cover", landscape(), egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id.with("cover"), cover.clone()));
            cover
        });
    card_presented(
        ui,
        "",
        CardOptions {
            width: Some(300.0),
            ..Default::default()
        },
        CardPresentation {
            cover: Some(CardCover {
                texture: texture.id(),
                label: "Lake at dawn",
                height: 120.0,
            }),
            ..Default::default()
        },
        |ui| {
            card_meta(
                ui,
                "Card title",
                "This is the description",
                Some(AvatarItem {
                    label: "AL",
                    background: Some(Theme::current(ui).primary.normal),
                    ..Default::default()
                }),
            )
        },
    );
    let mut cells = [CardGridCell::default(); 6];
    cells[1].hoverable = false;
    card_grid(
        ui,
        "Card Grid",
        CardOptions::default(),
        4,
        &cells,
        |ui, index| {
            ui.vertical_centered(|ui| {
                typography(ui, TextKind::Body, format!("Content {}", index + 1));
            });
        },
    );
}

/// Present a record as label and value pairs.
fn descriptions_demo(ui: &mut Ui, id: Id) {
    use egui_antd::{DescriptionItem, DescriptionSpan, DescriptionsOptions, descriptions_with};

    descriptions(
        ui,
        id,
        &[
            ("Project", "North Studio"),
            ("Owner", "Ada Lee"),
            ("Status", "In review"),
        ],
    );
    let entries = [
        DescriptionItem::new("Project", "North Studio"),
        DescriptionItem::new("Owner", "Ada Lee"),
        DescriptionItem::new("Region", "East Asia"),
        DescriptionItem {
            span: DescriptionSpan::Responsive(&[(576.0, 2), (992.0, 3)]),
            ..DescriptionItem::new("Visibility", "Workspace only")
        },
        DescriptionItem::new("Review status", "In review"),
        DescriptionItem {
            span: DescriptionSpan::Fill,
            ..DescriptionItem::new("Summary", "Design assets and review notes")
        },
    ];
    ui.add_space(14.0);
    let edit_id = id.with("descriptions-edit");
    let render_extra = |ui: &mut Ui| {
        if ui.add(Button::primary("Edit project details")).clicked() {
            let editing = ui
                .data(|data| data.get_temp::<bool>(edit_id))
                .unwrap_or_default();
            ui.data_mut(|data| data.insert_temp(edit_id, !editing));
        }
    };
    descriptions_with(
        ui,
        id.with("bordered"),
        &entries,
        DescriptionsOptions {
            title: Some("Project details"),
            extra: Some(&render_extra),
            bordered: true,
            size: Size::Middle,
            responsive_columns: &[(0.0, 1), (576.0, 2), (768.0, 3)],
            ..Default::default()
        },
        &mut [],
    );
    if ui
        .data(|data| data.get_temp::<bool>(edit_id))
        .unwrap_or_default()
    {
        typography(ui, TextKind::Body, "Editing project details");
    }
    ui.add_space(14.0);
    descriptions_with(
        ui,
        id.with("vertical"),
        &entries[..3],
        DescriptionsOptions {
            title: Some("Compact summary"),
            bordered: true,
            vertical: true,
            size: Size::Small,
            ..Default::default()
        },
        &mut [],
    );
    ui.add_space(14.0);
    let mut control = |ui: &mut Ui| {
        ui.add(Button::new("Inspect access"));
    };
    egui_antd::descriptions_with(
        ui,
        id.with("custom"),
        &[DescriptionItem::new("Permissions", "")],
        DescriptionsOptions {
            columns: 1,
            bordered: true,
            size: Size::Small,
            ..Default::default()
        },
        &mut [egui_antd::DescriptionNode {
            item: 0,
            label: false,
            size: vec2(120.0, 32.0),
            render: &mut control,
        }],
    );
}

/// Draw text and custom title dividers. Example: click “Run review” to update the title.
fn divider_demo(ui: &mut Ui) {
    typography(ui, TextKind::Body, "Project settings");
    divider(ui, None);
    typography(ui, TextKind::Body, "Workspace visibility");
    divider(ui, Some("Notifications"));
    typography(ui, TextKind::Body, "Weekly updates");
    egui_antd::divider_with(
        ui,
        egui_antd::DividerOptions {
            title: Some("Review"),
            placement: Align::Min,
            variant: egui_antd::DividerVariant::Dashed,
            plain: true,
            size: Size::Small,
            ..Default::default()
        },
    );
    let id = ui.make_persistent_id("divider review action");
    let active = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    let action = egui_antd::divider_with_title(
        ui,
        egui_antd::DividerOptions {
            placement: Align::Max,
            edge_margin: Some(24.0),
            ..Default::default()
        },
        vec2(136.0, 24.0),
        |ui| {
            ui.add(
                Button::new(if active {
                    "Review started"
                } else {
                    "Run review"
                })
                .block(true)
                .size(Size::Small),
            )
        },
    );
    if action.inner.is_some_and(|response| response.clicked()) {
        ui.data_mut(|data| data.insert_temp(id, !active));
        ui.ctx().request_repaint();
    }
    ui.horizontal(|ui| {
        typography(ui, TextKind::Body, "Edit");
        egui_antd::divider_with(
            ui,
            egui_antd::DividerOptions {
                vertical: true,
                ..Default::default()
            },
        );
        typography(ui, TextKind::Body, "Preview");
    });
}

/// Open a central modal or a side drawer. Example: click "Open drawer" and then "Close".
fn dialog_demo(ui: &mut Ui, id: Id, state: &mut DemoState, side: bool) {
    let trigger = if side { "Open drawer" } else { "Open modal" };
    if ui.add(Button::primary(trigger)).clicked() {
        state.open = true;
        state.alternate = false;
    }
    let alternate = if side {
        "Open bottom drawer"
    } else {
        "Open guarded modal"
    };
    if ui.add(Button::new(alternate)).clicked() {
        state.open = true;
        state.alternate = true;
        state.drawer_size = 220.0;
    }
    if state.dismissed {
        typography(
            ui,
            TextKind::Body,
            if side {
                "Drawer closed"
            } else {
                "Modal closed"
            },
        );
    }
    let was_open = state.open;
    if side && state.alternate {
        egui_antd::drawer_resizable(
            ui.ctx(),
            id.with("bottom"),
            &mut state.open,
            "Bottom inspector",
            DrawerPlacement::Bottom,
            &mut state.drawer_size,
            DialogOptions::default(),
            egui_antd::DrawerResizeOptions {
                min_size: 150.0,
                max_size: 450.0,
            },
            |ui| {
                typography(ui, TextKind::Body, "Project details docked at the bottom.");
            },
        );
    } else if !side && state.alternate {
        if let Some(result) = modal_with(
            ui.ctx(),
            id.with("guarded"),
            &mut state.open,
            "Review protected changes",
            DialogOptions {
                keyboard: false,
                mask_closable: false,
                close_label: None,
                footer: Some(DialogFooter {
                    ok_label: "Apply change",
                    cancel_label: Some("Cancel change"),
                    confirm_loading: false,
                }),
                ..Default::default()
            },
            |ui| {
                typography(
                    ui,
                    TextKind::Body,
                    "Confirm the visibility change for North Studio.",
                );
            },
            None,
        ) && result.action == Some(DialogAction::Confirm)
        {
            state.count += 1;
        }
        if state.count > 0 {
            typography(ui, TextKind::Body, "Change applied");
        }
    } else if side {
        drawer(
            ui.ctx(),
            id.with("drawer"),
            &mut state.open,
            "Project details",
            |ui| {
                typography(ui, TextKind::Body, "Owner: Ada Lee");
                typography(ui, TextKind::Body, "Visibility: team only");
            },
        );
    } else {
        modal(
            ui.ctx(),
            id.with("modal"),
            &mut state.open,
            "Review changes",
            |ui| {
                typography(ui, TextKind::Body, "The new project name is North Studio.");
            },
        );
    }
    state.dismissed = was_open && !state.open || state.dismissed;
    if !side {
        modal_context::show(ui, id.with("official scoped dialogs"));
    }
}

/// Switch between row and column layouts. Example: click "Change direction".
fn flex_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{FlexItem, FlexItemsOptions, FlexOptions, GridJustify, flex_items};

    if ui.add(Button::new("Change direction")).clicked() {
        state.alternate = !state.alternate;
    }
    typography(
        ui,
        TextKind::Body,
        if state.alternate {
            "Column layout"
        } else {
            "Row layout"
        },
    );
    let items = [FlexItem::fixed(vec2(100.0, 32.0)); 4];
    flex_items(
        ui,
        FlexItemsOptions {
            height: state.alternate.then_some(80.0),
            justify: if state.alternate {
                GridJustify::Start
            } else {
                GridJustify::SpaceBetween
            },
            flex: FlexOptions {
                vertical: state.alternate,
                wrap: state.alternate,
                align: Align::Center,
                gap: vec2(12.0, 8.0),
                ..Default::default()
            },
            ..Default::default()
        },
        &items,
        |ui, index| {
            ui.add(Button::new(format!("Action {}", index + 1)).block(true));
        },
    );
}

/// Select an official FloatButton example. Example: left and right menu placements.
fn float_button_demo(ui: &mut Ui, id: Id) {
    let state_id = id.with("official examples");
    let mut examples = ui
        .data(|data| data.get_temp::<float_examples::FloatExamples>(state_id))
        .unwrap_or_default();
    for (label, example) in [
        ("Basic", "basic"),
        ("Type", "type"),
        ("Shape", "shape"),
        ("Content", "content"),
        ("Tooltip", "tooltip"),
        ("Group", "group"),
        ("Menu", "group-menu"),
        ("Controlled", "controlled"),
        ("Placement", "placement"),
        ("Draggable", "draggable"),
        ("Back to top", "back-top"),
        ("Progress ring", "progress-ring"),
        ("Badge", "badge"),
        ("Styles", "style-class"),
    ] {
        if ui.add(Button::new(label).size(Size::Small)).clicked() {
            examples.example = example;
        }
    }
    let selected = examples.example;
    typography(
        ui,
        TextKind::Body,
        format!("Quick activations: {}", examples.activations),
    );
    ui.push_id(selected, |ui| examples.show(ui, selected));
    ui.data_mut(|data| data.insert_temp(state_id, examples));
}

/// Draw a three-column row of equal-width blocks.
fn grid_demo(ui: &mut Ui) {
    grid(ui, 3, |columns| {
        for (index, ui) in columns.iter_mut().enumerate() {
            let width = ui.available_width();
            let fill = if index == 1 {
                Theme::LIGHT.primary.background_hover
            } else {
                Theme::LIGHT.primary.background
            };
            tile(ui, "8 / 24", width, 60.0, fill);
        }
    });
    ui.add_space(12.0);
    let compact = egui_antd::GridBreakpoint::at_width(ui.ctx().content_rect().width())
        == egui_antd::GridBreakpoint::Xs;
    egui_antd::grid_row(
        ui,
        &[
            egui_antd::GridColumn {
                span: if compact { 24 } else { 12 },
                ..Default::default()
            },
            egui_antd::GridColumn {
                span: if compact { 24 } else { 8 },
                offset: if compact { 0 } else { 4 },
                ..Default::default()
            },
        ],
        egui_antd::GridRowOptions {
            gutter: vec2(16.0, 12.0),
            row_height: 48.0,
            ..Default::default()
        },
        |index, ui| {
            tile(
                ui,
                ["Main", "Details"][index],
                ui.available_width(),
                48.0,
                Theme::current(ui).primary.background,
            )
        },
    );
}

/// Place labels beside the built-in outline glyphs.
fn icon_demo(ui: &mut Ui) {
    ui.horizontal_wrapped(|ui| {
        for (glyph, name) in [
            (Icon::Plus, "Add"),
            (Icon::Close, "Close"),
            (Icon::Check, "Check"),
            (Icon::Search, "Search"),
            (Icon::Info, "Info"),
            (Icon::Warning, "Warning"),
        ] {
            Frame::new()
                .fill(Theme::LIGHT.surface)
                .stroke(Stroke::new(1.0, Theme::LIGHT.border))
                .corner_radius(6)
                .inner_margin(4)
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        ui.set_width(58.0);
                        icon(ui, glyph, 23.0, Theme::LIGHT.primary.normal);
                        typography(ui, TextKind::Body, name);
                    });
                });
        }
    });
}

/// Open a texture in its larger preview. Example: click "Open landscape preview".
fn image_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{
        ImageContent, ImageGroupOptions, ImageOptions, ImagePreviewItem, ImagePreviewPresentation,
        ImageSource, ImageToolbarAction, ImageToolbarInfo, ImageTransformEvent, ImageViewerOptions,
        image_content, image_preview_group_with, image_with, take_image_transform_events,
    };
    let texture = ui
        .data(|data| data.get_temp::<TextureHandle>(id.with("image")))
        .unwrap_or_else(|| {
            let texture =
                ui.ctx()
                    .load_texture("landscape-demo", landscape(), egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id.with("image"), texture.clone()));
            texture
        });
    image(
        ui,
        id.with("preview"),
        texture.id(),
        vec2(220.0, 132.0),
        "Open landscape preview",
        &mut state.open,
    );
    typography(ui, TextKind::Body, "Mountain lake");
    typography(ui, TextKind::Strong, "Preview group");
    let alternate = ui
        .data(|data| data.get_temp::<TextureHandle>(id.with("image-alternate")))
        .unwrap_or_else(|| {
            let mut picture = landscape();
            for pixel in picture.pixels_mut() {
                let [r, g, b, _] = pixel.to_array();
                *pixel = Color32::from_rgb(b, (f32::from(g) * 0.65).round() as u8, r);
            }
            let loaded =
                ui.ctx()
                    .load_texture("landscape-dusk", picture, egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id.with("image-alternate"), loaded.clone()));
            loaded
        });
    let mut current = ui
        .data(|data| data.get_temp::<Option<usize>>(id.with("image-index")))
        .flatten();
    ui.horizontal(|ui| {
        if ui
            .add(Button::new("Toggle group preview").size(Size::Small))
            .clicked()
        {
            state.count ^= 1;
        }
        if ui
            .add(Button::new("Custom toolbar and blur").size(Size::Small))
            .clicked()
        {
            state.count ^= 2;
        }
    });
    let custom = state.count & 2 != 0;
    let mut toolbar = |ui: &mut Ui, info: ImageToolbarInfo<'_>| {
        ui.horizontal(|ui| {
            let mut selected = None;
            for (label, action) in [
                ("Dusk", ImageToolbarAction::Show(1)),
                ("Turn right", ImageToolbarAction::RotateRight),
                ("Enlarge", ImageToolbarAction::ZoomIn),
                ("Reset view", ImageToolbarAction::Reset),
                ("Close viewer", ImageToolbarAction::Close),
            ] {
                let enabled = match action {
                    ImageToolbarAction::Show(index) => index < info.total && index != info.current,
                    ImageToolbarAction::ZoomIn => info.transform.scale < info.max_scale,
                    _ => true,
                };
                if ui.add_enabled(enabled, Button::new(label)).clicked() {
                    selected = Some(action);
                }
            }
            selected
        })
        .inner
    };
    image_preview_group_with(
        ui,
        id.with("preview-group"),
        &[
            egui_antd::ImagePreviewItem {
                texture: texture.id(),
                size: vec2(160.0, 96.0),
                label: "View the lake at dawn",
            },
            egui_antd::ImagePreviewItem {
                texture: alternate.id(),
                size: vec2(160.0, 96.0),
                label: "View the lake at dusk",
            },
        ],
        &mut current,
        ImageGroupOptions {
            preview: state.count & 1 == 0,
            ..Default::default()
        },
        ImagePreviewPresentation {
            blur_mask: custom,
            toolbar: custom.then_some(&mut toolbar),
            ..Default::default()
        },
    );
    ui.data_mut(|data| data.insert_temp(id.with("image-index"), current));
    if ui
        .add(Button::new("Finish image").size(Size::Small))
        .clicked()
    {
        state.dismissed = !state.dismissed;
    }
    ui.horizontal(|ui| {
        let mut open = state.alternate;
        image_with(
            ui,
            id.with("guarded preview"),
            ImagePreviewItem {
                texture: texture.id(),
                size: vec2(146.0, 88.0),
                label: "Open guarded preview",
            },
            &mut open,
            ImageOptions {
                preview_texture: Some(alternate.id()),
                viewer: ImageViewerOptions {
                    mask_closable: false,
                    wheel: false,
                    movable: false,
                    max_scale: 1.25,
                    scale_step: 0.25,
                    ..Default::default()
                },
                ..Default::default()
            },
            ImagePreviewPresentation::default(),
        );
        state.alternate = open;
        let passive = ImageOptions {
            preview: false,
            ..Default::default()
        };
        let mut passive_preview = false;
        image_content(
            ui,
            id.with("pending image"),
            ImageContent {
                source: if state.dismissed {
                    ImageSource::Loaded(texture.id())
                } else {
                    ImageSource::Loading(Some(0.6))
                },
                fallback: None,
                placeholder: None,
                size: vec2(146.0, 88.0),
                label: "Workspace image",
            },
            &mut passive_preview,
            passive,
            ImagePreviewPresentation::default(),
        );
        image_content(
            ui,
            id.with("fallback image"),
            ImageContent {
                source: ImageSource::Failed,
                fallback: Some(alternate.id()),
                placeholder: None,
                size: vec2(146.0, 88.0),
                label: "Fallback landscape",
            },
            &mut passive_preview,
            passive,
            ImagePreviewPresentation::default(),
        );
    });
    image_cover_demo(ui, id, texture.id());
    let last_event = id.with("last image transform");
    if let Some(event) = ["preview", "preview-group", "guarded preview"]
        .into_iter()
        .flat_map(|name| take_image_transform_events(ui.ctx(), id.with(name)))
        .last()
    {
        ui.data_mut(|data| data.insert_temp(last_event, event));
    }
    if let Some(event) = ui.data(|data| data.get_temp::<ImageTransformEvent>(last_event)) {
        typography(
            ui,
            TextKind::Body,
            format!(
                "{:?}: {:.2}×, {}°",
                event.action, event.transform.scale, event.transform.rotation,
            ),
        );
    }
}

/// Compare full, top and bottom covers, plus a thumbnail with preview disabled.
fn image_cover_demo(ui: &mut Ui, id: Id, texture: egui::TextureId) {
    use egui_antd::{
        IconColors, IconStyle, ImageCover, ImageCoverPlacement, ImageOptions, ImagePreviewItem,
        ImagePreviewPresentation, OfficialIcon, ThemeMetrics, image_with,
    };

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (placement, text, alt, enabled) in [
            (
                ImageCoverPlacement::Center,
                "Center",
                "Center cover sample",
                true,
            ),
            (ImageCoverPlacement::Top, "Top", "Top cover sample", true),
            (
                ImageCoverPlacement::Bottom,
                "Bottom",
                "Bottom cover sample",
                true,
            ),
            (
                ImageCoverPlacement::Bottom,
                "Disabled",
                "Disabled cover sample",
                false,
            ),
        ] {
            let image_id = id.with(alt);
            let mut open = ui
                .data(|data| data.get_temp::<bool>(image_id))
                .unwrap_or(false);
            let content = |ui: &mut Ui, bounds: egui::Rect| {
                let font = ThemeMetrics::current(ui).font(Size::Middle);
                let painter = ui.painter();
                let galley = painter.layout_no_wrap(text.to_owned(), font, Color32::WHITE);
                let left = bounds.center().x - (14.0 + 8.0 + galley.size().x) * 0.5;
                if let Some(icon) = OfficialIcon::find("zoom-in", IconStyle::Outlined) {
                    icon.paint(
                        ui,
                        egui::Rect::from_center_size(
                            egui::pos2(left + 7.0, bounds.center().y),
                            vec2(14.0, 14.0),
                        ),
                        IconColors {
                            primary: Color32::WHITE,
                            secondary: Color32::WHITE,
                        },
                    );
                }
                painter.galley(
                    egui::pos2(left + 22.0, bounds.center().y - galley.size().y * 0.5),
                    galley,
                    Color32::WHITE,
                );
            };
            image_with(
                ui,
                image_id,
                ImagePreviewItem {
                    texture,
                    size: vec2(96.0, 64.0),
                    label: alt,
                },
                &mut open,
                ImageOptions {
                    preview: enabled,
                    ..Default::default()
                },
                ImagePreviewPresentation {
                    cover: ImageCover {
                        placement,
                        height: 17.0,
                        render: Some(&content),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            ui.data_mut(|data| data.insert_temp(image_id, open));
        }
    });
}

/// Draw a deterministic illustrated texture for the image preview. Example: a 500 × 300 landscape.
pub(super) fn landscape() -> ColorImage {
    ColorImage::from_rgb(
        [500, 300],
        &(0_i32..300)
            .flat_map(|y| {
                (0..500).flat_map(move |x| {
                    let sky = [168 + ((180 - y).max(0) / 10) as u8, 208, 235];
                    let ridge =
                        133.0 - 62.0 * (1.0_f32 - (x as f32 - 240.0).abs() / 170.0).max(0.0);
                    let foreground =
                        163.0 - 70.0 * (1.0_f32 - (x as f32 - 102.0).abs() / 152.0).max(0.0);
                    if y > 183 {
                        let ripple = ((13 * x + 7 * y) % 32 == 0) as u8 * 10;
                        [71 + ripple, 135 + ripple, 154 + ripple]
                    } else if y as f32 > foreground {
                        [51, 91, 91]
                    } else if y as f32 > ridge {
                        if y < 96 {
                            [235, 244, 248]
                        } else {
                            [92, 123, 145]
                        }
                    } else {
                        sky
                    }
                })
            })
            .collect::<Vec<_>>(),
    )
}

/// Draw page regions and Sider triggers. Example: activate “Hide panel” to collapse the second Sider.
fn layout_demo(ui: &mut Ui) {
    layout(
        ui,
        |ui| {
            tile(
                ui,
                "Header",
                ui.available_width(),
                42.0,
                Theme::LIGHT.primary.background_hover,
            )
        },
        |ui| {
            tile(
                ui,
                "Content",
                ui.available_width(),
                105.0,
                Theme::LIGHT.primary.background,
            )
        },
        |ui| {
            tile(
                ui,
                "Footer",
                ui.available_width(),
                42.0,
                Theme::LIGHT.primary.background_hover,
            )
        },
    );
    let id = ui.scope_id().with("responsive sider");
    let mut collapsed = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    egui_antd::layout_sider_with(
        ui,
        &mut collapsed,
        124.0,
        egui_antd::LayoutSiderOptions {
            collapsible: true,
            collapsed_width: 0.0,
            ..Default::default()
        },
        egui_antd::LayoutSiderBehavior {
            breakpoint: Some(egui_antd::GridBreakpoint::Sm),
            zero_width_trigger: egui_antd::SiderZeroWidthTriggerStyle {
                size: Some(vec2(48.0, 36.0)),
                ..Default::default()
            },
            ..Default::default()
        },
        |ui| {
            egui_antd::paint_text(
                ui,
                "Workspace",
                egui::FontId::proportional(14.0),
                Color32::WHITE,
            );
        },
        |ui| {
            tile(
                ui,
                "Editor",
                ui.available_width(),
                124.0,
                Theme::current(ui).primary.background,
            )
        },
    );
    ui.data_mut(|data| data.insert_temp(id, collapsed));

    let custom_id = ui.scope_id().with("custom sider");
    let mut custom_collapsed = ui
        .data(|data| data.get_temp::<bool>(custom_id))
        .unwrap_or(false);
    let mut draw_trigger = |ui: &mut Ui, is_collapsed| {
        ui.painter().text(
            ui.max_rect().center(),
            Align2::CENTER_CENTER,
            if is_collapsed {
                "Show panel"
            } else {
                "Hide panel"
            },
            FontId::proportional(14.0),
            Color32::WHITE,
        );
    };
    egui_antd::layout_sider_with(
        ui,
        &mut custom_collapsed,
        124.0,
        egui_antd::LayoutSiderOptions {
            width: 160.0,
            collapsed_width: 120.0,
            collapsible: true,
            ..Default::default()
        },
        egui_antd::LayoutSiderBehavior {
            trigger: egui_antd::SiderTrigger::Custom {
                names: ["Hide panel", "Show panel"],
                draw: &mut draw_trigger,
            },
            ..Default::default()
        },
        |ui| {
            egui_antd::paint_text(ui, "Navigation", FontId::proportional(14.0), Color32::WHITE);
        },
        |ui| {
            tile(
                ui,
                "Document",
                ui.available_width(),
                124.0,
                Theme::current(ui).primary.background,
            );
        },
    );
    ui.data_mut(|data| data.insert_temp(custom_id, custom_collapsed));
}

/// Demonstrate List metadata, loading, empty, and alternate layouts. Example: switch to Vertical.
fn list_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{
        AvatarItem, ListAction, ListExtra, ListGrid, ListItem, ListItemPresentation, ListOptions,
        ListPagination, ListPaginationPosition, PaginationOptions, PaginationState,
        RichListOptions, SpinOptions, list_items,
    };

    let entries = [
        ("cedar", "Cedar House", "Workspace for research", "CH"),
        (
            "studio",
            "North Studio",
            "Design and review resources",
            "NS",
        ),
        (
            "workshop",
            "Open Workshop",
            "Shared prototypes and notes",
            "OW",
        ),
        ("garden", "Garden District", "Planning and scheduling", "GD"),
    ];
    const ACTIONS: [ListAction<'static>; 1] = [ListAction {
        label: "Open project",
        icon: None,
        enabled: true,
    }];
    let items = entries.map(|(key, title, description, initials)| ListItem {
        key,
        title,
        description,
        avatar: Some(AvatarItem {
            label: initials,
            background: Some(Theme::current(ui).primary.normal),
            ..Default::default()
        }),
        actions: &ACTIONS,
        ..Default::default()
    });
    let vertical_id = id.with("vertical");
    let mut vertical = ui
        .data(|data| data.get_temp::<bool>(vertical_id))
        .unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        if ui
            .add(Button::new(if state.alternate {
                "Show list"
            } else {
                "Show grid"
            }))
            .clicked()
        {
            state.alternate = !state.alternate;
            vertical = false;
        }
        if ui
            .add(Button::new(if vertical {
                "Show horizontal"
            } else {
                "Show vertical"
            }))
            .clicked()
        {
            vertical = !vertical;
            state.alternate = false;
        }
        if ui
            .add(Button::new(if state.open {
                "Finish loading"
            } else {
                "Load projects"
            }))
            .clicked()
        {
            state.open = !state.open;
        }
        if ui
            .add(Button::new(if state.dismissed {
                "Restore results"
            } else {
                "Clear results"
            }))
            .clicked()
        {
            state.dismissed = !state.dismissed;
        }
    });
    ui.data_mut(|data| data.insert_temp(vertical_id, vertical));
    let render_title = |ui: &mut Ui| {
        if ui
            .add(Button::new("Cedar House").variant(egui_antd::ButtonVariant::Link))
            .clicked()
        {
            ui.data_mut(|data| data.insert_temp(id.with("selected"), String::from("cedar")));
        }
    };
    let render_description = |ui: &mut Ui| {
        typography(ui, TextKind::Secondary, "Workspace for research");
    };
    let render_content = |ui: &mut Ui| {
        typography(
            ui,
            TextKind::Body,
            "Explore shared notes, prototypes, and design resources.",
        );
    };
    let render_extra = |ui: &mut Ui| {
        tile(
            ui,
            "Project preview",
            ui.available_width(),
            96.0,
            Theme::current(ui).primary.background,
        );
    };
    let render_empty = |ui: &mut Ui| {
        typography(ui, TextKind::Secondary, "No matching projects");
        ui.add_space(8.0);
        if ui.add(Button::primary("Reset project filters")).clicked() {
            ui.data_mut(|data| data.insert_temp(id.with("reset"), true));
        }
    };
    let mut items = items;
    if vertical {
        items[0].presentation = ListItemPresentation {
            title: Some(&render_title),
            description: Some(&render_description),
            content: Some(&render_content),
            extra: Some(ListExtra {
                width: 272.0,
                render: &render_extra,
            }),
            ..Default::default()
        };
    }
    let mut page = PaginationState {
        current: state.count.max(1),
        page_size: 2,
    };
    let result = list_items(
        ui,
        id,
        if state.dismissed { &[] } else { &items },
        RichListOptions {
            frame: ListOptions {
                header: Some("Projects"),
                footer: Some(if state.dismissed {
                    "0 projects"
                } else {
                    "4 projects"
                }),
                bordered: true,
                ..Default::default()
            },
            grid: state.alternate.then_some(ListGrid {
                columns: 2,
                gutter: 16.0,
                responsive_columns: &[(0.0, 1), (600.0, 2)],
            }),
            vertical,
            pagination: Some(ListPagination {
                state: &mut page,
                position: ListPaginationPosition::Bottom,
                align: egui::Align::Max,
                options: PaginationOptions {
                    hide_on_single_page: true,
                    ..Default::default()
                },
            }),
            loading: Some(SpinOptions {
                spinning: state.open,
                description: "Loading projects",
                ..Default::default()
            }),
            empty: Some(&render_empty),
            ..Default::default()
        },
    );
    state.count = page.current;
    if let Some((key, _)) = result.action {
        ui.data_mut(|data| data.insert_temp(id.with("selected"), key.to_owned()));
    }
    if ui
        .data_mut(|data| data.remove_temp::<bool>(id.with("reset")))
        .unwrap_or_default()
    {
        state.dismissed = false;
        ui.ctx().request_repaint();
    }
    if let Some(key) = ui.data(|data| data.get_temp::<String>(id.with("selected"))) {
        if let Some((_, title, _, _)) = entries.into_iter().find(|entry| entry.0 == key) {
            typography(ui, TextKind::Body, format!("Opened {title}"));
        }
    }
}

/// Render a small visible slice of 10,000 activity entries.
fn listy_demo(ui: &mut Ui, id: Id) {
    let grouped_id = id.with("grouped-contacts");
    let mut grouped = ui
        .data(|data| data.get_temp::<bool>(grouped_id))
        .unwrap_or_default();
    if ui
        .add(Button::new(if grouped {
            "Show activity"
        } else {
            "Show grouped contacts"
        }))
        .clicked()
    {
        grouped = !grouped;
        ui.data_mut(|data| data.insert_temp(grouped_id, grouped));
    }
    if grouped {
        listy_contacts(ui, grouped_id);
        return;
    }
    typography(ui, TextKind::Body, "10,000 activity entries");
    let jump = ui.add(Button::new("Show entry 5001")).clicked();
    egui_antd::listy_with(
        ui,
        id,
        10_000,
        egui_antd::ListyOptions {
            row_hoverable: true,
            scroll_to: jump.then_some(5000.0 * 46.0),
            ..Default::default()
        },
        egui_antd::ListyViewport::default(),
        |ui, index| {
            typography(ui, TextKind::Body, format!("Activity {:05}", index + 1));
        },
    )
    .y;
}

/// Show contacts under sticky alphabet headings. Example: scrolling from Aaron into Bella replaces A with B.
fn listy_contacts(ui: &mut Ui, id: Id) {
    use egui_antd::{
        AvatarItem, AvatarOptions, AvatarSize, ListyGroup, ListyOptions, avatar_with, listy_with,
    };

    let names = [
        "Aaron Baker",
        "Alice Adams",
        "Bella Carter",
        "Brian Diaz",
        "Chloe Evans",
        "Colin Foster",
        "Daisy Garcia",
        "David Hayes",
        "Elena Ingram",
        "Eric Jensen",
        "Fiona Kim",
        "Evan Lopez",
        "Grace Miller",
        "Gavin Nguyen",
        "Hannah Ortiz",
        "Henry Parker",
        "Iris Quincy",
        "Ivan Reed",
        "Jack Smith",
        "Julia Turner",
    ];
    let groups = ["A", "B", "C", "D", "E", "F", "G", "H", "I", "J"];
    let headings = std::array::from_fn::<_, 10, _>(|index| ListyGroup {
        first_row: index * 2,
        title: groups[index],
    });
    let colors = [0xf56a00_u32, 0x7265e6, 0xffbf00, 0x00a2ae, 0x87d068];
    listy_with(
        ui,
        id,
        names.len(),
        ListyOptions {
            viewport_height: 400.0,
            row_height: 49.0,
            ..Default::default()
        },
        ListyViewport {
            groups: &headings,
            sticky: true,
            ..Default::default()
        },
        |ui, index| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let [_, red, green, blue] = colors[(index / 2) % colors.len()].to_be_bytes();
                avatar_with(
                    ui,
                    AvatarItem {
                        label: groups[index / 2],
                        background: Some(Color32::from_rgb(red, green, blue)),
                        ..Default::default()
                    },
                    AvatarOptions {
                        size: AvatarSize::Standard(Size::Small),
                        ..Default::default()
                    },
                );
                typography(ui, TextKind::Body, names[index]);
            });
        },
    )
    .y;
}

/// Show responsive Masonry. Example: a 740-point viewport shows two columns with 12-point gaps.
fn masonry_demo(ui: &mut Ui) {
    use egui_antd::{
        CardOptions, GridBreakpoint, MasonryMeasuredItem, MasonryOptions, MasonryResponsive,
        card_with, masonry_measured,
    };

    let heights = [
        120.0, 55.0, 85.0, 160.0, 95.0, 140.0, 75.0, 110.0, 65.0, 130.0, 90.0, 145.0, 55.0, 100.0,
        80.0,
    ];
    let id = ui.make_persistent_id("responsive masonry");
    let items = std::array::from_fn::<_, 15, _>(|index| MasonryMeasuredItem {
        key: id.with(index),
        height: None,
        column: None,
    });
    masonry_measured(
        ui,
        id,
        MasonryOptions {
            columns: MasonryResponsive::Breakpoints(&[
                (GridBreakpoint::Xs, 1),
                (GridBreakpoint::Sm, 2),
                (GridBreakpoint::Md, 3),
                (GridBreakpoint::Lg, 4),
            ]),
            horizontal_gap: MasonryResponsive::Breakpoints(&[
                (GridBreakpoint::Xs, 8.0),
                (GridBreakpoint::Sm, 12.0),
                (GridBreakpoint::Md, 16.0),
            ]),
            ..Default::default()
        },
        &items,
        false,
        |ui, index| {
            let card = card_with(
                ui,
                "",
                CardOptions {
                    small: true,
                    width: Some(ui.available_width()),
                    ..Default::default()
                },
                |ui| {
                    // The small Card reserves 12 points of padding and a one-point border on each edge.
                    ui.set_min_height(heights[index] - 26.0);
                    typography(ui, TextKind::Body, format!("Project {}", index + 1));
                },
            );
            card.response.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Group,
                    ui.is_enabled(),
                    format!("Masonry card {}", index + 1),
                )
            });
        },
    );
}

/// Display a transient message or richer notification from a button.
fn feedback_demo(ui: &mut Ui, id: Id, state: &mut DemoState, notification: bool) {
    use egui_antd::{
        FeedbackEventKind, FeedbackOptions, IconStyle, MessageOptions, NotificationAction,
        NotificationPresentation, OfficialIcon,
    };

    let trigger = if notification {
        "Show notification"
    } else {
        "Show message"
    };
    if ui.add(Button::primary(trigger)).clicked() {
        if notification {
            state.feedback.notification(
                ui.ctx(),
                Status::Info,
                "Review requested",
                "Ada Lee shared the North Studio draft.",
            );
        } else {
            state
                .feedback
                .message(ui.ctx(), Status::Success, "Changes saved");
        }
    }
    if notification {
        if ui.add(Button::new("Show sync progress")).clicked() {
            state.feedback.notification_with(
                ui.ctx(),
                None,
                Status::Info,
                "Workspace is syncing",
                "New changes will appear here after the next refresh.",
                NotificationOptions {
                    placement: NoticePlacement::BottomLeft,
                    show_progress: true,
                    ..Default::default()
                },
                NotificationPresentation::default(),
            );
        }
        if ui.add(Button::new("Show persistent notice")).clicked() {
            state.feedback.notification_with(
                ui.ctx(),
                None,
                Status::Warning,
                "Review needed",
                "Dismiss this notification when you are done.",
                NotificationOptions {
                    placement: NoticePlacement::TopLeft,
                    duration: None,
                    ..Default::default()
                },
                NotificationPresentation::default(),
            );
        }
    }
    let update_key = id.with("feedback update");
    if ui.add(Button::new("Start update")).clicked() {
        if notification {
            state.feedback.notification_with(
                ui.ctx(),
                Some(update_key),
                Status::Info,
                "Refreshing the workspace",
                "Waiting for the new review activity.",
                NotificationOptions {
                    duration: None,
                    ..Default::default()
                },
                NotificationPresentation::default(),
            );
        } else {
            state.feedback.message_with(
                ui.ctx(),
                Some(update_key),
                Status::Info,
                "Saving the workspace",
                MessageOptions {
                    duration: None,
                    loading: true,
                    ..Default::default()
                },
            );
        }
    }
    if ui.add(Button::new("Resolve update")).clicked() {
        if notification {
            state.feedback.notification_with(
                ui.ctx(),
                Some(update_key),
                Status::Success,
                "Workspace refreshed",
                "Review activity is up to date.",
                NotificationOptions {
                    duration: None,
                    ..Default::default()
                },
                NotificationPresentation::default(),
            );
        } else {
            state.feedback.message_with(
                ui.ctx(),
                Some(update_key),
                Status::Success,
                "Workspace saved",
                MessageOptions {
                    duration: None,
                    ..Default::default()
                },
            );
        }
    }
    if ui.add(Button::new("Dismiss update")).clicked() {
        state.feedback.destroy(ui.ctx(), Some(update_key));
    }
    if ui.add(Button::new("Show queue limit")).clicked() {
        state.feedback = Feedback::with_options(FeedbackOptions {
            message_top: 40.0,
            notification_top: 48.0,
            max_messages: Some(2),
            max_notifications: Some(2),
            ..Default::default()
        });
        for index in 1..=3 {
            let title = format!("Queue entry {index}");
            if notification {
                state.feedback.notification(
                    ui.ctx(),
                    Status::Info,
                    title,
                    "Keeps the latest two notifications.",
                );
            } else {
                state.feedback.message(ui.ctx(), Status::Info, title);
            }
        }
    }
    if ui.add(Button::new("Show stacked feedback")).clicked() {
        state.feedback = Feedback::with_options(FeedbackOptions {
            message_stack: Some(3),
            ..Default::default()
        });
        for index in 1..=4 {
            let title = format!("Stack entry {index}");
            if notification {
                state.feedback.notification_with(
                    ui.ctx(),
                    None,
                    Status::Info,
                    title,
                    "Hover to expand notifications.",
                    NotificationOptions {
                        duration: None,
                        ..Default::default()
                    },
                    NotificationPresentation::default(),
                );
            } else {
                state.feedback.message_with(
                    ui.ctx(),
                    None,
                    Status::Info,
                    title,
                    MessageOptions {
                        duration: None,
                        ..Default::default()
                    },
                );
            }
        }
    }
    let action_key = id.with("notification actions");
    let message_key = id.with("message events");
    if !notification {
        if ui.add(Button::new("Show clickable message")).clicked() {
            state.count = 0;
            state.feedback.message_with(
                ui.ctx(),
                Some(message_key),
                Status::Info,
                "Click to acknowledge",
                MessageOptions {
                    duration: None,
                    clickable: true,
                    report_close: true,
                    ..Default::default()
                },
            );
        }
        if ui.add(Button::new("Close message")).clicked() {
            state.feedback.destroy(ui.ctx(), Some(message_key));
        }
        if ui.add(Button::new("Show timed message")).clicked() {
            state.feedback.message_with(
                ui.ctx(),
                Some(message_key),
                Status::Info,
                "Message expires in one second",
                MessageOptions {
                    duration: Some(std::time::Duration::from_secs(1)),
                    pause_on_hover: false,
                    report_close: true,
                    ..Default::default()
                },
            );
        }
    }
    if notification && ui.add(Button::new("Show notice actions")).clicked() {
        state.feedback.notification_with(
            ui.ctx(),
            Some(action_key),
            Status::Info,
            "Review ready",
            "Open the review or dismiss this notification.",
            NotificationOptions {
                duration: None,
                ..Default::default()
            },
            NotificationPresentation {
                icon: OfficialIcon::find("bells", IconStyle::Outlined)
                    .or_else(|| OfficialIcon::find("bell", IconStyle::Outlined)),
                close_icon: OfficialIcon::find("minus", IconStyle::Outlined),
                actions: vec![
                    NotificationAction {
                        label: "Later".into(),
                        primary: false,
                        dismiss: true,
                    },
                    NotificationAction {
                        label: "Open review".into(),
                        primary: true,
                        dismiss: false,
                    },
                ],
                polite: true,
                clickable: true,
                report_close: true,
                ..Default::default()
            },
        );
    }
    state.feedback.show(ui.ctx(), id.with("overlays"));
    for event in state.feedback.take_events() {
        if event.key == message_key {
            match event.kind {
                FeedbackEventKind::Activate => state.count += 1,
                FeedbackEventKind::Close => state.count += 1000,
                FeedbackEventKind::Action(_) => {}
            }
        }
        if event.key == action_key {
            state.count = match event.kind {
                FeedbackEventKind::Activate => 1,
                FeedbackEventKind::Action(0) => 2,
                FeedbackEventKind::Action(_) => 3,
                FeedbackEventKind::Close => 4,
            };
        }
    }
    if !notification {
        if state.count > 0 {
            typography(
                ui,
                TextKind::Body,
                format!("Message clicks: {}", state.count % 1000),
            );
        }
        if state.count >= 1000 {
            typography(
                ui,
                TextKind::Body,
                format!("Message closes: {}", state.count / 1000),
            );
        }
        return;
    }
    if let Some(outcome) = [
        "Notice activated",
        "Review deferred",
        "Review opened",
        "Notice closed",
    ]
    .get(state.count.wrapping_sub(1))
    {
        typography(ui, TextKind::Body, outcome);
    }
}

/// Require confirmation before recording removal. Example: click "Delete draft" and then "Confirm".
fn popconfirm_demo(ui: &mut Ui, state: &mut DemoState) {
    match anchored_examples::select_example(
        ui,
        "Popconfirm",
        &[
            "Popconfirm",
            "Custom icon",
            "Async confirmation",
            "Promise",
            "Semantic styles",
            "Placement",
            "Conditional trigger",
            "Scroll near edges",
            "Basic confirmation",
        ],
    ) {
        1 => return anchored_examples::popconfirm_icon(ui),
        2 => return anchored_examples::popconfirm_async(ui, false),
        3 => return anchored_examples::popconfirm_async(ui, true),
        4 => return anchored_examples::semantic_styles(ui, "popconfirm"),
        5 => return anchored_examples::family_placements(ui, "popconfirm", false),
        6 => return anchored_examples::popconfirm_dynamic(ui),
        7 => return anchored_examples::family_shift(ui, "popconfirm"),
        8 => return anchored_examples::popconfirm_basic(ui),
        _ => {}
    }
    if popconfirm(ui, "Delete draft", "Delete the North Studio draft?") {
        state.dismissed = true;
    }
    if state.dismissed {
        typography(ui, TextKind::Body, "Draft deleted");
    }
    if popconfirm_with(
        ui,
        "Publish draft",
        "Publish North Studio?",
        PopconfirmOptions {
            description: Some("Everyone on the team can view this draft."),
            confirm_label: "Publish now",
            cancel_label: None,
            ..Default::default()
        },
    ) {
        state.alternate = true;
    }
    if state.alternate {
        typography(ui, TextKind::Body, "Draft published");
    }
}

/// Present additional project details in a popup.
fn popover_demo(ui: &mut Ui) {
    match anchored_examples::select_example(
        ui,
        "Popover",
        &[
            "Popover",
            "Triggers",
            "Placement",
            "Arrow",
            "Hover and click",
            "Semantic styles",
            "Scroll near edges",
            "Basic hover",
            "Controlled",
        ],
    ) {
        1 => return anchored_examples::popover_triggers(ui),
        2 => return anchored_examples::placements(ui, false),
        3 => return anchored_examples::placements(ui, true),
        4 => return anchored_examples::popover_hover_click(ui),
        5 => return anchored_examples::semantic_styles(ui, "popover"),
        6 => return anchored_examples::family_shift(ui, "popover"),
        7 => return anchored_examples::popover_basic(ui, false),
        8 => return anchored_examples::popover_basic(ui, true),
        _ => {}
    }
    popover(ui, "Show project details", |ui| {
        typography(ui, TextKind::Strong, "North Studio details");
        typography(ui, TextKind::Body, "Owner: Ada Lee");
    });
    let trigger = ui.add(Button::new("Show review details"));
    popover_on(
        ui,
        &trigger,
        PopupOptions {
            placement: RectAlign::RIGHT,
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        PopupBehavior::default(),
        None,
        |ui| {
            typography(ui, TextKind::Strong, "Review details");
            typography(ui, TextKind::Body, "The draft is awaiting approval.");
        },
    );
    let hover = ui.add(Button::new("Inspect"));
    egui_antd::popover_on(
        ui,
        &hover,
        PopupOptions {
            placement: RectAlign::BOTTOM_START,
            ..Default::default()
        },
        egui_antd::PopupBehavior {
            mouse_enter_delay: std::time::Duration::from_millis(150),
            mouse_leave_delay: std::time::Duration::from_millis(200),
            ..Default::default()
        },
        None,
        |ui| {
            if ui.add(Button::primary("Copy item")).clicked() {
                ui.ctx().copy_text("North Studio".into());
            }
        },
    );
}

/// Increase a progress value in defined steps.
fn progress_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{
        ProgressGap, ProgressInfoPosition, ProgressLineCap, ProgressPresentation, ProgressStop,
        ProgressSuccess, progress_with,
    };

    progress(ui, state.fraction);
    progress_with(
        ui,
        state.fraction,
        ProgressOptions {
            steps: Some(10),
            status: ProgressStatus::Success,
            show_info: false,
            ..Default::default()
        },
        ProgressPresentation::default(),
    );
    ui.horizontal(|ui| {
        progress_with(
            ui,
            state.fraction,
            ProgressOptions {
                style: ProgressStyle::Circle,
                width: 98.0,
                stroke_width: 6.0,
                ..Default::default()
            },
            ProgressPresentation::default(),
        );
        progress_with(
            ui,
            state.fraction,
            ProgressOptions {
                style: ProgressStyle::Dashboard,
                status: ProgressStatus::Exception,
                width: 98.0,
                stroke_width: 6.0,
                ..Default::default()
            },
            ProgressPresentation::default(),
        );
    });
    if ui.add(Button::new("Advance progress")).clicked() {
        state.fraction = (state.fraction + 0.15).min(1.0);
    }
    typography(
        ui,
        TextKind::Body,
        format!("Progress: {}%", (100.0 * state.fraction).round()),
    );
    progress_with(
        ui,
        state.fraction,
        ProgressOptions {
            width: 300.0,
            stroke_width: 20.0,
            ..Default::default()
        },
        ProgressPresentation {
            info: ProgressInfoPosition::InnerCenter,
            success: Some(ProgressSuccess {
                fraction: 0.3,
                color: None,
            }),
            ..Default::default()
        },
    );
    ui.horizontal(|ui| {
        for style in [ProgressStyle::Circle, ProgressStyle::Dashboard] {
            progress_with(
                ui,
                state.fraction,
                ProgressOptions {
                    style,
                    width: 98.0,
                    stroke_width: 14.0,
                    steps: Some(8),
                    ..Default::default()
                },
                ProgressPresentation {
                    gap: if state.alternate {
                        ProgressGap::Top
                    } else {
                        ProgressGap::Bottom
                    },
                    step_gap: 4.0,
                    ..Default::default()
                },
            );
        }
    });
    if ui.add(Button::new("Move dashboard gap")).clicked() {
        state.alternate = !state.alternate;
    }
    let gradient = [
        ProgressStop {
            offset: 0.0,
            color: Color32::from_rgb(16, 142, 233),
        },
        ProgressStop {
            offset: 1.0,
            color: Color32::from_rgb(135, 208, 104),
        },
    ];
    let presentation = ProgressPresentation {
        gradient: &gradient,
        ..Default::default()
    };
    progress_with(
        ui,
        state.fraction,
        ProgressOptions {
            width: 300.0,
            ..Default::default()
        },
        presentation,
    );
    ui.horizontal(|ui| {
        progress_with(
            ui,
            state.fraction,
            ProgressOptions {
                style: ProgressStyle::Circle,
                width: 96.0,
                stroke_width: 7.0,
                ..Default::default()
            },
            presentation,
        );
        progress_with(
            ui,
            state.fraction,
            ProgressOptions {
                style: ProgressStyle::Circle,
                width: 14.0,
                stroke_width: 3.0,
                trail_color: Some(Color32::from_rgb(230, 244, 255)),
                ..Default::default()
            },
            ProgressPresentation {
                format: Some(release_progress_label),
                ..Default::default()
            },
        );
        typography(ui, TextKind::Body, "Code release");
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (label, line_cap) in [
            ("Round", ProgressLineCap::Round),
            ("Butt", ProgressLineCap::Butt),
            ("Square", ProgressLineCap::Square),
        ] {
            ui.vertical(|ui| {
                let progress = progress_with(
                    ui,
                    0.75,
                    ProgressOptions {
                        style: ProgressStyle::Circle,
                        width: 76.0,
                        stroke_width: 14.0,
                        ..Default::default()
                    },
                    ProgressPresentation {
                        line_cap: Some(line_cap),
                        ..Default::default()
                    },
                );
                typography(ui, TextKind::Body, label);
                progress.accessible_name(format!("{label} cap, 75%"));
            });
        }
    });
}

/// Report a compact circle's completion in its tooltip. Example: 0.6 gives "In progress, 60% complete".
fn release_progress_label(completion: f32, _successful: f32) -> String {
    format!("In progress, {:.0}% complete", completion * 100.0)
}

/// Draw active, loading, expired and scanned QR codes. Example: Refresh restores the expired code.
fn qr_code_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{
        IconStyle, OfficialIcon, QrCodeCorrection, QrCodeIcon, QrCodeOptions, QrCodeStatus,
    };

    let code = ui.data(|data| data.get_temp::<QrCode>(id.with("qr")));
    if let Some(code) = code.or_else(|| {
        let code = QrCode::new(b"https://ant.design").ok()?;
        ui.data_mut(|data| data.insert_temp(id.with("qr"), code.clone()));
        Some(code)
    }) {
        ui.horizontal_wrapped(|ui| {
            for status in [
                QrCodeStatus::Active,
                QrCodeStatus::Loading,
                if state.alternate {
                    QrCodeStatus::Active
                } else {
                    QrCodeStatus::Expired
                },
                QrCodeStatus::Scanned,
            ] {
                let response = code.show_with(
                    ui,
                    160.0,
                    QrCodeOptions {
                        status,
                        refresh: true,
                        ..Default::default()
                    },
                    None,
                    None,
                );
                if response.changed() {
                    state.alternate = true;
                }
            }
        });
    }
    if let Some(icon) = OfficialIcon::find("ant-design", IconStyle::Outlined) {
        let badge = ui.data(|data| data.get_temp::<QrCode>(id.with("qr-icon")));
        if let Some(badge) = badge.or_else(|| {
            let code =
                QrCode::with_error_correction(b"https://ant.design/", QrCodeCorrection::H).ok()?;
            ui.data_mut(|data| data.insert_temp(id.with("qr-icon"), code.clone()));
            Some(code)
        }) {
            badge.show_with(
                ui,
                160.0,
                QrCodeOptions::default(),
                Some(QrCodeIcon {
                    icon,
                    size: 40.0,
                    color: Some(Theme::current(ui).primary.normal),
                }),
                None,
            );
        }
    }
}

/// Draw an outcome and acknowledge it through its action.
fn result_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{ResultOptions, ResultStatus, result_with, segmented};

    let mut choice = state.count;
    ui.spacing_mut().item_spacing.y = 0.0;
    segmented(ui, &["Published", "403", "404", "500"], &mut choice);
    state.count = choice;
    if let Some((status, title, detail)) = [
        (
            ResultStatus::Forbidden,
            "403",
            "Sorry, you are not authorized to access this page.",
        ),
        (
            ResultStatus::NotFound,
            "404",
            "Sorry, the page you visited does not exist.",
        ),
        (
            ResultStatus::ServerError,
            "500",
            "Sorry, something went wrong.",
        ),
    ]
    .get(choice.saturating_sub(1))
    .filter(|_| choice > 0)
    .copied()
    {
        let home = result_with(
            ui,
            title,
            Some(detail),
            ResultOptions {
                status,
                ..Default::default()
            },
            Some(|ui: &mut Ui| ui.add(Button::primary("Back Home")).clicked()),
            None::<fn(&mut Ui)>,
        );
        if home == Some(true) {
            state.count = 0;
        }
        return;
    }
    result(
        ui,
        Status::Success,
        "Project published",
        "Your team can now access North Studio.",
        |ui| {
            if ui.add(Button::primary("Done")).clicked() {
                state.dismissed = true;
            }
            if state.dismissed {
                typography(ui, TextKind::Body, "Publication acknowledged");
            }
        },
    );
}

/// Swap placeholders for representative content. Example: click "Load content".
fn skeleton_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{
        IconStyle, OfficialIcon, SkeletonAvatar, SkeletonElement, SkeletonElementOptions,
        SkeletonOptions, SkeletonShape, SkeletonTokens, segmented, skeleton_element,
        skeleton_loading, skeleton_node, switch,
    };

    let id = ui.scope_id().with("skeleton demo controls");
    let mut controls = ui
        .data(|data| data.get_temp::<SkeletonDemoControls>(id))
        .unwrap_or_default();
    if ui.add(Button::new("Load content")).clicked() {
        state.dismissed = !state.dismissed;
    }
    skeleton_loading(
        ui,
        !state.dismissed,
        SkeletonOptions {
            active: controls.active,
            avatar: Some(SkeletonAvatar::default()),
            tokens: if controls.custom_tokens {
                SkeletonTokens {
                    gradient_from_color: Some(Color32::from_gray(34)),
                    gradient_to_color: Some(Color32::from_gray(68)),
                    title_height: Some(50.0),
                    block_radius: Some(30),
                    paragraph_margin_top: Some(30.0),
                    paragraph_line_height: Some(30.0),
                }
            } else {
                SkeletonTokens::default()
            },
            ..Default::default()
        },
        |ui| {
            typography(ui, TextKind::Strong, "North Studio summary");
            typography(ui, TextKind::Body, "12 members and 7 active documents");
        },
    );
    ui.add_space(8.0);
    let size = [Size::Middle, Size::Small, Size::Large][controls.size];
    let button_shape = [
        SkeletonShape::Default,
        SkeletonShape::Square,
        SkeletonShape::Round,
        SkeletonShape::Circle,
    ][controls.button_shape];
    let avatar_shape = [SkeletonShape::Circle, SkeletonShape::Square][controls.avatar_shape];
    let element = SkeletonElementOptions {
        size,
        active: controls.active,
        ..Default::default()
    };
    ui.horizontal_top(|ui| {
        skeleton_element(ui, SkeletonElement::Button(button_shape), element);
        skeleton_element(ui, SkeletonElement::Avatar(avatar_shape), element);
        skeleton_element(ui, SkeletonElement::Input, element);
    });
    if controls.block {
        let block = SkeletonElementOptions {
            block: true,
            ..element
        };
        skeleton_element(ui, SkeletonElement::Button(button_shape), block);
        skeleton_element(ui, SkeletonElement::Input, block);
    }
    ui.horizontal(|ui| {
        skeleton_element(ui, SkeletonElement::Image, element);
        skeleton_element(
            ui,
            SkeletonElement::Node(None),
            SkeletonElementOptions {
                width: Some(160.0),
                ..element
            },
        );
        let icon = OfficialIcon::find("dot-chart", IconStyle::Outlined);
        skeleton_element(ui, SkeletonElement::Node(icon), element);
        skeleton_node(ui, element, |painter, node| {
            let chart = egui::Rect::from_center_size(node.center(), vec2(40.0, 32.0));
            let stroke = Stroke::new(2.0, Color32::from_gray(191));
            painter.line_segment([chart.left_top(), chart.left_bottom()], stroke);
            painter.line_segment([chart.left_bottom(), chart.right_bottom()], stroke);
            painter.add(egui::Shape::line(
                vec![
                    chart.min + vec2(8.0, 23.0),
                    chart.min + vec2(17.0, 13.0),
                    chart.min + vec2(26.0, 18.0),
                    chart.min + vec2(36.0, 5.0),
                ],
                stroke,
            ));
        })
        .widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, "Chart placeholder"));
    });
    divider(ui, None);
    ui.horizontal_wrapped(|ui| {
        switch(ui, "Animate placeholders", &mut controls.active);
        switch(ui, "Full-width elements", &mut controls.block);
    });
    ui.horizontal_wrapped(|ui| {
        typography(ui, TextKind::Body, "Size");
        segmented(ui, &["Medium", "Small", "Large"], &mut controls.size);
        typography(ui, TextKind::Body, "Button shape");
        segmented(
            ui,
            &["Default", "Square", "Round", "Circle"],
            &mut controls.button_shape,
        );
    });
    ui.horizontal_wrapped(|ui| {
        typography(ui, TextKind::Body, "Avatar shape");
        segmented(
            ui,
            &["Circular", "Square avatar"],
            &mut controls.avatar_shape,
        );
    });
    switch(ui, "Custom skeleton tokens", &mut controls.custom_tokens);
    ui.data_mut(|data| data.insert_temp(id, controls));
}

/// Controls for the standalone and composite Skeleton samples.
#[derive(Clone, Default)]
struct SkeletonDemoControls {
    /// Run the shimmer on visible placeholders.
    active: bool,
    /// Show additional full-width button and input placeholders.
    block: bool,
    /// Apply the sizing and gradient colors from the component token example.
    custom_tokens: bool,
    /// Index of the selected middle, small or large size.
    size: usize,
    /// Index of the button silhouette.
    button_shape: usize,
    /// Index of the avatar silhouette.
    avatar_shape: usize,
}

/// Show a group of controls with a single large gap.
fn space_demo(ui: &mut Ui) {
    use egui_antd::{Input, SpaceAddonOptions, SpaceCompactOptions, space_addon, space_compact};

    space(ui, 20.0, |ui| {
        ui.add(Button::new("First action"));
        ui.add(Button::new("Second action"));
        ui.add(Button::primary("Primary action"));
    });
    egui_antd::space_with(
        ui,
        3,
        egui_antd::FlexOptions {
            gap: vec2(8.0, 12.0),
            ..Default::default()
        },
        Some(&mut |ui| {
            egui_antd::divider_with(
                ui,
                egui_antd::DividerOptions {
                    vertical: true,
                    ..Default::default()
                },
            );
        }),
        |index, ui| {
            ui.add(Button::new(["Edit", "Preview", "Share"][index]));
        },
    );
    let id = ui.scope_id().with("domain compact");
    let (mut domain, mut saved) = ui
        .data_mut(|data| data.remove_temp::<(String, Option<String>)>(id))
        .unwrap_or_else(|| ("example.com".to_owned(), None));
    space_compact(
        ui,
        3,
        SpaceCompactOptions::default(),
        |index, ui| match index {
            0 => {
                space_addon(ui, "https://", SpaceAddonOptions::default());
            }
            1 => {
                ui.add(Input::new(&mut domain).width(156.0))
                    .accessible_name("Domain");
            }
            _ => {
                if ui.add(Button::primary("Save domain")).clicked() {
                    saved = Some(domain.clone());
                }
            }
        },
    );
    if let Some(domain) = &saved {
        typography(ui, TextKind::Body, format!("Saved https://{domain}"));
    }
    ui.data_mut(|data| data.insert_temp(id, (domain, saved)));
    space_compact(
        ui,
        3,
        SpaceCompactOptions {
            vertical: true,
            size: Some(Size::Small),
            ..Default::default()
        },
        |index, ui| {
            ui.add(Button::new(["Copy", "Move", "Delete"][index]));
        },
    );
}

/// Toggle a loading indicator. Example: click "Finish loading".
fn spin_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{
        ComponentTokens, ConfigProvider, SpinOptions, SpinProgress, SpinTokens, ThemeMetrics,
        spin_fullscreen, spin_nested, spin_with, switch,
    };
    use std::time::Duration;

    if ui.add(Button::new("Finish loading")).clicked() {
        state.dismissed = true;
    }
    if state.dismissed {
        typography(ui, TextKind::Body, "Project loaded");
    } else {
        spin(ui, "Loading project");
    }
    let id = ui.scope_id().with("spinner demo");
    if ui.add(Button::new("Start delayed loading")).clicked() {
        state.alternate = !state.alternate;
    }
    spin_with(
        ui,
        id.with("delay"),
        SpinOptions {
            spinning: state.alternate,
            delay: Duration::from_millis(400),
            description: "Delayed loading",
            ..Default::default()
        },
    );
    let tokens_id = id.with("custom tokens");
    let mut custom_tokens = ui.data(|data| data.get_temp::<bool>(tokens_id).unwrap_or_default());
    if switch(ui, "Custom Spin sizes", &mut custom_tokens).changed() {
        ui.data_mut(|data| data.insert_temp(tokens_id, custom_tokens));
    }
    ConfigProvider::new(Theme::current(ui)).show_with(
        ui,
        ThemeMetrics::current(ui),
        ComponentTokens {
            spin: custom_tokens.then_some(SpinTokens {
                dot_size: Some(38.0),
                dot_size_sm: Some(23.0),
                dot_size_lg: Some(52.0),
            }),
            ..Default::default()
        },
        ComponentDefaults::default(),
        |ui| {
            ui.horizontal(|ui| {
                for (size, description) in [
                    (Size::Small, "Small indicator"),
                    (Size::Middle, "Medium indicator"),
                    (Size::Large, "Large indicator"),
                ] {
                    spin_with(
                        ui,
                        id.with(description),
                        SpinOptions {
                            size,
                            description,
                            progress: SpinProgress::Fraction(0.6),
                            ..Default::default()
                        },
                    );
                }
            });
        },
    );
    spin_nested(
        ui,
        id.with("nested"),
        SpinOptions {
            spinning: !state.dismissed,
            description: "Preparing workspace",
            ..Default::default()
        },
        |ui| {
            ui.set_min_size(vec2(320.0, 80.0));
            if ui.add(Button::new("Open workspace")).clicked() {
                state.count += 1;
            }
        },
    );
    if state.count > 0 {
        typography(
            ui,
            TextKind::Body,
            format!("Workspace opened {}", state.count),
        );
    }
    if ui.add(Button::new("Start fullscreen loading")).clicked() {
        state.open = true;
        let deadline = ui.input(|input| input.time) + 1.2;
        ui.data_mut(|data| data.insert_temp(id.with("end"), deadline));
    }
    if state.open {
        let deadline = ui
            .data(|data| data.get_temp::<f64>(id.with("end")))
            .unwrap_or(0.0);
        let elapsed = ui.input(|input| input.time);
        state.open = elapsed < deadline;
        if state.open {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(deadline - elapsed));
        }
    }
    spin_fullscreen(
        ui.ctx(),
        id.with("fullscreen"),
        SpinOptions {
            spinning: state.open,
            description: "Syncing workspace",
            progress: SpinProgress::Auto,
            ..Default::default()
        },
    );
}

/// Show drag-resizable panels and current split as a percentage.
fn splitter_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{SplitterEventKind, SplitterPresentation, splitter_with};

    let mut reset = false;
    let mut observe = |event: egui_antd::SplitterEvent| {
        reset |= event.kind == SplitterEventKind::DraggerDoubleClick;
    };
    splitter_with(
        ui,
        &mut state.fraction,
        115.0,
        Default::default(),
        SplitterPresentation {
            on_event: Some(&mut observe),
            dragger: Some(&|painter, grip| {
                for offset in [-4.0, 0.0, 4.0] {
                    painter.circle_filled(grip.center + vec2(0.0, offset), 1.0, grip.color);
                }
            }),
            ..Default::default()
        },
        |ui| {
            tile(
                ui,
                "Left panel",
                ui.available_width(),
                115.0,
                Theme::LIGHT.primary.background,
            );
        },
        |ui| {
            tile(
                ui,
                "Right panel",
                ui.available_width(),
                115.0,
                Theme::LIGHT.disabled_fill,
            );
        },
    );
    if reset {
        state.fraction = 0.5;
        ui.ctx().request_repaint();
    }
    typography(
        ui,
        TextKind::Body,
        format!("Left width: {}%", (100.0 * state.fraction).round()),
    );
    divider(ui, Some("Three panels"));
    let id = ui.scope_id().with("multi-splitter");
    let mut panels = ui.data(|data| data.get_temp(id)).unwrap_or([
        egui_antd::SplitterPanel {
            fraction: 0.3,
            ..Default::default()
        },
        egui_antd::SplitterPanel {
            fraction: 0.4,
            minimum: 0.2,
            ..Default::default()
        },
        egui_antd::SplitterPanel {
            fraction: 0.3,
            ..Default::default()
        },
    ]);
    let collapse = [
        egui_antd::SplitterPanelCollapse {
            end: true,
            visibility: egui_antd::SplitterCollapseVisibility::Always,
            ..Default::default()
        },
        egui_antd::SplitterPanelCollapse {
            start: true,
            visibility: egui_antd::SplitterCollapseVisibility::Always,
            ..Default::default()
        },
    ];
    egui_antd::splitter_panels_with(
        ui,
        &mut panels,
        108.0,
        Default::default(),
        &collapse,
        egui_antd::SplitterPresentation::default(),
        |index, ui| {
            let theme = Theme::current(ui);
            let colors = [
                theme.primary.background,
                theme.disabled_fill,
                theme.primary.background,
            ];
            tile(
                ui,
                ["Files", "Editor", "Preview"][index],
                ui.available_width(),
                108.0,
                colors[index],
            );
        },
    );
    ui.data_mut(|data| data.insert_temp(id, panels));
    divider(ui, Some("Mixed sizes and custom collapse arrows"));
    splitter_sizing_demo(ui);
}

/// Show fixed and proportional widths alongside an automatic panel and custom collapse controls.
fn splitter_sizing_demo(ui: &mut Ui) {
    use egui_antd::{
        SplitterCollapseArrow, SplitterCollapseIcon, SplitterCollapseVisibility,
        SplitterPanelCollapse, SplitterPresentation, SplitterSize, SplitterSizedPanel,
        splitter_sized,
    };

    let make_arrow = |direction: f32| {
        move |painter: &egui::Painter, arrow: SplitterCollapseArrow| {
            let center = arrow.rect.center();
            painter.add(egui::Shape::convex_polygon(
                vec![
                    center + vec2(direction * 4.0, 0.0),
                    center + vec2(-direction * 3.0, -4.0),
                    center + vec2(-direction * 3.0, 4.0),
                ],
                Color32::from_rgb(114, 46, 209),
                Stroke::NONE,
            ));
        }
    };
    splitter_sized(
        ui,
        &[
            SplitterSizedPanel {
                default_size: Some(SplitterSize::Points(100.0)),
                minimum: Some(SplitterSize::Points(80.0)),
                maximum: Some(SplitterSize::Points(140.0)),
                collapse: SplitterPanelCollapse {
                    end: true,
                    visibility: SplitterCollapseVisibility::Always,
                    ..Default::default()
                },
                ..Default::default()
            },
            SplitterSizedPanel::default(),
            SplitterSizedPanel {
                default_size: Some(SplitterSize::Percent(50.0)),
                ..Default::default()
            },
        ],
        100.0,
        Default::default(),
        SplitterPresentation {
            collapse_motion: Some(false),
            panel_destroy_on_hidden: &[Some(true)],
            collapse_icons: [
                Some(SplitterCollapseIcon {
                    label: Some("Hide inspector"),
                    paint: &make_arrow(-1.0),
                }),
                Some(SplitterCollapseIcon {
                    label: Some("Show inspector"),
                    paint: &make_arrow(1.0),
                }),
            ],
            ..Default::default()
        },
        |index, ui| {
            tile(
                ui,
                ["Inspector", "Editor", "Preview"][index],
                ui.available_width(),
                100.0,
                Theme::current(ui).surface,
            );
        },
    );
}

/// Display metrics and live timers. Example: start a three-second countdown.
fn statistic_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{
        IconColors, IconStyle, OfficialIcon, StatisticOptions, StatisticPresentation,
        StatisticTimerMode, StatisticTimerOptions, StatisticTimerState, StatisticValue,
        statistic_timer, statistic_with,
    };

    ui.horizontal(|ui| {
        ui.vertical(|ui| statistic(ui, "Active users", "1,326"));
        ui.add_space(32.0);
        ui.vertical(|ui| statistic(ui, "Completed reviews", "87"));
    });
    statistic_with(
        ui,
        "Account balance",
        "112893.459",
        StatisticOptions {
            prefix: "$",
            suffix: "USD",
            precision: Some(2),
            value_color: Some(Color32::from_rgb(63, 134, 0)),
            ..Default::default()
        },
    );
    statistic_with(
        ui,
        "Pending amount",
        "112893.459",
        StatisticOptions {
            loading: true,
            ..Default::default()
        },
    );
    let now_ms = (ui.input(|input| input.time) * 1_000.0).round() as u64;
    let deadline_id = id.with("deadline");
    if ui.add(Button::primary("Start countdown")).clicked() {
        ui.data_mut(|data| data.insert_temp(deadline_id, now_ms.saturating_add(3_000)));
        state.count = 0;
    }
    let deadline = ui.data(|data| data.get_temp::<u64>(deadline_id));
    let timer_id = id.with("timers");
    let (mut countdown, mut countup) = ui
        .data_mut(|data| data.remove_temp::<(StatisticTimerState, StatisticTimerState)>(timer_id))
        .unwrap_or_default();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            if let Some(deadline) = deadline {
                let rendered = statistic_timer(
                    ui,
                    &mut countdown,
                    "Countdown",
                    deadline,
                    now_ms,
                    StatisticTimerOptions {
                        format: "ss.SSS [s]",
                        ..Default::default()
                    },
                );
                state.count += usize::from(rendered.finished);
            } else {
                statistic(ui, "Countdown", "03.000 s");
            }
            if state.count > 0 {
                typography(
                    ui,
                    TextKind::Body,
                    format!("Countdown completed ({})", state.count),
                );
            }
        });
        ui.add_space(32.0);
        ui.vertical(|ui| {
            statistic_timer(
                ui,
                &mut countup,
                "Elapsed time",
                0,
                now_ms,
                StatisticTimerOptions {
                    mode: StatisticTimerMode::Countup,
                    ..Default::default()
                },
            );
        });
    });
    ui.data_mut(|data| data.insert_temp(timer_id, (countdown, countup)));
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            statistic_with(
                ui,
                "Feedback",
                "1128",
                StatisticOptions {
                    presentation: StatisticPresentation {
                        prefix: Some(&|ui, value| {
                            let side = value.format.font_id.size;
                            let (rect, response) =
                                ui.allocate_exact_size(vec2(side, side), Sense::hover());
                            response.widget_info(|| {
                                egui::WidgetInfo::labeled(
                                    egui::Role::Image,
                                    ui.is_enabled(),
                                    "Likes",
                                )
                            });
                            if let Some(icon) = OfficialIcon::find("like", IconStyle::Outlined) {
                                icon.paint(
                                    ui,
                                    rect,
                                    IconColors {
                                        primary: value.format.color,
                                        secondary: Theme::current(ui).surface,
                                    },
                                );
                            }
                        }),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        });
        ui.add_space(32.0);
        ui.vertical(|ui| {
            statistic_with(
                ui,
                "Unmerged",
                "93",
                StatisticOptions {
                    presentation: StatisticPresentation {
                        value: Some(&|ui, value: &StatisticValue<'_>| {
                            value.paint(ui);
                        }),
                        suffix: Some(&|ui, _| {
                            tag(ui, "/ 100", None, false);
                        }),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
        });
    });
}

/// Present a group of tags and remove Draft on request.
fn tag_demo(ui: &mut Ui, state: &mut DemoState) {
    ui.horizontal_wrapped(|ui| {
        tag(ui, "Published", Some(&Theme::LIGHT.primary), false);
        tag(ui, "In review", Some(&Theme::LIGHT.warning), false);
        tag_with(
            ui,
            "HQ",
            TagOptions {
                variant: TagVariant::Solid,
                accent: Some(&Theme::LIGHT.primary),
                ..Default::default()
            },
            TagPresentation::default(),
        );
        if !state.dismissed {
            state.dismissed = tag(ui, "Draft", None, true);
        }
    });
    if state.dismissed {
        typography(ui, TextKind::Body, "Draft tag removed");
    }
    checkable_tag(ui, "Design", &mut state.alternate);
    egui_antd::tag_with(
        ui,
        "Ant Design",
        TagOptions {
            variant: TagVariant::Solid,
            ..Default::default()
        },
        egui_antd::TagPresentation {
            color: Some(Color32::from_rgb(9, 88, 217)),
            icon: egui_antd::OfficialIcon::find("link", egui_antd::IconStyle::Outlined),
            href: Some("https://ant.design/"),
            new_tab: true,
            ..Default::default()
        },
    );
    if state.alternate {
        typography(ui, TextKind::Body, "Design filter enabled");
    }
    let id = ui.scope_id().with("checkable-group");
    let (mut single, mut multiple, mut disabled) = ui
        .data_mut(|data| data.remove_temp::<(Option<&'static str>, Vec<&'static str>, bool)>(id))
        .unwrap_or_else(|| (Some("Books"), vec!["Movies", "Music"], false));
    if ui
        .add(Button::new(if disabled {
            "Enable groups"
        } else {
            "Disable groups"
        }))
        .clicked()
    {
        disabled = !disabled;
    }
    let options =
        ["Movies", "Books", "Music", "Sports"].map(|label| egui_antd::CheckableTagOption {
            label,
            value: label,
        });
    typography(ui, TextKind::Body, "Single");
    egui_antd::checkable_tag_group(
        ui,
        id.with("single"),
        &options,
        egui_antd::CheckableTagSelection::Single(&mut single),
        disabled,
    );
    typography(ui, TextKind::Body, "Multiple");
    egui_antd::checkable_tag_group(
        ui,
        id.with("multiple"),
        &options,
        egui_antd::CheckableTagSelection::Multiple(&mut multiple),
        disabled,
    );
    ui.data_mut(|data| data.insert_temp(id, (single, multiple, disabled)));
    for variant in [TagVariant::Outlined, TagVariant::Filled, TagVariant::Solid] {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (label, preset) in PRESET_COLORS {
                egui_antd::tag_with(
                    ui,
                    label,
                    TagOptions {
                        variant,
                        ..Default::default()
                    },
                    egui_antd::TagPresentation {
                        preset: Some(preset),
                        ..Default::default()
                    },
                );
            }
        });
    }
}

/// Display project activity. Example: switch from Start to Alternate to move every other item.
fn timeline_demo(ui: &mut Ui, state: &mut DemoState) {
    use egui_antd::{
        TimelineItem, TimelineMode, TimelineOptions, TimelinePlacement, TimelineTitleSpan,
        timeline_with,
    };

    timeline(
        ui,
        &[
            ("09:30", "Draft created"),
            ("10:00", "Review requested"),
            ("11:15", "Published"),
        ],
    );
    timeline_with(
        ui,
        &[
            TimelineItem {
                content: "Draft",
                ..Default::default()
            },
            TimelineItem {
                content: "Synchronizing",
                loading: true,
                ..Default::default()
            },
            TimelineItem {
                content: "Published",
                color: Some(Color32::from_rgb(82, 196, 26)),
                ..Default::default()
            },
        ],
        TimelineOptions {
            horizontal: true,
            filled: true,
            ..Default::default()
        },
    );
    ui.horizontal_wrapped(|ui| {
        for (index, label) in ["Start", "End", "Alternate"].into_iter().enumerate() {
            let button = if state.count == index {
                Button::primary(label)
            } else {
                Button::new(label)
            };
            if ui.add(button).clicked() {
                state.count = index;
            }
        }
        if ui.add(Button::new("Reverse order")).clicked() {
            state.alternate = !state.alternate;
        }
        let label = if state.open {
            "Hide title span"
        } else {
            "Show title span"
        };
        if ui.add(Button::new(label)).clicked() {
            state.open = !state.open;
        }
        if state.open {
            let label = if state.dismissed {
                "Use point span"
            } else {
                "Use percentage span"
            };
            if ui.add(Button::new(label)).clicked() {
                state.dismissed = !state.dismissed;
            }
        }
    });
    let items = [
        TimelineItem {
            title: "2015-09-01",
            content: "Create a services site",
            ..Default::default()
        },
        TimelineItem {
            title: "2015-09-02",
            content: "Solve initial network problems",
            ..Default::default()
        },
        TimelineItem {
            title: "2015-09-03",
            content: "Technical testing",
            placement: Some(TimelinePlacement::End),
            ..Default::default()
        },
        TimelineItem {
            title: "2015-09-04",
            content: "Network problems being solved",
            placement: Some(TimelinePlacement::Start),
            ..Default::default()
        },
    ];
    timeline_with(
        ui,
        &items,
        TimelineOptions {
            mode: [
                TimelineMode::Start,
                TimelineMode::End,
                TimelineMode::Alternate,
            ][state.count],
            reverse: state.alternate,
            title_span: state.open.then_some(if state.dismissed {
                TimelineTitleSpan::Percent(25.0)
            } else if state.count == 1 {
                TimelineTitleSpan::Columns(18)
            } else {
                TimelineTitleSpan::Points(100.0)
            }),
            ..Default::default()
        },
    );
}

/// Reveal keyboard guidance on hover.
fn tooltip_demo(ui: &mut Ui) {
    match anchored_examples::select_example(
        ui,
        "Tooltip",
        &[
            "Tooltip",
            "Smooth transition",
            "Colors",
            "Disabled",
            "Custom anchor",
            "Semantic styles",
            "Placement",
            "Arrow",
            "Scroll near edges",
            "Basic hover",
            "Async alignment",
        ],
    ) {
        1 => return anchored_examples::tooltip_smooth(ui),
        2 => return anchored_examples::tooltip_colors(ui),
        3 => return anchored_examples::tooltip_disabled(ui),
        4 => return anchored_examples::tooltip_custom_anchor(ui),
        5 => return anchored_examples::semantic_styles(ui, "tooltip"),
        6 => return anchored_examples::family_placements(ui, "tooltip", false),
        7 => return anchored_examples::family_placements(ui, "tooltip", true),
        8 => return anchored_examples::family_shift(ui, "tooltip"),
        9 => return anchored_examples::tooltip_basic(ui),
        10 => return anchored_examples::tooltip_force_align(ui),
        _ => {}
    }
    let trigger = ui.add(Button::new("Hover for a shortcut"));
    tooltip(trigger, "Press Command + K to search");
    let trigger = ui.add(Button::new("Hover for billing help"));
    tooltip_with(
        trigger,
        "Manage your plan and invoices",
        Color32::from_rgb(47, 84, 235),
        PopupOptions {
            placement: RectAlign::RIGHT,
            ..Default::default()
        },
        PopupBehavior::default(),
        None,
    );
}

/// Run a two-step orientation flow. Example: click "Start tour", "Next", and "Finish".
fn tour_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    match anchored_examples::select_example(
        ui,
        "Tour",
        &[
            "Tour",
            "Non-modal",
            "Gap",
            "Semantic styles",
            "Placement",
            "Basic tour",
            "Mask",
        ],
    ) {
        1 => return anchored_examples::tour_examples(ui, false),
        2 => return anchored_examples::tour_gap(ui),
        3 => return anchored_examples::tour_examples(ui, true),
        4 => return anchored_examples::tour_placement(ui),
        5 => return anchored_examples::tour_basic(ui, false),
        6 => return anchored_examples::tour_basic(ui, true),
        _ => {}
    }
    if ui.add(Button::primary("Start tour")).clicked() {
        state.tour_step = Some(0);
        state.dismissed = false;
    }
    let targets = ui
        .horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let overview = ui.add(Button::new("Overview"));
            let invite = ui.add(Button::primary("Invite"));
            let other = ui.add(Button::new("Other actions"));
            if overview.clicked() || invite.clicked() || other.clicked() {
                state.count += 1;
            }
            [overview, invite].map(|response| {
                let transform = response.ctx.layer_transform_to_global(response.layer_id);
                Some(transform.map_or(response.rect, |transform| transform * response.rect))
            })
        })
        .inner;
    let steps = [
        TourStep {
            title: "Project overview",
            description: "See your team's recent activity.",
        },
        TourStep {
            title: "Invite teammates",
            description: "Share a project from the members panel.",
        },
    ];
    let started = state.tour_step.is_some();
    tour_with(
        ui.ctx(),
        id,
        &mut state.tour_step,
        &steps,
        TourOptions {
            targets: &targets,
            ..Default::default()
        },
        &[],
    );
    if started && state.tour_step.is_none() {
        state.dismissed = true;
    }
    if state.dismissed {
        typography(ui, TextKind::Body, "Tour closed");
    }
    if state.count > 0 {
        typography(
            ui,
            TextKind::Body,
            format!("Target activations: {}", state.count),
        );
    }
}

/// Show text treatments and actions. Example: Expand displays the full project paragraph.
fn typography_demo(ui: &mut Ui) {
    use egui_antd::{
        TypographyCopy, TypographyEdit, TypographyEllipsis, TypographyExpand, TypographyOptions,
        typography_actions,
    };

    let choice = ui.scope_id().with("typography example");
    let mut current = ui
        .data(|data| data.get_temp::<usize>(choice))
        .unwrap_or_default();
    egui_antd::segmented(ui, &["Overview", "Basic", "Table"], &mut current);
    ui.data_mut(|data| data.insert_temp(choice, current));
    match current {
        1 => return super::content_styles_examples::typography_basic(ui),
        2 => return super::content_styles_examples::typography_table(ui),
        _ => {}
    }

    typography(ui, TextKind::Title, "North Studio");
    typography(
        ui,
        TextKind::Body,
        "Manage project files, review and publish changes.",
    );
    typography(ui, TextKind::Secondary, "Updated 20 minutes ago");
    typography(ui, TextKind::Code, "project / north-studio");
    egui_antd::typography_shimmer(
        ui,
        TextKind::Body,
        "Thinking...",
        egui_antd::TypographyShimmer::default(),
    );
    ui.add_space(8.0);
    let id = ui.scope_id().with("typography-actions");
    let mut project = "Copy the deployment command".to_owned();
    typography_actions(
        ui,
        id.with("copy"),
        TextKind::Body,
        &mut project,
        TypographyOptions {
            copyable: Some(TypographyCopy {
                text: Some("deploy north-studio"),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let edit_id = id.with("edit-value");
    let mut editable = ui
        .data_mut(|data| data.remove_temp::<String>(edit_id))
        .unwrap_or_else(|| "Edit the release title".to_owned());
    typography_actions(
        ui,
        id.with("edit"),
        TextKind::Body,
        &mut editable,
        TypographyOptions {
            width: Some(300.0),
            editable: Some(TypographyEdit {
                max_length: Some(48),
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    ui.data_mut(|data| data.insert_temp(edit_id, editable));
    let mut passage = "The release includes dashboard improvements, faster review tools, and a new design system that keeps every workspace consistent.".to_owned();
    typography_actions(
        ui,
        id.with("paragraph"),
        TextKind::Body,
        &mut passage,
        TypographyOptions {
            width: Some(300.0),
            ellipsis: Some(TypographyEllipsis {
                rows: 2,
                expandable: TypographyExpand::Collapsible,
                tooltip: true,
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    let mut path = "workspace / releases / team-announce-preview".to_owned();
    typography_actions(
        ui,
        id.with("middle"),
        TextKind::Body,
        &mut path,
        TypographyOptions {
            width: Some(240.0),
            ellipsis: Some(TypographyEllipsis {
                suffix: ".md",
                tooltip: true,
                ..Default::default()
            }),
            ..Default::default()
        },
    );
    ui.add_space(16.0);
    for (level, label) in [
        (egui_antd::HeadingLevel::One, "h1. Ant Design"),
        (egui_antd::HeadingLevel::Two, "h2. Ant Design"),
        (egui_antd::HeadingLevel::Three, "h3. Ant Design"),
        (egui_antd::HeadingLevel::Four, "h4. Ant Design"),
        (egui_antd::HeadingLevel::Five, "h5. Ant Design"),
    ] {
        typography(ui, TextKind::Heading(level), label);
    }
    ui.add_space(16.0);
    for (kind, label) in [
        (TextKind::Body, "Ant Design (default)"),
        (TextKind::Secondary, "Ant Design (secondary)"),
        (TextKind::Success, "Ant Design (success)"),
        (TextKind::Warning, "Ant Design (warning)"),
        (TextKind::Danger, "Ant Design (danger)"),
        (TextKind::Disabled, "Ant Design (disabled)"),
        (TextKind::Mark, "Ant Design (mark)"),
        (TextKind::Code, "Ant Design (code)"),
        (TextKind::Keyboard, "Ant Design (keyboard)"),
        (TextKind::Underline, "Ant Design (underline)"),
        (TextKind::Delete, "Ant Design (delete)"),
        (TextKind::Strong, "Ant Design (strong)"),
        (TextKind::Italic, "Ant Design (italic)"),
    ] {
        typography(ui, kind, label);
    }
    egui_antd::typography_link(ui, "Ant Design (Link)", "https://ant.design", true);
}

/// Tile a watermark and keep covered controls clickable. Example: a marked drawer can still be closed.
fn watermark_demo(ui: &mut Ui, id: Id, state: &mut DemoState) {
    use egui_antd::{WatermarkFont, WatermarkLine, WatermarkOptions, segmented, watermark_with};

    watermark(ui, "INTERNAL PREVIEW", |ui| {
        card(ui, "North Studio draft", |ui| {
            ui.set_min_width(330.0);
            ui.set_min_height(130.0);
            typography(ui, TextKind::Body, "Quarterly plans and milestones");
            if ui.add(Button::new("Open draft")).clicked() {
                state.count += 1;
            }
            typography(ui, TextKind::Body, format!("Draft opened: {}", state.count));
        });
    });
    let texture_id = id.with("watermark art");
    let texture = ui
        .data(|data| data.get_temp::<TextureHandle>(texture_id))
        .unwrap_or_else(|| {
            let art =
                ui.ctx()
                    .load_texture("watermark art", landscape(), egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(texture_id, art.clone()));
            art
        });
    let mut choice = usize::from(state.alternate);
    segmented(ui, &["Two lines", "Image mark"], &mut choice);
    state.alternate = choice == 1;
    let detail = WatermarkFont {
        font: FontId::proportional(12.0),
        color: Color32::from_rgba_unmultiplied(22, 119, 255, 89),
        italic: true,
        ..Default::default()
    };
    let lines = [
        WatermarkLine {
            text: "North Studio",
            font: None,
        },
        WatermarkLine {
            text: "Internal preview",
            font: Some(&detail),
        },
    ];
    watermark_with(
        ui,
        WatermarkOptions {
            lines: &lines,
            image: state.alternate.then_some(texture.id()),
            width: state.alternate.then_some(76.0),
            height: state.alternate.then_some(46.0),
            rotate: 12.0,
            gap: vec2(40.0, 32.0),
            offset: Some(vec2(29.0, 22.0)),
            ..Default::default()
        },
        |ui| {
            tile(
                ui,
                "Protected content area",
                440.0,
                154.0,
                Theme::current(ui).surface,
            );
        },
    );
    let portal = id.with("watermark portal");
    let mut active = ui.data(|data| data.get_temp::<usize>(portal)).unwrap_or(0);
    ui.horizontal(|ui| {
        for (index, label) in ["Show in Modal", "Show in Drawer", "Not Show in Drawer"]
            .into_iter()
            .enumerate()
        {
            if ui.add(Button::primary(label)).clicked() {
                active = index + 1;
            }
        }
    });
    let mut modal_open = active == 1;
    watermark(ui, "Ant Design", |ui| {
        modal_with(
            ui.ctx(),
            id.with("marked modal"),
            &mut modal_open,
            "Modal",
            DialogOptions {
                footer: Some(DialogFooter {
                    ok_label: "OK",
                    cancel_label: Some("Cancel"),
                    confirm_loading: false,
                }),
                ..Default::default()
            },
            watermark_panel,
            None,
        );
    });
    if active == 1 && !modal_open {
        active = 0;
    }
    let lines = [WatermarkLine {
        text: "Ant Design",
        font: None,
    }];
    for (choice, inherit) in [(2, true), (3, false)] {
        let mut drawer_open = active == choice;
        watermark_with(
            ui,
            WatermarkOptions {
                lines: &lines,
                inherit,
                ..Default::default()
            },
            |ui| {
                drawer(
                    ui.ctx(),
                    id.with(choice),
                    &mut drawer_open,
                    "Drawer",
                    watermark_panel,
                );
            },
        );
        if active == choice && !drawer_open {
            active = 0;
        }
    }
    ui.data_mut(|data| data.insert_temp(portal, active));
}

/// Fill the portal example with the same placeholder as the official Watermark demo.
fn watermark_panel(ui: &mut Ui) {
    tile(
        ui,
        "A mock height",
        ui.available_width(),
        300.0,
        Color32::from_gray(234),
    );
}

/// Paint a labeled colored block used by the layout demos.
fn tile(ui: &mut Ui, label: &str, width: f32, height: f32, fill: Color32) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(width.max(1.0), height.max(1.0)), Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, label));
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    painter.rect(
        rect,
        4,
        fill,
        Stroke::new(1.0, Theme::LIGHT.border),
        StrokeKind::Inside,
    );
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(14.0),
        Theme::LIGHT.text,
    );
}
