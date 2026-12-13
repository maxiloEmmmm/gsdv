use crate::backdrop::{self, Backdrop};
use crate::stacking::{self, PopupType};
use crate::{
    Button, IconColors, IconStyle, OfficialIcon, Size, Theme, surface::themed_surface_frame,
};
use egui::{
    Align2, Color32, Context, Frame, Id, Key, LayerId, Modifiers, Popup, Pos2, Response, Sense, Ui,
    UiBuilder, Vec2,
    emath::{RectAlign, TSTransform},
    epaint::ClippedShape,
};
use std::{collections::HashMap, sync::Arc};

mod anchored;
mod confirm;
mod modal_style;
pub use anchored::{
    PopupBehavior, PopupInsetShadow, popover_with_behavior, tooltip_content_with,
    tooltip_with_behavior,
};
pub use confirm::{ConfirmOptions, modal_confirm, modal_confirm_with_footer};
pub use modal_style::ModalStyle;

/// Display trigger for a floating layer.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PopupTrigger {
    /// Toggle with a click and dismiss outside or on Escape.
    #[default]
    Click,
    /// Open after the Ant Design pointer entry delay.
    Hover,
    /// Open when the anchor has keyboard focus.
    Focus,
    /// Open at the position of a secondary click.
    ContextMenu,
}

/// Tooltip configuration shared with anchored rich popovers.
#[derive(Clone, Copy, Debug)]
pub struct PopupOptions {
    /// Preferred alignment relative to the anchor, with viewport fallback.
    pub placement: RectAlign,
    /// Input that opens the layer.
    pub trigger: PopupTrigger,
    /// Paint the pointer between the content and the anchor.
    pub arrow: bool,
}

impl Default for PopupOptions {
    /// Create a tooltip anchor above its target. Example: `PopupOptions::default()`.
    fn default() -> Self {
        Self {
            placement: RectAlign::TOP,
            trigger: PopupTrigger::Hover,
            arrow: true,
        }
    }
}

/// Show hover help attached to a widget. Example: `tooltip(response, "Shortcuts")`.
pub fn tooltip(response: Response, text: &str) -> Response {
    tooltip_with(
        response,
        text,
        Color32::from_gray(46),
        PopupOptions::default(),
    )
}

/// Attach a colored and positioned tooltip. Example: `tooltip_with(anchor, "Help", Color32::BLUE, options)`.
pub fn tooltip_with(
    response: Response,
    text: &str,
    fill: Color32,
    options: PopupOptions,
) -> Response {
    tooltip_with_behavior(
        response,
        text,
        fill,
        options,
        PopupBehavior::default(),
        None,
    )
}

/// Toggle an anchored rich popup. Example: `popover(ui, "Help", |ui| typography(ui, TextKind::Body, "Keyboard shortcuts"))`.
pub fn popover<R>(ui: &mut Ui, label: &str, content: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let trigger = ui.add(Button::new(label));
    popover_on(
        ui,
        &trigger,
        PopupOptions {
            placement: RectAlign::BOTTOM_START,
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        content,
    )
}

/// Attach rich popup content to a caller-provided anchor. Example: `popover_on(ui, &anchor, options, draw_actions)`.
pub fn popover_on<R>(
    ui: &Ui,
    anchor: &Response,
    options: PopupOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    popover_with_behavior(ui, anchor, options, PopupBehavior::default(), None, content)
}

/// Aim a painted popup arrow at its anchor. Example: a popup below a trigger points up.
pub(crate) fn popup_arrow(anchor: &Response, popup: &Response, fill: Color32) {
    let anchor = anchor
        .ctx
        .layer_transform_to_global(anchor.layer_id)
        .map_or(anchor.rect, |transform| transform * anchor.rect);
    paint_popup_arrow(anchor, popup, fill);
}

/// Paint an arrow toward a target already expressed in viewport coordinates.
fn paint_popup_arrow(anchor: egui::Rect, popup: &Response, fill: Color32) {
    let rect = popup.rect;
    let height = 6.0;
    let width = 6.0;
    let points = if rect.top() >= anchor.bottom() || rect.bottom() <= anchor.top() {
        let x = anchor.center().x.clamp(
            rect.left() + width,
            (rect.right() - width).max(rect.left() + width),
        );
        let (edge, direction) = if rect.top() >= anchor.bottom() {
            (rect.top(), -1.0)
        } else {
            (rect.bottom(), 1.0)
        };
        [
            egui::pos2(x - width, edge),
            egui::pos2(x, edge + direction * height),
            egui::pos2(x + width, edge),
        ]
    } else if rect.left() >= anchor.right() || rect.right() <= anchor.left() {
        let y = anchor.center().y.clamp(
            rect.top() + width,
            (rect.bottom() - width).max(rect.top() + width),
        );
        let (edge, direction) = if rect.left() >= anchor.right() {
            (rect.left(), -1.0)
        } else {
            (rect.right(), 1.0)
        };
        [
            egui::pos2(edge, y - width),
            egui::pos2(edge + direction * height, y),
            egui::pos2(edge, y + width),
        ]
    } else {
        return;
    };
    popup
        .ctx
        .layer_painter(popup.layer_id)
        .add(egui::Shape::convex_polygon(
            points.to_vec(),
            fill,
            egui::Stroke::NONE,
        ));
}

/// Leading icon for a confirmation popup.
#[derive(Clone, Copy, Debug, Default)]
pub enum PopconfirmIcon {
    /// Use the standard gold warning glyph.
    #[default]
    Warning,
    /// Draw the specified Ant icon and ink.
    Custom(OfficialIcon, IconColors),
    /// Omit the icon and its slot.
    Hidden,
}

/// Configure labels, details, and pending state of a confirmation popup.
#[derive(Clone, Copy, Debug)]
pub struct PopconfirmOptions<'a> {
    /// Preferred position of the popup relative to its trigger.
    pub placement: RectAlign,
    /// Optional explanatory text below the title.
    pub description: Option<&'a str>,
    /// Replace the title text with native content.
    pub title_content: Option<fn(&mut Ui)>,
    /// Replace the description text with native content.
    pub description_content: Option<fn(&mut Ui)>,
    /// Leading icon, including custom color or no icon.
    pub icon: PopconfirmIcon,
    /// Confirm button label. An empty label uses the active locale.
    pub confirm_label: &'a str,
    /// Semantic color of the confirm action.
    pub confirm_color: crate::ButtonColor,
    /// Surface treatment of the confirm action.
    pub confirm_variant: crate::ButtonVariant,
    /// Visual overrides for the confirmation button root.
    pub confirm_style: crate::ButtonStyle,
    /// Cancel button label. An empty label uses the active locale, and None hides Cancel.
    pub cancel_label: Option<&'a str>,
    /// Visual overrides for the cancellation button root.
    pub cancel_style: crate::ButtonStyle,
    /// Ignore trigger input while keeping the child button and caller-controlled visibility available.
    pub disabled: bool,
    /// Keep the confirmation button loading while a caller's operation is pending.
    pub confirm_loading: bool,
    /// Leave the popup open after reporting confirmation. The host can close it after a pending operation completes.
    pub keep_open_on_confirm: bool,
    /// Keep the confirmation button visible but unavailable.
    pub confirm_disabled: bool,
}

impl Default for PopconfirmOptions<'_> {
    /// Use the localized default labels. Example: EnUs shows "OK" and "Cancel".
    fn default() -> Self {
        Self {
            placement: RectAlign::TOP,
            description: None,
            title_content: None,
            description_content: None,
            icon: PopconfirmIcon::Warning,
            confirm_label: "",
            confirm_color: crate::ButtonColor::Primary,
            confirm_variant: crate::ButtonVariant::Solid,
            confirm_style: crate::ButtonStyle::default(),
            cancel_label: Some(""),
            cancel_style: crate::ButtonStyle::default(),
            disabled: false,
            confirm_loading: false,
            keep_open_on_confirm: false,
            confirm_disabled: false,
        }
    }
}

/// Ask before running a destructive action. Example: `popconfirm(ui, "Delete", "Delete this item?")`.
pub fn popconfirm(ui: &mut Ui, label: &str, message: &str) -> bool {
    popconfirm_with(
        ui,
        label,
        message,
        PopconfirmOptions {
            confirm_label: match crate::AntLocale::current(ui) {
                crate::AntLocale::EnUs => "Confirm",
                crate::AntLocale::ZhCn => "确定",
                crate::AntLocale::JaJp => "OK",
            },
            ..Default::default()
        },
    )
}

/// Ask for confirmation and report explicit approval. Example: omit `cancel_label` to hide Cancel.
pub fn popconfirm_with(
    ui: &mut Ui,
    label: &str,
    message: &str,
    options: PopconfirmOptions<'_>,
) -> bool {
    let trigger = ui.add(Button::new(label));
    popconfirm_on(
        ui,
        &trigger,
        message,
        options,
        PopupOptions {
            placement: options.placement,
            trigger: PopupTrigger::Click,
            ..Default::default()
        },
        PopupBehavior::default(),
        None,
    ) == Some(PopconfirmAction::Confirm)
}

/// Explicit response chosen inside a Popconfirm dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PopconfirmAction {
    /// Accepted the operation.
    Confirm,
    /// Selected its cancel action.
    Cancel,
}

/// Attach confirmation to a caller-drawn trigger and optionally synchronize visibility.
/// Example: `Some(PopconfirmAction::Cancel)` indicates the cancel button was pressed.
pub fn popconfirm_on(
    ui: &Ui,
    trigger: &Response,
    message: &str,
    options: PopconfirmOptions<'_>,
    popup: PopupOptions,
    behavior: PopupBehavior<'_>,
    open: Option<&mut bool>,
) -> Option<PopconfirmAction> {
    let (ok, cancel) = dialog_action_labels(ui);
    let confirm_label = label_or(options.confirm_label, ok);
    let cancel_label = options.cancel_label.map(|label| label_or(label, cancel));
    anchored::popover_of_type(
        ui,
        trigger,
        popup,
        behavior,
        open,
        PopupType::Popconfirm,
        !options.disabled,
        |ui| {
            ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
            ui.set_max_width(320.0);
            let message = ui.horizontal_top(|ui| {
                draw_popconfirm_icon(ui, options.icon);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    if let Some(title) = options.title_content {
                        title(ui);
                    } else {
                        let kind = if options.description.is_some()
                            || options.description_content.is_some()
                        {
                            crate::TextKind::Strong
                        } else {
                            crate::TextKind::Body
                        };
                        crate::typography(ui, kind, message);
                    }
                    if let Some(detail) = options.description_content {
                        detail(ui);
                    } else if let Some(detail) = options.description {
                        crate::typography(ui, crate::TextKind::Body, detail);
                    }
                });
            });
            let actions_width = popconfirm_button_width(ui, confirm_label, options.confirm_loading)
                + cancel_label.map_or(0.0, |label| 8.0 + popconfirm_button_width(ui, label, false));
            ui.horizontal(|ui| {
                ui.add_space((message.response.rect.width() - actions_width).max(0.0));
                if let Some(label) = cancel_label
                    && ui
                        .add(
                            Button::new(label)
                                .size(Size::Small)
                                .style(options.cancel_style),
                        )
                        .clicked()
                {
                    ui.close();
                    return Some(PopconfirmAction::Cancel);
                }
                let confirmed = ui
                    .add(
                        Button::new(confirm_label)
                            .color(options.confirm_color)
                            .variant(options.confirm_variant)
                            .style(options.confirm_style)
                            .size(Size::Small)
                            .enabled(!options.confirm_disabled)
                            .loading(options.confirm_loading),
                    )
                    .clicked();
                if confirmed && !options.keep_open_on_confirm {
                    ui.close();
                }
                confirmed.then_some(PopconfirmAction::Confirm)
            })
            .inner
        },
    )
    .flatten()
}

/// Paint a 14-point confirmation glyph. Example: Hidden leaves the text at the popup inset.
fn draw_popconfirm_icon(ui: &mut Ui, appearance: PopconfirmIcon) {
    let glyph = match appearance {
        PopconfirmIcon::Warning => {
            let ink = Theme::current(ui).warning.normal;
            OfficialIcon::find("exclamation-circle", IconStyle::Filled).map(|icon| {
                (
                    icon,
                    IconColors {
                        primary: ink,
                        secondary: ink,
                    },
                )
            })
        }
        PopconfirmIcon::Custom(icon, colors) => Some((icon, colors)),
        PopconfirmIcon::Hidden => None,
    };
    if let Some((icon, colors)) = glyph {
        let (space, _) = ui.allocate_exact_size(egui::vec2(14.0, 22.0), Sense::hover());
        icon.paint(
            ui,
            egui::Rect::from_center_size(space.center(), Vec2::splat(14.0)),
            colors,
        );
    }
}

