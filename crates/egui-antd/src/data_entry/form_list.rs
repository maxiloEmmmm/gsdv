use egui::{CursorIcon, Id, Key, Rect, Role, Sense, Ui, WidgetInfo, vec2};

use crate::{
    Button, ButtonVariant, IconPlacement, IconStyle, OfficialIcon, Size, TextKind, typography,
};

use super::icon_button;

/// One caller-owned entry with an identity that survives insertion or movement.
#[derive(Clone)]
pub struct FormListRow<T> {
    /// Stable field key used for editor focus and validation issues.
    pub id: Id,
    /// Current value supplied to the row's renderer.
    pub value: T,
}

/// Changes requested by the list controls during a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FormListAction {
    /// Append an entry after the current final row.
    Append,
    /// Insert an entry before index zero.
    Prepend,
    /// Remove the entry with this stable ID.
    Remove(Id),
    /// Move an entry to the index currently occupied by the destination ID.
    Move(Id, Id),
}

/// Render a controlled list of repeated field rows.
pub struct FormList<'a> {
    /// Stable scope for this field group.
    pub id: Id,
    /// Optional label displayed once before the rows.
    pub label: &'a str,
    /// Label for the append action.
    pub add_label: &'a str,
    /// Label for the optional prepend action.
    pub prepend_label: Option<&'a str>,
    /// List-level validation feedback.
    pub error: Option<&'a str>,
    /// Minimum number of entries the Remove action will permit.
    pub min_rows: usize,
    /// Optional capacity for Add actions.
    pub max_rows: Option<usize>,
    /// Show keyboard-accessible actions to move entries.
    pub movable: bool,
    /// Allow edits and list actions.
    pub enabled: bool,
}

impl FormList<'_> {
    /// Draw fields and return one requested structural edit. Example: adding at the head returns `Prepend`.
    pub fn show<T>(
        &self,
        ui: &mut Ui,
        rows: &mut [FormListRow<T>],
        mut render: impl FnMut(&mut Ui, &mut FormListRow<T>),
    ) -> Option<FormListAction> {
        self.show_indexed(ui, rows, |ui, _, row| render(ui, row))
    }

    /// Draw a repeated field with its current position. A moved entry keeps its stable row ID.
    pub fn show_indexed<T>(
        &self,
        ui: &mut Ui,
        rows: &mut [FormListRow<T>],
        render: impl FnMut(&mut Ui, usize, &mut FormListRow<T>),
    ) -> Option<FormListAction> {
        self.show_rows(ui, rows, false, render)
    }

    /// Draw a pointer drag handle before each row. Example: dropping row 1 over row 2 emits `Move`.
    pub fn show_sortable<T>(
        &self,
        ui: &mut Ui,
        rows: &mut [FormListRow<T>],
        render: impl FnMut(&mut Ui, usize, &mut FormListRow<T>),
    ) -> Option<FormListAction> {
        self.show_rows(ui, rows, true, render)
    }

    /// Draw repeated rows and collect their move requests. Example: ordered rows keep their IDs after drop.
    fn show_rows<T>(
        &self,
        ui: &mut Ui,
        rows: &mut [FormListRow<T>],
        sortable: bool,
        mut render: impl FnMut(&mut Ui, usize, &mut FormListRow<T>),
    ) -> Option<FormListAction> {
        ui.push_id(self.id, |ui| {
            ui.add_enabled_ui(self.enabled, |ui| {
                if !self.label.is_empty() {
                    typography(ui, TextKind::Body, self.label);
                }
                let count = rows.len();
                let mut action = None;
                let mut drag_rows = Vec::new();
                for index in 0..count {
                    let id = rows[index].id;
                    let previous = index.checked_sub(1).map(|index| rows[index].id);
                    let next = rows.get(index + 1).map(|row| row.id);
                    let row = ui.push_id(id, |ui| {
                        ui.horizontal_top(|ui| {
                            if sortable {
                                drag_handle(ui, self.id.with(id), index + 1, count > 1);
                            }
                            render(ui, index, &mut rows[index]);
                            if count > self.min_rows
                                && ui
                                    .add(
                                        icon_button(
                                            &format!("Remove row {}", index + 1),
                                            "minus-circle",
                                        )
                                        .size(Size::Small)
                                        .variant(ButtonVariant::Text),
                                    )
                                    .clicked()
                            {
                                action = Some(FormListAction::Remove(id));
                            }
                            if self.movable {
                                for (destination, name, icon) in [
                                    (previous, format!("Move row {} up", index + 1), "up"),
                                    (next, format!("Move row {} down", index + 1), "down"),
                                ] {
                                    if ui
                                        .add(
                                            icon_button(&name, icon)
                                                .size(Size::Small)
                                                .variant(ButtonVariant::Text)
                                                .enabled(destination.is_some()),
                                        )
                                        .clicked()
                                        && let Some(destination) = destination
                                    {
                                        action = Some(FormListAction::Move(id, destination));
                                    }
                                }
                            }
                        });
                    });
                    if sortable {
                        drag_rows.push((id, row.response.rect));
                    }
                }
                if action.is_none() && sortable {
                    action = drag_move(ui, self.id, &drag_rows);
                }
                let can_add = self.max_rows.is_none_or(|maximum| count < maximum);
                for (label, event) in [
                    (Some(self.add_label), FormListAction::Append),
                    (self.prepend_label, FormListAction::Prepend),
                ] {
                    if let Some(label) = label {
                        let mut button = Button::new(label)
                            .variant(ButtonVariant::Dashed)
                            .enabled(can_add);
                        if let Some(plus) = OfficialIcon::find("plus", IconStyle::Outlined) {
                            button = button.icon(plus, IconPlacement::Start);
                        }
                        if ui.add(button).clicked() {
                            action = Some(event);
                        }
                    }
                }
                if let Some(error) = self.error {
                    let theme = crate::Theme::current(ui);
                    let font = crate::ThemeMetrics::current(ui).font(Size::Middle);
                    crate::paint_text(ui, error, font, theme.error.normal);
                }
                action
            })
            .inner
        })
        .inner
    }
}

