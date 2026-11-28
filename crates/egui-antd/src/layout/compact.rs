use egui::{
    Align, Color32, CornerRadius, Frame, Id, InnerResponse, Layout, Margin, Rect, Response, Sense,
    Stroke, StrokeKind, Ui, UiBuilder, UiStackInfo, vec2,
};

use crate::{
    ComponentDefaults, ComponentTokens, InputStatus, InputVariant, Size, Theme, ThemeMetrics,
};

const ITEM_TAG: &str = "egui-antd Space.Compact item";
const ADDON_TAG: &str = "egui-antd Space.Addon content";

/// Options for a connected row or column of controls.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpaceCompactOptions {
    /// Stack controls vertically.
    pub vertical: bool,
    /// Reserve the full parent width.
    pub block: bool,
    /// Default size of each child without an explicit size.
    pub size: Option<Size>,
}

/// Join the borders and remove the inner corners of a group.
/// Example: render a unit, an input and an action in a three-member group.
pub fn space_compact(
    ui: &mut Ui,
    count: usize,
    options: SpaceCompactOptions,
    mut content: impl FnMut(usize, &mut Ui),
) -> Response {
    let inherited = CompactItem::current(ui);
    let size = options.size.or(inherited.and_then(|item| item.size));
    let layout = if options.vertical {
        Layout::top_down(Align::Min)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let draw = |ui: &mut Ui| {
        if count == 0 {
            return;
        }
        if options.block {
            ui.set_min_width(ui.available_width().max(0.0));
        }
        // Neighboring controls share one border pixel. Keep spacing within
        // each child unchanged so composite widgets retain their own layout.
        ui.spacing_mut().item_spacing = if options.vertical {
            vec2(0.0, -1.0)
        } else {
            vec2(-1.0, 0.0)
        };
        let seam_id = ui.unique_id().with("compact button seam");
        for index in 0..count {
            let parent = inherited.filter(|item| item.vertical == options.vertical);
            let item = CompactItem {
                vertical: options.vertical,
                head: index == 0 && parent.is_none_or(|item| item.head),
                tail: index == count - 1 && parent.is_none_or(|item| item.tail),
                size,
                full_width: options.block && options.vertical,
                seam_id,
                index,
            };
            ui.scope_builder(
                UiBuilder::new()
                    .id_salt(index)
                    .ui_stack_info(UiStackInfo::default().with_tag_value(ITEM_TAG, item)),
                |ui| content(index, ui),
            );
        }
        ui.data_mut(|data| data.remove::<usize>(seam_id));
    };
    if options.vertical {
        ui.with_layout(layout, draw).response
    } else {
        let size = size
            .or(ComponentDefaults::current(ui).size)
            .unwrap_or_default();
        let area = vec2(ui.available_width(), ThemeMetrics::current(ui).height(size));
        // The row aligns controls within its own height even when nested
        // inside a vertical scope with the rest of the viewport available.
        ui.allocate_ui_with_layout(area, layout, draw).response
    }
}

/// Location and size inherited by the widgets in one compact slot.
#[derive(Clone, Copy)]
pub(crate) struct CompactItem {
    /// Whether the shared edge is horizontal.
    vertical: bool,
    /// Keep corners at the start of the group.
    head: bool,
    /// Keep corners at the end of the group.
    tail: bool,
    /// Inherited size for this item.
    pub(crate) size: Option<Size>,
    /// Stretch this control across a vertical, block-width group.
    pub(crate) full_width: bool,
    /// ID of the current group's adjacent-button paint state.
    seam_id: Id,
    /// Position in this Compact group.
    index: usize,
}

impl CompactItem {
    /// Read the nearest compact position. Example: a widget outside Compact has no position.
    pub(crate) fn current(ui: &Ui) -> Option<Self> {
        ui.stack()
            .iter()
            // A nested control owns its corners. The Addon is the item joined to its siblings.
            .take_while(|stack| {
                !stack
                    .tags()
                    .get_downcast::<bool>(ADDON_TAG)
                    .is_some_and(|value| *value)
            })
            .find_map(|stack| stack.tags().get_downcast::<Self>(ITEM_TAG))
            .copied()
    }

    /// Limit rounded corners to the ends. Example: a horizontal middle item has four square corners.
    pub(crate) fn round(self, mut radius: CornerRadius) -> CornerRadius {
        if !self.head {
            radius.nw = 0;
            if self.vertical {
                radius.ne = 0;
            } else {
                radius.sw = 0;
            }
        }
        if !self.tail {
            radius.se = 0;
            if self.vertical {
                radius.sw = 0;
            } else {
                radius.ne = 0;
            }
        }
        radius
    }

    /// Paint the shared edge between enabled solid buttons. Example: split primary actions have a one-point divider.
    pub(crate) fn paint_button_seam(self, ui: &Ui, rect: Rect, color: Color32, hovered: bool) {
        let adjacent = ui.data_mut(|data| {
            let previous = data.get_temp::<usize>(self.seam_id);
            data.insert_temp(self.seam_id, self.index);
            previous.is_some_and(|previous_index| previous_index + 1 == self.index)
        });
        // The preceding slot must have rendered an enabled solid button in this pass.
        if adjacent && !hovered {
            let seam = if self.vertical {
                Rect::from_min_size(rect.left_top(), vec2(rect.width(), 1.0))
            } else {
                Rect::from_min_size(rect.left_top(), vec2(1.0, rect.height()))
            };
            ui.painter().rect_filled(seam, 0, color);
        }
    }
}

/// Appearance for a custom cell in a compact control group.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpaceAddonOptions {
    /// Background and border treatment.
    pub variant: InputVariant,
    /// Validation status color.
    pub status: InputStatus,
    /// Muted disabled appearance. Child controls keep their individual enabled states.
    pub disabled: bool,
    /// Explicit control size, or the group's size.
    pub size: Option<Size>,
}