/// Measure a small action without creating a second hit target. Example: Cancel contributes its label and padding.
fn popconfirm_button_width(ui: &Ui, label: &str, loading: bool) -> f32 {
    let tokens = crate::ComponentTokens::current(ui)
        .button
        .unwrap_or_default();
    let metrics = crate::ThemeMetrics::current(ui);
    let padding = tokens
        .padding_inline_small
        .filter(|value| value.is_finite())
        .unwrap_or(8.0)
        .max(0.0);
    let icon = if loading {
        tokens
            .icon_size
            .filter(|size| size.is_finite() && *size > 0.0)
            .unwrap_or(14.0)
            + if label.is_empty() { 0.0 } else { 8.0 }
    } else {
        0.0
    };
    let text = ui.painter().layout_no_wrap(
        label.to_owned(),
        metrics.font(Size::Small),
        Color32::PLACEHOLDER,
    );
    (text.size().x + padding * 2.0 + icon).max(metrics.height(Size::Small))
}

/// Labels and pending state for a dialog footer.
#[derive(Clone, Copy, Debug)]
pub struct DialogFooter<'a> {
    /// Primary confirmation label. An empty label uses the active locale.
    pub ok_label: &'a str,
    /// Optional secondary cancel label. An empty label uses the active locale.
    pub cancel_label: Option<&'a str>,
    /// Whether the confirmation action is waiting for a response.
    pub confirm_loading: bool,
}

impl Default for DialogFooter<'_> {
    /// Use localized OK and Cancel buttons. Example: ZhCn shows “确定” and “取消”.
    fn default() -> Self {
        Self {
            ok_label: "",
            cancel_label: Some(""),
            confirm_loading: false,
        }
    }
}

/// Read the shared Ant action labels. Example: ZhCn gives (“确定”, “取消”).
fn dialog_action_labels(ui: &Ui) -> (&'static str, &'static str) {
    match crate::AntLocale::current(ui) {
        crate::AntLocale::EnUs => ("OK", "Cancel"),
        crate::AntLocale::ZhCn => ("确定", "取消"),
        crate::AntLocale::JaJp => ("OK", "キャンセル"),
    }
}

/// Resolve an empty label to its locale value. Example: ("OK", "确定") gives "OK".
fn label_or<'a>(label: &'a str, fallback: &'static str) -> &'a str {
    if label.is_empty() { fallback } else { label }
}

/// Where the close control is placed in the dialog header.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DialogClosePlacement {
    /// Place the control before the title.
    Start,
    /// Place the control after the title and extra actions.
    End,
}

/// Width of a responsive modal at a matching viewport breakpoint.
#[derive(Clone, Copy, Debug)]
pub enum ModalWidth {
    /// Fixed panel width in points.
    Points(f32),
    /// Fraction of the viewport width. Example: 0.7 selects 70%.
    Fraction(f32),
}

/// Resolve the widest matching breakpoint and leave the official viewport margins.
/// Example: a fixed 1000-point modal in a 740-point window occupies 724 points.
fn modal_width(options: DialogOptions<'_>, viewport: f32) -> f32 {
    let active = crate::GridBreakpoint::at_width(viewport);
    let requested = options
        .responsive_width
        .iter()
        .filter(|(threshold, _)| *threshold <= active)
        .max_by_key(|(threshold, _)| *threshold)
        .map_or(options.size, |(_, width)| match width {
            ModalWidth::Points(points) => *points,
            ModalWidth::Fraction(fraction) => viewport * fraction,
        });
    let margin = if viewport <= 767.0 { 16.0 } else { 32.0 };
    dialog_size(requested, viewport - margin)
}

/// Native options shared by modal and drawer.
#[derive(Clone, Copy, Debug)]
pub struct DialogOptions<'a> {
    /// Optional styles for the modal container, sections and backdrop.
    pub modal_style: ModalStyle,
    /// Dialog width or drawer thickness in points.
    pub size: f32,
    /// Modal width overrides at viewport breakpoints. Example: use 70% at Md and 520 points at Lg.
    pub responsive_width: &'a [(crate::GridBreakpoint, ModalWidth)],
    /// Center the modal vertically. Drawers follow their viewport edge instead.
    pub centered: bool,
    /// Modal top offset in points before responsive margins. Example: Some(20.0) starts 20 points below a desktop viewport.
    pub modal_top: Option<f32>,
    /// Allow dragging the title within the viewport. Example: a floating details panel.
    pub draggable_title: bool,
    /// Scale and fade the modal panel and fade the backdrop.
    pub modal_motion: bool,
    /// Slide drawers in and out of view.
    pub drawer_motion: bool,
    /// Close button label. An empty label uses the active locale, and None removes the button.
    pub close_label: Option<&'a str>,
    /// Override the close button side. Drawer defaults to Start and Modal defaults to End.
    pub close_placement: Option<DialogClosePlacement>,
    /// Replace the default Ant close glyph.
    pub close_icon: Option<OfficialIcon>,
    /// Display the close button while preventing its activation.
    pub close_disabled: bool,
    /// Draw header content from the right edge inward. Return an action to dismiss the dialog.
    pub extra: Option<fn(&mut Ui) -> Option<DialogAction>>,
    /// Whether Escape can dismiss the active dialog.
    pub keyboard: bool,
    /// Whether to tint the backdrop.
    pub mask: bool,
    /// Blur a viewport snapshot behind the mask when the renderer supports screenshots.
    pub mask_blur: bool,
    /// Whether a click on the backdrop dismisses the dialog.
    pub mask_closable: bool,
    /// Restore the previously focused control when the dialog closes.
    pub restore_focus: bool,
    /// Notify the host once the opening or closing transition settles.
    pub after_open_change: Option<fn(&Context, Id, bool)>,
    /// Optional confirmation and cancel footer.
    pub footer: Option<DialogFooter<'a>>,
    /// Disable the standard confirm action while leaving other dismissal routes available.
    pub ok_disabled: bool,
    /// Disable the standard cancel action while leaving the header close button available.
    pub cancel_disabled: bool,
    /// Keep the modal open after confirmation so the caller can await a result.
    pub defer_confirm_close: bool,
    /// Draw a caller-defined footer in place of the confirmation and cancel buttons.
    pub footer_render: Option<fn(&mut Ui) -> Option<DialogAction>>,
}

impl Default for DialogOptions<'_> {
    /// Use the classic modal dimensions and dismiss policies. Example: width 520 points.
    fn default() -> Self {
        Self {
            modal_style: ModalStyle::default(),
            size: 520.0,
            responsive_width: &[],
            centered: false,
            modal_top: None,
            draggable_title: false,
            modal_motion: true,
            drawer_motion: true,
            close_label: Some(""),
            close_placement: None,
            close_icon: None,
            close_disabled: false,
            extra: None,
            keyboard: true,
            mask: true,
            mask_blur: false,
            mask_closable: true,
            restore_focus: true,
            after_open_change: None,
            footer: None,
            ok_disabled: false,
            cancel_disabled: false,
            defer_confirm_close: false,
            footer_render: None,
        }
    }
}

/// Viewport edge on which a drawer opens.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum DrawerPlacement {
    /// Left edge of the viewport.
    Left,
    /// Right edge of the viewport.
    #[default]
    Right,
    /// Top edge of the viewport.
    Top,
    /// Bottom edge of the viewport.
    Bottom,
}

/// Container and parent displacement for a Drawer.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawerPresentation {
    /// Host bounds for an inline Drawer. None anchors the Drawer to the viewport.
    pub container: Option<egui::Rect>,
    /// Push the parent away from its edge while the child is visible.
    pub child_open: bool,
    /// Parent displacement in points. None uses Ant's default 180.
    pub push_distance: Option<f32>,
    /// Appearance of this Drawer and its semantic regions.
    pub style: DrawerStyle,
}

/// Semantic appearance overrides for a Drawer panel.
#[derive(Clone, Copy, Debug, Default)]
pub struct DrawerStyle {
    /// Insets between the header separator and header content.
    pub header_padding: Option<egui::Margin>,
    /// Insets around the scrolling body content.
    pub body_padding: Option<egui::Margin>,
    /// Insets around footer actions.
    pub footer_padding: Option<egui::Margin>,
    /// Height reserved for footer controls. None fits one middle-size control row.
    pub footer_content_height: Option<f32>,
    /// Replace the footer's inherited panel surface.
    pub footer_background: Option<Color32>,
    /// Replace the mask color with a vertical gradient from top to bottom.
    pub mask_gradient: Option<[Color32; 2]>,
}

/// Size limits for the draggable edge of a Drawer.
#[derive(Clone, Copy, Debug)]
pub struct DrawerResizeOptions {
    /// Smallest panel thickness.
    pub min_size: f32,
    /// Largest panel thickness, still bounded by the viewport.
    pub max_size: f32,
}

impl Default for DrawerResizeOptions {
    /// Use viewport bounds. Example: a 500-point viewport allows sizes from 0 to 500.
    fn default() -> Self {
        Self {
            min_size: 0.0,
            max_size: f32::INFINITY,
        }
    }
}

/// Pointer resize phases emitted by a Drawer.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DrawerResizeEvent {
    /// The user started dragging the panel edge during this frame.
    pub started: bool,
    /// A different clamped panel thickness was requested.
    pub changed: Option<f32>,
    /// The user released the panel edge during this frame.
    pub ended: bool,
}

/// Action that closed an open dialog.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DialogAction {
    /// Primary footer action activated.
    Confirm,
    /// Secondary footer action activated.
    Cancel,
    /// Closed by the close button, Escape, the backdrop, or the dialog content.
    Dismiss,
}

/// Result of drawing an open modal or drawer during a frame.
pub struct DialogResult<R> {
    /// Value returned by the content closure.
    pub inner: R,
    /// Closing action, if any.
    pub action: Option<DialogAction>,
}

/// Show a modal that closes on Escape, close button or backdrop. Example: `modal(ctx, id, &mut open, "Details", draw)`.
pub fn modal<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    modal_with(ctx, id, open, title, DialogOptions::default(), content).map(|result| result.inner)
}

/// Draw a configurable modal and report its closing action. Example: an accepted footer returns `Confirm`.
/// Keep calling it while closed to show the exit.
pub fn modal_with<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    options: DialogOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<R>> {
    modal_panel(ctx, id, open, title, options, None, None, content)
}

/// Paint a modal with a footer that can capture host state.
/// Example: two submit buttons can share a pending flag while a Return button cancels.
pub fn modal_with_footer<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    options: DialogOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
    mut footer: impl FnMut(&mut Ui) -> Option<DialogAction>,
) -> Option<DialogResult<R>> {
    modal_panel(
        ctx,
        id,
        open,
        title,
        options,
        None,
        Some(&mut footer),
        content,
    )
}

