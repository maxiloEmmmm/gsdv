use std::time::Duration;

use egui::{
    Align, Align2, Color32, CursorIcon, Layout, Mesh, Popup, Rect, Response, Role, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo,
    ecolor::{hsv_from_rgb, rgb_from_hsv},
    pos2, vec2,
};

use crate::selection::picker_popup_frame;
use crate::{IconColors, IconStyle, Input, OfficialIcon, Size, Theme, ThemeMetrics};

mod modes;
mod stops;
pub use modes::{ColorPickerValue, color_picker_modes, color_picker_optional};
pub use stops::{ColorStop, gradient_color_picker};

const FORMATS: [&str; 3] = ["HEX", "HSB", "RGB"];

/// Pointer interaction that opens the color editing panel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorPickerTrigger {
    /// Toggle the panel on activation and dismiss it outside.
    #[default]
    Click,
    /// Open on pointer entry and close on pointer exit, with a 100 ms delay.
    Hover,
}

/// Preferred notation for the color channels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorFormat {
    /// Hexadecimal RGB digits with an optional alpha channel.
    #[default]
    Hex,
    /// Hue in degrees, with saturation and brightness as percentages.
    Hsb,
    /// Red, green and blue levels on a 0–255 scale.
    Rgb,
}

impl ColorFormat {
    /// Format a trigger description. Example: RGB blue yields `rgb(22,119,255)`.
    pub fn describe(self, color: Color32) -> String {
        format_color_text(color, self.index())
    }

    /// Convert a notation to its position in the format menu.
    fn index(self) -> usize {
        match self {
            Self::Hex => 0,
            Self::Hsb => 1,
            Self::Rgb => 2,
        }
    }

    /// Convert a menu position back to its format. Example: 2 is RGB.
    fn from_index(index: usize) -> Self {
        match index {
            1 => Self::Hsb,
            2 => Self::Rgb,
            _ => Self::Hex,
        }
    }
}

/// Named palette shown in the picker panel.
pub struct ColorPreset<'a> {
    /// Label displayed beside the disclosure arrow.
    pub label: &'a str,
    /// Swatches in display order.
    pub colors: &'a [Color32],
    /// Initial state of the palette.
    pub default_open: bool,
}

/// ColorPicker coordinates in the browser's sRGB color space.
#[derive(Clone, Copy, PartialEq)]
struct PickerChannels {
    /// Normalized hue.
    h: f32,
    /// Saturation relative to the brightest encoded channel.
    s: f32,
    /// Brightest encoded channel.
    v: f32,
    /// Alpha coverage.
    a: f32,
}

impl From<Color32> for PickerChannels {
    /// Decode a color using encoded channels. Example: `#1677FF` is about 91% saturated.
    fn from(color: Color32) -> Self {
        let [r, g, b, a] = color
            .to_srgba_unmultiplied()
            .map(|channel| f32::from(channel) / 255.0);
        let (h, s, v) = hsv_from_rgb([r, g, b]);
        Self { h, s, v, a }
    }
}

impl From<PickerChannels> for Color32 {
    /// Encode the picker value. Example: hue 0, saturation 50%, brightness 50% gives `#804040`.
    fn from(value: PickerChannels) -> Self {
        let [r, g, b] = rgb_from_hsv((value.h, value.s, value.v))
            .map(|channel| (channel * 255.0).round() as u8);
        Color32::from_rgba_unmultiplied(r, g, b, (value.a * 255.0).round() as u8)
    }
}

/// Pick saturation, brightness, hue and alpha, or enter a hexadecimal color.
pub fn color_picker(ui: &mut Ui, label: &str, color: &mut Color32) -> Response {
    color_picker_with(ui, label, color, ColorPickerOptions::default())
}

/// Value shown by a picker trigger without copying its gradient.
#[derive(Clone, Copy)]
pub enum ColorPickerPreview<'a> {
    /// Current solid color.
    Solid(Color32),
    /// Current horizontal gradient.
    Gradient(&'a [ColorStop]),
    /// The clear action erased the color.
    Clear,
}

/// Information available when drawing either trigger customization.
#[derive(Clone, Copy)]
pub struct ColorPickerTriggerState<'a> {
    /// Current color or gradient.
    pub preview: ColorPickerPreview<'a>,
    /// Whether the popup is open.
    pub open: bool,
}

/// Draw text or an icon next to the swatch. Example: use `state.open` to orient a chevron.
pub type ColorPickerTextRenderer<'a> = dyn Fn(&mut Ui, ColorPickerTriggerState<'_>) + 'a;

/// Draw a replacement control and return its response. Example: a primary button opens the panel.
pub type ColorPickerTriggerRenderer<'a> =
    dyn Fn(&mut Ui, ColorPickerTriggerState<'_>) -> Response + 'a;

/// Settings for the trigger and editing panel.
#[derive(Clone, Copy)]
pub struct ColorPickerOptions<'a> {
    /// Trigger size.
    pub size: Size,
    /// Show the current color next to the swatch.
    pub show_text: bool,
    /// Draw custom content next to the swatch in place of the default description.
    pub text_render: Option<&'a ColorPickerTextRenderer<'a>>,
    /// Draw a replacement for the built-in color swatch trigger.
    pub trigger_render: Option<&'a ColorPickerTriggerRenderer<'a>>,
    /// Show a committed color in a solid trigger while editing a separate draft.
    pub preview_color: Option<Color32>,
    /// Override the outer corner radius of the built-in trigger.
    pub trigger_radius: Option<u8>,
    /// Hide opacity controls and preserve the current opacity.
    pub disable_alpha: bool,
    /// Disable opening or editing.
    pub disabled: bool,
    /// Hide the format selector and always use the configured notation.
    pub disable_format: bool,
    /// Format when first opened, or the fixed format when switching is disabled.
    pub default_format: ColorFormat,
    /// Preset palettes displayed below the channel fields.
    pub presets: &'a [ColorPreset<'a>],
    /// Show the arrow pointing at the trigger.
    pub arrow: bool,
    /// Preferred direction for the panel.
    pub placement: egui::RectAlign,
    /// Pointer interaction that opens the panel.
    pub trigger: ColorPickerTrigger,
    /// Show the clear action for a picker that accepts a cleared value.
    pub allow_clear: bool,
    /// Draw content above the editing controls inside the popup.
    pub panel_header: Option<&'a dyn Fn(&mut Ui)>,
    /// Width of the popup content in points, excluding its padding.
    pub panel_width: Option<f32>,
    /// Optional outline around the popup surface.
    pub panel_border: Stroke,
    /// Arrange the picker and presets inside the popup.
    pub panel_render: Option<&'a ColorPickerPanelRenderer<'a>>,
}

