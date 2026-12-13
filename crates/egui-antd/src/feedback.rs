use crate::{
    Accent, ComponentTokens, IconColors, IconStyle, MessageTokens, NotificationProgressFill,
    NotificationTokens, OfficialIcon, Size, Theme, ThemeMetrics,
};
use egui::{
    Align2, Area, Color32, Context, Frame, Id, Rect, Response, Stroke, Ui, Vec2,
    epaint::ClippedShape, vec2,
};
use std::{sync::Arc, time::Duration};

mod progress;
mod result_view;
mod skeleton;
mod spin;
pub use progress::*;
pub use result_view::*;
pub use skeleton::*;
pub use spin::*;

/// Semantic feedback category.
#[derive(Clone, Copy, Debug)]
pub enum Status {
    /// Neutral or explanatory.
    Info,
    /// Operation succeeded.
    Success,
    /// A problem needs attention.
    Warning,
    /// Operation failed.
    Error,
}

impl Status {
    /// Resolve display colors. Example: warning uses gold.
    pub(crate) fn colors(self, theme: Theme) -> (Color32, Color32, Color32) {
        let Accent {
            normal,
            background,
            background_active,
            ..
        } = match self {
            Self::Info => theme.info,
            Self::Warning => theme.warning,
            Self::Error => theme.error,
            Self::Success => theme.success,
        };
        (normal, background, background_active)
    }

    /// Draw the official filled glyph for this status. Example: Success uses check-circle.
    fn draw_icon(self, ui: &mut Ui, size: f32, color: Color32) {
        if let Some(icon) = self.filled_icon() {
            icon.show_colored(
                ui,
                size,
                IconColors {
                    primary: color,
                    secondary: color,
                },
            );
        }
    }

    /// Resolve the filled icon used for this status.
    pub(crate) fn filled_icon(self) -> Option<OfficialIcon> {
        let name = match self {
            Self::Info => "info-circle",
            Self::Success => "check-circle",
            Self::Warning => "exclamation-circle",
            Self::Error => "close-circle",
        };
        OfficialIcon::find(name, IconStyle::Filled)
    }
}

/// Border treatment for contextual feedback.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum AlertVariant {
    /// A tinted surface with a semantic border.
    #[default]
    Outlined,
    /// A tinted surface with a transparent border.
    Filled,
}

/// Theme overrides for the rounded container, padding and detailed status icon.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlertTokens {
    /// Container radius, used by both outlined and filled alerts.
    pub container_border_radius: Option<egui::CornerRadius>,
    /// Insets for single-line alerts and loop banners.
    pub default_padding: Option<egui::Margin>,
    /// Insets when the alert has a description.
    pub with_description_padding: Option<egui::Margin>,
    /// Status icon size in points when the alert has a description.
    pub with_description_icon_size: Option<f32>,
}

impl AlertTokens {
    /// Merge fieldwise. Example: a local radius inherits the provider's description padding.
    pub(crate) fn merged(self, parent: Self) -> Self {
        Self {
            container_border_radius: self
                .container_border_radius
                .or(parent.container_border_radius),
            default_padding: self.default_padding.or(parent.default_padding),
            with_description_padding: self
                .with_description_padding
                .or(parent.with_description_padding),
            with_description_icon_size: self
                .with_description_icon_size
                .or(parent.with_description_icon_size),
        }
    }

    /// Resolve alert padding. Example: a plain alert defaults to 8 vertical and 12 horizontal points.
    fn padding(self, detailed: bool) -> egui::Margin {
        let padding = if detailed {
            self.with_description_padding
                .unwrap_or_else(|| egui::Margin::symmetric(24, 20))
        } else {
            self.default_padding
                .unwrap_or_else(|| egui::Margin::symmetric(12, 8))
        };
        egui::Margin {
            left: padding.left.max(0),
            right: padding.right.max(0),
            top: padding.top.max(0),
            bottom: padding.bottom.max(0),
        }
    }
}

/// Semantic appearance overrides for one Alert.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlertStyle {
    /// Override the root background.
    pub background: Option<Color32>,
    /// Override the root border. A transparent color reserves space for a custom border.
    pub border: Option<Stroke>,
    /// Draw the border as dashes around the rounded frame.
    pub dashed: bool,
    /// Override the icon foreground.
    pub icon_color: Option<Color32>,
    /// Override the status icon size for compact and detailed alerts.
    pub icon_size: Option<f32>,
    /// Override title weight in the font's weight scale.
    pub title_weight: Option<f32>,
}

/// Presentation and dismissal controls for contextual feedback.
#[derive(Clone, Copy, Debug)]
pub struct AlertOptions<'a> {
    /// Status palette.
    pub status: Status,
    /// Use the outlined or borderless filled appearance.
    pub variant: AlertVariant,
    /// Show an icon for the status.
    pub show_icon: bool,
    /// Custom icon replacing the semantic status glyph.
    pub icon: Option<OfficialIcon>,
    /// Wrap the alert in a flat banner without a rounded border.
    pub banner: bool,
    /// Label of the optional close action.
    pub dismiss_label: Option<&'a str>,
    /// Keep the close affordance visible while preventing dismissal.
    pub dismiss_disabled: bool,
    /// Component token overrides for this alert.
    pub tokens: AlertTokens,
    /// Individual appearance overrides.
    pub style: AlertStyle,
}

impl Default for AlertOptions<'_> {
    /// Start with the informational alert appearance.
    fn default() -> Self {
        Self {
            status: Status::Info,
            variant: AlertVariant::Outlined,
            show_icon: false,
            icon: None,
            banner: false,
            dismiss_label: None,
            dismiss_disabled: false,
            tokens: AlertTokens::default(),
            style: AlertStyle::default(),
        }
    }
}

/// Closure result and dismissal state from an alert.
pub struct AlertResult<R> {
    /// Value returned by the alert action.
    pub inner: R,
    /// Whether the dismiss button was pressed.
    pub dismissed: bool,
}

/// State changes of an alert with a caller-controlled lifetime.
pub struct ControlledAlertResult<R> {
    /// Value from the action closure, drawn while the alert is open.
    pub inner: Option<R>,
    /// Whether the dismiss control was triggered on this frame.
    pub dismissed: bool,
    /// Whether the alert finished its closing motion on this frame.
    pub after_close: bool,
}

/// Last painted alert retained while the layout collapses.
#[derive(Clone)]
struct AlertSnapshot {
    /// Bounds before closing, independent of the next frame's layout.
    bounds: Rect,
    /// Painted content without live controls or callbacks.
    shapes: Arc<[ClippedShape]>,
}

/// Draw an alert that keeps a clipped visual while closing. Call it each frame through the exit.
pub fn alert_controlled<R>(
    ui: &mut Ui,
    id: Id,
    open: &mut bool,
    title: &str,
    detail: Option<&str>,
    options: AlertOptions<'_>,
    action: impl FnOnce(&mut Ui) -> R,
) -> ControlledAlertResult<R> {
    use crate::overlays::{
        capture_shapes, release_paint, replay_shapes, retain_paint, retained_paint,
        settle_visibility, shape_count, visibility_motion,
    };
    let snapshot_id = id.with("Alert snapshot");
    let motion = crate::ThemeMetrics::current(ui).motion;
    if *open {
        settle_visibility(ui.ctx(), id);
        let first = shape_count(ui.ctx(), ui.layer_id());
        let alert = ui.scope(|ui| alert_with(ui, title, detail, options, action));
        if motion {
            let shapes = capture_shapes(ui.ctx(), ui.layer_id(), first);
            retain_paint(
                ui.ctx(),
                snapshot_id,
                AlertSnapshot {
                    bounds: alert.response.rect,
                    shapes,
                },
            );
        } else {
            // Keep only the existence of the previous alert for the after_close event.
            retain_paint(
                ui.ctx(),
                snapshot_id,
                AlertSnapshot {
                    bounds: Rect::NOTHING,
                    shapes: Arc::from([]),
                },
            );
        }
        if alert.inner.dismissed {
            *open = false;
            ui.ctx().request_repaint();
        }
        return ControlledAlertResult {
            inner: Some(alert.inner.inner),
            dismissed: alert.inner.dismissed,
            after_close: false,
        };
    }
    let mut after_close = false;
    if let Some(snapshot) = retained_paint::<AlertSnapshot>(ui.ctx(), snapshot_id) {
        let progress = if motion {
            visibility_motion(ui.ctx(), id, false)
        } else {
            0.0
        };
        if progress > 0.0 && snapshot.bounds.is_positive() {
            let extent = snapshot.bounds.size();
            let (rect, _) = ui.allocate_exact_size(
                vec2(extent.x.min(ui.available_width()), extent.y * progress),
                egui::Sense::hover(),
            );
            let mut painter = ui.painter().with_clip_rect(rect);
            painter.multiply_opacity(progress);
            replay_shapes(&painter, &snapshot.shapes, rect.min - snapshot.bounds.min);
        } else {
            release_paint::<AlertSnapshot>(ui.ctx(), snapshot_id);
            after_close = true;
        }
    }
    ControlledAlertResult {
        inner: None,
        dismissed: false,
        after_close,
    }
}