/// Share mask, positioning, motion and focus between regular and status dialogs.
/// Example: a confirmation paints its status icon beside the body and omits the regular header.
fn modal_panel<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    options: DialogOptions<'_>,
    confirm: Option<ConfirmOptions<'_>>,
    custom_footer: Option<&mut dyn FnMut(&mut Ui) -> Option<DialogAction>>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<R>> {
    remember_dialog_focus(ctx, id, *open, options.restore_focus);
    let snapshot_id = id.with("modal paint snapshot");
    let motion = options.modal_motion && crate::ThemeMetrics::current_context(ctx).motion;
    let (opacity, mask_opacity, origin) = modal_motion(ctx, id, *open, motion);
    let viewport = ctx.content_rect();
    let mut area = egui::Modal::default_area(id).fade_in(false);
    let layer = area.layer();
    if !*open {
        ctx.set_transform_layer(layer, TSTransform::IDENTITY);
        if opacity > 0.0 || mask_opacity > 0.0 {
            let blur = exiting_dialog_backdrop(ctx, id, options);
            let backdrop = modal_backdrop(ctx, id, &blur, options, mask_opacity);
            if let Some(snapshot) = retained_paint::<ModalSnapshot>(ctx, snapshot_id)
                && snapshot.opacity > 0.0
            {
                let mut painter = ctx.layer_painter(backdrop.layer_id);
                painter.multiply_opacity((opacity / snapshot.opacity).clamp(0.0, 1.0));
                let transform = modal_scale(snapshot.origin, opacity);
                for entry in snapshot.shapes.iter() {
                    let mut shape = entry.clone();
                    shape.transform(transform);
                    painter.with_clip_rect(shape.clip_rect).add(shape.shape);
                }
            }
        } else {
            release_paint::<ModalSnapshot>(ctx, snapshot_id);
            if options.mask_blur {
                backdrop::clear(ctx, id);
            }
            notify_dialog_settled(ctx, id, options, false);
        }
        return None;
    }
    // Keep the original anchor so a resized viewport also repositions a dragged dialog.
    let offset_id = id.with("modal title offset");
    let mut offset = if options.draggable_title {
        ctx.data(|d| d.get_temp::<Vec2>(offset_id))
            .unwrap_or_default()
    } else {
        Vec2::ZERO
    };
    let (alignment, base) = if options.centered {
        (Align2::CENTER_CENTER, Vec2::ZERO)
    } else {
        let top = options
            .modal_top
            .filter(|top| top.is_finite())
            .unwrap_or(100.0)
            + if viewport.width() <= 767.0 { 8.0 } else { 0.0 };
        (Align2::CENTER_TOP, Vec2::new(0.0, top))
    };
    if options.draggable_title
        && let Some(state) = egui::AreaState::load(ctx, id)
    {
        let original = alignment
            .align_size_within_rect(state.rect().size(), viewport)
            .translate(base);
        let min = viewport.min - original.min;
        let max = viewport.max - original.max;
        // Anchor an oversized panel to the leading edge instead of inverting its drag bounds.
        offset = offset.max(min).min(max.max(min));
        ctx.data_mut(|d| d.insert_temp(offset_id, offset));
    }
    area = area.anchor(alignment, base + offset);
    let blur = dialog_backdrop(ctx, id, options);
    let backdrop_response = modal_backdrop(ctx, id, &blur, options, mask_opacity);
    let any_popup_open = Popup::is_any_open(ctx);
    stacking::register_part(ctx, layer, backdrop_response.layer_id);
    let previous_origin =
        origin.or_else(|| egui::AreaState::load(ctx, id).map(|state| state.rect().center()));
    if let Some(origin) = previous_origin {
        ctx.set_transform_layer(layer, modal_scale(origin, opacity));
    }
    let first_shape = shape_count(ctx, layer);
    let style = options.modal_style;
    let frame = style.container(overlay_frame(&Theme::current_context(ctx)));
    let panel = area.show(ctx, |ui| {
        stacking::scoped_parent(ctx, layer, || {
            ui.multiply_opacity(if blur.capturing { 0.0 } else { opacity });
            ui.scope_builder(UiBuilder::new().sense(Sense::CLICK | Sense::DRAG), |ui| {
                crate::surface::popup_surface(ui, frame, |ui| {
                    ui.set_width(
                        (modal_width(options, viewport.width()) - frame.total_margin().sum().x)
                            .max(0.0),
                    );
                    // Modal sections have explicit Ant gaps. Keep inherited item spacing inside the body.
                    let content_gap = ui.spacing().item_spacing.y;
                    if confirm.is_some() {
                        ui.spacing_mut().item_spacing.y = 0.0;
                    }
                    let (inner, mut action) = if let Some(confirm) = confirm {
                        (
                            confirm::body(ui, title, confirm, |body| {
                                body.spacing_mut().item_spacing.y = content_gap;
                                content(body)
                            }),
                            None,
                        )
                    } else {
                        let header = !title.is_empty()
                            || options.close_label.is_some()
                            || options.extra.is_some();
                        let action = header
                            .then(|| {
                                ModalStyle::section(
                                    ui,
                                    style.header_padding,
                                    None,
                                    Default::default(),
                                    |ui| {
                                        dialog_header(
                                            ui,
                                            title,
                                            options,
                                            DialogClosePlacement::End,
                                            options.draggable_title.then_some(offset_id),
                                        )
                                    },
                                )
                            })
                            .flatten();
                        if header {
                            ui.add_space(6.0);
                        }
                        (
                            ModalStyle::section(
                                ui,
                                style.body_padding,
                                None,
                                Default::default(),
                                content,
                            ),
                            action,
                        )
                    };
                    if custom_footer.is_some()
                        || options.footer.is_some()
                        || options.footer_render.is_some()
                    {
                        ui.add_space(12.0);
                        let corners = egui::CornerRadius {
                            nw: 0,
                            ne: 0,
                            ..frame.corner_radius
                        };
                        action = ModalStyle::section(
                            ui,
                            style.footer_padding,
                            style.footer_fill,
                            corners,
                            |ui| {
                                if let Some(render) = custom_footer {
                                    ui.scope(render).inner
                                } else if let Some(confirm) = confirm {
                                    confirm::footer(ui, id, confirm, options)
                                } else {
                                    dialog_footer(ui, options)
                                }
                            },
                        )
                        .or(action);
                    }
                    crate::media::paint_inherited_watermark(ui, frame.fill_rect(ui.min_rect()));
                    (inner, action)
                })
            })
            .inner
        })
    });
    let origin = origin.unwrap_or_else(|| panel.response.rect.center());
    let transform = modal_scale(origin, opacity);
    ctx.set_transform_layer(layer, transform);
    if transform != TSTransform::IDENTITY {
        // egui maps pointer hits through the layer, but AccessKit uses widget coordinates.
        // Transform the panel root so assistive tools also report the visible positions.
        ctx.accesskit_node_builder(id, |node| {
            let scale = f64::from(transform.scaling);
            node.set_transform(egui::accesskit::Affine::new([
                scale,
                0.0,
                0.0,
                scale,
                f64::from(transform.translation.x),
                f64::from(transform.translation.y),
            ]));
        });
    }
    if motion && !blur.capturing {
        let shapes = capture_shapes(ctx, layer, first_shape);
        retain_paint(
            ctx,
            snapshot_id,
            ModalSnapshot {
                opacity,
                origin,
                shapes,
            },
        );
    }
    // Children may register a container-scoped drawer while the modal body is drawn.
    // Resolve the top dialog afterwards so Escape dismisses one active layer.
    let is_top_modal = ctx
        .memory(|memory| memory.top_modal_layer() == Some(backdrop_response.layer_id))
        && stacking::is_top_dialog(ctx, backdrop_response.layer_id);
    let response = egui::ModalResponse {
        response: panel.response,
        backdrop_response,
        inner: panel.inner,
        is_top_modal,
        any_popup_open,
    };
    if opacity == 1.0 && mask_opacity == 1.0 && !blur.capturing {
        notify_dialog_settled(ctx, id, options, true);
    }
    let result = dialog_result(response, open, options);
    remember_dialog_focus(ctx, id, *open, options.restore_focus);
    Some(result)
}

/// Replace the modal body with Ant's four-row loading skeleton. Example: pass `fetching` while data loads.
pub fn modal_loading<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    mut options: DialogOptions<'_>,
    loading: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<Option<R>>> {
    if loading {
        options.footer = None;
        options.footer_render = None;
    }
    modal_with(ctx, id, open, title, options, |ui| {
        if loading {
            crate::skeleton_with(
                ui,
                crate::SkeletonOptions {
                    active: true,
                    title: false,
                    rows: Some(4),
                    ..Default::default()
                },
            );
            None
        } else {
            Some(content(ui))
        }
    })
}

/// Paint and hit-test an unscaled mask beneath the panel. Example: alpha 0 still blocks background clicks.
fn modal_backdrop(
    ctx: &Context,
    id: Id,
    blur: &Backdrop,
    options: DialogOptions<'_>,
    opacity: f32,
) -> Response {
    let viewport = ctx.content_rect();
    let area = egui::Area::new(id.with("modal backdrop"))
        .order(egui::Order::Foreground)
        .anchor(Align2::LEFT_TOP, Vec2::ZERO)
        .sense(Sense::CLICK | Sense::DRAG)
        .fade_in(false);
    stacking::register(ctx, area.layer(), None, PopupType::Modal);
    ctx.memory_mut(|memory| memory.set_modal_layer(area.layer()));
    let painter = ctx.layer_painter(area.layer());
    if let Some(colors) = options.modal_style.mask_gradient
        && options.mask
        && !blur.capturing
    {
        blur.paint(&painter, ctx.viewport_rect(), opacity);
        ModalStyle::paint_gradient(&painter, colors, opacity);
    } else {
        paint_dialog_mask(&painter, blur, options.mask, opacity);
    }
    area.show(ctx, |ui| ui.set_min_size(viewport.size()))
        .response
}

/// Scale the panel around a stationary origin. Example: opacity 0 maps to scale 0.2.
fn modal_scale(origin: Pos2, opacity: f32) -> TSTransform {
    let scaling = egui::lerp(0.2..=1.0, opacity);
    TSTransform::new((1.0 - scaling) * origin.to_vec2(), scaling)
}

/// Starting values for the current Modal transition.
#[derive(Clone, Copy, Default)]
struct ModalMotion {
    /// Whether the motion is heading toward visibility.
    open: bool,
    /// Frame time at the last visibility change.
    started: f64,
    /// Panel opacity and scale progress at the visibility change.
    panel: f32,
    /// Backdrop opacity progress at the visibility change.
    mask: f32,
    /// Recent click position, held through reversal so the panel stays in place.
    origin: Option<Pos2>,
}

/// Evaluate the separate 200 ms panel and mask animations. Example: halfway through entry the mask is 0.5.
fn modal_motion(ctx: &Context, id: Id, open: bool, enabled: bool) -> (f32, f32, Option<Pos2>) {
    let (now, click) = ctx.input(|input| {
        let click = input
            .pointer
            .primary_clicked()
            .then(|| {
                input.events.iter().rev().find_map(|event| match event {
                    egui::Event::PointerButton {
                        pos,
                        pressed: false,
                        button: egui::PointerButton::Primary,
                        ..
                    } => Some(*pos),
                    _ => None,
                })
            })
            .flatten();
        (input.time, click)
    });
    let animation = id.with("modal animation");
    let (panel, mask, origin) = ctx.data_mut(|data| {
        let click_id = Id::unique("Ant modal last click");
        if let Some(pos) = click {
            data.insert_temp(click_id, (now, pos));
        }
        let mut state = data.get_temp::<ModalMotion>(animation).unwrap_or_default();
        if !enabled {
            let progress = f32::from(open);
            state = ModalMotion {
                open,
                started: now,
                panel: progress,
                mask: progress,
                origin: None,
            };
        } else if state.open != open {
            let (panel, mask) = modal_progress(state, now);
            let origin = if open && panel == 0.0 {
                data.get_temp::<(f64, Pos2)>(click_id)
                    .filter(|(time, _)| now - time < 0.1)
                    .map(|(_, pos)| pos)
            } else {
                state.origin
            };
            state = ModalMotion {
                open,
                started: now,
                panel,
                mask,
                origin,
            };
        }
        data.insert_temp(animation, state);
        let (panel, mask) = modal_progress(state, now);
        (panel, mask, state.origin)
    });
    if panel != f32::from(open) || mask != f32::from(open) {
        ctx.request_repaint();
    }
    (panel, mask, origin)
}

/// Resolve the current animation values. Example: an elapsed 200 ms returns both target values.
fn modal_progress(state: ModalMotion, now: f64) -> (f32, f32) {
    let target = f32::from(state.open);
    let t = ((now - state.started) as f32 / 0.2).clamp(0.0, 1.0);
    if t == 1.0 || (state.panel == target && state.mask == target) {
        return (target, target);
    }
    let (x1, y1, x2, y2) = if state.open {
        (0.08, 0.82, 0.17, 1.0)
    } else {
        (0.78, 0.14, 0.15, 0.86)
    };
    let panel = css_bezier(t, x1, y1, x2, y2);
    (
        egui::lerp(state.panel..=target, panel),
        egui::lerp(state.mask..=target, t),
    )
}

/// Resolve a CSS cubic Bézier by elapsed time. Example: t = 0.5 on a linear curve yields 0.5.
pub(crate) fn css_bezier(time: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> f32 {
    if time == 0.0 || time == 1.0 {
        return time;
    }
    let coordinate = |t: f32, a: f32, b: f32| {
        let remaining = 1.0 - t;
        3.0 * remaining * t * (remaining * a + t * b) + t.powi(3)
    };
    // CSS elapsed time is the x coordinate, so invert x before evaluating the y coordinate.
    let (mut left, mut right) = (0.0, 1.0);
    for _ in 0..14 {
        let mid = (left + right) * 0.5;
        if coordinate(mid, x1, x2) < time {
            left = mid;
        } else {
            right = mid;
        }
    }
    coordinate((left + right) * 0.5, y1, y2)
}

/// Last modal visuals and their alpha at the time of capture.
#[derive(Clone)]
struct ModalSnapshot {
    /// Opacity already applied to the captured visuals.
    opacity: f32,
    /// Global point the captured panel scales around during exit.
    origin: Pos2,
    /// Paint data without an interactive caller UI.
    shapes: Arc<[ClippedShape]>,
}

/// Show a right-side inspector with modal focus. Example: `drawer(ctx, id, &mut open, "Edit user", draw)`.
pub fn drawer<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    drawer_with(
        ctx,
        id,
        open,
        title,
        DrawerPlacement::Right,
        DialogOptions {
            size: 378.0,
            ..Default::default()
        },
        content,
    )
    .map(|result| result.inner)
}