impl Default for ColorPickerOptions<'_> {
    /// Start with HEX, the click trigger and no preset palettes.
    fn default() -> Self {
        Self {
            size: Size::Middle,
            show_text: false,
            text_render: None,
            trigger_render: None,
            preview_color: None,
            trigger_radius: None,
            disable_alpha: false,
            disabled: false,
            disable_format: false,
            default_format: ColorFormat::Hex,
            presets: &[],
            arrow: true,
            placement: egui::RectAlign::BOTTOM_START,
            trigger: ColorPickerTrigger::Click,
            allow_clear: false,
            panel_header: None,
            panel_width: None,
            panel_border: Stroke::NONE,
            panel_render: None,
        }
    }
}

/// Caller-owned visibility and channel notation for a solid ColorPicker.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ColorPickerState {
    /// Whether the panel is open.
    pub open: bool,
    /// Current format for the channel inputs and trigger text.
    pub format: ColorFormat,
}

/// Observable events from the ColorPicker during one frame.
pub struct ColorPickerUpdate {
    /// Trigger response. Its changed flag reports an updated color value.
    pub response: Response,
    /// The panel opened or closed.
    pub open_changed: bool,
    /// A different display format was selected.
    pub format_changed: bool,
    /// A color edit was completed by a pointer release or an explicit entry.
    pub change_complete: bool,
}

/// Draw a ColorPicker trigger and Ant Design's editing panel with configured controls.
pub fn color_picker_with(
    ui: &mut Ui,
    label: &str,
    color: &mut Color32,
    options: ColorPickerOptions<'_>,
) -> Response {
    solid_picker(ui, label, color, options, None).response
}

/// Edit a color while synchronizing picker state. Example: set `state.open` to show it programmatically.
pub fn color_picker_controlled(
    ui: &mut Ui,
    label: &str,
    color: &mut Color32,
    options: ColorPickerOptions<'_>,
    state: &mut ColorPickerState,
) -> ColorPickerUpdate {
    solid_picker(ui, label, color, options, Some(state))
}

/// Draw the solid panel and track changes to the caller's open and format values.
fn solid_picker(
    ui: &mut Ui,
    label: &str,
    color: &mut Color32,
    options: ColorPickerOptions<'_>,
    mut state: Option<&mut ColorPickerState>,
) -> ColorPickerUpdate {
    let before = *color;
    let preview = options.preview_color.unwrap_or(before);
    let previous = state.as_deref().copied();
    let text = options.show_text.then(|| {
        let channels = ui.next_auto_id().with("channels");
        if let Some(state) = previous {
            format_color_text(preview, state.format.index())
        } else {
            color_text(ui, channels, preview, options)
        }
    });
    let mut response = picker_trigger(
        ui,
        label,
        text,
        options,
        ColorPickerPreview::Solid(preview),
        previous.map(|state| state.open),
        |ui, swatch, radius| paint_trigger_swatch(ui, swatch, preview, radius),
    );
    let channels = response.id.with("channels");
    let requested_open = previous.map(|state| state.open);
    let open = show_picker_popup(ui, &response, options, requested_open, |ui| {
        if let Some(state) = state.as_deref_mut() {
            let (rect, format) = show_color_panel(ui, channels, color, options, Some(state.format));
            state.format = format;
            rect
        } else {
            color_panel(ui, channels, color, options)
        }
    });
    let changed = *color != before;
    if changed {
        response.mark_changed();
    }
    let complete_id = channels.with("pending completion");
    let pending = ui
        .data_mut(|data| data.remove_temp::<bool>(complete_id))
        .unwrap_or(false);
    let held = ui.input(|input| input.pointer.primary_down());
    let pending = pending || changed;
    if pending && held {
        ui.data_mut(|data| data.insert_temp(complete_id, true));
    }
    let mut open_changed = false;
    let mut format_changed = false;
    if let (Some(state), Some(previous)) = (state, previous) {
        state.open = open;
        open_changed = state.open != previous.open;
        format_changed = state.format != previous.format;
    }
    ColorPickerUpdate {
        response,
        open_changed,
        format_changed,
        change_complete: pending && !held,
    }
}