/// Settings for a one-line alert banner with looping text.
#[derive(Clone, Copy, Debug)]
pub struct AlertLoopOptions {
    /// Semantic colors and icon.
    pub status: Status,
    /// Horizontal travel in points per second.
    pub speed: f32,
    /// Pause while the pointer is over the banner.
    pub pause_on_hover: bool,
    /// Component token overrides for this banner.
    pub tokens: AlertTokens,
}

impl Default for AlertLoopOptions {
    /// Use the warning banner with a 50 point-per-second hover-pausable loop.
    fn default() -> Self {
        Self {
            status: Status::Warning,
            speed: 50.0,
            pause_on_hover: true,
            tokens: AlertTokens::default(),
        }
    }
}

/// Show a continuous headline with the same warning treatment as the Ant loop-banner demo.
pub fn alert_loop_banner(ui: &mut Ui, id: Id, text: &str, options: AlertLoopOptions) -> Response {
    let theme = Theme::current(ui);
    let (color, fill, _) = options.status.colors(theme);
    let padding = options
        .tokens
        .merged(
            crate::ComponentTokens::current(ui)
                .alert
                .unwrap_or_default(),
        )
        .padding(false);
    let width = ui.available_width().max(0.0);
    let line_height = 22.0;
    let height = line_height + padding.sum().y;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Alert, ui.is_enabled(), text));
    ui.painter().rect_filled(rect, 0, fill);

    let content = rect - padding;
    let icon_size = 14.0;
    if let Some(icon) = options.status.filled_icon() {
        let center = egui::pos2(content.left() + icon_size / 2.0, content.center().y);
        let bounds = Rect::from_center_size(center, Vec2::splat(icon_size));
        icon.paint(
            ui,
            bounds,
            IconColors {
                primary: color,
                secondary: color,
            },
        );
    }
    let text_rect = Rect::from_min_max(content.min + vec2(icon_size + 8.0, 0.0), content.max);
    if !text_rect.is_positive() || !ui.is_rect_visible(rect) {
        return response;
    }

    let painter = ui.painter().with_clip_rect(text_rect);
    let galley = painter.layout_no_wrap(
        text.to_owned(),
        crate::ThemeMetrics::current(ui).font(Size::Middle),
        theme.text,
    );
    let gap = 48.0;
    let period = galley.size().x + gap;
    let (now, dt) = ui.input(|input| (input.time, input.predicted_dt));
    let key = id.with(("Alert marquee", text));
    let motion =
        crate::ThemeMetrics::current(ui).motion && options.speed.is_finite() && options.speed > 0.0;
    let shift = ui.data_mut(|data| {
        let (previous, mut offset) = data.get_temp::<(f64, f32)>(key).unwrap_or((now, 0.0));
        if motion && (!options.pause_on_hover || !response.hovered()) {
            let step = ((now - previous) as f32).clamp(0.0, dt * 2.0);
            offset = (offset + options.speed * step).rem_euclid(period);
        }
        data.insert_temp(key, (now, offset));
        offset
    });
    let y = text_rect.center().y - galley.size().y * 0.5;
    let mut x = text_rect.left() - if motion { shift } else { 0.0 };
    while x < text_rect.right() {
        painter.galley(egui::pos2(x, y), galley.clone(), theme.text);
        if !motion {
            break;
        }
        x += period;
    }
    if motion && (!options.pause_on_hover || !response.hovered()) {
        ui.ctx().request_repaint();
    }
    response
}

/// Display contextual feedback and optionally report close. Example: `alert(ui, Status::Warning, "Quota", "10% left", true)`.
pub fn alert(ui: &mut Ui, status: Status, title: &str, detail: &str, dismissible: bool) -> bool {
    alert_with(
        ui,
        title,
        Some(detail),
        AlertOptions {
            status,
            show_icon: true,
            dismiss_label: dismissible.then_some("Dismiss alert"),
            ..Default::default()
        },
        |_| (),
    )
    .dismissed
}

/// Display an alert with a custom native action and optional dismissal. Example: show "Retry sync" beside an error.
pub fn alert_with<R>(
    ui: &mut Ui,
    title: &str,
    detail: Option<&str>,
    options: AlertOptions<'_>,
    action: impl FnOnce(&mut Ui) -> R,
) -> AlertResult<R> {
    let theme = Theme::current(ui);
    let (foreground, fill, border) = options.status.colors(theme);
    let style = options.style;
    let foreground = style.icon_color.unwrap_or(foreground);
    let fill = style.background.unwrap_or(fill);
    let tokens = options.tokens.merged(
        crate::ComponentTokens::current(ui)
            .alert
            .unwrap_or_default(),
    );
    let detailed = detail.is_some_and(|detail| !detail.is_empty());
    let frame = Frame::new()
        .fill(fill)
        .inner_margin(tokens.padding(detailed));
    let border = style.border.unwrap_or_else(|| {
        let color = if options.variant == AlertVariant::Outlined {
            border
        } else {
            Color32::TRANSPARENT
        };
        Stroke::new(1.0, color)
    });
    let frame = if options.banner {
        frame
    } else {
        frame
            .stroke(Stroke::new(
                border.width,
                if style.dashed {
                    Color32::TRANSPARENT
                } else {
                    border.color
                },
            ))
            .corner_radius(
                tokens
                    .container_border_radius
                    .unwrap_or(egui::CornerRadius::same(8)),
            )
    };
    let response = frame.show(ui, |ui| {
        let bounds = ui.available_rect_before_wrap();
        let line = if detailed { 24.0 } else { 22.0 };
        let icon_size = style
            .icon_size
            .filter(|size| size.is_finite() && *size >= 0.0)
            .unwrap_or_else(|| {
                if detailed {
                    tokens
                        .with_description_icon_size
                        .filter(|size| size.is_finite() && *size >= 0.0)
                        .unwrap_or(24.0)
                } else {
                    14.0
                }
            });
        let mut section = bounds;
        let mut height = line;
        if options.show_icon && icon_size > 0.0 {
            let offset = if detailed {
                0.0
            } else {
                (line - icon_size) * 0.5
            };
            let icon_bounds =
                Rect::from_min_size(bounds.min + vec2(0.0, offset), Vec2::splat(icon_size));
            let mut icon_ui = ui.new_child(egui::UiBuilder::new().max_rect(icon_bounds));
            if let Some(icon) = options.icon {
                icon.show_colored(
                    &mut icon_ui,
                    icon_size,
                    IconColors {
                        primary: foreground,
                        secondary: fill,
                    },
                );
            } else {
                options
                    .status
                    .draw_icon(&mut icon_ui, icon_size, foreground);
            }
            section.min.x += icon_size + if detailed { 12.0 } else { 8.0 };
            height = height.max(offset + icon_size);
        }
        let dismissed = options.dismiss_label.is_some_and(|label| {
            let close_size = 12.0;
            let offset = (line - close_size) * 0.5;
            let close_bounds = Rect::from_min_size(
                bounds.right_top() + vec2(-close_size, offset),
                Vec2::splat(close_size),
            );
            section.max.x = close_bounds.left() - 8.0;
            let mut builder = egui::UiBuilder::new().max_rect(close_bounds);
            if options.dismiss_disabled {
                builder = builder.disabled();
            }
            let mut close_ui = ui.new_child(builder);
            crate::overlays::close_icon(&mut close_ui, label, close_size)
        });
        section.max.x = section.max.x.max(section.min.x);
        // Measure the live action before laying out the wrapping title. Drawing twice
        // would call user callbacks twice, and laying out text first can push actions away.
        let mut action_bounds = section;
        action_bounds.min.y += (line - 24.0) * 0.5;
        let mut action_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(action_bounds)
                .layout(egui::Layout::right_to_left(egui::Align::Min)),
        );
        let inner = action(&mut action_ui);
        if action_ui.min_rect().width() > 0.0 {
            section.max.x = (action_ui.min_rect().left() - 8.0).max(section.min.x);
            height = height.max(action_ui.min_rect().bottom() - bounds.top());
        }
        let mut text_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(section)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        text_ui.spacing_mut().item_spacing.y = 8.0;
        // Ant uses fontSizeLG for a titled alert and fontSize otherwise.
        let metrics = crate::ThemeMetrics::current(ui);
        let title_size = metrics
            .font(if detailed { Size::Large } else { Size::Middle })
            .size;
        alert_line(
            &mut text_ui,
            title,
            title_size,
            line,
            theme.text,
            style.title_weight,
        );
        if let Some(detail) = detail.filter(|detail| !detail.is_empty()) {
            let detail_size = metrics.font(Size::Middle).size;
            alert_line(&mut text_ui, detail, detail_size, 22.0, theme.text, None);
        }
        height = height.max(text_ui.min_rect().height());
        ui.advance_cursor_after_rect(Rect::from_min_size(
            bounds.min,
            vec2(bounds.width(), height),
        ));
        AlertResult { inner, dismissed }
    });
    if style.dashed && !options.banner && border.width > 0.0 {
        let mut outline = Vec::new();
        let bounds = response.response.rect.shrink(border.width * 0.5);
        egui::epaint::tessellator::path::rounded_rectangle(
            &mut outline,
            egui::epaint::RoundedRect::new(bounds, frame.corner_radius),
        );
        if let Some(first) = outline.first().copied() {
            outline.push(first);
            ui.painter()
                .extend(egui::Shape::dashed_line(&outline, border, 6.0, 4.0));
        }
    }
    response.inner
}

