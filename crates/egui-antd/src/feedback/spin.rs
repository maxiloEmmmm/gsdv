use std::time::Duration;

use egui::{
    Align, Align2, Color32, Context, Id, Layout, Rect, Response, Sense, Stroke, Ui, UiBuilder,
    Vec2, vec2,
};

use crate::{ComponentTokens, IconColors, OfficialIcon, Size, Theme, ThemeMetrics};

/// Progress displayed by the loading indicator.
#[derive(Clone, Copy, Debug, Default)]
pub enum SpinProgress {
    /// Draw the four rotating loading dots.
    #[default]
    Dots,
    /// Draw a ring that advances gradually while loading.
    Auto,
    /// Draw a ring filled to the specified fraction from zero to one.
    Fraction(f32),
}

/// Overrides for Ant Design's small, middle, and large Spin holders.
#[derive(Clone, Copy, Debug, Default)]
pub struct SpinTokens {
    /// Middle indicator size in points.
    pub dot_size: Option<f32>,
    /// Small indicator size in points.
    pub dot_size_sm: Option<f32>,
    /// Large indicator size in points.
    pub dot_size_lg: Option<f32>,
}

impl SpinTokens {
    /// Merge fieldwise. Example: a scoped middle size can inherit the parent's small size.
    pub(crate) fn merged(self, parent: Self) -> Self {
        Self {
            dot_size: self.dot_size.or(parent.dot_size),
            dot_size_sm: self.dot_size_sm.or(parent.dot_size_sm),
            dot_size_lg: self.dot_size_lg.or(parent.dot_size_lg),
        }
    }
}

/// Loading indicator configuration.
#[derive(Clone, Copy)]
pub struct SpinOptions<'a> {
    /// Whether loading is in progress.
    pub spinning: bool,
    /// Keep the indicator hidden until loading lasts this long.
    pub delay: Duration,
    /// Size of the indicator.
    pub size: Size,
    /// Text under the indicator.
    pub description: &'a str,
    /// Custom Ant icon replacing the four dots.
    pub indicator: Option<OfficialIcon>,
    /// Rotate the custom icon while theme motion is enabled.
    pub indicator_spin: bool,
    /// Custom indicator color for inline and nested loading.
    pub color: Option<Color32>,
    /// Space around the spinner and its caption.
    pub padding: f32,
    /// Indicator appearance and completion.
    pub progress: SpinProgress,
    /// Local overrides for the indicator holder.
    pub tokens: SpinTokens,
}

impl Default for SpinOptions<'_> {
    /// Use a medium, immediate loading indicator.
    fn default() -> Self {
        Self {
            spinning: true,
            delay: Duration::ZERO,
            size: Size::Middle,
            description: "",
            indicator: None,
            indicator_spin: false,
            color: None,
            padding: 0.0,
            progress: SpinProgress::Dots,
            tokens: SpinTokens::default(),
        }
    }
}

/// Show loading dots with a description. Example: `spin(ui, "Loading files")`.
pub fn spin(ui: &mut Ui, label: &str) -> Response {
    let id = ui.next_auto_id();
    spin_with(
        ui,
        id,
        SpinOptions {
            description: label,
            ..Default::default()
        },
    )
    .unwrap_or_else(|| ui.allocate_response(Vec2::ZERO, Sense::hover()))
}

/// Show a controlled inline loading indicator after its delay.
/// Example: spinning false removes the indicator and its description.
pub fn spin_with(ui: &mut Ui, id: Id, options: SpinOptions<'_>) -> Option<Response> {
    let elapsed = elapsed(ui.ctx(), id, options)?;
    let color = options
        .color
        .unwrap_or_else(|| Theme::current(ui).primary.normal);
    Some(
        ui.push_id(id, |ui| indicator(ui, options, elapsed, color))
            .inner,
    )
}

/// Show a loading mask that covers the viewport. Example: spinning false releases input.
pub fn spin_fullscreen(ctx: &Context, id: Id, options: SpinOptions<'_>) -> Option<Response> {
    let elapsed = elapsed(ctx, id, options)?;
    let mask = egui::Modal::default_area(id)
        .fade_in(false)
        .anchor(egui::Align2::LEFT_TOP, Vec2::ZERO);
    let viewport = ctx.content_rect();
    crate::stacking::register(ctx, mask.layer(), None, crate::stacking::PopupType::Spin);
    ctx.memory_mut(|memory| memory.set_modal_layer(mask.layer()));
    let background = Color32::from_black_alpha(115);
    let color = Color32::WHITE;
    Some(
        mask.show(ctx, |ui| {
            ui.set_min_size(viewport.size());
            ui.painter().rect_filled(viewport, 0, background);
            indicator_centered(ui, viewport, options, elapsed, color, id);
        })
        .response,
    )
}