/// Draw a dialog against the selected edge. Keep calling it while closed to show the exit.
pub fn drawer_with<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    placement: DrawerPlacement,
    options: DialogOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<R>> {
    drawer_presented(
        ctx,
        id,
        open,
        title,
        placement,
        options,
        DrawerPresentation::default(),
        content,
    )
}

/// Draw a Drawer within host bounds or with a controlled child push.
/// Example: set child_open when the nested Drawer opens and give each Drawer its own ID.
pub fn drawer_presented<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    placement: DrawerPlacement,
    options: DialogOptions<'_>,
    presentation: DrawerPresentation,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<R>> {
    draw_drawer(
        ctx,
        id,
        open,
        title,
        placement,
        options,
        presentation,
        None,
        content,
    )
    .map(|(result, _)| result)
}

/// Show a Drawer whose body switches from the loading skeleton to its content.
/// Example: children are rendered once `loading` becomes false.
pub fn drawer_loading<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    placement: DrawerPlacement,
    options: DialogOptions<'_>,
    loading: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<DialogResult<Option<R>>> {
    drawer_with(ctx, id, open, title, placement, options, |ui| {
        if loading {
            crate::skeleton_with(
                ui,
                crate::SkeletonOptions {
                    active: true,
                    ..Default::default()
                },
            );
            None
        } else {
            Some(content(ui))
        }
    })
}

/// Show a Drawer with a controlled draggable edge. Example: dragging a right drawer left increases its size.
pub fn drawer_resizable<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    placement: DrawerPlacement,
    size: &mut f32,
    mut options: DialogOptions<'_>,
    resize: DrawerResizeOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<(DialogResult<R>, DrawerResizeEvent)> {
    let viewport = ctx.content_rect().size();
    let available = match placement {
        DrawerPlacement::Left | DrawerPlacement::Right => viewport.x,
        DrawerPlacement::Top | DrawerPlacement::Bottom => viewport.y,
    };
    let maximum = dialog_size(resize.max_size, available);
    let minimum = dialog_size(resize.min_size, maximum);
    let bounds = minimum..=maximum;
    options.size = dialog_size(*size, maximum).max(minimum);
    let (result, event) = draw_drawer(
        ctx,
        id,
        open,
        title,
        placement,
        options,
        DrawerPresentation::default(),
        Some(bounds),
        content,
    )?;
    if let Some(next) = event.changed {
        *size = next;
        ctx.request_repaint();
    }
    Some((result, event))
}

/// Draw a Drawer and collect its edge input. Example: no bounds draws a fixed-width panel.
fn draw_drawer<R>(
    ctx: &Context,
    id: Id,
    open: &mut bool,
    title: &str,
    placement: DrawerPlacement,
    options: DialogOptions<'_>,
    presentation: DrawerPresentation,
    resize: Option<std::ops::RangeInclusive<f32>>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<(DialogResult<R>, DrawerResizeEvent)> {
    remember_dialog_focus(ctx, id, *open, options.restore_focus);
    let snapshot_id = id.with("drawer paint snapshot");
    let motion = options.drawer_motion && crate::ThemeMetrics::current_context(ctx).motion;
    let progress = visibility_motion_with(ctx, id, *open, motion);
    if !*open && progress == 0.0 {
        release_paint::<DrawerSnapshot>(ctx, snapshot_id);
        if options.mask_blur {
            backdrop::clear(ctx, id);
        }
        notify_dialog_settled(ctx, id, options, false);
        return None;
    }
    let container = presentation
        .container
        .filter(|bounds| bounds.is_finite() && bounds.is_positive());
    let bounds = container.unwrap_or_else(|| ctx.content_rect());
    let viewport_modal = options.mask && container.is_none();
    let viewport = bounds.size();
    let (anchor, width, height) = match placement {
        DrawerPlacement::Left => (
            Align2::LEFT_TOP,
            dialog_size(options.size, viewport.x),
            viewport.y,
        ),
        DrawerPlacement::Right => (
            Align2::RIGHT_TOP,
            dialog_size(options.size, viewport.x),
            viewport.y,
        ),
        DrawerPlacement::Top => (
            Align2::LEFT_TOP,
            viewport.x,
            dialog_size(options.size, viewport.y),
        ),
        DrawerPlacement::Bottom => (
            Align2::LEFT_BOTTOM,
            viewport.x,
            dialog_size(options.size, viewport.y),
        ),
    };
    let outside = 1.0 - progress;
    let exit_offset = match placement {
        DrawerPlacement::Left => Vec2::new(-width, 0.0),
        DrawerPlacement::Right => Vec2::new(width, 0.0),
        DrawerPlacement::Top => Vec2::new(0.0, -height),
        DrawerPlacement::Bottom => Vec2::new(0.0, height),
    };
    let push = ctx.animate_bool_with_time(
        id.with("drawer child push"),
        presentation.child_open,
        if motion { 0.3 } else { 0.0 },
    );
    let distance = presentation
        .push_distance
        .filter(|distance| distance.is_finite())
        .unwrap_or(180.0)
        .max(0.0);
    let push_offset = -exit_offset.normalized() * distance * push;
    let offset = exit_offset * outside + push_offset;
    if !*open {
        if let Some(snapshot) = retained_paint::<DrawerSnapshot>(ctx, snapshot_id) {
            let blur = exiting_dialog_backdrop(ctx, id, options);
            let painter = leaving_overlay(
                ctx,
                id.with("drawer leaving"),
                &blur,
                options.mask,
                progress,
                container,
                presentation.style.mask_gradient,
            );
            replay_shapes(
                &painter,
                &snapshot.shapes,
                snapshot.exit_offset * outside + push_offset - snapshot.offset,
            );
        }
        return None;
    }
    let panel_size = Vec2::new(width, height);
    let area = if !viewport_modal {
        let rect = anchor.align_size_within_rect(panel_size, bounds);
        egui::Area::new(id)
            .kind(egui::UiKind::Modal)
            .order(egui::Order::Foreground)
            .sense(Sense::hover())
            .fixed_pos(rect.min + offset)
    } else {
        egui::Modal::default_area(id).anchor(anchor, offset)
    }
    .default_size(panel_size)
    .fade_in(false)
    .constrain(false);
    let layer = area.layer();
    let style = presentation.style;
    let frame = overlay_frame(&Theme::current_context(ctx))
        .corner_radius(0)
        .inner_margin(egui::Margin::ZERO);
    let blur = dialog_backdrop(ctx, id, options);
    let shadow = crate::surface::drawer_shadow(match placement {
        DrawerPlacement::Left => [1, 0],
        DrawerPlacement::Right => [-1, 0],
        DrawerPlacement::Top => [0, 1],
        DrawerPlacement::Bottom => [0, -1],
    });
    // Paint the mask separately so retained drawer shapes contain only the panel.
    let inline_backdrop = container.filter(|_| options.mask).map(|bounds| {
        inline_drawer_backdrop(ctx, id, bounds, &blur, progress, layer, style.mask_gradient)
    });
    if inline_backdrop.is_none() {
        stacking::register(ctx, layer, None, PopupType::Drawer);
    }
    if viewport_modal {
        paint_drawer_mask(
            &ctx.layer_painter(layer),
            &blur,
            options.mask,
            progress,
            None,
            style.mask_gradient,
        );
    }
    let first_shape = shape_count(ctx, layer);
    let mut resize_event = DrawerResizeEvent::default();
    let draw = |ui: &mut Ui| {
        stacking::scoped_parent(ctx, layer, || {
            if blur.capturing {
                // Keep the panel out of the backdrop capture, including its directional shadow.
                ui.set_opacity(0.0);
            }
            let item_gap = ui.spacing().item_spacing.y;
            crate::surface::shadowed_surface(ui, frame, shadow, |ui| {
                // Reserve the requested panel size before laying out its content. Narrow
                // headers may contain wide actions, which must not widen the anchored panel.
                let (panel, _) = ui.allocate_exact_size(panel_size, Sense::hover());
                let mut content_ui = ui.new_child(UiBuilder::new().max_rect(panel));
                content_ui.set_width(width);
                content_ui.set_height(height);
                content_ui.set_clip_rect(ui.clip_rect().intersect(panel));
                content_ui.spacing_mut().item_spacing.y = 0.0;
                let ui = &mut content_ui;
                let header_action = drawer_header(ui, title, options, style);
                let (footer_top, footer_action) = drawer_footer(ui, panel, options, style);
                let mut body_bounds = panel;
                body_bounds.min.y = ui.next_widget_position().y.min(footer_top);
                body_bounds.max.y = footer_top;
                let body_bounds = drawer_inset(
                    body_bounds,
                    style.body_padding.unwrap_or(egui::Margin::same(24)),
                );
                let mut body = ui.new_child(
                    UiBuilder::new()
                        .id_salt("drawer body")
                        .max_rect(body_bounds),
                );
                body.set_clip_rect(body.clip_rect().intersect(body_bounds));
                // Keep oversized content inside the body. A fixed footer must remain
                // reachable while the body scrolls or the drawer is resized.
                body.spacing_mut().item_spacing.y = item_gap;
                body.spacing_mut().scroll.fade.strength = 0.0;
                let inner = egui::ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .max_height(body_bounds.height())
                    .show(&mut body, content)
                    .inner;
                if let Some(bounds) = resize.filter(|_| !blur.capturing) {
                    resize_event = drawer_dragger(
                        ui,
                        id.with("resize"),
                        panel,
                        placement,
                        options.size,
                        bounds,
                    );
                }
                crate::media::paint_inherited_watermark(ui, panel);
                (inner, footer_action.or(header_action))
            })
            .inner
        })
    };
    let dialog_layer = inline_backdrop
        .as_ref()
        .map_or(layer, |backdrop| backdrop.layer_id);
    let mut response = if !viewport_modal {
        let any_popup_open = Popup::is_any_open(ctx);
        area.show(ctx, |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(bounds));
            let panel = ui.scope_builder(UiBuilder::new().sense(Sense::CLICK | Sense::DRAG), draw);
            egui::ModalResponse {
                // The shared result ignores backdrop clicks when there is no mask.
                backdrop_response: inline_backdrop.unwrap_or_else(|| panel.response.clone()),
                response: panel.response,
                inner: panel.inner,
                is_top_modal: false,
                any_popup_open,
            }
        })
        .inner
    } else {
        egui::Modal::new(id)
            .area(area)
            .backdrop_color(Color32::TRANSPARENT)
            .frame(Frame::NONE)
            .show(ctx, draw)
    };
    response.is_top_modal = stacking::is_top_dialog(ctx, dialog_layer);
    if motion && !blur.capturing {
        let shapes = capture_shapes(ctx, layer, first_shape);
        retain_paint(
            ctx,
            snapshot_id,
            DrawerSnapshot {
                offset,
                exit_offset,
                shapes,
            },
        );
    }
    if progress == 1.0 && !blur.capturing {
        notify_dialog_settled(ctx, id, options, true);
    }
    let result = dialog_result(
        response,
        open,
        DialogOptions {
            mask_closable: options.mask && options.mask_closable,
            ..options
        },
    );
    remember_dialog_focus(ctx, id, *open, options.restore_focus);
    Some((result, resize_event))
}

/// Cover and intercept only the host rectangle of an inline Drawer.
fn inline_drawer_backdrop(
    ctx: &Context,
    id: Id,
    bounds: egui::Rect,
    blur: &Backdrop,
    opacity: f32,
    panel: LayerId,
    gradient: Option<[Color32; 2]>,
) -> Response {
    let area = egui::Area::new(id.with("inline drawer backdrop"))
        .order(egui::Order::Foreground)
        .fixed_pos(bounds.min)
        .default_size(bounds.size())
        .constrain(false)
        .fade_in(false)
        .sense(Sense::CLICK | Sense::DRAG);
    stacking::register(ctx, area.layer(), None, PopupType::Drawer);
    stacking::register_part(ctx, panel, area.layer());
    paint_drawer_mask(
        &ctx.layer_painter(area.layer()),
        blur,
        true,
        opacity,
        Some(bounds),
        gradient,
    );
    area.show(ctx, |ui| ui.set_min_size(bounds.size())).response
}