/// Draw a text add-on for a compact group. Example: a read-only "https://" before a domain input.
pub fn space_addon(ui: &mut Ui, text: &str, options: SpaceAddonOptions) -> Response {
    let style = addon_style(ui, options);
    let text_layout = ui
        .painter()
        .layout_no_wrap(text.to_owned(), style.font, style.ink);
    let width = text_layout.size().x + f32::from(style.padding) * 2.0 + 2.0;
    let width = if style.block {
        ui.available_width().max(width)
    } else {
        width
    };
    let (rect, response) = ui.allocate_exact_size(vec2(width, style.height), Sense::hover());
    response.widget_info(|| {
        egui::WidgetInfo::labeled(
            egui::Role::Label,
            !options.disabled && ui.is_enabled(),
            text,
        )
    });
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            style.radius,
            style.fill,
            Stroke::new(1.0, style.border),
            StrokeKind::Inside,
        );
        ui.painter().galley(
            rect.center() - text_layout.size() * 0.5,
            text_layout,
            style.ink,
        );
    }
    response
}

/// Draw an Addon around arbitrary content and return the content's result.
/// Example: place a text Button in a compact suffix and handle `inner.clicked()`.
pub fn space_addon_with<R>(
    ui: &mut Ui,
    options: SpaceAddonOptions,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let style = addon_style(ui, options);
    let frame = Frame::new()
        .fill(style.fill)
        .stroke(Stroke::new(1.0, style.border))
        .corner_radius(style.radius)
        .inner_margin(Margin::symmetric(style.padding, 0));
    let inner_height = (style.height - 2.0).max(0.0);
    let width = if style.block {
        ui.available_width().max(0.0)
    } else {
        0.0
    };
    let result = ui.allocate_ui_with_layout(
        vec2(width, style.height),
        Layout::top_down(Align::Min),
        |ui| {
            frame
                .show(ui, |ui| {
                    ui.scope_builder(
                        UiBuilder::new()
                            .layout(Layout::left_to_right(Align::Center))
                            .ui_stack_info(UiStackInfo::default().with_tag_value(ADDON_TAG, true)),
                        |ui| {
                            ui.spacing_mut().item_spacing.x = 0.0;
                            ui.set_min_height(inner_height);
                            if style.block {
                                ui.set_min_width(ui.available_width().max(0.0));
                            }
                            content(ui)
                        },
                    )
                    .inner
                })
                .inner
        },
    );
    result
}

/// Resolved Addon geometry and colors for text or rich content.
struct AddonStyle {
    /// Corner radii after compact joining.
    radius: CornerRadius,
    /// Minimum outer height.
    height: f32,
    /// Insets on the two inline sides.
    padding: i8,
    /// Whether to occupy the width of the vertical compact group.
    block: bool,
    /// Font for the text-only convenience entry point.
    font: egui::FontId,
    /// Text-only foreground color.
    ink: Color32,
    /// Cell surface color.
    fill: Color32,
    /// Cell border color.
    border: Color32,
}

/// Resolve inherited compact size and input styling. Example: a small outlined Addon uses eight-point padding.
fn addon_style(ui: &Ui, options: SpaceAddonOptions) -> AddonStyle {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    let compact = CompactItem::current(ui);
    let size = options
        .size
        .or(compact.and_then(|item| item.size))
        .or(ComponentDefaults::current(ui).size)
        .unwrap_or_default();
    let enabled = !options.disabled && ui.is_enabled();
    let accent = match options.status {
        InputStatus::Normal => None,
        InputStatus::Warning => Some(theme.warning),
        InputStatus::Error => Some(theme.error),
    };
    let ink = if enabled {
        accent.map_or_else(
            || {
                ComponentTokens::current(ui)
                    .space_addon_text
                    .unwrap_or(theme.text)
            },
            |accent| accent.normal,
        )
    } else {
        theme.muted
    };
    let (fill, border) = match options.variant {
        InputVariant::Outlined => (
            theme.disabled_fill,
            accent.map_or(theme.border, |accent| accent.normal),
        ),
        InputVariant::Filled if enabled => (
            accent.map_or(theme.disabled_fill, |accent| accent.background),
            Color32::TRANSPARENT,
        ),
        InputVariant::Filled => (theme.disabled_fill, theme.border),
        InputVariant::Borderless | InputVariant::Underlined => {
            (Color32::TRANSPARENT, Color32::TRANSPARENT)
        }
    };
    let font = if size == Size::Small {
        egui::FontId::proportional((metrics.font(Size::Middle).size - 2.0).max(1.0))
    } else {
        metrics.font(size)
    };
    let radius = metrics.radius(size);
    AddonStyle {
        radius: compact.map_or(radius, |item| item.round(radius)),
        height: metrics.height(size),
        padding: if size == Size::Small { 8 } else { 12 },
        block: compact.is_some_and(|item| item.full_width),
        font,
        ink,
        fill,
        border,
    }
}