/// Dim and disable nested content while showing a centered indicator.
/// Example: a button inside the loading region stays present without accepting clicks.
pub fn spin_nested<R>(
    ui: &mut Ui,
    id: Id,
    options: SpinOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> egui::InnerResponse<R> {
    let elapsed = elapsed(ui.ctx(), id, options);
    let body = ui
        .push_id(id, |ui| {
            ui.scope(|ui| {
                if elapsed.is_some() {
                    ui.disable();
                }
                content(ui)
            })
        })
        .inner;
    if let Some(elapsed) = elapsed {
        let theme = Theme::current(ui);
        let bounds = body.response.rect;
        ui.painter()
            .rect_filled(bounds, 0, theme.surface.gamma_multiply(0.4));
        indicator_centered(
            ui,
            bounds,
            options,
            elapsed,
            options.color.unwrap_or(theme.primary.normal),
            id,
        );
    }
    body
}

/// Place the full caption and spinner as one item centered over a region.
fn indicator_centered(
    ui: &mut Ui,
    bounds: Rect,
    options: SpinOptions<'_>,
    elapsed: f64,
    color: Color32,
    id: Id,
) {
    let side = indicator_side(ui, options);
    let text = description(ui, options.description, color);
    let size =
        indicator_size(side, text.as_ref()) + Vec2::splat(spin_padding(options.padding) * 2.0);
    let rect = Align2::CENTER_CENTER.align_size_within_rect(size, bounds);
    let mut child = ui.new_child(
        UiBuilder::new()
            .id_salt(id.with("indicator"))
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    indicator(&mut child, options, elapsed, color);
}

/// Resolve the loading timer. Example: a 200 ms request stays hidden through its first 199 ms.
fn elapsed(ctx: &Context, id: Id, options: SpinOptions<'_>) -> Option<f64> {
    let id = id.with("spin timer");
    if !options.spinning {
        ctx.data_mut(|data| data.remove::<(u64, f64)>(id));
        return None;
    }
    let time = ctx.input(|input| input.time);
    let frame = ctx.cumulative_frame_nr();
    let start = ctx.data_mut(|data| {
        let state = data.get_temp_mut_or(id, (frame, time));
        if frame.saturating_sub(state.0) > 1 {
            state.1 = time;
        }
        state.0 = frame;
        state.1
    });
    let since_visible = time - start - options.delay.as_secs_f64();
    if since_visible < 0.0 {
        ctx.request_repaint_after(Duration::from_secs_f64(-since_visible));
        None
    } else {
        Some(since_visible)
    }
}

/// Lay out the spinner and its caption. Example: a large spinner has a 32-point holder.
fn indicator(ui: &mut Ui, options: SpinOptions<'_>, elapsed: f64, color: Color32) -> Response {
    let metrics = ThemeMetrics::current(ui);
    let motion = metrics.motion;
    let side = indicator_side(ui, options);
    let text = description(ui, options.description, color);
    let padding = spin_padding(options.padding);
    let (rect, response) = ui.allocate_exact_size(
        indicator_size(side, text.as_ref()) + Vec2::splat(padding * 2.0),
        Sense::hover(),
    );
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, options.description)
    });
    let rect = rect.shrink(padding);
    let bounds =
        Rect::from_center_size(rect.center_top() + vec2(0.0, side / 2.0), Vec2::splat(side));
    if let Some(text) = text {
        let top_left = rect.center_top() + vec2(-text.size().x / 2.0, side + 12.0);
        ui.painter().galley(top_left, text, color);
    }
    if side == 0.0 || !ui.is_rect_visible(rect) {
        return response;
    }
    let time = if motion { elapsed } else { 0.0 };
    match (options.indicator, options.progress) {
        (Some(icon), _) => {
            let angle = if motion && options.indicator_spin {
                ui.ctx().request_repaint();
                (time as f32).fract() * std::f32::consts::TAU
            } else {
                0.0
            };
            icon.paint_rotated(
                ui,
                bounds,
                IconColors {
                    primary: color,
                    secondary: color,
                },
                angle,
            );
        }
        (None, SpinProgress::Fraction(fraction)) if fraction > 0.0 => {
            paint_ring(ui, bounds, color, fraction.min(1.0))
        }
        (None, SpinProgress::Auto) => {
            let fraction = 0.9 - 0.7 * (-(time as f32) / 3.0).exp();
            paint_ring(ui, bounds, color, fraction);
            if motion {
                ui.ctx().request_repaint();
            }
        }
        _ => paint_dots(ui, bounds, color, time, motion),
    }
    response
}