/// Draw the four-point edge identified by the drawer placement. Example: a bottom drawer uses its top edge.
fn drawer_dragger(
    ui: &mut Ui,
    id: Id,
    mut edge: egui::Rect,
    placement: DrawerPlacement,
    size: f32,
    bounds: std::ops::RangeInclusive<f32>,
) -> DrawerResizeEvent {
    let horizontal = matches!(placement, DrawerPlacement::Left | DrawerPlacement::Right);
    match placement {
        DrawerPlacement::Left => edge.min.x = (edge.max.x - 4.0).max(edge.min.x),
        DrawerPlacement::Right => edge.max.x = (edge.min.x + 4.0).min(edge.max.x),
        DrawerPlacement::Top => edge.min.y = (edge.max.y - 4.0).max(edge.min.y),
        DrawerPlacement::Bottom => edge.max.y = (edge.min.y + 4.0).min(edge.max.y),
    }
    // The resize strip sits outside the frame's content margins. It shares
    // the panel layer but needs its own clip to receive pointer input.
    let mut handle = ui.new_child(UiBuilder::new().max_rect(edge));
    handle.set_clip_rect(edge.intersect(ui.ctx().content_rect()));
    let response = handle
        .interact(edge, id, Sense::drag())
        .on_hover_cursor(if horizontal {
            egui::CursorIcon::ResizeHorizontal
        } else {
            egui::CursorIcon::ResizeVertical
        });
    let dragging = response.dragged();
    if dragging || response.hovered() {
        let opacity = if dragging { 0.3 } else { 0.2 };
        ui.ctx().layer_painter(ui.layer_id()).rect_filled(
            edge,
            0,
            Theme::current(ui).primary.normal.gamma_multiply(opacity),
        );
    }
    let mut movement = if horizontal {
        response.drag_delta().x
    } else {
        response.drag_delta().y
    };
    if matches!(placement, DrawerPlacement::Right | DrawerPlacement::Bottom) {
        movement = -movement;
    }
    let next = (size + movement).clamp(*bounds.start(), *bounds.end());
    DrawerResizeEvent {
        started: response.drag_started(),
        changed: (dragging && next != size).then_some(next),
        ended: response.drag_stopped(),
    }
}

/// Draw the closing backdrop and retain modal input blocking without a live content callback.
fn leaving_overlay(
    ctx: &Context,
    id: Id,
    blur: &Backdrop,
    mask: bool,
    opacity: f32,
    container: Option<egui::Rect>,
    gradient: Option<[Color32; 2]>,
) -> egui::Painter {
    let area = egui::Modal::default_area(id).fade_in(false);
    stacking::register(ctx, area.layer(), None, PopupType::Drawer);
    let painter = ctx.layer_painter(area.layer());
    paint_drawer_mask(&painter, blur, mask, opacity, container, gradient);
    if !mask || container.is_some() {
        let bounds = container.unwrap_or_else(|| ctx.content_rect());
        return painter.with_clip_rect(bounds);
    }
    let modal = egui::Modal::new(id)
        .area(area)
        .backdrop_color(Color32::TRANSPARENT)
        .frame(Frame::NONE)
        .show(ctx, |_| ());
    debug_assert_eq!(painter.layer_id(), modal.response.layer_id);
    painter
}

/// Limit a Drawer backdrop to its host when rendered inline.
fn paint_drawer_mask(
    painter: &egui::Painter,
    blur: &Backdrop,
    mask: bool,
    opacity: f32,
    container: Option<egui::Rect>,
    gradient: Option<[Color32; 2]>,
) {
    let painter =
        container.map_or_else(|| painter.clone(), |bounds| painter.with_clip_rect(bounds));
    let Some([top, bottom]) = gradient else {
        paint_dialog_mask(&painter, blur, mask, opacity);
        return;
    };
    if mask && !blur.capturing {
        let ctx = painter.ctx();
        let bounds = container.unwrap_or_else(|| ctx.content_rect());
        blur.paint(&painter, ctx.viewport_rect(), opacity);
        let mut mesh = egui::Mesh::default();
        mesh.colored_vertex(bounds.left_top(), top.gamma_multiply(opacity));
        mesh.colored_vertex(bounds.right_top(), top.gamma_multiply(opacity));
        mesh.colored_vertex(bounds.right_bottom(), bottom.gamma_multiply(opacity));
        mesh.colored_vertex(bounds.left_bottom(), bottom.gamma_multiply(opacity));
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        painter.add(mesh);
    }
}

/// Capture the background only when blur is requested. Example: a standard dialog needs no texture.
fn dialog_backdrop(ctx: &Context, id: Id, options: DialogOptions<'_>) -> Backdrop {
    if options.mask_blur {
        backdrop::begin(ctx, id, options.mask)
    } else {
        Backdrop::NONE
    }
}

/// Keep an enabled blur on the mask through its exit fade.
fn exiting_dialog_backdrop(ctx: &Context, id: Id, options: DialogOptions<'_>) -> Backdrop {
    if options.mask && options.mask_blur {
        backdrop::retained(ctx, id)
    } else {
        Backdrop::NONE
    }
}

/// Paint the viewport blur and tint. While capturing, both layers stay transparent to expose the source pixels.
fn paint_dialog_mask(painter: &egui::Painter, blur: &Backdrop, mask: bool, opacity: f32) {
    if mask && !blur.capturing {
        let ctx = painter.ctx();
        blur.paint(painter, ctx.viewport_rect(), opacity);
        painter.rect_filled(
            ctx.content_rect(),
            0,
            Color32::from_black_alpha(115).gamma_multiply(opacity),
        );
    }
}

/// Last rendered drawer panel retained while the drawer is closing.
#[derive(Clone)]
struct DrawerSnapshot {
    /// Translation of the drawer from its settled position when these shapes were painted.
    offset: Vec2,
    /// Translation at which the panel is fully outside its original edge.
    exit_offset: Vec2,
    /// Panel visuals, kept independently of live input and content callbacks.
    shapes: Arc<[ClippedShape]>,
}

/// Paint snapshots retained while their component is used in consecutive frames.
struct RetainedPaint<T> {
    /// Current frame generation.
    generation: u32,
    /// Last touched generation and paint data for each component.
    entries: HashMap<Id, (u32, T)>,
}

impl<T> Default for RetainedPaint<T> {
    /// Create an empty snapshot cache.
    fn default() -> Self {
        Self {
            generation: 0,
            entries: HashMap::new(),
        }
    }
}

impl<T: Send + Sync + 'static> egui::cache::CacheTrait for RetainedPaint<T> {
    /// Release snapshots when their owning component has been unmounted.
    fn update(&mut self) {
        self.entries
            .retain(|_, (last_seen, _)| *last_seen == self.generation);
        self.generation = self.generation.wrapping_add(1);
    }

    /// Count retained component paints.
    fn len(&self) -> usize {
        self.entries.len()
    }
}

/// Retain the current paint output for a component.
pub(crate) fn retain_paint<T: Send + Sync + 'static>(ctx: &Context, id: Id, paint: T) {
    ctx.memory_mut(|memory| {
        let cache = memory.caches.cache::<RetainedPaint<T>>();
        cache.entries.insert(id, (cache.generation, paint));
    });
}

/// Read a paint snapshot and keep it until the next component frame.
pub(crate) fn retained_paint<T: Clone + Send + Sync + 'static>(ctx: &Context, id: Id) -> Option<T> {
    ctx.memory_mut(|memory| {
        let cache = memory.caches.cache::<RetainedPaint<T>>();
        let (last_seen, paint) = cache.entries.get_mut(&id)?;
        *last_seen = cache.generation;
        Some(paint.clone())
    })
}

/// Drop an exit snapshot immediately when its animation ends.
pub(crate) fn release_paint<T: Send + Sync + 'static>(ctx: &Context, id: Id) -> bool {
    ctx.memory_mut(|memory| {
        memory
            .caches
            .cache::<RetainedPaint<T>>()
            .entries
            .remove(&id)
            .is_some()
    })
}

/// A reversible animated visibility transition.
#[derive(Clone, Copy)]
struct VisibilityMotion {
    /// Animated value at the last target change.
    from: f32,
    /// Whether the transition ends fully open.
    open: bool,
    /// Time at which the currently active transition started.
    started: f64,
}

/// Evaluate a reversible 300 ms transition without jumps when the target changes mid-motion.
pub(crate) fn visibility_motion(ctx: &Context, id: Id, open: bool) -> f32 {
    visibility_motion_with(ctx, id, open, true)
}

/// Settle immediately when motion is disabled, retaining the settled value if re-enabled.
fn visibility_motion_with(ctx: &Context, id: Id, open: bool, enabled: bool) -> f32 {
    let now = ctx.input(|input| input.time);
    let animation = id.with("Ant visibility motion");
    let value = ctx.data_mut(|data| {
        let mut state = data
            .get_temp::<VisibilityMotion>(animation)
            .unwrap_or(VisibilityMotion {
                from: 0.0,
                open: false,
                started: now,
            });
        if !enabled || open != state.open {
            state = VisibilityMotion {
                from: if enabled {
                    motion_value(state, now)
                } else {
                    f32::from(open)
                },
                open,
                started: now,
            };
        }
        data.insert_temp(animation, state);
        motion_value(state, now)
    });
    if value != f32::from(open) {
        ctx.request_repaint();
    }
    value
}

/// Settle a surface immediately, for components that only animate when closing.
pub(crate) fn settle_visibility(ctx: &Context, id: Id) {
    let started = ctx.input(|input| input.time);
    ctx.data_mut(|data| {
        data.insert_temp(
            id.with("Ant visibility motion"),
            VisibilityMotion {
                from: 1.0,
                open: true,
                started,
            },
        )
    });
}

/// Resolve the current position of a visibility animation.
fn motion_value(state: VisibilityMotion, now: f64) -> f32 {
    let target = f32::from(state.open);
    let distance = (target - state.from).abs();
    if distance == 0.0 {
        return target;
    }
    let time = (((now - state.started) / 0.3) as f32 / distance).clamp(0.0, 1.0);
    let eased = if state.open {
        1.0 - (1.0 - time).powi(3)
    } else {
        time.powi(3)
    };
    if time == 1.0 {
        target
    } else {
        egui::lerp(state.from..=target, eased)
    }
}

/// Return the next index in a layer's paint list, or zero in an unpainted layer.
pub(crate) fn shape_count(ctx: &Context, layer: LayerId) -> usize {
    ctx.graphics(|graphics| graphics.get(layer).map_or(0, |list| list.next_idx().0))
}

/// Keep the existing output of a surface so animation can continue after its UI has closed.
pub(crate) fn capture_shapes(ctx: &Context, layer: LayerId, first: usize) -> Arc<[ClippedShape]> {
    ctx.graphics(|graphics| {
        graphics
            .get(layer)
            .into_iter()
            .flat_map(|list| list.all_entries().skip(first))
            .filter(|entry| can_replay(&entry.shape))
            .cloned()
            .collect()
    })
}

/// Skip paint callbacks because the original UI may release their renderer data on close.
fn can_replay(shape: &egui::Shape) -> bool {
    match shape {
        egui::Shape::Noop | egui::Shape::Callback(_) => false,
        egui::Shape::Vec(shapes) => shapes.iter().all(can_replay),
        _ => true,
    }
}

/// Redraw retained shapes with their original hit-free clips and an updated position.
pub(crate) fn replay_shapes(painter: &egui::Painter, shapes: &[ClippedShape], offset: Vec2) {
    for entry in shapes {
        let mut shape = entry.shape.clone();
        shape.translate(offset);
        painter
            .with_clip_rect(entry.clip_rect.translate(offset))
            .add(shape);
    }
}

/// Clamp a requested panel dimension to the visible area. Example: 520 in 400 available gives 400.
fn dialog_size(requested: f32, available: f32) -> f32 {
    if requested.is_finite() {
        requested.max(0.0).min(available.max(0.0))
    } else {
        available.max(0.0)
    }
}

