use std::{cell::Cell, collections::BTreeSet};

use egui::{Align, Frame, Key, Layout, Margin, ScrollArea, Ui};
use egui_antd::{
    IconStyle, InlineMenuOptions, Input, MenuEntry, MenuPresentation, OfficialIcon, PopupTrigger,
    Size, TabBar, TabBarExtras, TabEvent, TabItem, TabNode, TabReorder, TabsMore, TabsMorePopup,
    TabsOptions, TextKind, Theme, ThemeMetrics, inline_menu_with, paint_text, tabs_with,
    typography,
};

/// Show the Ant Design search example. Example: search for Tab-29 and press Down then Enter.
pub(super) fn searchable_tabs(ui: &mut Ui) {
    let instance = ui.scope_id().with("searchable-tabs");
    let active = ui
        .data(|data| data.get_temp::<usize>(instance))
        .unwrap_or(1);
    let labels: Vec<_> = (0..30).map(|index| format!("Tab-{index}")).collect();
    let items: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| TabItem {
            disabled: index == 28,
            ..TabItem::new(label, label)
        })
        .collect();
    let render = |ui: &mut Ui, popup: &mut TabsMorePopup<'_>| {
        search_popup(ui, popup, &labels[active]);
    };
    let (_, event) = tabs_with(
        ui,
        &items,
        Some(&labels[active]),
        TabsOptions {
            more: TabsMore {
                triggers: &[PopupTrigger::Click],
                popup_render: Some(&render),
                ..Default::default()
            },
            ..Default::default()
        },
        TabBarExtras::default(),
        |ui, key| typography(ui, TextKind::Body, format!("Content of tab {}", &key[4..])),
    );
    if let Some(TabEvent::Select(key)) = event
        && let Some(index) = labels.iter().position(|label| label == key)
    {
        ui.data_mut(|data| data.insert_temp(instance, index));
        ui.ctx().request_repaint();
    }
}

/// Show the official drag example. Example: drag Tab 1 onto Tab 3 to move it to the end.
pub(super) fn reorderable_tabs(ui: &mut Ui) {
    let id = ui.scope_id().with("reorderable-tabs");
    let (mut items, mut active) = ui
        .data(|data| data.get_temp::<([TabItem<'static>; 3], &'static str)>(id))
        .unwrap_or((
            [
                TabItem::new("1", "Tab 1"),
                TabItem::new("2", "Tab 2"),
                TabItem::new("3", "Tab 3"),
            ],
            "1",
        ));
    let movement = Cell::new(None);
    let render_bar = |ui: &mut Ui, bar: &mut TabBar<'_, '_>| bar.default_bar(ui);
    let render_node = |ui: &mut Ui, node: TabNode<'_>, default: &mut dyn FnMut(&mut Ui)| {
        if node.dragging {
            ui.painter()
                .rect_filled(node.rect, 0, Theme::current(ui).primary.background);
        }
        default(ui);
    };
    let on_reorder = |change: TabReorder<'_>| {
        if let Some(from) = items.iter().position(|item| item.key == change.key)
            && let Some(to) = items.iter().position(|item| item.key == change.over)
        {
            movement.set(Some((from, to)));
        }
    };
    let (_, event) = tabs_with(
        ui,
        &items,
        Some(active),
        TabsOptions {
            render_tab_bar: Some(&render_bar),
            render_tab_node: Some(&render_node),
            on_tab_reorder: Some(&on_reorder),
            ..Default::default()
        },
        TabBarExtras::default(),
        |ui, key| typography(ui, TextKind::Body, format!("Content of Tab Pane {key}")),
    );
    if let Some(TabEvent::Select(key)) = event {
        active = key;
        ui.ctx().request_repaint();
    }
    if let Some((from, to)) = movement.get() {
        if from < to {
            items[from..=to].rotate_left(1);
        } else {
            items[to..=from].rotate_right(1);
        }
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, (items, active)));
}

/// Render a search field and the matching hidden tabs. Example: typing 28 keeps Tab-28 disabled.
fn search_popup(ui: &mut Ui, popup: &mut TabsMorePopup<'_>, active: &str) {
    let width = 200.0_f32.min(ui.ctx().content_rect().width());
    ui.set_width(width);
    ui.spacing_mut().item_spacing.y = 0.0;
    let id = ui.scope_id().with("tab-search");
    let mut query = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_default();
    let arrow =
        ui.input(|input| input.key_pressed(Key::ArrowDown) || input.key_pressed(Key::ArrowUp));
    let theme = Theme::current(ui);
    let field = Frame::new()
        .inner_margin(Margin::symmetric(12, 8))
        .show(ui, |ui| {
            let mut input = Input::new(&mut query)
                .width(ui.available_width())
                .placeholder("Search tabs...")
                .allow_clear("Clear tab search");
            if let Some(icon) = OfficialIcon::find("search", IconStyle::Outlined) {
                input = input.prefix_icon(icon);
            }
            ui.add(input)
        });
    ui.ctx()
        .accesskit_node_builder(field.inner.id, |node| node.set_label("Search tabs..."));
    if popup.focus_requested {
        field.inner.request_focus();
    }
    ui.painter().hline(
        field.response.rect.x_range(),
        field.response.rect.bottom(),
        (1.0, theme.border),
    );
    let needle = query.to_lowercase();
    let matching: Vec<_> = popup
        .items()
        .filter(|item| item.label.to_lowercase().contains(&needle))
        .collect();
    let menu_id = id.with("results");
    if arrow
        && field.inner.has_focus()
        && let Some(first) = matching.iter().find(|item| !item.disabled)
    {
        // Start menu navigation on the first enabled match after the input consumes its key.
        ui.memory_mut(|memory| {
            memory.request_focus(menu_id.with(first.key));
            memory.move_focus(Default::default());
        });
    }
    if matching.is_empty() {
        Frame::new().inner_margin(Margin::same(12)).show(ui, |ui| {
            ui.with_layout(Layout::top_down(Align::Center), |ui| {
                paint_text(
                    ui,
                    "No matching tabs",
                    ThemeMetrics::current(ui).font(Size::Middle),
                    theme.muted,
                );
            });
        });
    } else {
        let entries: Vec<_> = matching
            .iter()
            .map(|item| MenuEntry::Item {
                key: item.key,
                label: item.label,
                icon: None,
                disabled: item.disabled,
                danger: false,
            })
            .collect();
        // The menu paints its own rows. The scroll viewport only clips and routes scrolling.
        let result = ScrollArea::vertical()
            .max_height(300.0)
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(ui, |ui| {
                ui.spacing_mut().scroll.fade.strength = 0.0;
                inline_menu_with(
                    ui,
                    menu_id,
                    &entries,
                    &BTreeSet::from([active.to_owned()]),
                    &BTreeSet::new(),
                    InlineMenuOptions {
                        width,
                        indent: 16.0,
                        ..Default::default()
                    },
                    MenuPresentation::default(),
                )
            });
        if let Some(click) = result.inner.click {
            popup.select(click.key);
            query.clear();
        }
    }
    ui.data_mut(|data| data.insert_temp(id, query));
}
