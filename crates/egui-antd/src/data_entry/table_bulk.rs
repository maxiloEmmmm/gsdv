use std::{collections::BTreeSet, hash::Hash};

use egui::{Role, Sense, Ui, WidgetInfo, vec2};

use crate::{
    DropdownItem, DropdownOptions, DropdownSelection, DropdownTrigger, IconColors, IconStyle,
    OfficialIcon, Theme, dropdown_on,
};

use super::{Table, TableSelection, TableState};

/// Action offered next to the table's page selection checkbox.
pub enum TableSelectionAction<'a, Key> {
    /// Replace selection with the current filtered results, keeping disabled selected rows in those results.
    All,
    /// Toggle the enabled keys of the visible page.
    Invert,
    /// Clear selection while preserving disabled selected records.
    None,
    /// Apply a caller action to the enabled keys of the visible page.
    Custom {
        /// Menu item text.
        label: &'a str,
        /// Modify the selection using the enabled page keys in their current order.
        apply: fn(&[Key], &mut BTreeSet<Key>),
    },
}

impl<Row, Key: Copy + Ord + Hash> Table<'_, Row, Key> {
    /// Draw the page checkbox and the optional selection menu. Example: inverting leaves other pages untouched.
    pub(super) fn page_selection(
        &self,
        ui: &mut Ui,
        state: &mut TableState<Key>,
        page: impl ExactSizeIterator<Item = usize> + Clone,
        selection: &TableSelection<Row>,
        actions: &[TableSelectionAction<'_, Key>],
    ) {
        if actions.is_empty() || selection.mode == super::TableSelectionMode::Radio {
            self.select_page(ui, state, page, selection);
            return;
        }
        let Some(action) = Self::selection_menu(ui, actions, |ui| {
            self.select_page(ui, state, page.clone(), selection);
        }) else {
            return;
        };
        self.clear_selection_anchor(ui);
        let page_keys = || {
            page.filter_map(|index| {
                let row = &self.rows[index];
                selection.row_enabled(row).then(|| (self.row_key)(row))
            })
        };
        match action {
            TableSelectionAction::All => {
                state.selected = self
                    .order(state)
                    .into_iter()
                    .filter_map(|index| {
                        let row = &self.rows[index];
                        let key = (self.row_key)(row);
                        (selection.row_enabled(row) || state.selected.contains(&key)).then_some(key)
                    })
                    .collect();
            }
            TableSelectionAction::Invert => {
                for key in page_keys() {
                    if !state.selected.remove(&key) {
                        state.selected.insert(key);
                    }
                }
            }
            TableSelectionAction::None => {
                state.selected = self
                    .rows
                    .iter()
                    .filter_map(|row| {
                        let key = (self.row_key)(row);
                        (!selection.row_enabled(row) && state.selected.contains(&key))
                            .then_some(key)
                    })
                    .collect();
            }
            TableSelectionAction::Custom { apply, .. } => {
                apply(&page_keys().collect::<Vec<_>>(), &mut state.selected);
            }
        }
        ui.ctx().request_repaint();
    }

    /// Place the shared selection dropdown next to the caller's page checkbox.
    pub(super) fn selection_menu<'a>(
        ui: &mut Ui,
        actions: &'a [TableSelectionAction<'_, Key>],
        checkbox: impl FnOnce(&mut Ui),
    ) -> Option<&'a TableSelectionAction<'a, Key>> {
        if actions.is_empty() {
            checkbox(ui);
            return None;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            checkbox(ui);
            let (id, rect) = ui.allocate_space(vec2(12.0, 16.0));
            let trigger = ui.interact(rect, id, Sense::click());
            trigger.widget_info(|| {
                WidgetInfo::labeled(Role::Button, ui.is_enabled(), "Selection menu")
            });
            if let Some(icon) = OfficialIcon::find("down", IconStyle::Outlined) {
                let theme = Theme::current(ui);
                icon.paint(
                    ui,
                    rect.shrink2(vec2(0.0, 2.0)),
                    IconColors {
                        primary: if trigger.hovered() || trigger.has_focus() {
                            theme.primary.normal
                        } else {
                            theme.text
                        },
                        secondary: theme.surface,
                    },
                );
            }
            let items: Vec<_> = actions
                .iter()
                .map(|action| {
                    DropdownItem::new(match action {
                        TableSelectionAction::All => "Select all data",
                        TableSelectionAction::Invert => "Invert current page",
                        TableSelectionAction::None => "Clear all data",
                        TableSelectionAction::Custom { label, .. } => label,
                    })
                })
                .collect();
            let trigger = trigger.on_hover_cursor(egui::CursorIcon::PointingHand);
            dropdown_on(
                ui,
                &trigger,
                &items,
                DropdownOptions {
                    trigger: DropdownTrigger::Hover,
                    ..DropdownOptions::default()
                },
                None,
                DropdownSelection::None,
                None,
            )
            .item
            .map(|index| &actions[index])
        })
        .inner
    }
}