/// Apply explicit dismissal rules and move the opened state with its closing action.
fn dialog_result<R>(
    response: egui::ModalResponse<(R, Option<DialogAction>)>,
    open: &mut bool,
    options: DialogOptions<'_>,
) -> DialogResult<R> {
    let escape = options.keyboard
        && response.is_top_modal
        && !response.any_popup_open
        && response
            .response
            .ctx
            .input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape));
    let dismiss = escape
        || response.response.should_close()
        || (options.mask_closable && response.backdrop_response.clicked());
    let action = response
        .inner
        .1
        .or(dismiss.then_some(DialogAction::Dismiss));
    if action.is_some() && !(action == Some(DialogAction::Confirm) && options.defer_confirm_close) {
        *open = false;
        response.response.ctx.request_repaint();
    }
    DialogResult {
        inner: response.inner.0,
        action,
    }
}

/// Notify the host when the settled visibility changes. Example: a dialog born closed emits nothing.
fn notify_dialog_settled(ctx: &Context, id: Id, options: DialogOptions<'_>, open: bool) {
    let Some(callback) = options.after_open_change else {
        return;
    };
    let key = id.with(("settled visibility", ctx.viewport_id()));
    let changed = ctx.data_mut(|data| {
        let previous = data.get_temp::<bool>(key).unwrap_or_default();
        if previous == open {
            return false;
        }
        data.insert_temp(key, open);
        true
    });
    if changed {
        callback(ctx, id, open);
    }
}

/// Capture focus once per open cycle and restore it on dismissal.
/// Example: Escape in an inspector returns focus to the button that opened it.
fn remember_dialog_focus(ctx: &Context, id: Id, open: bool, enabled: bool) {
    let state_id = id.with("previous dialog focus");
    if !enabled {
        ctx.data_mut(|data| data.remove::<Option<Id>>(state_id));
        return;
    }
    if open {
        if ctx
            .data(|data| data.get_temp::<Option<Id>>(state_id))
            .is_none()
        {
            let focused = ctx.memory(|memory| memory.focused());
            ctx.data_mut(|data| data.insert_temp(state_id, focused));
        }
    } else if let Some(restore) = ctx.data(|data| data.get_temp::<Option<Id>>(state_id)) {
        if let Some(restore) = restore
            && let Some(response) = ctx.read_response(restore)
            && !ctx.memory(|memory| memory.allows_interaction(response.layer_id))
        {
            // The old modal layer still blocks focus through its exit and until
            // egui processes the first pass without that layer.
            ctx.request_repaint();
            return;
        }
        ctx.data_mut(|data| data.remove::<Option<Id>>(state_id));
        if let Some(restore) = restore
            && ctx
                .read_response(restore)
                .is_some_and(|response| response.enabled())
        {
            ctx.memory_mut(|memory| memory.request_focus(restore));
            ctx.request_repaint();
        }
    }
}

/// Draw the title, close button and header extras, returning any dismissal action.
fn dialog_header(
    ui: &mut Ui,
    title: &str,
    options: DialogOptions<'_>,
    default_close_placement: DialogClosePlacement,
    drag_offset_id: Option<Id>,
) -> Option<DialogAction> {
    let close_placement = options.close_placement.unwrap_or(default_close_placement);
    let mut action = None;
    ui.horizontal(|ui| {
        if close_placement == DialogClosePlacement::Start && dialog_close_button(ui, options) {
            action = Some(DialogAction::Dismiss);
        }
        let mut title_format = crate::display::typography_format(ui, crate::TextKind::Strong);
        title_format.font_id = crate::ThemeMetrics::current(ui).font(Size::Large);
        title_format.line_height = Some(24.0);
        let title_response = crate::display::paint_text_format(ui, title, title_format);
        if let Some(offset_id) = drag_offset_id {
            let handle = title_response
                .interact(Sense::drag())
                .on_hover_cursor(egui::CursorIcon::Move);
            if handle.dragged() {
                let delta = handle.drag_delta();
                ui.ctx()
                    .data_mut(|d| *d.get_temp_mut_or_default::<Vec2>(offset_id) += delta);
                ui.ctx().request_repaint();
            }
        }
        if options.extra.is_some() || close_placement == DialogClosePlacement::End {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if close_placement == DialogClosePlacement::End && dialog_close_button(ui, options)
                {
                    action = Some(DialogAction::Dismiss);
                }
                if let Some(extra) = options.extra
                    && let Some(result) = extra(ui)
                {
                    action = Some(result);
                }
            });
        }
    });
    action
}

/// Draw and reserve the Drawer header only if it has content. Example: a titleless profile skips it.
fn drawer_header(
    ui: &mut Ui,
    title: &str,
    options: DialogOptions<'_>,
    style: DrawerStyle,
) -> Option<DialogAction> {
    if title.is_empty() && options.close_label.is_none() && options.extra.is_none() {
        return None;
    }
    let response = Frame::new()
        .inner_margin(
            style
                .header_padding
                .unwrap_or(egui::Margin::symmetric(24, 16)),
        )
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            dialog_header(ui, title, options, DialogClosePlacement::Start, None)
        });
    let (rule, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter()
        .rect_filled(rule, 0, Theme::current(ui).text.gamma_multiply(0.06));
    response.inner
}

/// Apply Drawer padding and collapse undersized regions. Example: a 12-point panel can have a zero-width body.
fn drawer_inset(rect: egui::Rect, padding: egui::Margin) -> egui::Rect {
    let min = (rect.min + padding.left_top().max(Vec2::ZERO)).min(rect.max);
    let max = (rect.max - padding.right_bottom().max(Vec2::ZERO)).max(min);
    egui::Rect::from_min_max(min, max)
}

/// Draw custom or default dialog actions. Example: a pending confirmation cannot be clicked.
fn dialog_footer(ui: &mut Ui, options: DialogOptions<'_>) -> Option<DialogAction> {
    let mut action = None;
    if let Some(render_footer) = options.footer_render {
        action = ui.scope(render_footer).inner;
    } else if let Some(footer) = options.footer {
        let (ok, cancel) = dialog_action_labels(ui);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add(
                    Button::primary(label_or(footer.ok_label, ok))
                        .loading(footer.confirm_loading)
                        .enabled(!options.ok_disabled),
                )
                .clicked()
            {
                action = Some(DialogAction::Confirm);
            }
            if let Some(label) = footer.cancel_label
                && ui
                    .add(Button::new(label_or(label, cancel)).enabled(!options.cancel_disabled))
                    .clicked()
            {
                action = Some(DialogAction::Cancel);
            }
        });
    }
    action
}

/// Anchor a Drawer footer to the bottom and return the available body boundary.
fn drawer_footer(
    ui: &mut Ui,
    panel: egui::Rect,
    options: DialogOptions<'_>,
    style: DrawerStyle,
) -> (f32, Option<DialogAction>) {
    if options.footer.is_none() && options.footer_render.is_none() {
        return (panel.bottom(), None);
    }
    let top = ui.next_widget_position().y.min(panel.bottom());
    let padding = style
        .footer_padding
        .unwrap_or(egui::Margin::symmetric(16, 8));
    let mut area = drawer_inset(panel.with_min_y(top), padding);
    let content_height = style
        .footer_content_height
        .filter(|height| height.is_finite())
        .unwrap_or_else(|| crate::ThemeMetrics::current(ui).height(Size::Middle))
        .max(0.0);
    // A right-to-left row centers into its available height. Bound that height
    // to the action row so the footer cannot reserve the entire body.
    area.min.y = (area.max.y - content_height).max(area.min.y);
    // Reserve the paint slot before the footer draws buttons, since its height is content-dependent.
    let background = style
        .footer_background
        .map(|_| ui.painter().add(egui::Shape::Noop));
    let mut footer = ui.new_child(
        UiBuilder::new()
            .id_salt("drawer footer")
            .max_rect(area)
            .layout(egui::Layout::bottom_up(egui::Align::Min)),
    );
    footer.set_clip_rect(footer.clip_rect().intersect(area));
    let action = dialog_footer(&mut footer, options);
    let boundary = (area.top() - padding.topf().max(0.0) - 1.0).max(top);
    if let Some((shape, color)) = background.zip(style.footer_background) {
        ui.painter().set(
            shape,
            egui::Shape::rect_filled(panel.with_min_y(boundary), 0, color),
        );
    }
    ui.painter().hline(
        panel.x_range(),
        boundary + 0.5,
        egui::Stroke::new(1.0, Theme::current(ui).text.gamma_multiply(0.06)),
    );
    (boundary, action)
}

/// Draw a configured dialog close control. Example: disabled close remains visible.
fn dialog_close_button(ui: &mut Ui, options: DialogOptions<'_>) -> bool {
    options.close_label.is_some_and(|label| {
        let label = label_or(
            label,
            match crate::AntLocale::current(ui) {
                crate::AntLocale::EnUs => "Close",
                crate::AntLocale::ZhCn => "关闭",
                crate::AntLocale::JaJp => "閉じる",
            },
        );
        if options.close_disabled {
            ui.add_enabled_ui(false, |ui| {
                close_button(ui, label, 24.0, options.close_icon)
            })
            .inner
        } else {
            close_button(ui, label, 24.0, options.close_icon)
        }
    })
}

/// Build a raised Ant surface. Example: modal frames use the same surface as popovers.
pub(crate) fn overlay_frame(theme: &Theme) -> Frame {
    themed_surface_frame(theme)
        .stroke(egui::Stroke::NONE)
        .shadow(overlay_shadow())
}

/// Build the native shadow used by raised popups, tooltip, modal, and drawer surfaces.
fn overlay_shadow() -> egui::epaint::Shadow {
    egui::epaint::Shadow {
        offset: [0, 6],
        blur: 16,
        spread: 0,
        color: Color32::from_black_alpha(30),
    }
}

/// Draw an accessible close glyph sized to the current surface.
pub(crate) fn close_icon(ui: &mut Ui, label: &str, size: f32) -> bool {
    close_button(ui, label, size, None)
}

/// Draw a close button with an optional replacement glyph. Example: `None` uses Ant Close.
fn close_button(ui: &mut Ui, label: &str, size: f32, glyph: Option<OfficialIcon>) -> bool {
    let theme = Theme::current(ui);
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), egui::Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if response.is_pointer_button_down_on() {
        ui.painter().rect_filled(rect, 4, theme.active_fill);
    } else if response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 4, theme.hover_fill);
    }
    if let Some(icon) = glyph.or_else(|| OfficialIcon::find("close", IconStyle::Outlined)) {
        let color = if response.hovered() || response.has_focus() {
            theme.text
        } else {
            theme.secondary_text()
        };
        icon.paint(
            ui,
            egui::Rect::from_center_size(rect.center(), Vec2::splat(12.0)),
            IconColors {
                primary: color,
                secondary: color,
            },
        );
    }
    response.clicked()
}

/// Content for one step of a guided tour.
#[derive(Clone, Copy, Debug)]
pub struct TourStep<'a> {
    /// Heading for the explanation.
    pub title: &'a str,
    /// Instructions or information for this step.
    pub description: &'a str,
}

/// Configure the target, mask and navigation of an Ant guided tour.
#[derive(Clone, Copy, Debug)]
pub struct TourOptions<'a> {
    /// Viewport-space target rectangles in step order. An absent target centers the panel.
    pub targets: &'a [Option<egui::Rect>],
    /// Preferred placement relative to a target. Use [`TOUR_CENTER`] to center over it.
    pub placement: RectAlign,
    /// Extra horizontal and vertical space inside the highlight cutout.
    pub gap: Vec2,
    /// Radius of the highlight cutout.
    pub highlight_radius: f32,
    /// Color of the mask. Omit it to allow interaction with the rest of the viewport.
    pub mask: Option<Color32>,
    /// Block pointer input inside the highlighted region.
    pub disabled_interaction: bool,
    /// Draw an arrow toward the active target.
    pub arrow: bool,
    /// Handle Escape and the left and right arrow keys.
    pub keyboard: bool,
}

/// Center the card over the target or, when there is none, in the viewport.
pub const TOUR_CENTER: RectAlign = RectAlign {
    parent: Align2::CENTER_CENTER,
    child: Align2::CENTER_CENTER,
};

impl Default for TourOptions<'_> {
    /// Use a bottom panel and a six-point highlight gap. Example: a missing target centers the panel.
    fn default() -> Self {
        Self {
            targets: &[],
            placement: RectAlign::BOTTOM,
            gap: Vec2::splat(6.0),
            highlight_radius: 2.0,
            mask: Some(Color32::from_black_alpha(128)),
            disabled_interaction: false,
            arrow: true,
            keyboard: true,
        }
    }
}