/// Paint the specified line height for each row. Example: a two-row title takes 44 points.
fn alert_line(ui: &mut Ui, text: &str, size: f32, line: f32, color: Color32, weight: Option<f32>) {
    let mut format = egui::text::TextFormat::simple(egui::FontId::proportional(size), color);
    format.line_height = Some(line);
    if let Some(weight) = weight.filter(|weight| weight.is_finite()) {
        format.coords.push("wght", weight.clamp(1.0, 1000.0));
    }
    crate::paint_text_format(ui, text, format);
}

/// Display a completion view. Example: `result(ui, Status::Success, "Published", "Live now", draw_actions)`.
pub fn result<R>(
    ui: &mut Ui,
    status: Status,
    title: &str,
    description: &str,
    actions: impl FnOnce(&mut Ui) -> R,
) -> R {
    result_with(
        ui,
        title,
        Some(description),
        ResultOptions {
            status: ResultStatus::Feedback(status),
            ..Default::default()
        },
        Some(actions),
        None::<fn(&mut Ui)>,
    )
    .expect("the actions closure is present")
}

/// Display an empty state. Example: `empty(ui, "No results")`.
pub fn empty(ui: &mut Ui, message: &str) {
    empty_with(
        ui,
        Some(message),
        EmptyIllustration::Simple,
        |_, _| {},
        None::<fn(&mut Ui)>,
    );
}

/// Built-in or caller-provided Empty illustration.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum EmptyIllustration {
    /// The default Empty artwork at 100 points high.
    #[default]
    Default,
    /// The compact tray illustration.
    Simple,
    /// An illustration drawn by the supplied callback, with the default image height.
    Custom,
    /// Only display the description and footer.
    None,
}

/// Display an Empty panel. Example: supply a footer closure to add a Create action.
pub fn empty_with<R>(
    ui: &mut Ui,
    description: Option<&str>,
    image: EmptyIllustration,
    draw_image: impl FnOnce(&Ui, Rect),
    footer: Option<impl FnOnce(&mut Ui) -> R>,
) -> Option<R> {
    empty_presented(
        ui,
        image,
        draw_image,
        description.map(|description| {
            move |ui: &mut Ui| {
                let theme = Theme::current(ui);
                let metrics = ThemeMetrics::current(ui);
                crate::paint_text(
                    ui,
                    description,
                    metrics.font(Size::Middle),
                    theme.tertiary_text(),
                );
            }
        }),
        footer,
    )
}

/// Draw an Empty panel with custom description and footer slots. Example: style a link in the description.
pub fn empty_presented<R>(
    ui: &mut Ui,
    image: EmptyIllustration,
    draw_image: impl FnOnce(&Ui, Rect),
    description: Option<impl FnOnce(&mut Ui)>,
    footer: Option<impl FnOnce(&mut Ui) -> R>,
) -> Option<R> {
    let theme = Theme::current(ui);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        if image != EmptyIllustration::None {
            let height = if image == EmptyIllustration::Simple {
                40.0
            } else {
                100.0
            };
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), height), egui::Sense::hover());
            match image {
                EmptyIllustration::Custom => draw_image(ui, rect),
                _ => paint_empty_art(ui, rect, image, theme),
            }
            if description.is_some() {
                ui.add_space(8.0);
            }
        }
        if let Some(description) = description {
            description(ui);
        }
        footer.map(|footer| {
            ui.add_space(16.0);
            footer(ui)
        })
    })
    .inner
}

/// Draw the compact empty illustration inside a selector popup. Example: no remaining choices shows No data.
pub(crate) fn picker_empty(ui: &mut Ui, description: &str) {
    let theme = Theme::current(ui);
    let metrics = ThemeMetrics::current(ui);
    ui.vertical_centered(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(13.0);
        let (rect, _) = ui.allocate_exact_size(
            vec2(ui.available_width(), metrics.height(Size::Large) * 0.875),
            egui::Sense::hover(),
        );
        paint_empty_art(ui, rect, EmptyIllustration::Simple, theme);
        ui.add_space(8.0);
        crate::paint_text(
            ui,
            description,
            metrics.font(Size::Middle),
            theme.tertiary_text(),
        );
        ui.add_space(13.0);
    });
}

