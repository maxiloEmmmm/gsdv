use std::collections::BTreeSet;

use egui::{Id, Key, Popup, PopupCloseBehavior, Ui};

use crate::{
    Button, ButtonColor, ButtonVariant, IconStyle, Input, OfficialIcon, Size, checkbox,
    checkbox_with, radio, selection::picker_popup_frame,
};

use super::data_text;

/// Named value shown in a column filter.
pub struct TableFilterOption<'a> {
    /// User-visible choice.
    pub label: &'a str,
    /// Stable value passed to the predicate.
    pub value: &'a str,
}

/// A branch or value in a column filter tree.
pub struct TableFilterNode<'a> {
    /// Visible node title.
    pub label: &'a str,
    /// Value reported for a selected node. Groups may derive their values from descendants.
    pub value: Option<&'a str>,
    /// Nested filter nodes.
    pub children: &'a [TableFilterNode<'a>],
}

/// Visible controls for a column filter popup.
pub enum TableFilterPanel<'a> {
    /// Render the column's flat list of options.
    Menu,
    /// Render nested, checkable filter groups.
    Tree(&'a [TableFilterNode<'a>]),
    /// Draw a custom panel with mutable pending values and search text.
    Custom(fn(&mut Ui, &mut BTreeSet<String>, &mut String) -> TableFilterAction),
    /// Draw custom controls with a caller-selected table header icon.
    CustomWithIcon {
        /// Custom draft editor. Example: a text field with Search and Reset.
        render: fn(&mut Ui, &mut BTreeSet<String>, &mut String) -> TableFilterAction,
        /// Official icon for the filter's open action.
        icon: OfficialIcon,
    },
}

/// An action returned by a custom column filter panel.
pub enum TableFilterAction {
    /// Continue editing the draft.
    None,
    /// Apply current choices and optionally keep the popup open.
    Confirm {
        /// Close the popup after applying.
        close: bool,
    },
    /// Clear the draft and optionally apply and close.
    Reset {
        /// Apply the cleared values immediately.
        confirm: bool,
        /// Close the popup after resetting.
        close: bool,
    },
    /// Close the popup without changing the committed filter.
    Close,
}

/// Checkbox or radio filtering for a table column.
pub struct TableFilter<'a, Row> {
    /// Choices in display order.
    pub options: &'a [TableFilterOption<'a>],
    /// Use the ordinary menu, a nested tree, or caller-provided controls.
    pub panel: TableFilterPanel<'a>,
    /// Whether several values may be selected within the column.
    pub multiple: bool,
    /// Whether to include a field that searches the option labels.
    pub searchable: bool,
    /// Whether closing the menu applies pending choices.
    pub apply_on_close: bool,
    /// Checks whether one active value matches a record.
    pub matches: fn(&Row, &str) -> bool,
}

/// Filter choices retained while a menu is open.
#[derive(Clone, Default)]
struct FilterDraft {
    /// Copy of the committed selection when editing started.
    original: BTreeSet<String>,
    /// Uncommitted selections.
    values: BTreeSet<String>,
    /// Search text scoped to this menu.
    query: String,
    /// Current popup visibility.
    open: bool,
}