/// Render the active step in the center of the viewport. Example: `tour(ctx, id, &mut step, &steps)`.
pub fn tour(ctx: &Context, id: Id, active: &mut Option<usize>, steps: &[TourStep<'_>]) {
    tour_with(ctx, id, active, steps, TourOptions::default());
}

/// Highlight the active target and guide the user through the configured steps.
/// Example: `TourOptions { targets: &[Some(button_rect)], ..Default::default() }`.
pub fn tour_with(
    ctx: &Context,
    id: Id,
    active: &mut Option<usize>,
    steps: &[TourStep<'_>],
    options: TourOptions<'_>,
) {
    tour_presented(ctx, id, active, steps, options, &[]);
}

/// Per-step presentation for guided tours.
#[derive(Clone, Copy, Default)]
pub struct TourPresentation<'a> {
    /// Draw the card and arrow in the primary color.
    pub primary: bool,
    /// Override this step's panel placement.
    pub placement: Option<RectAlign>,
    /// Override this step's mask. An inner `None` allows clicks outside the guide.
    pub mask: Option<Option<Color32>>,
    /// A background tint applied across the viewport behind the cutout mask.
    pub mask_background: Option<Color32>,
    /// Override arrow visibility.
    pub arrow: Option<bool>,
    /// Label for the close button. Use an empty string to hide it.
    pub close_label: Option<&'a str>,
    /// Label for Previous.
    pub previous_label: Option<&'a str>,
    /// Label for Next or Finish.
    pub next_label: Option<&'a str>,
    /// Draw a cover inside the panel before its title.
    pub cover: Option<fn(&mut Ui)>,
    /// Replace the title text with native content. Example: a heading with a status icon.
    pub title: Option<&'a dyn Fn(&mut Ui)>,
    /// Replace the description text with native content. Example: a button that opens help.
    pub description: Option<&'a dyn Fn(&mut Ui)>,
    /// Draw the step indicator. Example: render `current + 1` and `total` instead of dots.
    pub indicators: Option<fn(&mut Ui, usize, usize)>,
    /// Draw the footer actions. Example: return `Next` when the caller's button is pressed.
    pub actions: Option<fn(&mut Ui, usize, usize) -> Option<TourAction>>,
    /// Reserve space for custom contents, before the panel padding is added.
    pub min_width: Option<f32>,
    /// Use a custom close glyph in the existing keyboard-accessible button.
    pub close_icon: Option<OfficialIcon>,
    /// Render the whole body of this step's card with caller-owned controls.
    pub panel: Option<&'a TourPanelRenderer<'a>>,
    /// Replace the card background, shadow and padding. The placement arrow uses its fill.
    pub panel_frame: Option<Frame>,
    /// Visible rectangle of the target's scroll container. Defaults to the root viewport.
    pub scroll_viewport: Option<egui::Rect>,
    /// Request that the host reveal an offscreen target for this step.
    pub scroll_into_view: Option<&'a dyn Fn(TourScrollRequest)>,
}

/// Information available to a full Tour card renderer.
#[derive(Clone, Copy, Debug)]
pub struct TourPanelInfo<'a> {
    /// Zero-based active step.
    pub index: usize,
    /// Total number of steps.
    pub total: usize,
    /// Title and description provided for this step.
    pub step: TourStep<'a>,
}

/// Paint the active Tour card. Return a navigation action after a control activates.
pub type TourPanelRenderer<'a> = dyn Fn(&mut Ui, TourPanelInfo<'_>) -> Option<TourAction> + 'a;

/// Geometry sent to the host when a tour target needs to be scrolled into view.
#[derive(Clone, Copy, Debug)]
pub struct TourScrollRequest {
    /// Zero-based active step.
    pub index: usize,
    /// Complete viewport-space target rectangle, including the part beyond the clip.
    pub target: egui::Rect,
    /// Visible rectangle of the target's scroll container.
    pub viewport: egui::Rect,
}

/// A navigation event for an open tour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TourEvent {
    /// Changed to the indicated step.
    Changed(usize),
    /// Dismissed this step.
    Closed(usize),
    /// Completed the last step.
    Finished,
}

/// Draw a tour with step-specific presentation and return its navigation event.
/// Example: the last step's primary action returns `TourEvent::Finished`.
pub fn tour_presented(
    ctx: &Context,
    id: Id,
    active: &mut Option<usize>,
    steps: &[TourStep<'_>],
    mut options: TourOptions<'_>,
    presentations: &[TourPresentation<'_>],
) -> Option<TourEvent> {
    let highlight_id = id.with("tour highlight motion");
    let scroll_id = id.with("tour scroll request");
    let Some(index) = *active else {
        clear_tour_geometry(ctx, highlight_id, scroll_id);
        return None;
    };
    let Some(step) = steps.get(index) else {
        *active = None;
        clear_tour_geometry(ctx, highlight_id, scroll_id);
        return None;
    };
    let presentation = presentations.get(index).copied().unwrap_or_default();
    options.placement = presentation.placement.unwrap_or(options.placement);
    options.mask = presentation.mask.unwrap_or(options.mask);
    options.arrow = presentation.arrow.unwrap_or(options.arrow);
    let viewport = ctx.content_rect();
    let target = options
        .targets
        .get(index)
        .copied()
        .flatten()
        .filter(|rect| rect.is_finite() && rect.is_positive());
    request_tour_scroll(ctx, scroll_id, index, target, viewport, presentation);
    let highlight = target
        .map(|rect| {
            rect.expand2(options.gap.max(Vec2::ZERO))
                .intersect(viewport)
        })
        .filter(|rect| rect.is_positive());
    let painted_highlight = tour_highlight_motion(ctx, highlight_id, index, highlight);
    let mask_layer = tour_mask(
        ctx,
        id,
        viewport,
        highlight,
        painted_highlight,
        options,
        presentation.mask_background,
    );
    let panel_id = id.with("tour panel");
    let panel_layer = LayerId::new(egui::Order::Foreground, panel_id);
    stacking::register_part(ctx, panel_layer, mask_layer);
    let center_panel = options.placement == TOUR_CENTER;
    let theme = Theme::current_context(ctx);
    let last = index + 1 == steps.len();
    let next_label = presentation
        .next_label
        .unwrap_or(if last { "Finish" } else { "Next" });
    let previous_label = presentation.previous_label.unwrap_or("Previous");
    let preferred_width = tour_width(
        ctx,
        step,
        steps.len(),
        index > 0,
        previous_label,
        next_label,
    )
    .max(
        presentation
            .min_width
            .filter(|width| width.is_finite())
            .unwrap_or(0.0),
    )
    .min(488.0);
    let fill = if presentation.primary {
        theme.primary.normal
    } else {
        theme.surface
    };
    let horizontal = options.placement.parent.y() == options.placement.child.y()
        && options.placement.parent.x() != options.placement.child.x();
    let radius = if presentation.primary && !horizontal {
        6
    } else {
        8
    };
    let frame = presentation.panel_frame.unwrap_or_else(|| {
        overlay_frame(&theme)
            .fill(fill)
            .inner_margin(16)
            .corner_radius(radius)
    });
    let margin = frame.total_margin().sum().x;
    let width = preferred_width.min((viewport.width() - margin).max(1.0));
    let card_width = width + margin;
    let draw = |ui: &mut Ui| {
        stacking::scoped_parent(ctx, panel_layer, || {
            if let Some(panel) = presentation.panel {
                ui.set_width(width);
                panel(
                    ui,
                    TourPanelInfo {
                        index,
                        total: steps.len(),
                        step: *step,
                    },
                )
            } else {
                tour_panel(
                    ui,
                    step,
                    index,
                    steps.len(),
                    width,
                    next_label,
                    presentation,
                )
            }
        })
    };
    let panel = if let Some(highlight) = highlight.filter(|_| !center_panel) {
        let align = options.placement;
        let expected_height =
            egui::AreaState::load(ctx, panel_id).map_or(116.0, |state| state.rect().height());
        let desired_size = egui::vec2(card_width, expected_height);
        let aligned = align.align_rect(&highlight, desired_size, 12.0);
        // Ant keeps the preferred side when only the cross-axis is obstructed.
        // Shift on that axis instead of falling back to a different side.
        let shift = tour_cross_axis_shift(align, aligned, viewport);
        Popup::new(
            panel_id,
            ctx.clone(),
            highlight.translate(shift),
            mask_layer,
        )
        .align(align)
        .gap(12.0)
        .width(desired_size.x)
        .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
        .frame(frame)
        .show(draw)
    } else {
        let centered = egui::Area::new(panel_id)
            .order(egui::Order::Foreground)
            .default_width(card_width)
            .fade_in(false)
            .movable(false);
        let centered = if let Some(target) = target.filter(|_| center_panel) {
            // The upstream center placement shares the target's center, even near a viewport edge.
            centered
                .fixed_pos(target.center())
                .pivot(Align2::CENTER_CENTER)
                .constrain(false)
        } else {
            centered.anchor(Align2::CENTER_CENTER, Vec2::ZERO)
        };
        Some(centered.show(ctx, |ui| frame.show(ui, draw).inner))
    };
    let panel = panel?;
    if options.arrow
        && !center_panel
        && let Some(target) = target.filter(|_| highlight.is_some())
    {
        paint_popup_arrow(target, &panel.response, frame.fill);
    }
    let mut action = panel.inner;
    if options.keyboard && action.is_none() {
        action = ctx.input_mut(|input| {
            if presentation.close_label != Some("")
                && input.consume_key(Modifiers::NONE, Key::Escape)
            {
                Some(TourAction::Close)
            } else if index > 0 && input.consume_key(Modifiers::NONE, Key::ArrowLeft) {
                Some(TourAction::Previous)
            } else if !last && input.consume_key(Modifiers::NONE, Key::ArrowRight) {
                Some(TourAction::Next)
            } else {
                None
            }
        });
    }
    let event = match action? {
        TourAction::Close => TourEvent::Closed(index),
        TourAction::Previous => TourEvent::Changed(index.checked_sub(1)?),
        TourAction::Next if last => TourEvent::Finished,
        TourAction::Next => TourEvent::Changed(index + 1),
    };
    *active = match event {
        TourEvent::Changed(index) => Some(index),
        TourEvent::Closed(_) | TourEvent::Finished => None,
    };
    ctx.data_mut(|data| data.remove::<usize>(scroll_id));
    ctx.request_repaint();
    Some(event)
}

/// Drop target geometry from a completed session. Example: a reopened tour may request scrolling again.
fn clear_tour_geometry(ctx: &Context, highlight: Id, scroll: Id) {
    ctx.data_mut(|data| {
        data.remove::<TourHighlightMotion>(highlight);
        data.remove::<usize>(scroll);
    });
}

/// Tell the host that a target is clipped. Example: target below a scroll area requests one reveal.
fn request_tour_scroll(
    ctx: &Context,
    id: Id,
    index: usize,
    target: Option<egui::Rect>,
    viewport: egui::Rect,
    presentation: TourPresentation<'_>,
) {
    let viewport = presentation
        .scroll_viewport
        .map_or(viewport, |container| viewport.intersect(container));
    if let (Some(scroll), Some(target)) = (presentation.scroll_into_view, target)
        && viewport.is_positive()
        && !viewport.contains_rect(target)
    {
        let requested = ctx.data_mut(|data| {
            if data.get_temp::<usize>(id) == Some(index) {
                return false;
            }
            data.insert_temp(id, index);
            true
        });
        if requested {
            // Only one request per clipped interval lets a smooth host scroll finish without restarting.
            scroll(TourScrollRequest {
                index,
                target,
                viewport,
            });
            ctx.request_repaint();
        }
    } else {
        ctx.data_mut(|data| data.remove::<usize>(id));
    }
}

/// A transition between target cutouts. The settled target separately owns pointer interactions.
#[derive(Clone, Copy)]
struct TourHighlightMotion {
    /// Step currently being highlighted.
    step: usize,
    /// Visible rectangle when the transition started.
    from: egui::Rect,
    /// Rectangle at the destination step.
    to: egui::Rect,
    /// Start time in egui seconds.
    started: f64,
}

impl TourHighlightMotion {
    /// Locate the cutout in the 300 ms transition. Example: after 300 ms it equals the destination.
    fn rect(self, now: f64) -> egui::Rect {
        let time = ((now - self.started) / 0.3).clamp(0.0, 1.0) as f32;
        self.from
            .lerp_towards(&self.to, css_bezier(time, 0.25, 0.1, 0.25, 1.0))
    }
}

/// Animate between highlighted steps, settling immediately when no previous target is available.
fn tour_highlight_motion(
    ctx: &Context,
    id: Id,
    step: usize,
    target: Option<egui::Rect>,
) -> Option<egui::Rect> {
    let Some(to) = target else {
        ctx.data_mut(|data| data.remove::<TourHighlightMotion>(id));
        return None;
    };
    let now = ctx.input(|input| input.time);
    let motion = crate::ThemeMetrics::current_context(ctx).motion;
    let rect = ctx.data_mut(|data| {
        let state = data.get_temp_mut_or(
            id,
            TourHighlightMotion {
                step,
                from: to,
                to,
                started: now,
            },
        );
        if !motion || state.step != step {
            *state = TourHighlightMotion {
                step,
                from: if motion { state.rect(now) } else { to },
                to,
                started: now,
            };
        } else if state.to != to {
            // A layout change on the same step follows the target immediately.
            *state = TourHighlightMotion {
                step,
                from: to,
                to,
                started: now,
            };
        }
        state.rect(now)
    });
    if rect != to {
        ctx.request_repaint();
    }
    Some(rect)
}

/// Navigation action available to a custom guide footer.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TourAction {
    /// Dismiss the guide.
    Close,
    /// Return to the preceding step.
    Previous,
    /// Advance one step, or finish when the last step is active.
    Next,
}

/// Measure the default heading, description and actions for a tour panel.
fn tour_width(
    ctx: &Context,
    step: &TourStep<'_>,
    total: usize,
    has_previous: bool,
    previous_label: &str,
    next_label: &str,
) -> f32 {
    let font = crate::ThemeMetrics::current_context(ctx).font(Size::Middle);
    ctx.fonts_mut(|fonts| {
        let mut text_width = |text: &str| {
            fonts
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
        };
        let actions = text_width(next_label)
            + 16.0
            + if has_previous {
                24.0 + text_width(previous_label)
            } else {
                0.0
            };
        let indicators = if total > 1 { total as f32 * 12.0 } else { 0.0 };
        let footer = indicators + actions;
        let title = if step.title.is_empty() {
            22.0
        } else {
            text_width(step.title) + 30.0
        };
        title.max(text_width(step.description)).max(footer)
    })
}

/// Shift a panel along its edge while preserving the preferred side of the target.
fn tour_cross_axis_shift(align: RectAlign, panel: egui::Rect, viewport: egui::Rect) -> Vec2 {
    let shift =
        |min: f32, max: f32, low: f32, high: f32| (low - min).max(0.0) - (max - high).max(0.0);
    if align.parent.x() == align.child.x() {
        egui::vec2(
            shift(panel.min.x, panel.max.x, viewport.min.x, viewport.max.x),
            0.0,
        )
    } else {
        egui::vec2(
            0.0,
            shift(panel.min.y, panel.max.y, viewport.min.y, viewport.max.y),
        )
    }
}

/// Draw one guide card with a heading, status dots and the available actions.
fn tour_panel(
    ui: &mut Ui,
    step: &TourStep<'_>,
    index: usize,
    total: usize,
    width: f32,
    next_label: &str,
    presentation: TourPresentation<'_>,
) -> Option<TourAction> {
    ui.set_width(width);
    ui.spacing_mut().item_spacing = egui::vec2(8.0, 8.0);
    let theme = Theme::current(ui);
    let foreground = if presentation.primary {
        theme.on_accent
    } else {
        theme.text
    };
    let mut action = None;
    let has_title = presentation.title.is_some() || !step.title.is_empty();
    let top = ui.next_widget_position();
    let close = egui::Rect::from_min_size(
        top + egui::vec2((width - 22.0).max(0.0), 0.0),
        Vec2::splat(22.0),
    );
    let close_label = presentation.close_label.unwrap_or("Close tour");
    if !close_label.is_empty() {
        if tour_close_button(ui, close, close_label, presentation) {
            action = Some(TourAction::Close);
        }
    }
    if let Some(cover) = presentation.cover {
        if !close_label.is_empty() {
            // The cover starts below the close button, which stays pinned to the card.
            ui.add_space(30.0);
        }
        cover(ui);
        if has_title {
            ui.add_space(8.0);
        }
    }
    let mut text_theme = theme;
    text_theme.text = foreground;
    if has_title {
        crate::ConfigProvider::new(text_theme).show(ui, |ui| {
            ui.set_max_width(if close_label.is_empty() {
                width
            } else {
                (width - 30.0).max(1.0)
            });
            if let Some(title) = presentation.title {
                title(ui);
            } else {
                crate::typography(ui, crate::TextKind::Strong, step.title);
            }
        });
    }
    if presentation.description.is_some() || !step.description.is_empty() {
        crate::ConfigProvider::new(text_theme).show(ui, |ui| {
            if let Some(description) = presentation.description {
                description(ui);
            } else {
                crate::typography(ui, crate::TextKind::Body, step.description);
            }
        });
    }
    if !close_label.is_empty() && presentation.cover.is_none() {
        // A very short card still needs a full hit region for the close button.
        let remaining = close.bottom() - ui.next_widget_position().y;
        if remaining > 0.0 {
            ui.add_space(remaining);
        }
    }
    ui.horizontal(|ui| {
        if total > 1 {
            if let Some(indicators) = presentation.indicators {
                crate::ConfigProvider::new(text_theme).show(ui, |ui| indicators(ui, index, total));
            } else {
                tour_indicators(ui, index, total, presentation.primary, foreground);
            }
        }
        if let Some(actions) = presentation.actions {
            if let Some(selected) = ui
                .with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    actions(ui, index, total)
                })
                .inner
            {
                action = Some(selected);
            }
            return;
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let mut next_theme = theme;
            if presentation.primary {
                next_theme.surface = theme.on_accent;
                next_theme.text = theme.primary.normal;
                next_theme.border = theme.on_accent;
            }
            let next = if presentation.primary {
                Button::new(next_label).theme(&next_theme)
            } else {
                Button::primary(next_label)
            };
            if ui.add(next.size(Size::Small)).clicked() {
                action = Some(TourAction::Next);
            }
            let mut previous_theme = theme;
            if presentation.primary {
                previous_theme.surface = theme.primary.normal;
                previous_theme.text = foreground;
                previous_theme.border = foreground.gamma_multiply(0.15);
            }
            if index > 0
                && ui
                    .add(
                        Button::new(presentation.previous_label.unwrap_or("Previous"))
                            .theme(&previous_theme)
                            .size(Size::Small),
                    )
                    .clicked()
            {
                action = Some(TourAction::Previous);
            }
        });
    });
    action
}