/// Draw the trigger with its current preview. Example: `Size::Small` uses a 16-point swatch.
fn picker_trigger(
    ui: &mut Ui,
    label: &str,
    text: Option<String>,
    options: ColorPickerOptions<'_>,
    preview: ColorPickerPreview<'_>,
    controlled_open: Option<bool>,
    swatch_content: impl FnOnce(&Ui, Rect, u8),
) -> Response {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let compact = crate::layout::CompactItem::current(ui);
    let size = if options.size == Size::Middle {
        compact.and_then(|item| item.size).unwrap_or(options.size)
    } else {
        options.size
    };
    let radius = options
        .trigger_radius
        .map_or_else(|| metrics.radius(size), egui::CornerRadius::same);
    let radius = compact.map_or(radius, |item| item.round(radius));
    let height = metrics.height(size);
    let enabled = ui.is_enabled() && !options.disabled;
    let id = ui.next_auto_id();
    let anchor_id = options
        .trigger_render
        .and_then(|_| ui.data(|data| data.get_temp::<egui::Id>(id.with("custom trigger"))));
    let open = enabled
        && controlled_open
            .unwrap_or_else(|| picker_open(ui, anchor_id.unwrap_or(id), options.trigger));
    let state = ColorPickerTriggerState { preview, open };
    if let Some(render) = options.trigger_render {
        // A replacement can contain its own interaction. Scope its ID and enabled state together
        // so disabled custom buttons look and behave the same as the rest of the picker.
        let builder = if enabled {
            egui::UiBuilder::new()
        } else {
            egui::UiBuilder::new().disabled()
        };
        let response = ui.scope_builder(builder, |ui| render(ui, state)).inner;
        ui.data_mut(|data| data.insert_temp(id.with("custom trigger"), response.id));
        return response;
    }
    let text = text.map(|text| {
        ui.painter().layout_no_wrap(
            text,
            metrics.font(size),
            if enabled { theme.text } else { theme.muted },
        )
    });
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let background = ui.painter().add(Shape::Noop);
    let (rect, response) = if let Some(render) = options.text_render {
        let rect = ui
            .allocate_ui_with_layout(
                vec2(height, height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    ui.allocate_space(vec2(height + 4.0, height));
                    render(ui, state);
                    ui.add_space(8.0);
                },
            )
            .response
            .rect;
        (rect, ui.interact(rect, id, sense))
    } else {
        let width = height + text.as_ref().map_or(0.0, |text| text.size().x + 12.0);
        ui.allocate_exact_size(vec2(width, height), sense)
    };
    if open && metrics.focus_outline {
        ui.painter().rect_stroke(
            rect.expand(1.0),
            radius + 1,
            Stroke::new(2.0, theme.primary.outline),
            StrokeKind::Outside,
        );
    }
    let fill = if enabled {
        theme.surface
    } else {
        theme.disabled_fill
    };
    let edge = if open {
        theme.primary.normal
    } else if enabled && response.hovered() {
        theme.primary.hover
    } else {
        theme.border
    };
    ui.painter().set(
        background,
        Shape::Rect(egui::epaint::RectShape::new(
            rect,
            radius,
            fill,
            Stroke::new(1.0, edge),
            StrokeKind::Inside,
        )),
    );
    let swatch = Rect::from_min_size(rect.min + vec2(4.0, 4.0), vec2(height - 8.0, height - 8.0));
    let swatch_radius = match size {
        Size::Small => metrics.radius(Size::Small).nw.saturating_sub(2),
        Size::Middle => metrics.radius(Size::Small).nw,
        Size::Large => metrics.radius(Size::Middle).nw,
    };
    swatch_content(ui, swatch, swatch_radius);
    if let Some(galley) = text.filter(|_| options.text_render.is_none()) {
        let position = pos2(
            swatch.right() + 8.0,
            rect.center().y - galley.size().y / 2.0,
        );
        ui.painter().galley(position, galley, theme.text);
    }
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    if enabled {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response.on_hover_cursor(CursorIcon::NotAllowed)
    }
}

/// Read an uncontrolled trigger's popup state. Example: a delayed hover can keep the panel open.
fn picker_open(ui: &Ui, id: egui::Id, trigger: ColorPickerTrigger) -> bool {
    ui.data(|data| match trigger {
        ColorPickerTrigger::Click => data
            .get_temp::<bool>(id.with("color-picker-open"))
            .unwrap_or(false),
        ColorPickerTrigger::Hover => data
            .get_temp::<PickerHover>(id.with("color-picker-hover"))
            .is_some_and(|state| state.open),
    })
}

/// Paint the trigger's solid swatch, including Ant Design's inset edge.
fn paint_trigger_swatch(ui: &Ui, rect: Rect, color: Color32, radius: u8) {
    color_sample(ui, rect, color, radius);
    ui.painter().rect_stroke(
        rect,
        radius,
        Stroke::new(1.0, Color32::from_black_alpha(15)),
        StrokeKind::Inside,
    );
}

/// Place a picker panel below its trigger. A child format menu also counts as panel content.
fn picker_popup(
    ui: &Ui,
    response: &Response,
    options: ColorPickerOptions<'_>,
    content: impl FnOnce(&mut Ui) -> Option<Rect>,
) {
    show_picker_popup(ui, response, options, None, content);
}