/// Sanitize a presentational inset. Example: negative padding becomes zero.
fn spin_padding(padding: f32) -> f32 {
    if padding.is_finite() {
        padding.max(0.0)
    } else {
        0.0
    }
}

/// Resolve the Ant holder size. Example: medium has a 20-point indicator.
fn indicator_side(ui: &Ui, options: SpinOptions<'_>) -> f32 {
    let metrics = ThemeMetrics::current(ui);
    let tokens = options
        .tokens
        .merged(ComponentTokens::current(ui).spin.unwrap_or_default());
    let (override_size, default_size) = match options.size {
        Size::Small => (tokens.dot_size_sm, metrics.height(Size::Large) * 0.35),
        Size::Middle => (tokens.dot_size, metrics.height(Size::Large) / 2.0),
        Size::Large => (tokens.dot_size_lg, metrics.height(Size::Middle)),
    };
    override_size
        .filter(|size| size.is_finite() && *size >= 0.0)
        .unwrap_or(default_size)
}

/// Prepare the optional caption with Ant body typography.
fn description(ui: &Ui, description: &str, color: Color32) -> Option<std::sync::Arc<egui::Galley>> {
    (!description.is_empty()).then(|| {
        let font = ThemeMetrics::current(ui).font(Size::Middle);
        ui.painter()
            .layout_no_wrap(description.to_owned(), font, color)
    })
}

/// Measure the indicator and its vertical caption. Example: an empty caption leaves a square.
fn indicator_size(side: f32, text: Option<&std::sync::Arc<egui::Galley>>) -> Vec2 {
    text.map_or(Vec2::splat(side), |text| {
        vec2(text.size().x.max(side), side + 12.0 + text.size().y)
    })
}

/// Draw the rotating four dots using Ant's relative dot diameter and timing.
fn paint_dots(ui: &Ui, bounds: Rect, color: Color32, time: f64, motion: bool) {
    let dot = ((bounds.width() - 2.0) / 2.0).max(0.0);
    // Rotate the centers of the four corner-aligned dots around the holder center.
    let orbit = (bounds.width() - dot) / std::f32::consts::SQRT_2;
    let rotation = (time / 1.2).fract() as f32 * std::f32::consts::TAU;
    for index in 0..4 {
        let angle =
            rotation - std::f32::consts::FRAC_PI_2 + index as f32 * std::f32::consts::FRAC_PI_2;
        let active = (time - 0.4 * f64::from(index)).max(0.0).rem_euclid(2.0) as f32;
        let alpha = 0.3 + 0.7 * (1.0 - (active - 1.0).abs());
        let center = bounds.center() + Vec2::angled(angle) * orbit;
        ui.painter()
            .circle_filled(center, dot * 0.375, color.gamma_multiply(alpha));
    }
    if motion {
        ui.ctx().request_repaint();
    }
}

/// Draw a progress ring beginning at twelve o'clock.
fn paint_ring(ui: &Ui, bounds: Rect, color: Color32, fraction: f32) {
    let width = bounds.width();
    let radius = width * 0.4;
    let stroke = width * 0.2;
    let rail = if Theme::current(ui).is_dark() {
        Color32::from_white_alpha(31)
    } else {
        Color32::from_black_alpha(15)
    };
    let painter = ui.painter();
    // egui strokes closed circles outwards, whereas SVG centers the stroke on its radius.
    let inner_radius = radius - stroke / 2.0;
    painter.circle_stroke(bounds.center(), inner_radius, Stroke::new(stroke, rail));
    if fraction >= 1.0 {
        painter.circle_stroke(bounds.center(), inner_radius, Stroke::new(stroke, color));
    } else {
        let points: Vec<_> = (0..=48)
            .map(|index| {
                let angle = -std::f32::consts::FRAC_PI_2
                    + index as f32 / 48.0 * std::f32::consts::TAU * fraction;
                bounds.center() + Vec2::angled(angle) * radius
            })
            .collect();
        painter.circle_filled(points[0], stroke / 2.0, color);
        painter.circle_filled(points[48], stroke / 2.0, color);
        painter.add(egui::Shape::line(points, Stroke::new(stroke, color)));
    }
}
