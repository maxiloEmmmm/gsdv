//! Status and confirmation dialogs using the shared modal layer.
use super::{
    DialogAction, DialogFooter, DialogOptions, DialogResult, dialog_action_labels, label_or,
    modal_panel,
};
use crate::{
    AntLocale, Button, ButtonColor, IconColors, OfficialIcon, Size, Status, TextKind, Theme,
    ThemeMetrics,
};
use egui::{Align, Context, Id, Layout, Rect, Sense, Ui, Vec2, vec2};

/// Options for one host-owned status or confirmation dialog.
#[derive(Clone, Copy, Debug)]
pub struct ConfirmOptions<'a> {
    /// Feedback tone used for the leading icon.
    pub status: Status,
    /// Optional replacement for the status glyph.
    pub icon: Option<OfficialIcon>,
    /// Use a destructive primary button for operations such as deletion.
    pub danger: bool,
    /// Modal dimensions, dismissal behavior, pending state and action labels.
    pub dialog: DialogOptions<'a>,
}

impl ConfirmOptions<'_> {
    /// Show a single acknowledgement action. Example: a successful save uses a green check.
    pub fn notice(status: Status) -> Self {
        Self {
            status,
            icon: None,
            danger: false,
            dialog: DialogOptions {
                size: 416.0,
                mask_closable: false,
                close_label: None,
                footer: Some(DialogFooter {
                    cancel_label: None,
                    ..Default::default()
                }),
                ..Default::default()
            },
        }
    }

    /// Request a decision. Example: deletion shows Cancel and OK next to a warning glyph.
    pub fn confirm() -> Self {
        let mut options = Self::notice(Status::Warning);
        options.dialog.footer = Some(DialogFooter::default());
        options
    }
}

/// Paint a controlled notice or confirmation and report its action to the host.
/// Example: keep calling with an updated body for a countdown, then set open to false to dismiss.
pub fn modal_confirm<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    options: ConfirmOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<R>> {
    if !*open {
        ctx.data_mut(|data| data.remove::<bool>(id.with("confirm autofocus")));
    }
    modal_panel(
        ctx,
        id,
        open,
        title,
        options.dialog,
        Some(options),
        None,
        content,
    )
}

/// Paint a status or confirmation dialog with a stateful replacement footer.
/// Example: a host can add a third action next to Cancel and OK.
pub fn modal_confirm_with_footer<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    options: ConfirmOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
    mut footer: impl FnMut(&mut Ui) -> Option<DialogAction>,
) -> Option<DialogResult<R>> {
    if !*open {
        ctx.data_mut(|data| data.remove::<bool>(id.with("confirm autofocus")));
    }
    modal_panel(
        ctx,
        id,
        open,
        title,
        options.dialog,
        Some(options),
        Some(&mut footer),
        content,
    )
}

/// Lay out the status glyph and optional heading alongside the caller's content.
/// Example: a titleless success message starts on the icon's first line.
pub(super) fn body<R>(
    ui: &mut Ui,
    title: &str,
    options: ConfirmOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> R {
    let theme = Theme::current(ui);
    let color = options.status.colors(theme).0;
    let size = ThemeMetrics::current(ui).font_size + 8.0;
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), 0.0),
        Layout::left_to_right(Align::Min),
        |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            if let Some(icon) = options.icon.or_else(|| options.status.filled_icon()) {
                let (row, _) = ui.allocate_exact_size(
                    vec2(size, if title.is_empty() { size } else { size + 2.0 }),
                    Sense::hover(),
                );
                icon.paint(
                    ui,
                    Rect::from_center_size(row.center(), Vec2::splat(size)),
                    IconColors {
                        primary: color,
                        secondary: color,
                    },
                );
            }
            ui.vertical(|ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 8.0;
                if !title.is_empty() {
                    let mut format = crate::display::typography_format(ui, TextKind::Strong);
                    format.font_id = ThemeMetrics::current(ui).font(Size::Large);
                    format.line_height = Some(24.0);
                    crate::display::paint_text_format(ui, title, format);
                }
                content(ui)
            })
            .inner
        },
    )
    .inner
}

/// Focus the primary action once when a confirmation opens. Example: Enter acknowledges a notice.
pub(super) fn footer(
    ui: &mut Ui,
    id: Id,
    confirm: ConfirmOptions<'_>,
    options: DialogOptions<'_>,
) -> Option<DialogAction> {
    if let Some(render) = options.footer_render {
        return ui.scope(render).inner;
    }
    let footer = options.footer?;
    let (ok, cancel) = dialog_action_labels(ui);
    let ok = if footer.cancel_label.is_none() && AntLocale::current(ui) == AntLocale::ZhCn {
        "知道了"
    } else {
        ok
    };
    let height = ThemeMetrics::current(ui).height(Size::Middle);
    ui.allocate_ui_with_layout(
        vec2(ui.available_width(), height),
        Layout::right_to_left(Align::Center),
        |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let mut button = Button::primary(label_or(footer.ok_label, ok))
                .loading(footer.confirm_loading)
                .enabled(!options.ok_disabled);
            if confirm.danger {
                button = button
                    .color(ButtonColor::Danger)
                    .variant(crate::ButtonVariant::Outlined);
            }
            let response = ui.add(button);
            // The sizing pass paints a hidden copy. Focus once on the first interactive frame.
            let focus_id = id.with("confirm autofocus");
            if !ui.is_sizing_pass()
                && !options.ok_disabled
                && !ui
                    .ctx()
                    .data(|data| data.get_temp::<bool>(focus_id).unwrap_or(false))
            {
                response.request_focus();
                ui.ctx().data_mut(|data| data.insert_temp(focus_id, true));
            }
            let accepted = response.clicked();
            let cancelled = footer.cancel_label.is_some_and(|label| {
                ui.add(Button::new(label_or(label, cancel)).enabled(!options.cancel_disabled))
                    .clicked()
            });
            if accepted {
                Some(DialogAction::Confirm)
            } else if cancelled {
                Some(DialogAction::Cancel)
            } else {
                None
            }
        },
    )
    .inner
}