/// Draw the panel and report its final visibility. Example: clicking outside closes a click-triggered panel.
fn show_picker_popup(
    ui: &Ui,
    response: &Response,
    options: ColorPickerOptions<'_>,
    controlled: Option<bool>,
    content: impl FnOnce(&mut Ui) -> Option<Rect>,
) -> bool {
    let hover_id = response.id.with("color-picker-hover");
    let open_id = response.id.with("color-picker-open");
    let hover_trigger = options.trigger == ColorPickerTrigger::Hover;
    if options.disabled || !response.enabled() {
        ui.data_mut(|data| {
            data.remove::<PickerHover>(hover_id);
            data.remove::<bool>(open_id);
        });
        return false;
    }

    let theme = Theme::current(ui);
    let mut hover = PickerHover::default();
    let mut click_open = controlled.unwrap_or_else(|| {
        ui.data(|data| data.get_temp::<bool>(open_id))
            .unwrap_or(false)
    });
    let popup = if hover_trigger {
        hover = ui
            .data_mut(|data| data.remove_temp::<PickerHover>(hover_id))
            .unwrap_or_default();
        hover.update(response);
        if let Some(requested) = controlled {
            let remembered = ui.data(|data| data.get_temp::<bool>(hover_id.with("reported")));
            if Some(requested) != remembered {
                hover.open = requested;
                hover.dismissed = !requested && response.contains_pointer();
                hover.deadline = None;
            }
        }
        Popup::from_response(response).open_bool(&mut hover.open)
    } else {
        // Each picker owns its visibility so a picker inside a Select can open
        // beside the parent instead of replacing its egui memory popup.
        ui.data_mut(|data| data.remove::<PickerHover>(hover_id));
        click_open ^= response.clicked();
        Popup::from_response(response).open_bool(&mut click_open)
    }
    .frame(
        picker_popup_frame(ui)
            .inner_margin(12)
            .stroke(Stroke::new(
                options.panel_border.width,
                Color32::TRANSPARENT,
            ))
            .shadow(egui::epaint::Shadow {
                offset: [0, 8],
                blur: 30,
                spread: 1,
                color: Color32::from_black_alpha(36),
            }),
    )
    .close_behavior(egui::PopupCloseBehavior::IgnoreClicks)
    .align(options.placement)
    .gap(if options.arrow { 11.0 } else { 4.0 })
    .show(|ui| {
        let layer = ui.layer_id();
        crate::stacking::register(
            ui.ctx(),
            layer,
            Some(response.layer_id),
            crate::stacking::PopupType::SelectLike,
        );
        let width = options
            .panel_width
            .filter(|width| width.is_finite() && *width > 0.0)
            .unwrap_or(234.0);
        ui.set_width(width);
        let ctx = ui.ctx().clone();
        crate::stacking::scoped_parent(&ctx, layer, || {
            if let Some(header) = options.panel_header {
                header(ui);
            }
            content(ui)
        })
    });
    let hover_open = hover.open && popup.is_some();
    if hover_trigger {
        hover.panel = popup
            .as_ref()
            .filter(|_| hover.open)
            .map(|popup| popup.response.rect);
        hover.format = popup
            .as_ref()
            .filter(|_| hover.open)
            .and_then(|popup| popup.inner);
        if popup.is_some() && !hover.open {
            // Escape can close while the pointer stays over the trigger. Wait for a new entry.
            hover.dismissed = response.contains_pointer();
            hover.deadline = None;
            ui.ctx().request_repaint();
        }
        ui.data_mut(|data| {
            data.insert_temp(hover_id, hover);
            if controlled.is_some() {
                data.insert_temp(hover_id.with("reported"), hover_open);
            }
        });
    }

    if let Some(popup) = popup {
        if !options.panel_border.is_empty() {
            // Ant Design outlines the popup root, whose content keeps its own rounded corners.
            ui.ctx().layer_painter(popup.response.layer_id).rect_stroke(
                popup.response.rect,
                0,
                options.panel_border,
                StrokeKind::Inside,
            );
        }
        if options.arrow {
            crate::overlays::popup_arrow(response, &popup.response, theme.surface);
        }
        // The format list has its own layer. Interactions there must keep the parent open.
        if let Some(point) = ui.input(|input| {
            input
                .pointer
                .any_click()
                .then(|| input.pointer.interact_pos())
                .flatten()
        }) && !hover_trigger
            && !response.rect.contains(point)
            && !popup.response.rect.contains(point)
            && !popup.inner.is_some_and(|rect| rect.contains(point))
            && !ui.ctx().layer_id_at(point).is_some_and(|layer| {
                crate::stacking::is_descendant(ui.ctx(), layer, popup.response.layer_id)
            })
        {
            click_open = false;
        }
    }
    ui.data_mut(|data| data.insert_temp(open_id, !hover_trigger && click_open));
    if hover_trigger {
        hover_open
    } else {
        click_open
    }
}

/// Tracks delayed pointer transitions between a trigger and its floating panel.
#[derive(Clone, Default)]
struct PickerHover {
    /// Panel visibility for the current frame.
    open: bool,
    /// Escape suppressed reopening until the pointer leaves the trigger.
    dismissed: bool,
    /// Input time at which a pending entry or exit commits.
    deadline: Option<f64>,
    /// Panel geometry from the preceding layout.
    panel: Option<Rect>,
    /// Child menu geometry, which can extend past its parent panel.
    format: Option<Rect>,
}

impl PickerHover {
    /// Apply Ant Design's hover delays. Example: trigger → gap → panel cancels the pending close.
    fn update(&mut self, trigger: &Response) {
        let over_trigger = trigger.contains_pointer();
        self.dismissed &= over_trigger;
        let (now, pointer) = trigger
            .ctx
            .input(|input| (input.time, input.pointer.hover_pos()));
        let over_panel = self.open
            && pointer.is_some_and(|point| {
                [self.panel, self.format]
                    .into_iter()
                    .flatten()
                    .any(|rect| rect.contains(point))
            });
        let should_open = !self.dismissed && (over_trigger || over_panel);
        if should_open == self.open {
            self.deadline = None;
            return;
        }
        let deadline = *self.deadline.get_or_insert(now + 0.1);
        if now >= deadline {
            self.open = should_open;
            self.deadline = None;
        } else {
            trigger
                .ctx
                .request_repaint_after(Duration::from_secs_f64(deadline - now));
        }
    }
}

/// Edit the selected solid color. Gradient mode reuses this surface for the active stop.
fn color_panel(
    ui: &mut Ui,
    id: egui::Id,
    color: &mut Color32,
    options: ColorPickerOptions<'_>,
) -> Option<Rect> {
    show_color_panel(ui, id, color, options, None).0
}

/// Arrange the standard channel editor and preset palettes within a floating panel.
/// Example: `ui.horizontal(|ui| { panel.presets(ui); panel.picker(ui); });`.
pub type ColorPickerPanelRenderer<'a> = dyn Fn(&mut Ui, &mut ColorPickerPanel<'_>) + 'a;

/// The standard editor and presets, sharing the selected color and channel drafts.
pub struct ColorPickerPanel<'a> {
    /// Persistent ID of the color editor.
    id: egui::Id,
    /// Settings for formats, alpha and displayed palettes.
    options: ColorPickerOptions<'a>,
    /// Editable HSVA color in both panels.
    channels: PickerChannels,
    /// Active notation and text being edited.
    draft: ColorEdit,
    /// Hit area of the detached format list, when open.
    format_rect: Option<Rect>,
}

