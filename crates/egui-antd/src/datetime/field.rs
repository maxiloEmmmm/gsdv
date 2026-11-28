use egui::{Color32, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo, pos2, vec2};

use crate::{
    ComponentDefaults, IconColors, IconStyle, InputStatus, InputVariant, OfficialIcon, Size, Theme,
    ThemeMetrics,
};

/// Local appearance overrides for date and time fields.
#[derive(Clone, Copy, Debug, Default)]
pub struct TemporalFieldOptions {
    /// Control size. Omit it to inherit from ConfigProvider.
    pub size: Option<Size>,
    /// Field surface treatment. Omit it to inherit from ConfigProvider.
    pub variant: Option<InputVariant>,
    /// Validation treatment. Example: Error draws the themed error border.
    pub status: InputStatus,
    /// Glyph before the text. Example: use a calendar icon as the leading decoration.
    pub prefix_icon: Option<OfficialIcon>,
    /// Glyph in place of the default calendar or clock.
    pub suffix_icon: Option<OfficialIcon>,
    /// Leading text, before the value. Example: "Event Period".
    pub prefix_text: Option<&'static str>,
    /// Trailing text that replaces the default icon. Example: "ab".
    pub suffix_text: Option<&'static str>,
    /// Explicit width of the visible input. Example: Some(200.0) sets a 200-point field.
    pub width: Option<f32>,
    /// Override the field's resting border color.
    pub border_color: Option<Color32>,
    /// Render field text in italic.
    pub italic: bool,
    /// Override the input and separator icon color.
    pub affix_color: Option<Color32>,
    /// Add a stroke around the popup's existing surface.
    pub popup_stroke: Option<Stroke>,
}