/// Paint the Ant Empty artwork from its source SVG with colors resolved over the current surface.
fn paint_empty_art(ui: &Ui, rect: Rect, image: EmptyIllustration, theme: Theme) {
    let simple = image == EmptyIllustration::Simple;
    let aspect = if simple { 64.0 / 41.0 } else { 184.0 / 152.0 };
    let height = rect.height().min(rect.width() / aspect);
    if !height.is_finite() || height <= 0.0 {
        return;
    }
    let atlas_height = (height * ui.ctx().pixels_per_point())
        .round()
        .clamp(1.0, 600.0) as u32;
    let id = Id::unique((
        "ant-design empty illustration",
        simple,
        theme.surface,
        atlas_height,
    ));
    let texture = ui
        .data(|data| data.get_temp::<egui::TextureHandle>(id))
        .or_else(|| {
            let tint = |light: u8, dark: u8| {
                let color = theme.surface.blend(if theme.is_dark() {
                    Color32::from_white_alpha(dark)
                } else {
                    Color32::from_black_alpha(light)
                });
                let [r, g, b, _] = color.to_array();
                format!("#{r:02x}{g:02x}{b:02x}")
            };
            let [r, g, b, _] = theme.surface.to_array();
            let asset = if simple {
                include_str!("../assets/empty/simple.svg")
            } else {
                include_str!("../assets/empty/default.svg")
            };
            let svg = asset
                .replace("PANEL", &tint(10, 20))
                .replace(
                    "BORDER",
                    &tint(if simple { 38 } else { 64 }, if simple { 46 } else { 64 }),
                )
                .replace("DETAIL", &tint(38, 46))
                .replace(
                    "SHADOW",
                    &tint(if simple { 10 } else { 15 }, if simple { 20 } else { 31 }),
                )
                .replace("SURFACE", &format!("#{r:02x}{g:02x}{b:02x}"))
                .replace("CONTENT", &tint(5, 10));
            let tree = resvg::usvg::Tree::from_str(&svg, &resvg::usvg::Options::default()).ok()?;
            let width = (atlas_height as f32 * aspect).round() as u32;
            let mut pixmap = resvg::tiny_skia::Pixmap::new(width, atlas_height)?;
            let scale = atlas_height as f32 / tree.size().height();
            resvg::render(
                &tree,
                resvg::tiny_skia::Transform::from_scale(scale, scale),
                &mut pixmap.as_mut(),
            );
            let buffer = egui::ColorImage::from_rgba_premultiplied(
                [width as usize, atlas_height as usize],
                pixmap.data(),
            );
            let texture = ui
                .ctx()
                .load_texture("Ant Empty", buffer, egui::TextureOptions::LINEAR);
            ui.data_mut(|data| data.insert_temp(id, texture.clone()));
            Some(texture)
        });
    if let Some(texture) = texture {
        ui.painter().image(
            texture.id(),
            Rect::from_center_size(rect.center(), vec2(height * aspect, height)),
            Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

/// Position of a Message or Notification stack on the viewport.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum NoticePlacement {
    /// Top center.
    Top,
    /// Top left corner.
    TopLeft,
    /// Top right corner.
    #[default]
    TopRight,
    /// Bottom center.
    Bottom,
    /// Bottom left corner.
    BottomLeft,
    /// Bottom right corner.
    BottomRight,
}

impl NoticePlacement {
    /// Resolve the viewport anchor. Example: BottomRight aligns at the lower right.
    fn alignment(self) -> Align2 {
        match self {
            Self::Top => Align2::CENTER_TOP,
            Self::TopLeft => Align2::LEFT_TOP,
            Self::TopRight => Align2::RIGHT_TOP,
            Self::Bottom => Align2::CENTER_BOTTOM,
            Self::BottomLeft => Align2::LEFT_BOTTOM,
            Self::BottomRight => Align2::RIGHT_BOTTOM,
        }
    }

    /// Offset on the hidden end of the transition. Example: top-right slides in from the right.
    fn motion_offset(self) -> Vec2 {
        match self {
            Self::Top => vec2(0.0, -64.0),
            Self::Bottom => vec2(0.0, 64.0),
            Self::TopLeft | Self::BottomLeft => vec2(-64.0, 0.0),
            Self::TopRight | Self::BottomRight => vec2(64.0, 0.0),
        }
    }
}

/// Placement, expiration, and dismissal controls for a detailed notification.
#[derive(Clone, Copy, Debug)]
pub struct NotificationOptions {
    /// Edge of the viewport where the notification appears.
    pub placement: NoticePlacement,
    /// Visible duration. Omit it or use zero to keep the notification until dismissed.
    pub duration: Option<Duration>,
    /// Stop the countdown while the pointer rests on the card.
    pub pause_on_hover: bool,
    /// Draw the remaining time along the bottom edge.
    pub show_progress: bool,
    /// Show a close action.
    pub closable: bool,
}

impl Default for NotificationOptions {
    /// Use Ant's top-right placement and a 4.5 second duration.
    fn default() -> Self {
        Self {
            placement: NoticePlacement::TopRight,
            duration: Some(Duration::from_millis(4_500)),
            pause_on_hover: true,
            show_progress: false,
            closable: true,
        }
    }
}

/// Native semantic styles shared by Message and Notification.
#[derive(Clone, Copy, Debug, Default)]
pub struct FeedbackStyle {
    /// Background of the individual card.
    pub background: Option<Color32>,
    /// Border around the individual card.
    pub border: Option<Stroke>,
    /// Corner radius in points.
    pub radius: Option<u8>,
    /// Shadow shown instead of the default popup shadow.
    pub shadow: Option<egui::epaint::Shadow>,
    /// Status or loading icon color.
    pub icon_color: Option<Color32>,
    /// Title text color.
    pub title_color: Option<Color32>,
    /// Use the strong Ant type weight for the title.
    pub strong_title: bool,
    /// Content text color of a detailed notification.
    pub description_color: Option<Color32>,
}

/// Lifetime and hover behavior for a Message.
#[derive(Clone, Copy, Debug)]
pub struct MessageOptions {
    /// Visible duration. `None` or zero keeps the message until dismissed.
    pub duration: Option<Duration>,
    /// Stop the countdown while the pointer is above the message.
    pub pause_on_hover: bool,
    /// Show the loading spinner instead of the status icon.
    pub loading: bool,
    /// Override the status icon with a named Ant glyph.
    pub icon: Option<OfficialIcon>,
    /// Individual root, icon and title styles. Example: a tinted warning card.
    pub style: FeedbackStyle,
    /// Report body activation through `Feedback::take_events` when the message has a key.
    pub clickable: bool,
    /// Report timed dismissal through `Feedback::take_events` when the message has a key.
    pub report_close: bool,
}

impl Default for MessageOptions {
    /// Use Ant's three-second lifetime with hover pause.
    fn default() -> Self {
        Self {
            duration: Some(Duration::from_secs(3)),
            pause_on_hover: true,
            loading: false,
            icon: None,
            style: FeedbackStyle::default(),
            clickable: false,
            report_close: false,
        }
    }
}

/// Configurable viewport offsets and queue limits for a Feedback host.
#[derive(Clone, Copy, Debug)]
pub struct FeedbackOptions {
    /// Distance from the top edge for brief messages.
    pub message_top: f32,
    /// Default edge used by notification() when the caller supplies no per-notice options.
    pub notification_placement: NoticePlacement,
    /// Distance from the top edge for detailed notifications.
    pub notification_top: f32,
    /// Distance from the bottom edge for detailed notifications.
    pub notification_bottom: f32,
    /// Maximum active brief messages. `None` leaves the queue unbounded.
    pub max_messages: Option<usize>,
    /// Maximum active detailed notifications across this host.
    pub max_notifications: Option<usize>,
    /// Collapse brief messages when their count exceeds this threshold.
    pub message_stack: Option<usize>,
    /// Collapse detailed notifications above this count and expand them on hover.
    pub notification_stack: Option<usize>,
}

impl Default for FeedbackOptions {
    /// Use Ant's eight-point Message inset and 24-point Notification insets.
    fn default() -> Self {
        Self {
            message_top: 8.0,
            notification_placement: NoticePlacement::TopRight,
            notification_top: 24.0,
            notification_bottom: 24.0,
            max_messages: None,
            max_notifications: None,
            message_stack: None,
            notification_stack: Some(3),
        }
    }
}

/// One button displayed in a notification's action row.
#[derive(Clone, Debug)]
pub struct NotificationAction {
    /// Label printed on the button.
    pub label: String,
    /// Draw the button with primary emphasis.
    pub primary: bool,
    /// Dismiss the notification after activating the button.
    pub dismiss: bool,
}

/// Appearance and event options for a detailed notification.
#[derive(Clone, Debug, Default)]
pub struct NotificationPresentation {
    /// Individual root, icon, title and description styles.
    pub style: FeedbackStyle,
    /// Override the built-in status icon.
    pub icon: Option<OfficialIcon>,
    /// Override the icon ink. Example: a custom Smile glyph uses #108ee9.
    pub icon_color: Option<Color32>,
    /// Omit the automatic status icon. Example: a plain notification starts with its title.
    pub hide_status_icon: bool,
    /// Override the glyph on the dismiss button.
    pub close_icon: Option<OfficialIcon>,
    /// Extra buttons placed below the description.
    pub actions: Vec<NotificationAction>,
    /// Announce as a polite status instead of an alert.
    pub polite: bool,
    /// Report activation of the notice body.
    pub clickable: bool,
    /// Report dismissals and expiry.
    pub report_close: bool,
}

/// Interaction reported by a feedback host.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FeedbackEventKind {
    /// The notice body was activated.
    Activate,
    /// An action button was activated by index.
    Action(usize),
    /// The notice was closed or expired.
    Close,
}

/// Event paired with the key used to open the notice.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeedbackEvent {
    /// Key supplied by the host.
    pub key: Id,
    /// The event to handle.
    pub kind: FeedbackEventKind,
}

/// Overlay messages and notifications owned by the app.
#[derive(Clone, Default)]
pub struct Feedback {
    /// Active overlays, retained until dismissed or expired.
    notices: Vec<Notice>,
    /// Stable UI identifier for each new notice.
    next_id: u64,
    /// Limits applied when opening entries and positions resolved when rendering.
    options: FeedbackOptions,
    /// Events waiting for the app to handle.
    events: Vec<FeedbackEvent>,
}