impl ColorPickerPanel<'_> {
    /// Draw the editor once. Example: call `panel.picker(ui)` in the right column.
    pub fn picker(&mut self, ui: &mut Ui) {
        let options = self.options;
        let format_rect = ui
            .push_id(self.id.with("picker"), |ui| {
                ui.vertical(|ui| {
                    ui.set_width(234.0);
                    draw_color_editor(ui, &mut self.channels, &mut self.draft, options)
                })
                .inner
            })
            .inner;
        self.format_rect = format_rect;
    }

    /// Draw the palette groups once. Example: call `panel.presets(ui)` in the left column.
    pub fn presets(&mut self, ui: &mut Ui) {
        let current = Color32::from(self.channels);
        let selected = ui
            .push_id(self.id.with("presets"), |ui| {
                preset_groups(ui, self.id, self.options.presets, current)
            })
            .inner;
        if let Some(selected) = selected {
            let selected = PickerChannels::from(selected);
            self.channels = PickerChannels {
                a: if self.options.disable_alpha {
                    self.channels.a
                } else {
                    selected.a
                },
                ..selected
            };
            self.draft.fields = Default::default();
        }
    }
}

/// Draw the default or configured panel and report the active notation.
fn show_color_panel(
    ui: &mut Ui,
    id: egui::Id,
    color: &mut Color32,
    options: ColorPickerOptions<'_>,
    controlled_format: Option<ColorFormat>,
) -> (Option<Rect>, ColorFormat) {
    let channels = ui
        .data(|data| data.get_temp::<(Color32, PickerChannels)>(id))
        .filter(|(last, _)| last == color)
        .map_or_else(|| PickerChannels::from(*color), |(_, channels)| channels);
    let draft_id = id.with("format");
    let mut draft = ui
        .data_mut(|data| data.remove_temp::<ColorEdit>(draft_id))
        .unwrap_or_else(|| ColorEdit {
            format: options.default_format.index(),
            ..Default::default()
        });
    let required = controlled_format.or(options.disable_format.then_some(options.default_format));
    if let Some(format) = required
        && draft.format != format.index()
    {
        draft = ColorEdit {
            format: format.index(),
            ..Default::default()
        };
    }
    let mut panel = ColorPickerPanel {
        id,
        options,
        channels,
        draft,
        format_rect: None,
    };
    if let Some(render) = options.panel_render {
        render(ui, &mut panel);
    } else {
        panel.format_rect = draw_color_editor(ui, &mut panel.channels, &mut panel.draft, options);
        if !options.presets.is_empty() {
            ui.add_space(4.0);
            crate::divider(ui, None);
            panel.presets(ui);
        }
    }
    if panel.channels != channels {
        *color = Color32::from(panel.channels);
    }
    let format = ColorFormat::from_index(panel.draft.format);
    ui.data_mut(|data| {
        data.insert_temp(id, (*color, panel.channels));
        data.insert_temp(draft_id, panel.draft);
    });
    (panel.format_rect, format)
}

/// Draw the saturation plane, channel sliders, and notation-specific fields.
fn draw_color_editor(
    ui: &mut Ui,
    channels: &mut PickerChannels,
    draft: &mut ColorEdit,
    options: ColorPickerOptions<'_>,
) -> Option<Rect> {
    let metrics = ThemeMetrics::current(ui);
    let mut format_rect = None;
    let (plane, track) = ui.allocate_exact_size(
        vec2(234.0, metrics.height(Size::Large) * 4.0),
        Sense::click_and_drag(),
    );
    let hue_color = Color32::from(PickerChannels {
        h: channels.h,
        s: 1.0,
        v: 1.0,
        a: 1.0,
    });
    gradient(
        ui,
        plane,
        [Color32::WHITE, hue_color, hue_color, Color32::WHITE],
        [4.0, 4.0],
    );
    gradient(
        ui,
        plane,
        [
            Color32::TRANSPARENT,
            Color32::TRANSPARENT,
            Color32::BLACK,
            Color32::BLACK,
        ],
        [4.0, 4.0],
    );
    track.widget_info(|| {
        WidgetInfo::labeled(Role::Slider, track.enabled(), "Saturation and brightness")
    });
    if let Some(point) = track_point(&track, plane) {
        channels.s = point.x;
        channels.v = 1.0 - point.y;
    }
    let cursor = pos2(
        plane.left() + plane.width() * channels.s,
        plane.top() + plane.height() * (1.0 - channels.v),
    );
    ui.painter().with_clip_rect(plane).circle(
        cursor,
        7.0,
        Color32::from(PickerChannels {
            a: 1.0,
            ..*channels
        }),
        Stroke::new(2.0, Color32::WHITE),
    );
    ui.add_space(9.0);
    let spectrum: Vec<_> = (0..=6)
        .map(|index| {
            Color32::from(PickerChannels {
                h: index as f32 / 6.0,
                s: 1.0,
                v: 1.0,
                a: 1.0,
            })
        })
        .collect();
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        if options.disable_alpha {
            ui.allocate_ui_with_layout(
                vec2(194.0, 28.0),
                Layout::left_to_right(Align::Center),
                |ui| channels.h = strip(ui, "Hue", channels.h, &spectrum),
            );
        } else {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 12.0;
                channels.h = strip(ui, "Hue", channels.h, &spectrum);
                let opaque = Color32::from(PickerChannels {
                    a: 1.0,
                    ..*channels
                });
                channels.a = strip(ui, "Opacity", channels.a, &[Color32::TRANSPARENT, opaque]);
            });
        }
        let (preview, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
        color_sample(ui, preview, Color32::from(*channels), 4);
    });
    ui.add_space(9.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if !options.disable_format {
            let (selected, list_rect) = select_format(ui, draft.format);
            format_rect = list_rect;
            ui.add_space(4.0);
            if let Some(format) = selected {
                *draft = ColorEdit {
                    format,
                    ..ColorEdit::default()
                };
            }
        }
        let width = ui.available_width() - if options.disable_alpha { 0.0 } else { 48.0 };
        edit_channels(ui, draft, channels, width, options.disable_alpha);
    });
    format_rect
}