/// Draw the Tour close control. Example: the primary card keeps a white glyph on hover.
fn tour_close_button(
    ui: &mut Ui,
    rect: egui::Rect,
    label: &str,
    presentation: TourPresentation<'_>,
) -> bool {
    let theme = Theme::current(ui);
    let response = ui
        .interact(rect, ui.scope_id().with("tour close"), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), label));
    if response.is_pointer_button_down_on() || response.hovered() {
        let alpha = if response.is_pointer_button_down_on() {
            38
        } else {
            15
        };
        let background = if theme.is_dark() {
            Color32::from_white_alpha(alpha)
        } else {
            Color32::from_black_alpha(alpha)
        };
        ui.painter().rect_filled(rect, 4, background);
    }
    if response.has_focus() && crate::ThemeMetrics::current(ui).focus_outline {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            4,
            egui::Stroke::new(3.0, theme.primary.border_hover),
            egui::StrokeKind::Outside,
        );
    }
    if let Some(icon) = presentation
        .close_icon
        .or_else(|| OfficialIcon::find("close", IconStyle::Outlined))
    {
        let color = if presentation.primary {
            theme.on_accent
        } else if response.hovered() {
            theme.text
        } else {
            theme.tertiary_text()
        };
        icon.paint(
            ui,
            egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(40.0 / 3.0)),
            IconColors {
                primary: color,
                secondary: color,
            },
        );
    }
    response.clicked()
}

/// Draw the built-in dots with a step count for assistive technology.
fn tour_indicators(ui: &mut Ui, index: usize, total: usize, primary: bool, foreground: Color32) {
    let theme = Theme::current(ui);
    let display_width = (total as f32 * 12.0 - 6.0).max(0.0);
    let (rect, response) = ui.allocate_exact_size(egui::vec2(display_width, 24.0), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Label,
            true,
            format!("Step {} of {total}", index + 1),
        )
    });
    for indicator in 0..total {
        let color = if primary && index == indicator {
            foreground
        } else if primary {
            foreground.gamma_multiply(0.15)
        } else if index == indicator {
            theme.primary.normal
        } else {
            theme.active_fill
        };
        let center = egui::pos2(rect.left() + 3.0 + 12.0 * indicator as f32, rect.center().y);
        ui.painter().circle_filled(center, 3.0, color);
    }
}

/// Paint the dimmed region and intercept pointer events around the highlighted target.
fn tour_mask(
    ctx: &Context,
    id: Id,
    viewport: egui::Rect,
    highlight: Option<egui::Rect>,
    painted_highlight: Option<egui::Rect>,
    options: TourOptions<'_>,
    background: Option<Color32>,
) -> LayerId {
    let layer = LayerId::new(egui::Order::Foreground, id.with("tour mask"));
    stacking::register(ctx, layer, None, PopupType::Tour);
    let painter = ctx.layer_painter(layer);
    if let Some(background) = background {
        painter.rect_filled(viewport, 0, background);
    }
    if let Some(color) = options.mask {
        if let Some(painted) = painted_highlight {
            for rect in tour_mask_regions(viewport, painted)
                .into_iter()
                .filter(|rect| rect.is_positive())
            {
                painter.rect_filled(rect, 0, color);
            }
            paint_tour_corners(&painter, painted, options.highlight_radius, color);
        } else {
            painter.rect_filled(viewport, 0, color);
        }
        if let Some(highlight) = highlight {
            // Ant Design moves the visible hole while its pointer blockers use the new target.
            for (index, rect) in tour_mask_regions(viewport, highlight)
                .into_iter()
                .enumerate()
                .filter(|(_, rect)| rect.is_positive())
            {
                tour_blocker(ctx, id.with(("tour mask block", index)), rect, layer);
            }
        } else {
            tour_blocker(ctx, id.with("tour viewport blocker"), viewport, layer);
        }
    }
    if options.disabled_interaction
        && let Some(highlight) = highlight
    {
        tour_blocker(ctx, id.with("tour highlight blocker"), highlight, layer);
    }
    layer
}

/// Divide the viewport outside the cutout into four disjoint rectangles.
fn tour_mask_regions(viewport: egui::Rect, cutout: egui::Rect) -> [egui::Rect; 4] {
    [
        egui::Rect::from_min_max(viewport.min, egui::pos2(viewport.right(), cutout.top())),
        egui::Rect::from_min_max(egui::pos2(viewport.left(), cutout.bottom()), viewport.max),
        egui::Rect::from_min_max(
            egui::pos2(viewport.left(), cutout.top()),
            cutout.left_bottom(),
        ),
        egui::Rect::from_min_max(
            cutout.right_top(),
            egui::pos2(viewport.right(), cutout.bottom()),
        ),
    ]
}

/// Make a mask rectangle own pointer events without adding a visible widget.
fn tour_blocker(ctx: &Context, id: Id, rect: egui::Rect, parent: LayerId) {
    stacking::register_part(ctx, LayerId::new(egui::Order::Foreground, id), parent);
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(rect.min)
        .default_size(rect.size())
        .constrain(false)
        .fade_in(false)
        .sense(Sense::CLICK | Sense::DRAG)
        .show(ctx, |ui| ui.set_min_size(rect.size()));
}

/// Fill the outside of each rounded highlight corner using a quarter-circle fan.
fn paint_tour_corners(painter: &egui::Painter, highlight: egui::Rect, radius: f32, color: Color32) {
    let radius = radius.max(0.0).min(highlight.size().min_elem() / 2.0);
    if radius == 0.0 {
        return;
    }
    let mut mesh = egui::Mesh::default();
    for (corner, direction, start) in [
        (highlight.left_top(), egui::vec2(1.0, 1.0), 2.0),
        (highlight.right_top(), egui::vec2(-1.0, 1.0), 3.0),
        (highlight.right_bottom(), egui::vec2(-1.0, -1.0), 0.0),
        (highlight.left_bottom(), egui::vec2(1.0, -1.0), 1.0),
    ] {
        let center = corner + direction * radius;
        let root = mesh.vertices.len() as u32;
        mesh.colored_vertex(corner, color);
        for step in 0..=8 {
            let angle = (start + step as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
            mesh.colored_vertex(center + Vec2::angled(angle) * radius, color);
            if step > 0 {
                mesh.add_triangle(root, root + step, root + step + 1);
            }
        }
    }
    painter.add(egui::Shape::mesh(mesh));
}
