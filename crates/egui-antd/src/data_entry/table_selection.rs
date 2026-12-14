use std::collections::BTreeSet;

use egui::{CursorIcon, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

use crate::{Theme, checkbox};

/// Selection style for a table's leading column.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum TableSelectionMode {
    /// Independently toggle rows and select the current page.
    #[default]
    Checkbox,
    /// Keep one selected row key.
    Radio,
}

/// Configure row selection on a standard or virtual table.
pub struct TableSelection<Row> {
    /// Whether rows are selected individually or in groups.
    pub mode: TableSelectionMode,
    /// Report which rows are locked against user changes.
    pub disabled: Option<fn(&Row) -> bool>,
}

impl<Row> Clone for TableSelection<Row> {
    /// Copy the mode and predicate. Example: one selection reused by two tables.
    fn clone(&self) -> Self {
        *self
    }
}

impl<Row> Copy for TableSelection<Row> {}

impl<Row> Default for TableSelection<Row> {
    /// Enable the original checkbox behavior. Example: all rows can be selected.
    fn default() -> Self {
        Self {
            mode: TableSelectionMode::Checkbox,
            disabled: None,
        }
    }
}

impl<Row> TableSelection<Row> {
    /// Keep one key in radio mode. Example: switching from checkbox mode preserves the lowest key.
    pub(super) fn normalize<Key: Ord>(&self, keys: &mut BTreeSet<Key>) {
        if self.mode == TableSelectionMode::Radio
            && keys.len() > 1
            && let Some(first) = keys.pop_first()
        {
            keys.clear();
            keys.insert(first);
        }
    }

    /// Check whether the user may select a record. Example: archived records can be locked.
    pub(super) fn row_enabled(&self, row: &Row) -> bool {
        !self.disabled.is_some_and(|disabled| disabled(row))
    }

    /// Render and name an indicator. Example: a radio for Ada is announced as `Select Ada`.
    pub(super) fn row_control(
        &self,
        ui: &mut Ui,
        name: &str,
        enabled: bool,
        checked: &mut bool,
    ) -> Response {
        let enabled = enabled && ui.is_enabled();
        if self.mode == TableSelectionMode::Checkbox && enabled {
            return checkbox(ui, "", checked).accessible_name(name);
        }

        let sense = if enabled {
            Sense::click()
        } else {
            Sense::hover()
        };
        let (rect, mut response) = ui.allocate_exact_size(vec2(16.0, 16.0), sense);
        let role = if self.mode == TableSelectionMode::Radio {
            if enabled && response.clicked() && !*checked {
                *checked = true;
                response.mark_changed();
            }
            Role::RadioButton
        } else {
            Role::CheckBox
        };
        response.widget_info(|| WidgetInfo::selected(role, enabled, *checked, name));

        let theme = Theme::current(ui);
        let border = if enabled && (*checked || response.hovered()) {
            theme.primary.normal
        } else {
            theme.border
        };
        let fill = if !enabled {
            theme.disabled_fill
        } else if *checked {
            theme.primary.normal
        } else {
            theme.surface
        };
        let mark = if enabled {
            theme.on_accent
        } else {
            theme.muted
        };
        let painter = ui.painter();
        if self.mode == TableSelectionMode::Radio {
            painter.circle(rect.center(), 7.5, fill, Stroke::new(1.0, border));
            if *checked {
                painter.circle_filled(rect.center(), 3.0, mark);
            }
        } else {
            painter.rect(rect, 4, fill, Stroke::new(1.0, border), StrokeKind::Inside);
            if *checked {
                let center = rect.center();
                painter.add(egui::Shape::line(
                    vec![
                        center + vec2(-4.0, 0.0),
                        center + vec2(-1.0, 3.0),
                        center + vec2(4.0, -3.0),
                    ],
                    Stroke::new(1.6, mark),
                ));
            }
        }
        if enabled && response.has_focus() {
            // Ant Table selection uses Checkbox and Radio, whose rings follow the indicator.
            let radius = if self.mode == TableSelectionMode::Radio {
                rect.width() * 0.5
            } else {
                4.0
            };
            crate::theme::focus_ring(ui, rect, radius);
        }
        response.on_hover_cursor(if enabled {
            CursorIcon::PointingHand
        } else {
            CursorIcon::NotAllowed
        })
    }
}
