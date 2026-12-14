use std::collections::BTreeSet;

use egui::{
    Color32, Frame, Layout, Rect, Response, Sense, Stroke, Ui, UiBuilder, WidgetInfo, pos2, vec2,
};
use egui_antd::{
    AffixOptions, AnchorAffixOptions, AnchorItem, BreadcrumbEvent, BreadcrumbItem,
    BreadcrumbOptions, Button, ButtonVariant, DropdownMenuOptions, DropdownOptions,
    DropdownTrigger, IconPlacement, IconStyle, MenuEntry, OfficialIcon, Size, TabBarExtras,
    TextKind, ThemeMetrics, active_anchor_with_offsets, affix_in_scroll, anchor_items,
    breadcrumb_with, dropdown_menu, paint_text, scroll_to_anchor_with_offset, typography,
};

/// Show explicit placement controls. Example: the start tab bar is left of its content.
pub fn tabs_placement_sample(ui: &mut Ui) {
    use egui_antd::{
        RadioButtonItem, TabEvent, TabItem, TabPlacement, TabsOptions, radio_buttons, tabs_with,
    };

    let id = ui.make_persistent_id("official tab placement");
    let (mut placement, mut active) = ui
        .data(|data| data.get_temp::<(usize, &'static str)>(id))
        .unwrap_or((2, "1"));
    let choices = ["top", "bottom", "start", "end"].map(RadioButtonItem::new);
    ui.horizontal_wrapped(|ui| {
        typography(ui, TextKind::Body, "Tab placement:");
        radio_buttons(
            ui,
            id.with("placement"),
            "Tab placement",
            &choices,
            &mut placement,
            Default::default(),
        );
    });
    ui.add_space(24.0);
    let tabs = [
        TabItem::new("1", "Tab 1"),
        TabItem::new("2", "Tab 2"),
        TabItem::new("3", "Tab 3"),
    ];
    let placements = [
        TabPlacement::Top,
        TabPlacement::Bottom,
        TabPlacement::Start,
        TabPlacement::End,
    ];
    if let (_, Some(TabEvent::Select(key))) = tabs_with(
        ui,
        &tabs,
        Some(active),
        TabsOptions {
            placement: placements[placement],
            ..Default::default()
        },
        TabBarExtras::default(),
        |ui, key| typography(ui, TextKind::Body, format!("Content of Tab {key}")),
    ) {
        active = key;
    }
    ui.data_mut(|data| data.insert_temp(id, (placement, active)));
}

/// State shared by the inline and floating views of the Menu mode example.
#[derive(Clone)]
struct MenuModeSample {
    /// Whether submenus open as floating panels.
    vertical: bool,
    /// Whether the menu uses its dark palette.
    dark: bool,
    /// Active destinations shared between modes.
    selected: BTreeSet<String>,
    /// Expanded branches that return when inline mode resumes.
    inline_open: BTreeSet<String>,
    /// Open floating branches for the current visit.
    floating_open: BTreeSet<String>,
}

/// Draw the Menu mode and theme switches. Example: restore the inline branch after selecting from its floating submenu.
pub fn menu_mode_sample(ui: &mut Ui) {
    use egui_antd::{
        DividerOptions, InlineMenuOptions, MenuOptions, MenuPresentation, MenuTheme, divider_with,
        inline_menu_with, menu_with, switch,
    };

    let id = ui.make_persistent_id("official Menu mode");
    let mut state = ui
        .data(|data| data.get_temp::<MenuModeSample>(id))
        .unwrap_or_else(|| MenuModeSample {
            vertical: false,
            dark: false,
            selected: BTreeSet::from(["1".into()]),
            inline_open: BTreeSet::from(["sub1".into()]),
            floating_open: BTreeSet::new(),
        });
    let previous_mode = state.vertical;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        switch(ui, "Change Mode", &mut state.vertical);
        divider_with(
            ui,
            DividerOptions {
                vertical: true,
                ..Default::default()
            },
        );
        switch(ui, "Change Style", &mut state.dark);
    });
    if state.vertical != previous_mode {
        // The floating popup closes across a mode change while the inline tree keeps its expansion.
        state.floating_open.clear();
    }
    ui.add_space(22.0);
    let icon = |name| OfficialIcon::find(name, IconStyle::Outlined);
    let leaf = |key, label, glyph| MenuEntry::Item {
        key,
        label,
        icon: icon(glyph),
        disabled: false,
        danger: false,
    };
    let entries = [
        leaf("1", "Navigation One", "mail"),
        leaf("2", "Navigation Two", "calendar"),
        MenuEntry::SubMenu {
            key: "sub1",
            label: "Navigation Two",
            icon: icon("appstore"),
            disabled: false,
            children: &[
                MenuEntry::item("3", "Option 3"),
                MenuEntry::item("4", "Option 4"),
                MenuEntry::SubMenu {
                    key: "sub1-2",
                    label: "Submenu",
                    icon: None,
                    disabled: false,
                    children: &[
                        MenuEntry::item("5", "Option 5"),
                        MenuEntry::item("6", "Option 6"),
                    ],
                },
            ],
        },
        MenuEntry::SubMenu {
            key: "sub2",
            label: "Navigation Three",
            icon: icon("setting"),
            disabled: false,
            children: &[
                MenuEntry::item("7", "Option 7"),
                MenuEntry::item("8", "Option 8"),
                MenuEntry::item("9", "Option 9"),
                MenuEntry::item("10", "Option 10"),
            ],
        },
        leaf("link", "Ant Design", "link"),
    ];
    let presentation = MenuPresentation {
        theme: Some(if state.dark {
            MenuTheme::Dark
        } else {
            MenuTheme::Light
        }),
        ..Default::default()
    };
    let changes = if state.vertical {
        menu_with(
            ui,
            id,
            &entries,
            &state.selected,
            MenuOptions {
                open_keys: Some(&state.floating_open),
                ..Default::default()
            },
            presentation,
        )
    } else {
        inline_menu_with(
            ui,
            id,
            &entries,
            &state.selected,
            &state.inline_open,
            InlineMenuOptions::default(),
            presentation,
        )
    };
    if let Some(selection) = changes.selection {
        state.selected = selection.selected_keys;
    }
    if let Some(next) = changes.open_keys {
        if state.vertical {
            state.floating_open = next;
        } else {
            state.inline_open = next;
        }
    }
    if changes.click.is_some_and(|click| click.key == "link") {
        ui.ctx().open_url(egui::OpenUrl {
            url: "https://ant.design".into(),
            new_tab: true,
        });
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Open a gallery example from the navigation selector.
pub fn choose(ui: &mut Ui, items: &[&str]) -> usize {
    let id = ui.make_persistent_id(("navigation examples", items[0]));
    let mut selected = ui.data(|data| data.get_temp::<usize>(id)).unwrap_or(0);
    if let Some(next) = egui_antd::dropdown(ui, items[selected], items) {
        selected = next;
        ui.data_mut(|data| data.insert_temp(id, next));
    }
    selected
}

/// Provide a fixed highlight while the document's pointer and keyboard links stay active.
pub fn fixed_anchor(ui: &mut Ui) {
    const CHILDREN: &[AnchorItem<'_>] = &[
        AnchorItem::new("anchor-props", "#anchor-props", "Anchor Props"),
        AnchorItem::new("link-props", "#link-props", "Link Props"),
    ];
    let items = [
        AnchorItem::new("basic", "#anchor-demo-basic", "Basic demo"),
        AnchorItem::new("static", "#anchor-demo-static", "Static demo"),
        AnchorItem {
            children: CHILDREN,
            ..AnchorItem::new("api", "#api", "API")
        },
    ];
    let id = ui.make_persistent_id("fixed anchor");
    anchor_items(ui, id, &items, Some("#anchor-demo-static"));
}

/// Navigate a scrollable document and replace the host's current history entry.
pub fn replacing_anchor(ui: &mut Ui, styled: bool) {
    const ITEMS: [AnchorItem<'static>; 3] = [
        AnchorItem::new("part-1", "#part-1", "Part 1"),
        AnchorItem::new("part-2", "#part-2", "Part 2"),
        AnchorItem::new("part-3", "#part-3", "Part 3"),
    ];
    let id = ui.make_persistent_id(("replace anchor", styled));
    let (mut active, mut history, mut offset) = ui
        .data(|data| data.get_temp::<(usize, [&'static str; 2], Option<f32>)>(id))
        .unwrap_or((0, ["#overview", "#part-1"], None));
    let width = ui.available_width();
    let height = 260.0;
    ui.horizontal_top(|ui| {
        let document_width = (width * 0.65).floor();
        let mut scroll = egui::ScrollArea::vertical()
            .id_salt(id)
            .max_width(document_width)
            .max_height(height)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden);
        if let Some(position) = offset.take() {
            scroll = scroll.vertical_scroll_offset(position);
        }
        let output = scroll.show(ui, |ui| {
            ui.spacing_mut().scroll.fade.strength = 0.0;
            ui.spacing_mut().item_spacing.y = 0.0;
            // ScrollArea preserves its parent's layout. The document sections must stack vertically.
            ui.vertical(|ui| {
                for tone in [Color32::RED, Color32::GREEN, Color32::BLUE] {
                    let (_, section) = ui.allocate_space(vec2(document_width, height));
                    ui.painter().rect_filled(
                        section,
                        0,
                        tone.gamma_multiply(if styled { 0.08 } else { 0.02 }),
                    );
                }
            });
        });
        active = (output.state.clamped_offset().y / height + 0.02).floor() as usize;
        Frame::new()
            .fill(if styled {
                Color32::from_rgb(255, 253, 242)
            } else {
                Color32::TRANSPARENT
            })
            .show(ui, |ui| {
                ui.set_min_size(vec2(width * 0.29, height));
                if let Some(clicked) = anchor_items(
                    ui,
                    id.with("links"),
                    &ITEMS,
                    Some(ITEMS[active.min(2)].href),
                ) {
                    active = ITEMS
                        .iter()
                        .position(|item| item.key == clicked.key)
                        .unwrap_or(0);
                    history[1] = clicked.href;
                    offset = Some(active as f32 * height);
                    ui.ctx().request_repaint();
                }
            });
    });
    // This state belongs to the host router. Replacing a link leaves the previous history slot intact.
    ui.data_mut(|data| data.insert_temp(id, (active, history, offset)));
}

/// Read the current and previous host history entries for this document.
pub fn anchor_history(ui: &Ui, styled: bool) -> Option<[&'static str; 2]> {
    let id = ui.make_persistent_id(("replace anchor", styled));
    ui.data(|data| data.get_temp::<(usize, [&'static str; 2], Option<f32>)>(id))
        .map(|(_, history, _)| history)
}

/// Navigate a document with fixed content over its first 30% of height. Example: Part 2 lands below the top block.
pub fn offset_anchor(ui: &mut Ui) -> (Rect, [Rect; 3]) {
    const ITEMS: [AnchorItem<'static>; 3] = [
        AnchorItem::new("part-1", "#part-1", "Part 1"),
        AnchorItem::new("part-2", "#part-2", "Part 2"),
        AnchorItem::new("part-3", "#part-3", "Part 3"),
    ];
    let id = ui.make_persistent_id("anchor target offset");
    let height = ui.available_height().min(ui.ctx().content_rect().height());
    let (_, viewport) = ui.allocate_space(vec2(ui.available_width(), height));
    let mut document = viewport;
    document.max.x = viewport.left() + viewport.width() * 0.75;
    let mut header = document;
    header.max.y = header.top() + height * 0.3;
    let mut side = viewport;
    side.min.x = document.right();
    let options = AnchorAffixOptions {
        target_offset: Some(header.height()),
        ..Default::default()
    };
    let mut anchor = ui.new_child(
        UiBuilder::new()
            .id_salt(id.with("directory"))
            .max_rect(side)
            .layout(Layout::top_down(egui::Align::Min)),
    );
    let selected = ui.data(|data| data.get_temp::<&'static str>(id));
    let clicked = anchor_items(&mut anchor, id.with("links"), &ITEMS, selected);

    let mut body = ui.new_child(
        UiBuilder::new()
            .id_salt(id.with("document"))
            .max_rect(document)
            .layout(Layout::top_down(egui::Align::Min)),
    );
    body.spacing_mut().item_spacing.y = 0.0;
    body.spacing_mut().scroll.fade.strength = 0.0;
    let font = ThemeMetrics::current(ui).font(Size::Middle);
    let output = egui::ScrollArea::vertical()
        .id_salt(id.with("scroll"))
        .max_height(height)
        .min_scrolled_height(height)
        .animated(false)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut body, |ui| {
            ui.add_space(header.height());
            std::array::from_fn::<_, 3, _>(|index| {
                let item = ITEMS[index];
                let section = Rect::from_min_size(ui.cursor().min, vec2(document.width(), height));
                let tone = [Color32::RED, Color32::GREEN, Color32::BLUE][index];
                ui.painter()
                    .rect_filled(section, 0, tone.gamma_multiply(0.02));
                let title = typography(ui, TextKind::Body, item.title);
                if clicked.is_some_and(|clicked| clicked.key == item.key) {
                    scroll_to_anchor_with_offset(ui, &title, options.scroll_offset(item));
                }
                ui.add_space(height - title.rect.height());
                title.rect
            })
        });
    let scroll_top = output.state.clamped_offset().y;
    let positions = std::array::from_fn::<_, 3, _>(|index| header.height() + height * index as f32);
    let active = clicked.map(|item| item.href).or_else(|| {
        active_anchor_with_offsets(&positions, scroll_top, header.height(), &[], 5.0)
            .map(|index| ITEMS[index].href)
    });
    if active != selected {
        ui.data_mut(|data| {
            data.remove_temp::<&'static str>(id);
            if let Some(active) = active {
                data.insert_temp(id, active);
            }
        });
        ui.ctx().request_repaint();
    }

    // The fixed block paints over the scrolling document without affecting its target positions.
    ui.painter()
        .rect_filled(header, 0, Color32::from_black_alpha(217));
    let mut top = ui.new_child(UiBuilder::new().id_salt(id.with("fixed")).max_rect(header));
    paint_text(&mut top, "Fixed Top Block", font, Color32::WHITE);
    (header, output.inner)
}

/// Show default and parameterized trails. Example: :id is displayed as 1 and activates the supplied href.
pub fn breadcrumb_sample(ui: &mut Ui, with_params: bool) -> Option<BreadcrumbEvent<'static>> {
    if with_params {
        breadcrumb_with(
            ui,
            &[
                BreadcrumbItem::page("Users"),
                BreadcrumbItem::link(":id", ""),
            ],
            BreadcrumbOptions {
                params: &[("id", "1")],
                ..Default::default()
            },
            |_| None,
        )
    } else {
        breadcrumb_with(
            ui,
            &[
                BreadcrumbItem::page("Home"),
                BreadcrumbItem::link("Application Center", ""),
                BreadcrumbItem::link("Application List", ""),
                BreadcrumbItem::page("An Application"),
            ],
            BreadcrumbOptions::default(),
            |_| None,
        )
    }
}

/// Draw the official Affix scroll target and expose its edge transitions to the caller.
pub fn affix_sample(ui: &mut Ui, target_mode: bool) -> (bool, usize) {
    let id = ui.make_persistent_id(("affix example", target_mode));
    let width = ui.available_width();
    let height = if target_mode { 100.0 } else { 330.0 };
    let target = Rect::from_min_size(ui.cursor().min, vec2(width, height));
    if target_mode {
        ui.painter().rect_stroke(
            target,
            0,
            Stroke::new(1.0, Color32::from_rgb(22, 119, 255)),
            egui::StrokeKind::Outside,
        );
    }
    let mut changes = ui
        .data(|data| data.get_temp::<usize>(id))
        .unwrap_or_default();
    ui.spacing_mut().scroll.fade.strength = 0.0;
    let outcome = egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(height)
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.set_min_width(width);
            if !target_mode {
                ui.add_space(180.0);
            }
            let affix = affix_in_scroll(
                ui,
                id.with("button"),
                vec2(256.0, 32.0),
                AffixOptions {
                    target: Some(target),
                    offset_top: Some(if target_mode { 0.0 } else { 120.0 }),
                    offset_bottom: None,
                },
                |ui| {
                    ui.add(if target_mode {
                        Button::primary("Fixed at the top of container")
                    } else {
                        Button::new("120px to affix top")
                    })
                },
            );
            ui.add_space(900.0);
            affix
        });
    changes += usize::from(outcome.inner.changed);
    ui.data_mut(|data| data.insert_temp(id, changes));
    (outcome.inner.affixed, changes)
}

/// Move the top and bottom Affix offsets independently. Example: clicking "Affix bottom" adds ten points.
pub fn affix_basic(ui: &mut Ui) {
    let id = ui.make_persistent_id("dynamic Affix offsets");
    let mut offsets = ui
        .data(|data| data.get_temp::<[f32; 2]>(id))
        .unwrap_or([100.0; 2]);
    let width = ui.available_width();
    let target = Rect::from_min_size(ui.cursor().min, vec2(width, 510.0));
    ui.spacing_mut().scroll.fade.strength = 0.0;
    egui::ScrollArea::vertical()
        .id_salt(id)
        .max_height(target.height())
        .min_scrolled_height(target.height())
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(ui, |ui| {
            ui.set_min_width(width);
            ui.add_space(275.0);
            for (index, label) in ["Affix top", "Affix bottom"].into_iter().enumerate() {
                let output = affix_in_scroll(
                    ui,
                    id.with(index),
                    vec2(128.0, 32.0),
                    AffixOptions {
                        target: Some(target),
                        offset_top: (index == 0).then_some(offsets[index]),
                        offset_bottom: (index == 1).then_some(offsets[index]),
                    },
                    |ui| ui.add(Button::primary(label)),
                );
                if output.inner.clicked() {
                    offsets[index] += 10.0;
                }
                ui.add_space(if index == 0 { 142.0 } else { 700.0 });
            }
        });
    ui.data_mut(|data| data.insert_temp(id, offsets));
}

/// Provide the shared Dropdown trigger with its default chevron.
fn trigger(ui: &mut Ui, label: &str, primary: bool) -> Response {
    let icon = OfficialIcon::find("down", IconStyle::Outlined).expect("down icon");
    let button = if primary {
        Button::primary(label)
    } else {
        Button::new(label)
    };
    ui.add(button.icon(icon, IconPlacement::End))
}

/// Open linked and disabled Dropdown items with a divider between them.
pub fn dropdown_items(ui: &mut Ui) {
    let icon = OfficialIcon::find("down", IconStyle::Outlined).expect("down icon");
    let response = ui.add(
        Button::new("Hover me")
            .variant(ButtonVariant::Link)
            .icon(icon, IconPlacement::End),
    );
    let entries = [
        MenuEntry::item("0", "1st menu item"),
        MenuEntry::item("1", "2nd menu item"),
        MenuEntry::Divider,
        MenuEntry::Item {
            key: "3",
            label: "3rd menu item (disabled)",
            icon: None,
            disabled: true,
            danger: false,
        },
    ];
    if let Some(click) =
        dropdown_menu(ui, &response, &entries, DropdownMenuOptions::default()).click
    {
        let destination = if click.key == "0" {
            "https://www.antgroup.com"
        } else {
            "https://www.aliyun.com"
        };
        ui.ctx().open_url(egui::OpenUrl {
            url: destination.into(),
            new_tab: true,
        });
    }
}

/// Show hover and click variants of the semantic Dropdown styling.
pub fn dropdown_styles(ui: &mut Ui) {
    use egui_antd::{DropdownItem, DropdownSelection, dropdown_on};
    let items = [
        DropdownItem::new("Profile"),
        DropdownItem {
            icon: OfficialIcon::find("setting", IconStyle::Outlined),
            ..DropdownItem::new("Settings")
        },
        DropdownItem {
            icon: OfficialIcon::find("logout", IconStyle::Outlined),
            danger: true,
            ..DropdownItem::new("Logout")
        },
    ];
    for (label, primary) in [("Object Style", false), ("Function Style", true)] {
        let response = trigger(ui, label, primary);
        dropdown_on(
            ui,
            &response,
            &items,
            DropdownOptions {
                trigger: if primary {
                    DropdownTrigger::Click
                } else {
                    DropdownTrigger::Hover
                },
                ..Default::default()
            },
            None,
            DropdownSelection::None,
            Some(&mut |ui, menu| {
                Frame::new()
                    .fill(Color32::WHITE)
                    .inner_margin(2)
                    .corner_radius(if primary { 8 } else { 4 })
                    .stroke(Stroke::new(
                        1.0,
                        if primary {
                            Color32::from_rgb(24, 144, 255)
                        } else {
                            Color32::from_gray(217)
                        },
                    ))
                    .show(ui, |ui| menu(ui));
            }),
        );
        ui.add_space(20.0);
    }
}

/// Paragraph available to native range selection.
const PARAGRAPH: &str = "Select any text in this paragraph to open a Dropdown menu near the selection. This is useful for actions such as masking sensitive words, marking entities, or searching the selected keyword. Example data: Alice, phone 13800138000, ID 110101199001011234.";

/// Open the selected-text menu from the measured native range after pointer release.
pub fn dropdown_selection(ui: &mut Ui) {
    let id = ui.make_persistent_id("selection dropdown");
    let (mut range, mut open, mut outcome) = ui
        .data(|data| data.get_temp::<(Option<(usize, usize)>, bool, String)>(id))
        .unwrap_or_default();
    let width = ui.available_width();
    Frame::new()
        .fill(Color32::from_gray(245))
        .corner_radius(8)
        .inner_margin(24)
        .show(ui, |ui| {
            let mut job = egui::text::LayoutJob::default();
            let mut format = egui::text::TextFormat::simple(
                egui::FontId::proportional(14.0),
                Color32::from_gray(31),
            );
            format.line_height = Some(22.0);
            job.wrap.max_width = (width - 48.0).max(1.0);
            job.append(PARAGRAPH, 0.0, format.clone());
            let galley = ui.fonts_mut(|fonts| fonts.layout_job(job.clone()));
            let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::click_and_drag());
            response.widget_info(|| WidgetInfo::labeled(egui::Role::Label, true, PARAGRAPH));
            let (press, cursor, released) = ui.input(|input| {
                (
                    input.pointer.press_origin(),
                    input.pointer.interact_pos(),
                    input.pointer.any_released(),
                )
            });
            if response.drag_started() {
                if let Some(origin) = press {
                    let start = usize::from(galley.cursor_from_pos(origin - rect.min).index);
                    range = Some((start, start));
                }
                open = false;
            }
            if (response.dragged() || response.drag_stopped())
                && let (Some((start, _)), Some(pointer)) = (range, cursor)
            {
                let end = usize::from(galley.cursor_from_pos(pointer - rect.min).index);
                range = Some((start, end));
                open = released && start != end;
            }
            let selected = range
                .filter(|(start, end)| start != end)
                .map(|(start, end)| (start.min(end), start.max(end)));
            let mut anchor_rect = Rect::NOTHING;
            if let Some((start, end)) = selected {
                let first = galley
                    .pos_from_cursor(egui::text::CCursor::new(start))
                    .translate(rect.min.to_vec2());
                let last = galley
                    .pos_from_cursor(egui::text::CCursor::new(end))
                    .translate(rect.min.to_vec2());
                anchor_rect = first.union(last);
                // The galley keeps its measured wrapping. Apply selection only to its paint sections.
                let mut selected_format = format.clone();
                selected_format.background = Color32::from_rgb(186, 224, 255);
                let before = PARAGRAPH.chars().take(start).collect::<String>();
                let selected = PARAGRAPH
                    .chars()
                    .skip(start)
                    .take(end - start)
                    .collect::<String>();
                let after = PARAGRAPH.chars().skip(end).collect::<String>();
                job.text.clear();
                job.sections.clear();
                job.append(&before, 0.0, format.clone());
                job.append(&selected, 0.0, selected_format);
                job.append(&after, 0.0, format);
            }
            let painted = ui.fonts_mut(|fonts| fonts.layout_job(job));
            ui.painter().galley(rect.min, painted, Color32::PLACEHOLDER);
            if open && let Some((start, end)) = selected {
                let point = Rect::from_center_size(
                    pos2(anchor_rect.center().x, anchor_rect.bottom() + 4.0),
                    vec2(1.0, 1.0),
                );
                let anchor = ui.interact(point, id.with("selection anchor"), Sense::hover());
                let items = [
                    MenuEntry::item("mask", "Mask keyword"),
                    MenuEntry::item("mark", "Mark keyword"),
                    MenuEntry::item("search", "Search keyword"),
                ];
                let changes = dropdown_menu(
                    ui,
                    &anchor,
                    &items,
                    DropdownMenuOptions {
                        popup: DropdownOptions {
                            triggers: Some(&[]),
                            placement: egui::RectAlign::BOTTOM,
                            ..Default::default()
                        },
                        open: Some(open),
                        ..Default::default()
                    },
                );
                if let Some(action) = &changes.click {
                    let title = match action.key {
                        "mask" => "Mask keyword",
                        "mark" => "Mark keyword",
                        _ => "Search keyword",
                    };
                    let text = PARAGRAPH
                        .chars()
                        .skip(start)
                        .take(end - start)
                        .collect::<String>();
                    outcome = format!("{title}: {}", text.trim());
                }
                if changes.open_change.is_some_and(|change| !change.open) || changes.click.is_some()
                {
                    open = false;
                    range = None;
                    ui.ctx().request_repaint();
                }
            }
        });
    if !outcome.is_empty() {
        paint_text(
            ui,
            &outcome,
            egui::FontId::proportional(14.0),
            Color32::from_gray(31),
        );
    }
    ui.data_mut(|data| data.insert_temp(id, (range, open, outcome)));
}