/// Pending overlay entry.
#[derive(Clone)]
struct Notice {
    /// Unique identifier within the feedback host.
    id: u64,
    /// Caller-supplied key used to replace or dismiss an existing notice.
    key: Option<Id>,
    /// Positive, neutral, or negative semantic treatment.
    status: Status,
    /// Visible heading or short message.
    title: String,
    /// Description for notifications.
    detail: Option<String>,
    /// Appearance and lifetime settings of this card.
    options: NotificationOptions,
    /// Message-only icon and activity overrides.
    message: MessageOptions,
    /// Appearance and actions for detailed notifications.
    presentation: NotificationPresentation,
    /// Whether an opted-in close event was already recorded.
    reported_close: bool,
    /// Start time of the slide into place.
    opened_at: f64,
    /// Seconds on the egui clock at which the entry expires.
    expires: f64,
    /// Time at which the pointer entered the notice.
    paused_at: Option<f64>,
    /// Last visible geometry for exit painting.
    snapshot: Option<NoticeSnapshot>,
}

/// The most recent visible notice kept for a hit-free exit transition.
#[derive(Clone)]
struct NoticeSnapshot {
    /// Bounds allocated by the stack in the resting position.
    settled_bounds: Rect,
    /// Offset already present in the captured paint during an unfinished entrance.
    entrance_offset: Vec2,
    /// Previously painted shapes, including the progress strip.
    shapes: Arc<[ClippedShape]>,
}

/// The active palette and the component overrides used to draw feedback cards.
#[derive(Clone, Copy)]
struct NoticeTheme {
    /// Shared palette for text, icons and the default surface.
    theme: Theme,
    /// Overrides for compact messages.
    message: MessageTokens,
    /// Overrides for detailed notifications.
    notification: NotificationTokens,
}

impl NoticeTheme {
    /// Pick card fill. Example: a Warning notification can have a different surface than Info.
    fn fill(self, status: Status, detailed: bool) -> Color32 {
        let override_color = if detailed {
            match status {
                Status::Info => self.notification.info_bg,
                Status::Warning => self.notification.warning_bg,
                Status::Error => self.notification.error_bg,
                Status::Success => self.notification.success_bg,
            }
        } else {
            self.message.content_bg
        };
        override_color.unwrap_or(self.theme.surface)
    }
}

const NOTICE_MOTION_SECONDS: f64 = 0.2;

impl Feedback {
    /// Create a Feedback host with custom settings. Example: retain at most two messages.
    pub fn with_options(options: FeedbackOptions) -> Self {
        Self {
            options,
            ..Self::default()
        }
    }

    /// Change the collapse thresholds for open cards. Example: None expands every notification.
    pub fn set_stack_thresholds(
        &mut self,
        ctx: &Context,
        messages: Option<usize>,
        notifications: Option<usize>,
    ) {
        self.options.message_stack = messages;
        self.options.notification_stack = notifications;
        ctx.request_repaint();
    }

    /// Queue a brief message. Example: `feedback.message(ctx, Status::Success, "Saved")`.
    pub fn message(&mut self, ctx: &Context, status: Status, text: impl Into<String>) {
        self.message_with(ctx, None, status, text, MessageOptions::default());
    }

    /// Display or update a message. Example: reuse `Some(Id::new("save"))` to replace "Saving" with "Saved".
    pub fn message_with(
        &mut self,
        ctx: &Context,
        key: Option<Id>,
        status: Status,
        text: impl Into<String>,
        options: MessageOptions,
    ) {
        self.push(
            ctx,
            Notice {
                key,
                status,
                title: text.into(),
                detail: None,
                options: NotificationOptions {
                    placement: NoticePlacement::Top,
                    duration: options.duration,
                    pause_on_hover: options.pause_on_hover,
                    closable: false,
                    ..Default::default()
                },
                message: options,
                presentation: NotificationPresentation::default(),
                reported_close: false,
                opened_at: 0.0,
                id: 0,
                expires: f64::INFINITY,
                paused_at: None,
                snapshot: None,
            },
        );
    }

    /// Queue a detailed notification. Example: `feedback.notification(ctx, Status::Info, "Update", "New build available")`.
    pub fn notification(
        &mut self,
        ctx: &Context,
        status: Status,
        title: impl Into<String>,
        detail: impl Into<String>,
    ) {
        self.notification_with(
            ctx,
            status,
            title,
            detail,
            NotificationOptions {
                placement: self.options.notification_placement,
                ..Default::default()
            },
        );
    }

    /// Queue a notification with placement and lifetime overrides.
    pub fn notification_with(
        &mut self,
        ctx: &Context,
        status: Status,
        title: impl Into<String>,
        detail: impl Into<String>,
        options: NotificationOptions,
    ) {
        self.notification_with_key(ctx, None, status, title, detail, options);
    }

    /// Display or update a detailed notice. Example: reuse a key to update progress without stacking a second card.
    pub fn notification_with_key(
        &mut self,
        ctx: &Context,
        key: Option<Id>,
        status: Status,
        title: impl Into<String>,
        detail: impl Into<String>,
        options: NotificationOptions,
    ) {
        self.push_notification(
            ctx,
            key,
            status,
            title.into(),
            detail.into(),
            options,
            NotificationPresentation::default(),
        );
    }

    /// Open a keyed notification that supports custom icons, action buttons and events.
    /// Example: a button at index zero reports `FeedbackEventKind::Action(0)`.
    pub fn notification_presented(
        &mut self,
        ctx: &Context,
        key: Id,
        status: Status,
        title: impl Into<String>,
        detail: impl Into<String>,
        options: NotificationOptions,
        presentation: NotificationPresentation,
    ) {
        self.push_notification(
            ctx,
            Some(key),
            status,
            title.into(),
            detail.into(),
            options,
            presentation,
        );
    }

    /// Drain interaction events after showing the feedback host.
    pub fn take_events(&mut self) -> Vec<FeedbackEvent> {
        std::mem::take(&mut self.events)
    }

    /// Record a detailed notice using the common queue and update path.
    fn push_notification(
        &mut self,
        ctx: &Context,
        key: Option<Id>,
        status: Status,
        title: String,
        detail: String,
        options: NotificationOptions,
        presentation: NotificationPresentation,
    ) {
        self.push(
            ctx,
            Notice {
                key,
                id: 0,
                status,
                title,
                detail: Some(detail),
                options,
                message: MessageOptions::default(),
                presentation,
                reported_close: false,
                opened_at: 0.0,
                expires: f64::INFINITY,
                paused_at: None,
                snapshot: None,
            },
        );
    }

    /// Begin closing notices with a matching key, or all notices when the key is absent.
    pub fn destroy(&mut self, ctx: &Context, key: Option<Id>) {
        let now = ctx.input(|input| input.time);
        for notice in &mut self.notices {
            if (key.is_none() || key == notice.key) && notice.live_at(now) {
                notice.expires = now;
                notice.paused_at = None;
                if notice.detail.is_some() {
                    notice.report_close(&mut self.events);
                } else {
                    // Ant's imperative close bypasses Message's onClose handler.
                    notice.reported_close = true;
                }
            }
        }
        ctx.request_repaint();
    }

    /// Give a new entry a deadline and reuse the visible slot when updating its key.
    fn push(&mut self, ctx: &Context, mut notice: Notice) {
        let now = ctx.input(|input| input.time);
        notice.opened_at = now;
        notice.expires = notice
            .options
            .duration
            .filter(|duration| !duration.is_zero())
            .map_or(f64::INFINITY, |duration| now + duration.as_secs_f64());
        if let Some(key) = notice.key
            && let Some(existing) = self.notices.iter_mut().find(|existing| {
                existing.key == Some(key) && existing.detail.is_some() == notice.detail.is_some()
            })
        {
            notice.id = existing.id;
            if existing.live_at(now) {
                notice.opened_at = existing.opened_at;
            }
            *existing = notice;
        } else {
            let detailed = notice.detail.is_some();
            let same_queue =
                |entry: &Notice| entry.detail.is_some() == detailed && entry.live_at(now);
            let limit = if detailed {
                self.options.max_notifications
            } else {
                self.options.max_messages
            };
            if let Some(limit) = limit.filter(|&limit| limit > 0)
                && self
                    .notices
                    .iter()
                    .filter(|entry| same_queue(entry))
                    .count()
                    >= limit
                && let Some(index) = self.notices.iter().position(same_queue)
            {
                // Ant drops the oldest active entry when capping the queue. This bypasses the
                // close action and its callback even if the oldest entry is in another corner.
                self.notices.remove(index);
            }
            notice.id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            self.notices.push(notice);
        }
        ctx.request_repaint();
    }

