use egui::{Align2, CursorIcon, Id, Key, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, vec2};

use crate::{Input, InputStatus, InputVariant, Size, Theme, ThemeMetrics, paint_text};

/// Pending edit attached to one stable Table cell.
#[derive(Clone)]
struct CellDraft {
    /// Record value when editing began.
    original: String,
    /// Uncommitted text entered by the user.
    text: String,
    /// Message from the most recent rejected submission.
    error: Option<String>,
    /// Focus the editor on its first rendered frame.
    focus: bool,
}

/// Show a click-to-edit text cell with the Ant Design filled editor.
/// Example: return `Some("Name is required.")` from `validate` to keep empty drafts open.
/// The caller applies the returned value after rendering the table. Derive `id` from the row key and column.
pub fn table_editable_text(
    ui: &mut Ui,
    id: Id,
    label: &str,
    value: &str,
    width: f32,
    row_hovered: bool,
    validate: impl FnOnce(&str) -> Option<String>,
) -> Option<String> {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let height = metrics.height(Size::Middle);
    let draft_id = id.with("cell draft");
    let editor_id = id.with("editor");
    let mut draft = ui.data(|data| data.get_temp::<CellDraft>(draft_id));
    if draft.as_ref().is_some_and(|draft| draft.original != value) {
        // External record changes supersede a draft opened against the older value.
        ui.data_mut(|data| data.remove::<CellDraft>(draft_id));
        draft = None;
    }
    if let Some(mut draft) = draft {
        if draft.focus && !ui.is_sizing_pass() {
            ui.memory_mut(|memory| memory.request_focus(editor_id));
            draft.focus = false;
        }
        let response = ui
            .vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_max_width(width);
                let response = ui
                    .add(
                        Input::new(&mut draft.text)
                            .editor_id(editor_id)
                            .keep_focus_on_enter(true)
                            .width(width)
                            .variant(InputVariant::Filled)
                            .status(if draft.error.is_some() {
                                InputStatus::Error
                            } else {
                                InputStatus::Normal
                            }),
                    )
                    .accessible_name(label);
                if let Some(error) = &draft.error {
                    paint_text(ui, error, metrics.font(Size::Middle), theme.error.normal);
                }
                response
            })
            .inner;
        if ui.is_sizing_pass() {
            return None;
        }
        let (enter, escape) = ui.input(|input| {
            (
                input.key_pressed(Key::Enter),
                input.key_pressed(Key::Escape),
            )
        });
        if escape && (response.has_focus() || response.lost_focus()) {
            ui.data_mut(|data| data.remove::<CellDraft>(draft_id));
            ui.request_repaint();
            return None;
        }
        if response.lost_focus() || enter && response.has_focus() {
            draft.error = validate(&draft.text);
            if draft.error.is_none() {
                ui.data_mut(|data| data.remove::<CellDraft>(draft_id));
                ui.request_repaint();
                return (draft.text != value).then_some(draft.text);
            }
            ui.request_repaint();
        }
        ui.data_mut(|data| data.insert_temp(draft_id, draft));
        return None;
    }

    let (_, rect) = ui.allocate_space(vec2(width, height));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, ui.is_enabled(), label));
    if row_hovered || response.hovered() || response.has_focus() {
        ui.painter().rect_stroke(
            rect,
            metrics.radius(Size::Small),
            Stroke::new(1.0, theme.border),
            StrokeKind::Inside,
        );
    }
    ui.painter()
        .with_clip_rect(rect.shrink2(vec2(12.0, 0.0)))
        .text(
            rect.left_center() + vec2(13.0, 0.0),
            Align2::LEFT_CENTER,
            value,
            metrics.font(Size::Middle),
            theme.text,
        );
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    if response.clicked() {
        ui.data_mut(|data| {
            data.insert_temp(
                draft_id,
                CellDraft {
                    original: value.to_owned(),
                    text: value.to_owned(),
                    error: None,
                    focus: true,
                },
            );
        });
        ui.request_repaint();
    }
    None
}