/// Paint a holder icon over a drag hit region. Example: row 2 exposes the accessible name "Drag row 2".
fn drag_handle(ui: &mut Ui, id: Id, position: usize, enabled: bool) {
    let (rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
    let enabled = enabled && ui.is_enabled();
    let response = ui.interact(
        rect,
        id,
        if enabled {
            Sense::drag()
        } else {
            Sense::hover()
        },
    );
    response
        .widget_info(|| WidgetInfo::labeled(Role::Button, enabled, format!("Drag row {position}")));
    if enabled && (response.hovered() || response.dragged()) {
        ui.ctx().set_cursor_icon(CursorIcon::Move);
        ui.painter()
            .rect_filled(rect, 4.0, crate::Theme::current(ui).hover_fill);
    }
    if let Some(icon) = OfficialIcon::find("holder", IconStyle::Outlined) {
        let theme = crate::Theme::current(ui);
        icon.paint(
            ui,
            Rect::from_center_size(rect.center(), vec2(14.0, 14.0)),
            crate::IconColors {
                primary: if enabled { theme.text } else { theme.muted },
                secondary: theme.surface,
            },
        );
    }
}

/// Resolve a vertical drop using stable row keys. Example: releasing outside the list cancels.
fn drag_move(ui: &Ui, id: Id, rows: &[(Id, Rect)]) -> Option<FormListAction> {
    let dragging = ui.ctx().dragged_id();
    let stopped = ui.ctx().drag_stopped_id();
    let source = rows
        .iter()
        .position(|(key, _)| Some(id.with(*key)) == dragging.or(stopped))?;
    if !ui.is_enabled() || ui.input(|input| input.key_pressed(Key::Escape)) {
        ui.ctx().stop_dragging();
        return None;
    }
    let pointer = ui.input(|input| input.pointer.interact_pos())?;
    let pointer = ui
        .ctx()
        .layer_transform_from_global(ui.layer_id())
        .map_or(pointer, |transform| transform * pointer);
    let bounds = rows.first()?.1.union(rows.last()?.1);
    if !bounds.contains(pointer) || !ui.clip_rect().contains(pointer) {
        return None;
    }
    let (target, &(target_id, rect)) =
        rows.iter()
            .enumerate()
            .min_by(|(_, (_, first)), (_, (_, second))| {
                (first.center().y - pointer.y)
                    .abs()
                    .total_cmp(&(second.center().y - pointer.y).abs())
            })?;
    if source == target {
        return None;
    }
    if stopped.is_some() {
        return ui
            .input(|input| input.pointer.primary_released())
            .then_some(FormListAction::Move(rows[source].0, target_id));
    }
    let edge = if target > source {
        rect.bottom()
    } else {
        rect.top()
    };
    ui.painter().hline(
        bounds.x_range(),
        edge,
        (2.0, crate::Theme::current(ui).primary.normal),
    );
    None
}