    /// Draw pending overlays once per frame. Example: `feedback.show(ctx, id)`.
    pub fn show(&mut self, ctx: &Context, id: Id) {
        let now = ctx.input(|input| input.time);
        let components = ComponentTokens::current_context(ctx);
        let style = NoticeTheme {
            theme: Theme::current_context(ctx),
            message: components.message.unwrap_or_default(),
            notification: components.notification.unwrap_or_default(),
        };
        self.notices.retain_mut(|notice| {
            if !notice.live_at(now) {
                notice.report_close(&mut self.events);
            }
            notice.paused_at.is_some() || notice.expires + NOTICE_MOTION_SECONDS > now
        });
        for (details, placement) in [
            (false, NoticePlacement::Top),
            (true, NoticePlacement::Top),
            (true, NoticePlacement::TopLeft),
            (true, NoticePlacement::TopRight),
            (true, NoticePlacement::Bottom),
            (true, NoticePlacement::BottomLeft),
            (true, NoticePlacement::BottomRight),
        ] {
            let in_stack = |notice: &Notice| {
                notice.detail.is_some() == details && notice.options.placement == placement
            };
            if !self.notices.iter().any(in_stack) {
                continue;
            }
            let alignment = placement.alignment();
            let y = if !details {
                self.options.message_top
            } else if alignment.y() == egui::Align::Min {
                self.options.notification_top
            } else {
                self.options.notification_bottom
            };
            let y = if y.is_finite() { y } else { 0.0 };
            let offset = vec2(
                (1.0 - 2.0 * alignment.x().to_factor()) * 24.0,
                (1.0 - 2.0 * alignment.y().to_factor()) * y,
            );
            let mut live_entries = self
                .notices
                .iter()
                .filter(|notice| in_stack(notice) && notice.live_at(now));
            let latest = live_entries.next_back().map(|notice| notice.id);
            let count = live_entries.clone().count() + usize::from(latest.is_some());
            let threshold = if details {
                self.options.notification_stack
            } else {
                self.options.message_stack
            };
            let stack_id = id.with((details, placement));
            let hovered = ctx.pointer_hover_pos();
            let stack_hovered = details
                && threshold.is_some_and(|limit| count > limit)
                && ctx
                    .data(|data| data.get_temp::<Rect>(stack_id.with("hover bounds")))
                    .is_some_and(|rect| hovered.is_some_and(|point| rect.contains(point)));
            let is_stack = threshold.is_some_and(|limit| count > limit);
            let collapsed = is_stack && !stack_hovered;
            let edges = if is_stack && details {
                std::array::from_fn(|_| {
                    live_entries
                        .next_back()
                        .map(|notice| notice.background(style))
                })
            } else {
                [Some(style.fill(Status::Info, false)); 2]
            };
            let area = Area::new(stack_id)
                .order(egui::Order::Foreground)
                .movable(false)
                .fade_in(false)
                .interactable(latest.is_some())
                .anchor(alignment, offset);
            let layer = area.layer();
            crate::stacking::register(
                ctx,
                layer,
                None,
                if details {
                    crate::stacking::PopupType::Notification
                } else {
                    crate::stacking::PopupType::Message
                },
            );
            let area = area.show(ctx, |ui| {
                crate::stacking::scoped_parent(ctx, layer, || {
                    let motion = crate::ThemeMetrics::current(ui).motion;
                    let expansion = ctx.animate_bool_with_time(
                        stack_id.with("stack expansion"),
                        !collapsed,
                        if motion && is_stack { 0.3 } else { 0.0 },
                    );
                    let width = (ctx.content_rect().width() - 48.0).max(1.0);
                    ui.spacing_mut().item_spacing.y = 16.0;
                    let background =
                        (is_stack && expansion < 1.0).then(|| ui.painter().add(egui::Shape::Noop));
                    let mut entries: Vec<_> = self
                        .notices
                        .iter_mut()
                        .filter(|notice| in_stack(notice))
                        .collect();
                    let from_top = alignment.y() == egui::Align::Min;
                    if is_stack && from_top {
                        entries.reverse();
                    }
                    let mut preceding_height = 0.0;
                    let mut front = None;
                    for notice in entries {
                        let is_front = Some(notice.id) == latest;
                        if !notice.live_at(now) {
                            if !collapsed && motion {
                                notice.paint_exit(ui, now);
                            }
                            continue;
                        }
                        if !is_front && expansion == 0.0 {
                            notice.update_hover(now, false);
                            continue;
                        }
                        // Keep the leading card fixed and compress the spacing below it while
                        // the additional cards fade. Hit boxes use the same layout positions.
                        let fading = is_stack && !is_front && expansion < 1.0;
                        if fading && from_top {
                            ui.add_space(-(1.0 - expansion) * (preceding_height + 8.0));
                        }
                        let first = crate::overlays::shape_count(ctx, ui.layer_id());
                        let (drawn, entrance_offset) = ui
                            .push_id(notice.id, |ui| {
                                if fading {
                                    ui.set_opacity(expansion);
                                }
                                notice.draw_entering(ui, style, width, now, motion, stack_hovered)
                            })
                            .inner;
                        preceding_height = drawn.response.rect.height();
                        if is_front {
                            front = Some(drawn.response.rect);
                        }
                        if fading && !from_top {
                            ui.add_space(-(1.0 - expansion) * (preceding_height + 8.0));
                        }
                        if motion {
                            notice.snapshot = Some(NoticeSnapshot {
                                settled_bounds: drawn.response.rect.translate(-entrance_offset),
                                entrance_offset,
                                shapes: crate::overlays::capture_shapes(ctx, ui.layer_id(), first),
                            });
                        }
                        let interaction = drawn.inner;
                        if let Some(action) = interaction.action {
                            notice.report(&mut self.events, FeedbackEventKind::Action(action));
                        } else if interaction.activated
                            || (!interaction.dismissed
                                && details
                                && notice.presentation.clickable
                                && drawn.response.contains_pointer()
                                && ui.input(|input| {
                                    input.pointer.button_clicked(egui::PointerButton::Primary)
                                }))
                        {
                            notice.report(&mut self.events, FeedbackEventKind::Activate);
                        }
                        if interaction.dismissed {
                            notice.expires = now;
                            notice.paused_at = None;
                            notice.report_close(&mut self.events);
                            ctx.request_repaint();
                        }
                    }
                    if let (Some(background), Some(front)) = (background, front) {
                        paint_collapsed_notices(
                            ui,
                            background,
                            style.theme,
                            front,
                            alignment,
                            details,
                            1.0 - expansion,
                            edges,
                        );
                    }
                })
            });
            ctx.data_mut(|data| {
                data.insert_temp(stack_id.with("hover bounds"), area.response.rect)
            });
        }
        if let Some(deadline) = self
            .notices
            .iter()
            .filter(|notice| notice.paused_at.is_none())
            .map(|notice| notice.expires)
            .filter(|expires| expires.is_finite() && *expires > now)
            .reduce(f64::min)
        {
            ctx.request_repaint_after(Duration::from_secs_f64((deadline - now).max(0.0)));
        }
    }
}

/// Paint two staggered card edges below the front of a collapsed stack.
fn paint_collapsed_notices(
    ui: &Ui,
    position: egui::layers::ShapeIdx,
    theme: Theme,
    front: Rect,
    alignment: Align2,
    details: bool,
    opacity: f32,
    colors: [Option<Color32>; 2],
) {
    let direction = if alignment.y() == egui::Align::Min {
        1.0
    } else {
        -1.0
    };
    let mut frame = crate::overlays::overlay_frame(&theme)
        .inner_margin(0)
        .shadow(egui::epaint::Shadow::NONE);
    let shadow = if details {
        crate::surface::POPUP_SHADOW
    } else {
        crate::surface::MESSAGE_PLACEHOLDER_SHADOW
    };
    let edges = colors
        .into_iter()
        .enumerate()
        .rev()
        .filter_map(|(index, color)| {
            frame.fill = color?.gamma_multiply(opacity);
            let depth = (index + 1) as f32;
            let inset = if details { front.width() * 0.03 } else { 8.0 } * depth;
            let width = (front.width() - inset * 2.0).max(1.0);
            let edge = if direction > 0.0 {
                front.bottom()
            } else {
                front.top()
            };
            let center = egui::pos2(front.center().x, edge + direction * (8.0 * depth - 8.0));
            let rect = Rect::from_center_size(center, vec2(width, 16.0));
            let mut shadow =
                crate::surface::surface_shadow(rect, frame.corner_radius, theme, shadow);
            egui::epaint::shape_transform::adjust_colors(&mut shadow, move |color| {
                *color = color.gamma_multiply(opacity);
            });
            Some(egui::Shape::Vec(vec![shadow, frame.paint(rect)]))
        });
    ui.painter()
        .set(position, egui::Shape::Vec(edges.collect()));
}