/// Resolved Ant appearance for one date or time field.
#[derive(Clone, Copy)]
pub(super) struct FieldAppearance {
    /// Controls font size and spacing.
    pub(super) size: Size,
    /// Controls surface and focus treatment.
    pub(super) variant: InputVariant,
    /// Validation state used by the field surface and affordances.
    pub(super) status: InputStatus,
    /// Optional leading icon for single and joined date and time values.
    pub(super) prefix_icon: Option<OfficialIcon>,
    /// Optional replacement for the trailing icon.
    pub(super) suffix_icon: Option<OfficialIcon>,
    /// Leading text and its measured width including the gap.
    prefix: Option<(&'static str, f32)>,
    /// Trailing text and its measured width.
    suffix: Option<(&'static str, f32)>,
    /// Width override for compositional layouts.
    pub(super) width: Option<f32>,
    /// Resting border color supplied by the caller.
    border_color: Option<Color32>,
    /// Internal text format uses italic glyphs when enabled.
    pub(super) italic: bool,
    /// Foreground of semantic decoration slots.
    affix_color: Option<Color32>,
}

impl FieldAppearance {
    /// Apply an explicit override before the closest ConfigProvider default.
    pub(super) fn new(ui: &Ui, options: TemporalFieldOptions) -> Self {
        let defaults = ComponentDefaults::current(ui);
        let compact = crate::layout::CompactItem::current(ui);
        let size = options
            .size
            .or(compact.and_then(|item| item.size))
            .or(defaults.size)
            .unwrap_or_default();
        let font = ThemeMetrics::current(ui).font(size);
        let measure = |text: &str| {
            ui.painter()
                .layout_no_wrap(text.to_owned(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
        };
        Self {
            size,
            variant: options
                .variant
                .or(defaults.input_variant)
                .unwrap_or_default(),
            status: options.status,
            prefix_icon: options.prefix_icon,
            suffix_icon: options.suffix_icon,
            prefix: options
                .prefix_text
                .filter(|text| !text.is_empty())
                .map(|text| (text, measure(text) + 4.0)),
            suffix: options
                .suffix_text
                .filter(|text| !text.is_empty())
                .map(|text| (text, measure(text).max(14.0))),
            width: options
                .width
                .filter(|width| width.is_finite() && *width > 0.0),
            border_color: options.border_color,
            italic: options.italic,
            affix_color: options.affix_color,
        }
    }

    /// Resolve the palette for the validation state. Example: Error uses the red accent.
    pub(super) fn accent(self, theme: Theme) -> crate::theme::Accent {
        match self.status {
            InputStatus::Normal => theme.primary,
            InputStatus::Warning => theme.warning,
            InputStatus::Error => theme.error,
        }
    }

    /// Color a suffix or separator. Example: a disabled error field keeps its muted icon.
    pub(super) fn affix(self, theme: Theme, enabled: bool) -> Color32 {
        if enabled && let Some(color) = self.affix_color {
            color
        } else if enabled && self.status != InputStatus::Normal {
            self.accent(theme).normal
        } else {
            theme.muted
        }
    }

    /// Reserve room for a leading icon. Example: a glyph plus its gap occupies 18 points.
    pub(super) fn prefix_width(self) -> f32 {
        self.prefix.map_or(
            if self.prefix_icon.is_some() {
                18.0
            } else {
                0.0
            },
            |(_, width)| width,
        )
    }

    /// Reserve the trailing slot. Example: a wide suffix reserves space before the right inset.
    pub(super) fn suffix_width(self) -> f32 {
        self.suffix.map_or(14.0, |(_, width)| width)
    }

    /// Draw the close action, text suffix, or glyph at the trailing inset.
    pub(super) fn paint_suffix(
        self,
        ui: &Ui,
        center: egui::Pos2,
        fallback: &str,
        clear: bool,
        enabled: bool,
    ) {
        let color = self.affix(Theme::current(ui), enabled);
        if !clear && let Some((text, _)) = self.suffix {
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                text,
                ThemeMetrics::current(ui).font(self.size),
                color,
            );
        } else {
            let icon = if clear {
                OfficialIcon::find("close-circle", IconStyle::Filled)
            } else {
                self.suffix_icon
                    .or_else(|| OfficialIcon::find(fallback, IconStyle::Outlined))
            };
            if let Some(icon) = icon {
                paint_field_icon(ui, icon, center, color);
            }
        }
    }

    /// Shape semantic input text. Example: apply italic to a preview value.
    pub(super) fn layout_text(
        self,
        ui: &Ui,
        text: &str,
        font: egui::FontId,
        color: Color32,
    ) -> std::sync::Arc<egui::Galley> {
        let mut format = egui::text::TextFormat::simple(font, color);
        format.italics = self.italic;
        let mut job = egui::text::LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        job.append(text, 0.0, format);
        ui.fonts_mut(|fonts| fonts.layout_job(job))
    }

    /// Draw a leading icon in the inset before the chosen value. Example: a smile before a date.
    pub(super) fn paint_prefix(self, ui: &Ui, rect: Rect, enabled: bool) {
        if let Some((text, _)) = self.prefix {
            ui.painter().text(
                pos2(rect.left() + self.inset(), rect.center().y),
                egui::Align2::LEFT_CENTER,
                text,
                ThemeMetrics::current(ui).font(self.size),
                self.affix(Theme::current(ui), enabled),
            );
        } else if let Some(icon) = self.prefix_icon {
            paint_field_icon(
                ui,
                icon,
                pos2(rect.left() + self.inset() + 7.0, rect.center().y),
                self.affix(Theme::current(ui), enabled),
            );
        }
    }

    /// Resolve the visual height. The borderless picker uses medium vertical padding.
    pub(super) fn height(self, metrics: ThemeMetrics) -> f32 {
        if self.variant == InputVariant::Borderless {
            metrics.height(Size::Middle) + metrics.font(self.size).size
                - metrics.font(Size::Middle).size
        } else {
            metrics.height(self.size)
        }
    }

    /// Return the inset including the field border, e.g. 8 points for a small outlined field.
    pub(super) fn inset(self) -> f32 {
        let padding = if self.size == Size::Small { 8.0 } else { 12.0 };
        if matches!(
            self.variant,
            InputVariant::Borderless | InputVariant::Underlined
        ) {
            padding - 1.0
        } else {
            padding
        }
    }

    /// Paint outlined, filled, borderless or bottom-bordered field chrome.
    pub(super) fn paint(self, ui: &Ui, rect: Rect, enabled: bool, focused: bool) {
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let hovered = enabled && ui.rect_contains_pointer(rect);
        let focused = enabled && focused;
        let accent = self.accent(theme);
        let radius = metrics.radius(self.size);
        let radius =
            crate::layout::CompactItem::current(ui).map_or(radius, |item| item.round(radius));
        let border = if focused {
            accent.normal
        } else if !enabled || !hovered && self.status == InputStatus::Normal {
            if enabled {
                self.border_color.unwrap_or(theme.border)
            } else {
                theme.border
            }
        } else if hovered && self.status == InputStatus::Normal {
            accent.hover
        } else if hovered {
            accent.border_hover
        } else {
            accent.normal
        };
        let surface = if enabled {
            theme.surface
        } else {
            theme.disabled_fill
        };
        let (fill, stroke) = match self.variant {
            InputVariant::Outlined => {
                if focused && metrics.focus_outline {
                    ui.painter().rect_stroke(
                        rect.expand(1.0),
                        radius,
                        Stroke::new(2.0, accent.outline),
                        StrokeKind::Outside,
                    );
                }
                (surface, border)
            }
            InputVariant::Filled if focused || !enabled => (surface, border),
            InputVariant::Filled => (
                match (self.status, hovered) {
                    (InputStatus::Normal, false) => theme.disabled_fill,
                    (InputStatus::Normal, true) => theme.hover_fill,
                    (_, false) => accent.background,
                    (_, true) => accent.background_hover,
                },
                Color32::TRANSPARENT,
            ),
            InputVariant::Underlined => {
                ui.painter().rect_filled(rect, 0, theme.surface);
                ui.painter().hline(
                    rect.x_range(),
                    rect.bottom() - 0.5,
                    Stroke::new(1.0, border),
                );
                return;
            }
            InputVariant::Borderless => return,
        };
        ui.painter().rect(
            rect,
            radius,
            fill,
            Stroke::new(1.0, stroke),
            StrokeKind::Inside,
        );
    }
}

/// Apply the semantic popup stroke to the default surface. Example: draw a one-point purple outline.
pub(super) fn temporal_popup_frame(ui: &Ui, options: TemporalFieldOptions) -> egui::Frame {
    let frame = crate::selection::picker_popup_frame(ui).inner_margin(0);
    if let Some(stroke) = options.popup_stroke {
        frame.stroke(stroke)
    } else {
        frame
    }
}

/// Paint an Ant calendar or clock trigger. The suffix and clear control use independent hit targets.
pub(super) fn temporal_trigger(
    ui: &mut Ui,
    options: TemporalFieldOptions,
    display: &str,
    placeholder: bool,
    suffix: &'static str,
    enabled: bool,
    clear_label: Option<&str>,
) -> (Response, bool) {
    paint_temporal_trigger(
        ui,
        options,
        display,
        placeholder,
        suffix,
        enabled,
        clear_label,
        None,
        false,
    )
}

/// Paint a clock field sized for its format. Example: HH:mm reserves 10 input characters.
pub(super) fn time_trigger(
    ui: &mut Ui,
    options: TemporalFieldOptions,
    display: &str,
    placeholder: bool,
    enabled: bool,
    clear_label: Option<&str>,
    input_characters: usize,
) -> (Response, bool) {
    paint_temporal_trigger(
        ui,
        options,
        display,
        placeholder,
        "clock-circle",
        enabled,
        clear_label,
        Some(input_characters),
        false,
    )
}

/// Paint a date or time field, keeping its active outline while its popup owns input.
pub(super) fn paint_temporal_trigger(
    ui: &mut Ui,
    options: TemporalFieldOptions,
    display: &str,
    placeholder: bool,
    suffix: &'static str,
    enabled: bool,
    clear_label: Option<&str>,
    input_characters: Option<usize>,
    popup_active: bool,
) -> (Response, bool) {
    let metrics = ThemeMetrics::current(ui);
    let theme = Theme::current(ui);
    let appearance = FieldAppearance::new(ui, options);
    let enabled = enabled && ui.is_enabled();
    let inset = appearance.inset();
    let color = if enabled && !placeholder {
        theme.text
    } else {
        theme.muted
    };
    let label = appearance.layout_text(ui, display, metrics.font(appearance.size), color);
    let baseline_width = if suffix == "clock-circle" {
        123.0
    } else {
        137.0
    };
    let width_delta = match appearance.size {
        Size::Small => -8.0,
        Size::Middle => 0.0,
        Size::Large => {
            if suffix == "clock-circle" {
                8.0
            } else {
                11.0
            }
        }
    };
    let width = input_characters.map_or_else(
        || (label.size().x + 2.0 * inset + 24.0).max(baseline_width + width_delta),
        |characters| {
            intrinsic_time_width(ui, metrics.font(appearance.size), characters) + 2.0 * inset + 18.0
        },
    ) + appearance.prefix_width()
        + appearance.suffix_width()
        - 14.0;
    let width = appearance
        .width
        .unwrap_or(width)
        .min(ui.available_width().max(48.0));
    let (id, rect) = ui.allocate_space(vec2(width, appearance.height(metrics)));
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let suffix_center = pos2(
        rect.right() - inset - appearance.suffix_width() * 0.5,
        rect.center().y,
    );
    let field_rect = if clear_label.is_some() {
        Rect::from_min_max(
            rect.min,
            pos2(
                (suffix_center.x - appearance.suffix_width() * 0.5 - 5.0).max(rect.left()),
                rect.bottom(),
            ),
        )
    } else {
        rect
    };
    let response = ui.interact(field_rect, id, sense);
    response.widget_info(|| WidgetInfo::labeled(Role::ComboBox, enabled, display));
    let clear = clear_label.map(|name| {
        let hit = Rect::from_min_max(pos2(field_rect.right(), rect.top()), rect.max);
        let response = ui.interact(hit, id.with("clear"), sense);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, name));
        response
    });
    let focused =
        popup_active || response.has_focus() || clear.as_ref().is_some_and(Response::has_focus);
    appearance.paint(ui, rect, enabled, focused);
    if enabled && focused && appearance.variant == InputVariant::Borderless {
        ui.painter().rect_stroke(
            rect,
            metrics.radius(appearance.size),
            Stroke::new(2.0, appearance.accent(theme).normal),
            StrokeKind::Inside,
        );
    }
    appearance.paint_prefix(ui, rect, enabled);
    let label_origin = pos2(
        rect.left() + inset + appearance.prefix_width(),
        rect.center().y - label.size().y * 0.5,
    );
    let text_end = suffix_center.x
        - (appearance.suffix_width() - 14.0) * 0.5
        - if input_characters.is_some() {
            11.0
        } else {
            9.0
        };
    ui.painter()
        .with_clip_rect(Rect::from_min_max(rect.min, pos2(text_end, rect.bottom())))
        .galley(label_origin, label, color);
    let clear_visible = clear.is_some() && (ui.rect_contains_pointer(rect) || focused);
    appearance.paint_suffix(ui, suffix_center, suffix, clear_visible, enabled);
    let response = if enabled {
        response.on_hover_cursor(egui::CursorIcon::Text)
    } else {
        response
    };
    (response, clear.is_some_and(|clear| clear.clicked()))
}

/// Paint a field glyph within its 14-point slot. Example: center the clock at the suffix point.
pub(super) fn paint_field_icon(ui: &Ui, icon: OfficialIcon, center: egui::Pos2, color: Color32) {
    icon.paint(
        ui,
        Rect::from_center_size(center, vec2(14.0, 14.0)),
        IconColors {
            primary: color,
            secondary: Color32::TRANSPARENT,
        },
    );
}

/// Approximate Chromium's text input width from egui font metrics. Example: Arial 14 reserves 76 points for 10 characters.
fn intrinsic_time_width(ui: &Ui, font: egui::FontId, characters: usize) -> f32 {
    // Chromium on macOS uses the x advance plus an allowance based on the font ascent.
    // Egui exposes these metrics on a laid-out glyph, so the control tracks the active font.
    let glyph = ui
        .painter()
        .layout_no_wrap("x".to_owned(), font.clone(), Color32::WHITE);
    let Some(glyph) = glyph.rows.first().and_then(|row| row.glyphs.first()) else {
        return (characters as f32 * font.size * 0.5).ceil();
    };
    let average = glyph.advance_width.max(glyph.advance_width.round());
    let allowance = (glyph.font_face_ascent - average).max(0.0);
    (average * characters as f32 + allowance).ceil()
}