/// Show collapsible preset palettes. Example: selecting `#FF4D4F` returns that swatch.
fn preset_groups(
    ui: &mut Ui,
    id: egui::Id,
    presets: &[ColorPreset<'_>],
    current: Color32,
) -> Option<Color32> {
    let theme = Theme::current(ui);
    let mut selected = None;
    for preset in presets {
        let group = id.with(preset.label);
        let mut open = ui
            .data(|data| data.get_temp(group))
            .unwrap_or(preset.default_open);
        let (rect, header) =
            ui.allocate_exact_size(vec2(ui.available_width(), 18.0), Sense::click());
        header.widget_info(|| WidgetInfo::labeled(Role::Button, true, preset.label));
        if header.clicked() {
            open = !open;
            ui.data_mut(|data| data.insert_temp(group, open));
        }
        ui.ctx()
            .accesskit_node_builder(header.id, |node| node.set_expanded(open));
        if let Some(icon) =
            OfficialIcon::find(if open { "down" } else { "right" }, IconStyle::Outlined)
        {
            icon.paint(
                ui,
                Rect::from_center_size(rect.left_center() + vec2(6.0, 0.0), vec2(10.0, 10.0)),
                IconColors {
                    primary: theme.muted,
                    secondary: theme.surface,
                },
            );
        }
        ui.painter().text(
            rect.left_center() + vec2(28.0, 0.0),
            Align2::LEFT_CENTER,
            preset.label,
            ThemeMetrics::current(ui).small_font(),
            theme.text,
        );
        if open {
            // The preset rows use eight points of body padding above and below the swatches.
            // The parent already inserts the normal vertical spacing after each widget.
            let padding = (8.0 - ui.spacing().item_spacing.y).max(0.0);
            ui.add_space(padding);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                let mut radio = |color: Color32| {
                    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                    response.widget_info(|| {
                        WidgetInfo::selected(Role::RadioButton, true, color == current, hex(color))
                    });
                    color_sample(ui, rect, color, 4);
                    if response.hovered() || response.has_focus() {
                        ui.painter().rect_stroke(
                            rect.expand(2.0),
                            6,
                            Stroke::new(1.0, theme.border),
                            StrokeKind::Inside,
                        );
                    }
                    if color == current
                        && let Some(icon) = OfficialIcon::find("check", IconStyle::Outlined)
                    {
                        let [red, green, blue, _] = color.to_srgba_unmultiplied();
                        let ink = if u32::from(red) * 299
                            + u32::from(green) * 587
                            + u32::from(blue) * 114
                            > 170_000
                        {
                            Color32::from_gray(117)
                        } else {
                            Color32::WHITE
                        };
                        icon.paint(
                            ui,
                            rect.shrink(5.0),
                            IconColors {
                                primary: ink,
                                secondary: theme.surface,
                            },
                        );
                    }
                    if response.clicked() {
                        selected = Some(color);
                    }
                };
                preset.colors.iter().copied().for_each(&mut radio);
            });
            ui.add_space(padding + 4.0);
        }
    }
    selected
}

/// Current color format and editable channel drafts.
#[derive(Clone, Default)]
struct ColorEdit {
    /// Active display format, in HEX, HSB and RGB order.
    format: usize,
    /// Channel buffers preserve partial input while their editor has focus.
    fields: [ChannelDraft; 4],
}

/// Controlled input draft for one displayed value.
#[derive(Clone, Default)]
struct ChannelDraft {
    /// Characters entered so far.
    text: String,
    /// Focus state from the last layout pass.
    focused: bool,
}

/// Choose the editor's color notation. Example: HEX → HSB.
fn select_format(ui: &mut Ui, current: usize) -> (Option<usize>, Option<Rect>) {
    let theme = Theme::current(ui);
    let size = vec2(40.0, ThemeMetrics::current(ui).height(Size::Small));
    let (rect, trigger) = ui.allocate_exact_size(size, Sense::click());
    let trigger = trigger.on_hover_cursor(CursorIcon::PointingHand);
    trigger.widget_info(|| WidgetInfo::labeled(Role::ComboBox, true, "Color format"));
    ui.painter().text(
        rect.left_center(),
        Align2::LEFT_CENTER,
        FORMATS[current],
        ThemeMetrics::current(ui).small_font(),
        theme.text,
    );
    if trigger.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(1.0),
            4,
            Stroke::new(1.0, theme.primary.border_hover),
            StrokeKind::Inside,
        );
    }
    if let Some(icon) = OfficialIcon::find("down", IconStyle::Outlined) {
        icon.paint(
            ui,
            Rect::from_center_size(rect.right_center() - vec2(9.0, 0.0), vec2(10.0, 10.0)),
            IconColors {
                primary: theme.muted,
                secondary: theme.surface,
            },
        );
    }
    // The format list is nested. Give it local visibility so opening it does
    // not replace the parent ColorPicker in egui's popup memory.
    let id = trigger.id.with("format-open");
    let mut open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    open ^= trigger.clicked();
    let mut selected = None;
    let popup = Popup::from_response(&trigger)
        .open_bool(&mut open)
        .frame(picker_popup_frame(ui))
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .align(egui::RectAlign::BOTTOM_END)
        .gap(4.0)
        .width(68.0)
        .show(|ui| {
            crate::stacking::register(
                ui.ctx(),
                ui.layer_id(),
                Some(trigger.layer_id),
                crate::stacking::PopupType::SelectLike,
            );
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, label) in FORMATS.into_iter().enumerate() {
                if format_option(ui, label, current == index).clicked() {
                    selected = Some(index);
                    ui.close();
                }
            }
        });
    ui.data_mut(|data| data.insert_temp(id, open));
    (selected, popup.map(|popup| popup.response.rect))
}