impl Notice {
    /// Move a notice and its hit box together. Example: a top-left card enters horizontally.
    fn draw_entering(
        &mut self,
        ui: &mut Ui,
        style: NoticeTheme,
        width: f32,
        now: f64,
        motion: bool,
        stack_hovered: bool,
    ) -> (egui::InnerResponse<NoticeInteraction>, Vec2) {
        let progress = if motion && !ui.is_sizing_pass() {
            ((now - self.opened_at) / NOTICE_MOTION_SECONDS).clamp(0.0, 1.0) as f32
        } else {
            1.0
        };
        if progress < 1.0 {
            ui.ctx().request_repaint();
        }
        let opacity = notice_ease(progress);
        let offset = self.options.placement.motion_offset() * (1.0 - opacity);
        let layout = ui.available_rect_before_wrap().translate(offset);
        let mut entering = ui.new_child(
            egui::UiBuilder::new()
                .id_salt("notice entrance")
                .max_rect(layout),
        );
        entering.multiply_opacity(opacity);
        let drawn = self.draw(&mut entering, style, width);
        if self.options.pause_on_hover {
            self.update_hover(now, stack_hovered || drawn.response.contains_pointer());
        }
        self.paint_progress(&entering, style, drawn.response.rect, now);
        // The stack reserves the settled position while paint and input move with the card.
        ui.advance_cursor_after_rect(drawn.response.rect.translate(-offset));
        (drawn, offset)
    }

    /// Fade an old notice using the last frame's paint without adding interactive controls.
    fn paint_exit(&self, ui: &mut Ui, now: f64) {
        let Some(snapshot) = &self.snapshot else {
            return;
        };
        let progress = ((now - self.expires) / NOTICE_MOTION_SECONDS) as f32;
        if progress >= 1.0 {
            return;
        }
        let (rect, _) =
            ui.allocate_exact_size(snapshot.settled_bounds.size(), egui::Sense::hover());
        let mut painter = ui.painter().clone();
        let motion = notice_ease(progress);
        painter.multiply_opacity(1.0 - motion);
        let exit_offset = self.options.placement.motion_offset();
        let delta = rect.min - snapshot.settled_bounds.min
            + (exit_offset - snapshot.entrance_offset) * motion;
        crate::overlays::replay_shapes(&painter, &snapshot.shapes, delta);
        ui.ctx().request_repaint();
    }

    /// Record a keyed event for the caller.
    fn report(&self, events: &mut Vec<FeedbackEvent>, kind: FeedbackEventKind) {
        if let Some(key) = self.key {
            events.push(FeedbackEvent { key, kind });
        }
    }

    /// Report a dismissal once, regardless of whether the exit transition still needs painting.
    fn report_close(&mut self, events: &mut Vec<FeedbackEvent>) {
        let reports = if self.detail.is_some() {
            self.presentation.report_close
        } else {
            self.message.report_close
        };
        if reports && !self.reported_close {
            self.reported_close = true;
            self.report(events, FeedbackEventKind::Close);
        }
    }

    /// Keep a notice interactive until its deadline. Example: hovering preserves an expired deadline.
    fn live_at(&self, now: f64) -> bool {
        self.paused_at.is_some() || self.expires > now
    }

    /// Stop the countdown while the pointer is over the card. Example: hovering for two seconds shifts its expiry by two seconds.
    fn update_hover(&mut self, now: f64, hovered: bool) {
        if hovered {
            self.paused_at.get_or_insert(now);
        } else if let Some(paused_at) = self.paused_at.take() {
            self.expires += (now - paused_at).max(0.0);
        }
    }

    /// Paint the remaining timeout in Ant's two-point gradient strip.
    fn paint_progress(&self, ui: &Ui, style: NoticeTheme, bounds: Rect, now: f64) {
        let Some(duration) = self.options.duration.filter(|duration| !duration.is_zero()) else {
            return;
        };
        if !self.options.show_progress {
            return;
        }
        let elapsed_at = self.paused_at.unwrap_or(now);
        let fraction =
            ((self.expires - elapsed_at) / duration.as_secs_f64()).clamp(0.0, 1.0) as f32;
        let track = Rect::from_min_max(
            bounds.left_bottom() + vec2(8.0, -2.0),
            bounds.right_bottom() - vec2(8.0, 0.0),
        );
        if !track.is_positive() {
            return;
        }
        let painter = ui.painter();
        painter.rect_filled(track, 1, Color32::from_black_alpha(10));
        let right = track.left() + track.width() * fraction;
        let value = Rect::from_min_max(track.min, egui::pos2(right, track.bottom()));
        let fill = style
            .notification
            .progress_bg
            .unwrap_or(NotificationProgressFill::Linear([
                style.theme.primary.border_hover,
                style.theme.primary.normal,
            ]));
        match fill {
            NotificationProgressFill::Solid(color) => {
                painter.rect_filled(value, 1, color);
            }
            NotificationProgressFill::Linear([start, end]) => {
                let mut strip = egui::Mesh::default();
                for (position, color) in [
                    (value.left_top(), start),
                    (value.right_top(), end),
                    (value.right_bottom(), end),
                    (value.left_bottom(), start),
                ] {
                    strip.colored_vertex(position, color);
                }
                strip.add_triangle(0, 1, 2);
                strip.add_triangle(0, 2, 3);
                painter.add(egui::Shape::mesh(strip));
            }
        }
        if self.paused_at.is_none() {
            ui.ctx().request_repaint();
        }
    }

    /// Resolve the individual background above inherited component tokens.
    fn background(&self, style: NoticeTheme) -> Color32 {
        self.card_style()
            .background
            .unwrap_or_else(|| style.fill(self.status, self.detail.is_some()))
    }

    /// Select styles for the current kind of card. Example: Message styles come from MessageOptions.
    fn card_style(&self) -> FeedbackStyle {
        if self.detail.is_some() {
            self.presentation.style
        } else {
            self.message.style
        }
    }