impl<Row> TableFilter<'_, Row> {
    /// Open or edit a column filter. Example: selecting Design and clicking OK returns `{"design"}`.
    pub(crate) fn show(
        &self,
        ui: &mut Ui,
        id: Id,
        title: &str,
        active: Option<&BTreeSet<String>>,
    ) -> Option<BTreeSet<String>> {
        let active = active.filter(|values| !values.is_empty());
        let name = format!("Filter {title}");
        let (custom, icon) = match self.panel {
            TableFilterPanel::CustomWithIcon { render, icon } => (Some(render), Some(icon)),
            TableFilterPanel::Custom(render) => (Some(render), None),
            _ => (None, None),
        };
        let icon = icon.or_else(|| OfficialIcon::find("filter", IconStyle::Filled));
        let button = icon.map_or_else(
            || Button::new(name.clone()),
            |icon| Button::icon_only(name.clone(), icon),
        );
        let trigger = ui.add(button.size(Size::Small).variant(ButtonVariant::Text).color(
            if active.is_some() {
                ButtonColor::Primary
            } else {
                ButtonColor::Default
            },
        ));
        let mut draft = ui
            .data_mut(|data| data.remove_temp::<FilterDraft>(id))
            .unwrap_or_default();
        if draft.original.iter().ne(active.into_iter().flatten()) {
            // A host-controlled reset can happen while the popup is open. Discard pending
            // picks when its committed source has changed so closing cannot restore old values.
            draft.original = active.cloned().unwrap_or_default();
            draft.values.clone_from(&draft.original);
        }
        let was_open = draft.open;
        if trigger.clicked() {
            draft.open = !draft.open;
        }
        let mut confirm = false;
        let mut discard = false;
        let popup = Popup::from_response(&trigger)
            .id(id)
            .open_bool(&mut draft.open)
            .frame(picker_popup_frame(ui).inner_margin(8))
            .close_behavior(PopupCloseBehavior::IgnoreClicks)
            .show(|ui| {
                let layer = ui.layer_id();
                crate::stacking::register(
                    ui.ctx(),
                    layer,
                    Some(trigger.layer_id),
                    crate::stacking::PopupType::SelectLike,
                );
                if let Some(render) = custom {
                    let ctx = ui.ctx().clone();
                    let action = crate::stacking::scoped_parent(&ctx, layer, || {
                        render(ui, &mut draft.values, &mut draft.query)
                    });
                    match action {
                        TableFilterAction::None => {}
                        TableFilterAction::Confirm { close } => {
                            confirm = true;
                            if close {
                                ui.close();
                            }
                        }
                        TableFilterAction::Reset {
                            confirm: apply,
                            close,
                        } => {
                            draft.values.clear();
                            draft.query.clear();
                            confirm = apply;
                            discard = !apply;
                            if close {
                                ui.close();
                            }
                        }
                        TableFilterAction::Close => {
                            discard = true;
                            ui.close();
                        }
                    }
                    return;
                }
                if self.searchable {
                    let name = format!("Search {title} filters");
                    ui.add(
                        Input::new(&mut draft.query)
                            .size(Size::Small)
                            .placeholder(&name)
                            .width(160.0),
                    )
                    .accessible_name(name);
                }
                match &self.panel {
                    TableFilterPanel::Menu => self.options(ui, &draft.query, &mut draft.values),
                    TableFilterPanel::Tree(nodes) => self.tree(
                        ui,
                        nodes,
                        &draft.query.trim().to_lowercase(),
                        &mut draft.values,
                    ),
                    TableFilterPanel::Custom(_) | TableFilterPanel::CustomWithIcon { .. } => {
                        unreachable!("custom panel handled earlier")
                    }
                }
                crate::divider(ui, None);
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            Button::new("Reset")
                                .size(Size::Small)
                                .variant(ButtonVariant::Link)
                                .enabled(!draft.values.is_empty()),
                        )
                        .clicked()
                    {
                        draft.values.clear();
                        draft.query.clear();
                    }
                    if ui.add(Button::primary("OK").size(Size::Small)).clicked() {
                        confirm = true;
                        ui.close();
                    }
                });
            });
        if let Some(popup) = popup
            && trigger.clicked_elsewhere()
            && popup.response.clicked_elsewhere()
            && !ui
                .ctx()
                .pointer_interact_pos()
                .and_then(|point| ui.ctx().layer_id_at(point))
                .is_some_and(|layer| {
                    crate::stacking::is_descendant(ui.ctx(), layer, popup.response.layer_id)
                })
        {
            draft.open = false;
        }
        let escaped = ui.input(|input| input.key_pressed(Key::Escape));
        let apply_on_close = self.apply_on_close && custom.is_none();
        let apply = confirm || (apply_on_close && was_open && !draft.open && !escaped && !discard);
        let changed = apply && draft.values != draft.original;
        if changed && !draft.open {
            return Some(draft.values);
        }
        let result = changed.then(|| draft.values.clone());
        if draft.open {
            ui.data_mut(|data| data.insert_temp(id, draft));
        }
        result
    }

    /// Draw matching choices. Example: searching "eng" reveals the Engineering option.
    fn options(&self, ui: &mut Ui, query: &str, selected: &mut BTreeSet<String>) {
        let query = query.trim().to_lowercase();
        let mut options = self
            .options
            .iter()
            .filter(|option| query.is_empty() || option.label.to_lowercase().contains(&query))
            .peekable();
        if options.peek().is_none() {
            data_text(ui, "No filters", true);
        }
        for option in options {
            self.choice(ui, option.label, option.value, selected);
        }
    }

    /// Draw matching branches and selectable values. Example: a matching descendant keeps its parent visible.
    fn tree(
        &self,
        ui: &mut Ui,
        nodes: &[TableFilterNode<'_>],
        query: &str,
        selected: &mut BTreeSet<String>,
    ) {
        for (index, node) in nodes.iter().enumerate() {
            if !node.matches_query(query) {
                continue;
            }
            ui.push_id(index, |ui| {
                if node.children.is_empty() {
                    if let Some(value) = node.value {
                        self.choice(ui, node.label, value, selected);
                    }
                    return;
                }
                let child_query = if node.label.to_lowercase().contains(query) {
                    ""
                } else {
                    query
                };
                let expanded_id = ui.make_persistent_id("expanded");
                let mut expanded = ui
                    .data(|data| data.get_temp::<bool>(expanded_id))
                    .unwrap_or(true);
                let icon = OfficialIcon::find(
                    if expanded { "down" } else { "right" },
                    IconStyle::Outlined,
                );
                ui.horizontal(|ui| {
                    if let Some(icon) = icon
                        && ui
                            .add(
                                Button::icon_only(format!("Toggle {}", node.label), icon)
                                    .size(Size::Small)
                                    .variant(ButtonVariant::Text),
                            )
                            .clicked()
                    {
                        expanded = !expanded;
                        ui.data_mut(|data| data.insert_temp(expanded_id, expanded));
                    }
                    data_text(ui, node.label, false);
                });
                if expanded {
                    ui.indent("children", |ui| {
                        if self.multiple {
                            let mut group = BTreeSet::new();
                            node.collect_values(&mut group);
                            let matches = group
                                .iter()
                                .filter(|value| selected.contains(**value))
                                .count();
                            let mut all = !group.is_empty() && matches == group.len();
                            let partial = matches > 0 && !all;
                            let label = format!("Select all {}", node.label);
                            if checkbox_with(
                                ui,
                                &label,
                                &mut all,
                                partial,
                                crate::CheckboxStyle::default(),
                            )
                            .changed()
                            {
                                if all {
                                    selected.extend(group.into_iter().map(str::to_owned));
                                } else {
                                    selected.retain(|value| !group.contains(value.as_str()));
                                }
                            }
                        } else if let Some(value) = node.value {
                            self.choice(ui, node.label, value, selected);
                        }
                        self.tree(ui, node.children, child_query, selected);
                    });
                }
            });
        }
    }

    /// Draw a choice and update its filter set. Example: a single choice replaces the active value.
    fn choice(&self, ui: &mut Ui, label: &str, value: &str, selected: &mut BTreeSet<String>) {
        let mut checked = selected.contains(value);
        if self.multiple {
            if checkbox(ui, label, &mut checked).changed() {
                if checked {
                    selected.insert(value.to_owned());
                } else {
                    selected.remove(value);
                }
            }
        } else {
            let mut choice = if checked { 0 } else { usize::MAX };
            if radio(ui, &[label], &mut choice).changed() {
                selected.clear();
                selected.insert(value.to_owned());
            }
        }
    }
}

impl<'a> TableFilterNode<'a> {
    /// Check this node and its descendants. Example: "engineering" matches its parent branch.
    fn matches_query(&self, query: &str) -> bool {
        query.is_empty()
            || self.label.to_lowercase().contains(query)
            || self.children.iter().any(|node| node.matches_query(query))
    }

    /// Collect a branch's selectable values. Example: selecting three descendants inserts three keys.
    fn collect_values(&self, values: &mut BTreeSet<&'a str>) {
        values.extend(self.value);
        for child in self.children {
            child.collect_values(values);
        }
    }
}