/// Paint one compact format option. Example: selected HEX is bold on a blue fill.
fn format_option(ui: &mut Ui, label: &str, selected: bool) -> Response {
    let theme = Theme::current(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(60.0, 30.0), Sense::click());
    let fill = if selected {
        theme.primary.background
    } else if response.hovered() || response.has_focus() {
        theme.hover_fill
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, 4, fill);
    let mut format =
        egui::TextFormat::simple(ThemeMetrics::current(ui).font(Size::Small), theme.text);
    if selected {
        format.coords.push("wght", 600.0);
    }
    let job = egui::text::LayoutJob::single_section(label.to_owned(), format);
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(
        pos2(rect.left() + 12.0, rect.center().y - galley.size().y / 2.0),
        galley,
        theme.text,
    );
    response.widget_info(|| WidgetInfo::selected(Role::ListBoxOption, true, selected, label));
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Edit one hexadecimal value or three channel values. Example: RGB green can be entered as R=0, G=255, B=0.
fn edit_channels(
    ui: &mut Ui,
    draft: &mut ColorEdit,
    color: &mut PickerChannels,
    width: f32,
    disable_alpha: bool,
) {
    let [first, second, third, opacity] = &mut draft.fields;
    let mut alpha = color.a;
    if draft.format == 0 {
        let opaque = Color32::from(PickerChannels { a: 1.0, ..*color });
        let value = hex(opaque);
        if !first.focused {
            first.text = value[1..].to_owned();
        }
        let field = ui
            .add(
                Input::new(&mut first.text)
                    .size(Size::Small)
                    .width(width)
                    .compact_text(12.0, 8)
                    .prefix("#")
                    .max_length(9),
            )
            .accessible_name("Hex color");
        first.focused = field.has_focus();
        let digits = first.text.trim().trim_start_matches('#');
        if field.changed()
            && matches!(digits.len(), 6 | 8)
            && let Ok(value) = Color32::from_hex(&format!("#{digits}"))
        {
            *color = PickerChannels::from(value);
            if !disable_alpha && digits.len() == 8 {
                alpha = color.a;
            }
        }
    } else {
        let width = (width - 8.0) / 3.0;
        if draft.format == 1 {
            color.h = (edit_channel(ui, first, "Color hue", color.h * 360.0, width, 360.0, "")
                / 360.0)
                .rem_euclid(1.0);
            color.s = edit_channel(
                ui,
                second,
                "Color saturation",
                color.s * 100.0,
                width,
                100.0,
                "%",
            ) / 100.0;
            color.v = edit_channel(
                ui,
                third,
                "Color brightness",
                color.v * 100.0,
                width,
                100.0,
                "%",
            ) / 100.0;
        } else {
            let opaque = Color32::from(PickerChannels { a: 1.0, ..*color });
            let [red, green, blue, _] = opaque.to_srgba_unmultiplied();
            let next = [
                edit_channel(ui, first, "Color red", f32::from(red), width, 255.0, ""),
                edit_channel(
                    ui,
                    second,
                    "Color green",
                    f32::from(green),
                    width,
                    255.0,
                    "",
                ),
                edit_channel(ui, third, "Color blue", f32::from(blue), width, 255.0, ""),
            ]
            .map(|value| value.round() as u8);
            if next != [red, green, blue] {
                *color = PickerChannels::from(Color32::from_rgb(next[0], next[1], next[2]));
            }
        }
    }
    if !disable_alpha {
        alpha = edit_channel(
            ui,
            opacity,
            "Color opacity percent",
            alpha * 100.0,
            44.0,
            100.0,
            "%",
        ) / 100.0;
    }
    color.a = alpha;
}

/// Edit a bounded numeric channel. Example: opacity above 100 is clamped to 100.
fn edit_channel(
    ui: &mut Ui,
    draft: &mut ChannelDraft,
    name: &str,
    value: f32,
    width: f32,
    maximum: f32,
    suffix: &str,
) -> f32 {
    if !draft.focused {
        draft.text = format!("{value:.0}");
    }
    let response = ui
        .add(
            Input::new(&mut draft.text)
                .size(Size::Small)
                .width(width)
                .compact_text(12.0, 4)
                .suffix(suffix),
        )
        .accessible_name(name);
    draft.focused = response.has_focus();
    if response.changed()
        && let Ok(next) = draft.text.trim().parse::<f32>()
        && next.is_finite()
    {
        return next.clamp(0.0, maximum);
    }
    if draft.focused {
        let step = ui.input(|input| {
            i32::from(input.key_pressed(egui::Key::ArrowUp))
                - i32::from(input.key_pressed(egui::Key::ArrowDown))
        });
        if step != 0 {
            let next = (value.round() + step as f32).clamp(0.0, maximum);
            draft.text = next.to_string();
            return next;
        }
    }
    value
}

/// Format a color for the text editor. Example: opaque blue is "#1677FF".
fn hex(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("#{r:02X}{g:02X}{b:02X}")
    } else {
        format!("#{r:02X}{g:02X}{b:02X}{a:02X}")
    }
}

/// Display a solid color in the panel's selected format. Example: RGB blue is `rgb(22,119,255)`.
fn color_text(ui: &Ui, id: egui::Id, color: Color32, options: ColorPickerOptions<'_>) -> String {
    let format = if options.disable_format {
        options.default_format.index()
    } else {
        ui.data(|data| data.get_temp::<ColorEdit>(id.with("format")))
            .map_or(options.default_format.index(), |draft| draft.format)
    };
    format_color_text(color, format)
}