    /// Paint a message or notification and report which control was pressed.
    fn draw(
        &self,
        ui: &mut Ui,
        style: NoticeTheme,
        available_width: f32,
    ) -> egui::InnerResponse<NoticeInteraction> {
        if let Some(detail) = &self.detail {
            let theme = style.theme;
            let fill = self.background(style);
            let card_style = self.card_style();
            let frame = feedback_frame(&theme, fill, card_style);
            let icon_color = card_style
                .icon_color
                .or(self.presentation.icon_color)
                .unwrap_or_else(|| self.status.colors(theme).0);
            let preferred_width = style
                .notification
                .width
                .filter(|width| width.is_finite() && *width > 0.0)
                .unwrap_or(384.0);
            let drawn = feedback_surface(
                ui,
                frame.inner_margin(egui::Margin::symmetric(24, 20)),
                card_style.shadow,
                |ui| {
                    let width = (available_width.min(preferred_width) - 48.0).max(0.0);
                    ui.set_width(width);
                    let top = ui.next_widget_position();
                    let close_bounds = Rect::from_min_size(
                        top + vec2((width - 22.0).max(0.0), 0.0),
                        Vec2::splat(22.0),
                    );
                    let mut close_ui = ui.new_child(egui::UiBuilder::new().max_rect(close_bounds));
                    let dismissed = self.options.closable && self.draw_close(&mut close_ui);
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if let Some(icon) = self.presentation.icon {
                            icon.show_colored(
                                ui,
                                24.0,
                                IconColors {
                                    primary: icon_color,
                                    secondary: fill,
                                },
                            );
                        } else if !self.presentation.hide_status_icon {
                            self.status.draw_icon(ui, 24.0, icon_color);
                        }
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 8.0;
                            ui.scope(|ui| {
                                if self.options.closable {
                                    ui.set_max_width((ui.available_width() - 24.0).max(1.0));
                                }
                                let mut title_format = feedback_title_format(ui, card_style);
                                // Ant notification titles use fontSizeLG.
                                title_format.font_id =
                                    crate::ThemeMetrics::current(ui).font(Size::Large);
                                // The notification title uses Ant's 24-point large line height.
                                title_format.line_height = Some(24.0);
                                crate::paint_text_format(ui, self.title.as_str(), title_format);
                            });
                            let mut description =
                                crate::display::typography_format(ui, crate::TextKind::Body);
                            if let Some(color) = card_style.description_color {
                                description.color = color;
                            }
                            crate::paint_text_format(ui, detail.as_str(), description);
                        });
                    });
                    let mut action = None;
                    if !self.presentation.actions.is_empty() {
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            for (index, spec) in self.presentation.actions.iter().enumerate().rev()
                            {
                                let button = if spec.primary {
                                    crate::Button::primary(&spec.label)
                                } else {
                                    crate::Button::new(&spec.label)
                                };
                                if ui.add(button.size(crate::Size::Small)).clicked() {
                                    action = Some(index);
                                }
                            }
                        });
                    }
                    NoticeInteraction {
                        dismissed: dismissed
                            || action.is_some_and(|index| self.presentation.actions[index].dismiss),
                        action,
                        activated: false,
                    }
                },
            );
            drawn.response.widget_info(|| {
                egui::WidgetInfo::new(if self.presentation.polite {
                    egui::Role::Status
                } else {
                    egui::Role::Alert
                })
            });
            return drawn;
        }
        paint_message_card(
            ui,
            self.status,
            &self.title,
            style.theme,
            style.message,
            self.message,
            available_width,
        )
    }

    /// Paint the normal dismiss glyph or a caller-supplied replacement.
    fn draw_close(&self, ui: &mut Ui) -> bool {
        let Some(icon) = self.presentation.close_icon else {
            return crate::overlays::close_icon(ui, "Dismiss", 22.0);
        };
        let theme = Theme::current(ui);
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(22.0), egui::Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Button, ui.is_enabled(), "Dismiss")
        });
        if response.hovered() || response.has_focus() {
            ui.painter().rect_filled(rect, 4, theme.hover_fill);
        }
        icon.paint(
            ui,
            Rect::from_center_size(rect.center(), Vec2::splat(12.0)),
            IconColors {
                primary: theme.secondary_text(),
                secondary: theme.surface,
            },
        );
        response.clicked()
    }
}

/// Evaluate Ant's CSS timing curve at elapsed time. Example: 0.5 gives about 0.517 opacity.
fn notice_ease(progress: f32) -> f32 {
    if progress <= 0.0 || progress >= 1.0 {
        return progress.clamp(0.0, 1.0);
    }
    let bezier = |time: f32, first: f32, second: f32| {
        let rest = 1.0 - time;
        3.0 * time * rest * (rest * first + time * second) + time.powi(3)
    };
    // Solve x(t) for elapsed time before evaluating y(t), as CSS timing curves do.
    let (mut low, mut high) = (0.0, 1.0);
    for _ in 0..12 {
        let middle = (low + high) / 2.0;
        if bezier(middle, 0.645, 0.355) < progress {
            low = middle;
        } else {
            high = middle;
        }
    }
    bezier((low + high) / 2.0, 0.045, 1.0)
}

/// Controls activated inside a notice during this frame.
#[derive(Default)]
struct NoticeInteraction {
    /// The notice should start its exit motion.
    dismissed: bool,
    /// Index of the activated action button.
    action: Option<usize>,
    /// The body of a clickable message was activated.
    activated: bool,
}

/// Render a Message inside a caller-owned overlay. Example: a router keeps a save message until its own timer expires.
pub fn message_card(ui: &mut Ui, status: Status, text: &str) -> Response {
    let theme = Theme::current(ui);
    let tokens = ComponentTokens::current(ui).message.unwrap_or_default();
    paint_message_card(
        ui,
        status,
        text,
        theme,
        tokens,
        MessageOptions::default(),
        ui.available_width(),
    )
    .response
}

/// Paint the same message for both external and Feedback-owned stacks. Example: Success displays a check icon.
fn paint_message_card(
    ui: &mut Ui,
    status: Status,
    text: &str,
    theme: Theme,
    tokens: MessageTokens,
    options: MessageOptions,
    available_width: f32,
) -> egui::InnerResponse<NoticeInteraction> {
    let card_style = options.style;
    let fill = card_style
        .background
        .or(tokens.content_bg)
        .unwrap_or(theme.surface);
    let frame = feedback_frame(&theme, fill, card_style);
    let icon_color = card_style
        .icon_color
        .unwrap_or_else(|| status.colors(theme).0);
    let padding = tokens
        .content_padding
        .unwrap_or(egui::Margin::symmetric(12, 9));
    let padding = egui::Margin {
        left: padding.left.max(0),
        right: padding.right.max(0),
        top: padding.top.max(0),
        bottom: padding.bottom.max(0),
    };
    let mut drawn = feedback_surface(ui, frame.inner_margin(padding), card_style.shadow, |ui| {
        ui.set_max_width((available_width - padding.sum().x).max(1.0));
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            if let Some(icon) = options.icon {
                icon.show_colored(
                    ui,
                    16.0,
                    IconColors {
                        primary: icon_color,
                        secondary: fill,
                    },
                );
            } else if options.loading {
                paint_message_loading_icon(
                    ui,
                    card_style.icon_color.unwrap_or(theme.primary.normal),
                    theme.surface,
                );
            } else {
                status.draw_icon(ui, 16.0, icon_color);
            }
            ui.vertical(|ui| {
                crate::paint_text_format(ui, text, feedback_title_format(ui, card_style));
            });
        });
        NoticeInteraction::default()
    });
    if options.clickable {
        let response = ui.interact(
            drawn.response.rect,
            ui.scope_id().with("message activate"),
            egui::Sense::click(),
        );
        response.widget_info(|| egui::WidgetInfo::new(egui::Role::Button));
        drawn.inner.activated = response.clicked();
        if response.has_focus() && crate::ThemeMetrics::current(ui).focus_outline {
            ui.painter().rect_stroke(
                response.rect.expand(1.0),
                8,
                Stroke::new(3.0, theme.primary.background_active),
                egui::StrokeKind::Outside,
            );
        }
    }
    drawn
}

/// Apply shared feedback frame overrides. Example: custom radius affects Message and Notification alike.
fn feedback_frame(theme: &Theme, fill: Color32, card_style: FeedbackStyle) -> Frame {
    let mut frame = crate::overlays::overlay_frame(theme).fill(fill);
    if let Some(border) = card_style.border {
        frame = frame.stroke(border);
    }
    if let Some(radius) = card_style.radius {
        frame = frame.corner_radius(radius);
    }
    frame
}

/// Paint an individual shadow or use the common Ant popup shadow.
fn feedback_surface<R>(
    ui: &mut Ui,
    frame: Frame,
    shadow: Option<egui::epaint::Shadow>,
    content: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    if let Some(shadow) = shadow {
        frame.shadow(shadow).show(ui, content)
    } else {
        crate::surface::shadowed_surface(ui, frame, crate::surface::POPUP_SHADOW, content)
    }
}

/// Resolve title ink and weight. Example: a strong error heading uses the configured red.
fn feedback_title_format(ui: &Ui, style: FeedbackStyle) -> egui::text::TextFormat {
    let mut format = crate::display::typography_format(
        ui,
        if style.strong_title {
            crate::TextKind::Strong
        } else {
            crate::TextKind::Body
        },
    );
    if let Some(color) = style.title_color {
        format.color = color;
    }
    format
}

/// Paint the 16-point loading glyph. A full rotation takes one second when motion is enabled.
fn paint_message_loading_icon(ui: &mut Ui, color: Color32, surface: Color32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
    if let Some(icon) = OfficialIcon::find("loading", IconStyle::Outlined) {
        let angle = if crate::ThemeMetrics::current(ui).motion {
            ui.ctx().request_repaint();
            ui.input(|input| input.time.fract() as f32 * std::f32::consts::TAU)
        } else {
            0.0
        };
        icon.paint_rotated(
            ui,
            rect,
            IconColors {
                primary: color,
                secondary: surface,
            },
            angle,
        );
    }
}