/// Use the official display syntax in the trigger. Example: RGB blue is `rgb(22,119,255)`.
fn format_color_text(color: Color32, format: usize) -> String {
    match format {
        1 => {
            let channels = PickerChannels::from(color);
            let h = channels.h * 360.0;
            let s = channels.s * 100.0;
            let b = channels.v * 100.0;
            if channels.a == 1.0 {
                format!("hsb({h:.0}, {s:.0}%, {b:.0}%)")
            } else if channels.a == 0.0 {
                format!("hsba({h:.0}, {s:.0}%, {b:.0}%, 0)")
            } else {
                format!("hsba({h:.0}, {s:.0}%, {b:.0}%, {:.2})", channels.a)
            }
        }
        2 => rgb_text(color),
        _ => {
            let [r, g, b, a] = color.to_srgba_unmultiplied();
            let percent = (f32::from(a) * 100.0 / 255.0).round() as u8;
            if percent == 100 {
                format!("#{r:02X}{g:02X}{b:02X}")
            } else {
                format!("#{r:02X}{g:02X}{b:02X},{percent}%")
            }
        }
    }
}

/// Display sRGB channels and optional alpha. Example: semitransparent blue is `rgba(22,119,255,0.5)`.
fn rgb_text(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    if a == 255 {
        format!("rgb({r},{g},{b})")
    } else {
        let alpha = format!("{:.2}", f32::from(a) / 255.0);
        let alpha = alpha.trim_end_matches('0').trim_end_matches('.');
        format!("rgba({r},{g},{b},{alpha})")
    }
}

/// Draw a swatch with a checkerboard showing any transparency.
fn color_sample(ui: &Ui, rect: Rect, color: Color32, radius: u8) {
    if color.a() < 255 {
        checkerboard(ui, rect);
    }
    ui.painter().rect_filled(rect, radius, color);
}

/// Draw the background squares used to display alpha.
fn checkerboard(ui: &Ui, rect: Rect) {
    let step = 5.0;
    let rows = (rect.height() / step).ceil() as usize;
    let cols = (rect.width() / step).ceil() as usize;
    for row in 0..rows {
        for col in 0..cols {
            let min = rect.min + vec2(col as f32 * step, row as f32 * step);
            let cell = Rect::from_min_size(min, vec2(step, step)).intersect(rect);
            let color = if (row + col) % 2 == 0 {
                Color32::WHITE
            } else {
                Color32::from_gray(214)
            };
            ui.painter().rect_filled(cell, 0, color);
        }
    }
}

/// Draw a four-corner color gradient using egui's mesh primitive.
fn gradient(ui: &Ui, rect: Rect, corners: [Color32; 4], radii: [f32; 2]) {
    let mut mesh = Mesh::default();
    let color_at = |point: egui::Pos2| {
        let position = (point - rect.min) / rect.size();
        let top = corners[0].lerp_to_gamma(corners[1], position.x);
        let bottom = corners[3].lerp_to_gamma(corners[2], position.x);
        top.lerp_to_gamma(bottom, position.y)
    };
    mesh.colored_vertex(rect.center(), color_at(rect.center()));
    for (index, (corner, radius, offset)) in [
        (rect.left_top(), radii[0], vec2(1.0, 1.0)),
        (rect.right_top(), radii[1], vec2(-1.0, 1.0)),
        (rect.right_bottom(), radii[1], vec2(-1.0, -1.0)),
        (rect.left_bottom(), radii[0], vec2(1.0, -1.0)),
    ]
    .into_iter()
    .enumerate()
    {
        if radius == 0.0 {
            mesh.colored_vertex(corner, color_at(corner));
            continue;
        }
        let center = corner + offset * radius;
        for step in 0..=4 {
            let angle = (2.0 + index as f32 + step as f32 / 4.0) * std::f32::consts::FRAC_PI_2;
            let point = center + egui::Vec2::angled(angle) * radius;
            mesh.colored_vertex(point, color_at(point));
        }
    }
    let last = mesh.vertices.len() as u32 - 1;
    for index in 1..last {
        mesh.add_triangle(0, index, index + 1);
    }
    mesh.add_triangle(0, last, 1);
    ui.painter().add(Shape::mesh(mesh));
}

/// Convert a pressed or dragged pointer to a point in the swatch's unit square.
fn track_point(response: &Response, rect: Rect) -> Option<egui::Vec2> {
    if response.is_pointer_button_down_on() || response.clicked() || response.dragged() {
        response.interact_pointer_pos().map(|point| {
            vec2(
                ((point.x - rect.left()) / rect.width()).clamp(0.0, 1.0),
                ((point.y - rect.top()) / rect.height()).clamp(0.0, 1.0),
            )
        })
    } else {
        None
    }
}

/// Operate a horizontal color channel strip and paint its marker.
fn strip(ui: &mut Ui, label: &str, position: f32, stops: &[Color32]) -> f32 {
    let (rect, response) = ui.allocate_exact_size(vec2(194.0, 8.0), Sense::click_and_drag());
    response.widget_info(|| WidgetInfo::slider(response.enabled(), f64::from(position), label));
    if stops.iter().any(|color| color.a() < 255) {
        checkerboard(ui, rect);
    }
    let width = rect.width() / (stops.len() - 1) as f32;
    for (index, pair) in stops.windows(2).enumerate() {
        let min = rect.min + vec2(width * index as f32, 0.0);
        gradient(
            ui,
            Rect::from_min_size(min, vec2(width, rect.height())),
            [pair[0], pair[1], pair[1], pair[0]],
            [
                if index == 0 { 4.0 } else { 0.0 },
                if index + 2 == stops.len() { 4.0 } else { 0.0 },
            ],
        );
    }
    let next = track_point(&response, rect).map_or(position, |point| point.x);
    ui.painter().circle_stroke(
        pos2(rect.left() + next * rect.width(), rect.center().y),
        5.0,
        Stroke::new(2.0, Color32::WHITE),
    );
    next
}
