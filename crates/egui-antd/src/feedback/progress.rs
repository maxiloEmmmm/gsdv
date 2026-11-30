use crate::{ComponentTokens, IconColors, IconStyle, OfficialIcon, Theme, ThemeMetrics};
use egui::{Align2, Color32, Rect, Response, Stroke, Ui, Vec2, vec2};

/// Geometry used to display completion.
#[derive(Clone, Copy, Debug, Default)]
pub enum ProgressStyle {
    /// Horizontal track, optionally separated into steps.
    #[default]
    Line,
    /// Full ring.
    Circle,
    /// Ring with space around the lower edge.
    Dashboard,
}

/// Semantic state used by a progress indicator.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum ProgressStatus {
    /// Standard primary color, switching to success at completion.
    #[default]
    Normal,
    /// Animated band across the visible portion of a line.
    Active,
    /// Successful end state.
    Success,
    /// Failed or interrupted state.
    Exception,
}

/// Customize track geometry, step count, color, and label.
#[derive(Clone, Copy, Debug)]
pub struct ProgressOptions {
    /// Shape of the track.
    pub style: ProgressStyle,
    /// Semantic status for color and motion.
    pub status: ProgressStatus,
    /// Width of a line or diameter of a ring, in points.
    pub width: f32,
    /// Width of the painted track along its shortest axis.
    pub stroke_width: f32,
    /// Optional number of discrete cells on a line or ring.
    pub steps: Option<usize>,
    /// Draw the numeric percentage.
    pub show_info: bool,
    /// Optional override for the completion color.
    pub stroke_color: Option<Color32>,
    /// Optional override for the incomplete track.
    pub trail_color: Option<Color32>,
}

impl Default for ProgressOptions {
    /// Start with the standard 340-point line progress.
    fn default() -> Self {
        Self {
            style: ProgressStyle::Line,
            status: ProgressStatus::Normal,
            width: 340.0,
            stroke_width: 8.0,
            steps: None,
            show_info: true,
            stroke_color: None,
            trail_color: None,
        }
    }
}

/// Position of a visible line percentage.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressInfoPosition {
    /// Before the track.
    OuterStart,
    /// Beneath the track.
    OuterCenter,
    /// After the track.
    #[default]
    OuterEnd,
    /// Inside the start of the filled track.
    InnerStart,
    /// At the center of the filled track.
    InnerCenter,
    /// Inside the end of the filled track.
    InnerEnd,
}

impl ProgressInfoPosition {
    /// Identify labels painted inside the painted completion. Example: InnerCenter is interior.
    fn is_inner(self) -> bool {
        matches!(self, Self::InnerStart | Self::InnerCenter | Self::InnerEnd)
    }
}

/// Location of an open ring's missing section.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressGap {
    /// At twelve o'clock.
    Top,
    /// At three o'clock.
    Right,
    /// At six o'clock.
    #[default]
    Bottom,
    /// At nine o'clock.
    Left,
}

/// Already successful portion of a completion value.
#[derive(Clone, Copy, Debug)]
pub struct ProgressSuccess {
    /// Share of the total track. Example: 0.3 is thirty points of completion.
    pub fraction: f32,
    /// Override the normal success color.
    pub color: Option<Color32>,
}

/// A color stop along the filled line or ring.
#[derive(Clone, Copy, Debug)]
pub struct ProgressStop {
    /// Position from zero to one.
    pub offset: f32,
    /// Color at this offset.
    pub color: Color32,
}

/// Shape of the visible ends of a continuous Progress track.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ProgressLineCap {
    /// Semicircular ends, the default in Ant Design.
    #[default]
    Round,
    /// Flat ends that stop at the start and end of the path.
    Butt,
    /// Flat ends that extend by half the stroke width on circular tracks.
    Square,
}

/// Component tokens for Ant Design's line and ring progress indicators.
#[derive(Clone, Copy, Debug, Default)]
pub struct ProgressTokens {
    /// Fill used for normal and active completion.
    pub default_color: Option<Color32>,
    /// Fill for the uncompleted rail in each progress style.
    pub remaining_color: Option<Color32>,
    /// Color of a normal ring's centered percentage.
    pub circle_text_color: Option<Color32>,
    /// Corner radius of a linear progress bar in points for round caps.
    pub line_border_radius: Option<f32>,
    /// Centered ring label font size in points.
    pub circle_text_font_size: Option<f32>,
    /// Centered ring status icon size in points.
    pub circle_icon_font_size: Option<f32>,
}

impl ProgressTokens {
    /// Merge fieldwise. Example: a local rail color inherits the provider's ring label font size.
    pub(crate) fn merged(self, parent: Self) -> Self {
        Self {
            default_color: self.default_color.or(parent.default_color),
            remaining_color: self.remaining_color.or(parent.remaining_color),
            circle_text_color: self.circle_text_color.or(parent.circle_text_color),
            line_border_radius: self.line_border_radius.or(parent.line_border_radius),
            circle_text_font_size: self.circle_text_font_size.or(parent.circle_text_font_size),
            circle_icon_font_size: self.circle_icon_font_size.or(parent.circle_icon_font_size),
        }
    }
}

/// Settings for segmented completion, dashboard gaps and labels.
#[derive(Clone, Copy, Debug)]
pub struct ProgressPresentation<'a> {
    /// Position of the label for line progress.
    pub info: ProgressInfoPosition,
    /// Optional formatter. Receives the completion and success fractions in the zero-to-one range.
    pub format: Option<fn(f32, f32) -> String>,
    /// Optional success subdivision.
    pub success: Option<ProgressSuccess>,
    /// Colors for individual completed steps.
    pub step_colors: &'a [Color32],
    /// Gradient colors for the continuous portion of the track.
    pub gradient: &'a [ProgressStop],
    /// Gap between steps in points.
    pub step_gap: f32,
    /// Angular size of an open ring. Dashboards default to 75 degrees.
    pub gap_degrees: Option<f32>,
    /// Where the angular gap sits.
    pub gap: ProgressGap,
    /// Use rounded ends for continuous tracks.
    pub round: bool,
    /// Explicit end shape, overriding `round` when supplied.
    pub line_cap: Option<ProgressLineCap>,
    /// Component token overrides for this progress indicator.
    pub tokens: ProgressTokens,
}

impl Default for ProgressPresentation<'_> {
    /// Use an end label, bottom dashboard gap and round caps.
    fn default() -> Self {
        Self {
            info: ProgressInfoPosition::OuterEnd,
            format: None,
            success: None,
            step_colors: &[],
            gradient: &[],
            step_gap: 2.0,
            gap_degrees: None,
            gap: ProgressGap::Bottom,
            round: true,
            line_cap: None,
            tokens: ProgressTokens::default(),
        }
    }
}

impl ProgressPresentation<'_> {
    /// Resolve the configured end shape. Example: `round: false` selects Butt when `line_cap` is absent.
    fn resolved_line_cap(self) -> ProgressLineCap {
        self.line_cap.unwrap_or(if self.round {
            ProgressLineCap::Round
        } else {
            ProgressLineCap::Butt
        })
    }
}

/// Show task completion. Example: `progress(ui, 0.68)`.
pub fn progress(ui: &mut Ui, fraction: f32) -> Response {
    progress_with(ui, fraction, ProgressOptions::default())
}

/// Render and label a task completion fraction. Example: use `ProgressStyle::Circle` for a ring.
pub fn progress_with(ui: &mut Ui, fraction: f32, options: ProgressOptions) -> Response {
    progress_with_presentation(ui, fraction, options, ProgressPresentation::default())
}

/// Render Progress with status segments and configurable label placement.
/// Example: use InnerCenter to paint a percentage inside the track.
pub fn progress_with_presentation(
    ui: &mut Ui,
    fraction: f32,
    options: ProgressOptions,
    presentation: ProgressPresentation<'_>,
) -> Response {
    let value = fraction.clamp(0.0, 1.0);
    let value = if value.is_nan() { 0.0 } else { value };
    let mut gradient: Vec<_> = presentation
        .gradient
        .iter()
        .copied()
        .filter_map(|mut stop| {
            stop.offset.is_finite().then(|| {
                stop.offset = stop.offset.clamp(0.0, 1.0);
                stop
            })
        })
        .collect();
    gradient.sort_by(|first, second| first.offset.total_cmp(&second.offset));
    let theme = Theme::current(ui);
    let tokens = presentation
        .tokens
        .merged(ComponentTokens::current(ui).progress.unwrap_or_default());
    let success = presentation
        .success
        .map_or(0.0, |success| success.fraction.clamp(0.0, value))
        .max(0.0);
    let success_color = presentation
        .success
        .and_then(|success| success.color)
        .unwrap_or_else(|| theme.success.normal);
    let status_color = match options.status {
        ProgressStatus::Exception => Some(theme.error.normal),
        ProgressStatus::Success => Some(theme.success.normal),
        ProgressStatus::Normal if value == 1.0 => Some(theme.success.normal),
        _ => None,
    };
    let foreground = options
        .stroke_color
        .or(status_color)
        .or(tokens.default_color)
        .unwrap_or(theme.info.normal);
    let trail = options
        .trail_color
        .or(tokens.remaining_color)
        .unwrap_or_else(|| {
            if theme.is_dark() {
                Color32::from_white_alpha(31)
            } else {
                Color32::from_black_alpha(15)
            }
        });
    let width = options.width.max(0.0).min(ui.available_width().max(0.0));
    let stroke = options.stroke_width.max(0.0).min(width);
    let label = presentation.format.map_or_else(
        || format!("{}%", (value * 100.0).round() as u32),
        |format| format(value, success),
    );
    let line = matches!(options.style, ProgressStyle::Line);
    let info = options.show_info && (line || width > 20.0);
    let (rect, response) = ui.allocate_exact_size(
        vec2(
            width,
            if line {
                if info && presentation.info == ProgressInfoPosition::OuterCenter {
                    stroke + 26.0
                } else if info && !presentation.info.is_inner() {
                    stroke.max(22.0)
                } else {
                    stroke
                }
            } else {
                width
            },
        ),
        egui::Sense::hover(),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &label));
    let marker = if presentation.format.is_some() || (line && presentation.info.is_inner()) {
        None
    } else {
        match options.status {
            ProgressStatus::Exception => Some("close"),
            ProgressStatus::Success => Some("check"),
            ProgressStatus::Normal if value == 1.0 => Some("check"),
            _ => None,
        }
    };
    let paint = ProgressPaint {
        foreground,
        trail,
        success_color,
        value,
        success,
        stroke,
        label: &label,
        marker,
        info,
        gradient: &gradient,
        tokens,
        indicator_color: status_color,
    };
    match options.style {
        ProgressStyle::Line => draw_progress_line(ui, rect, &paint, options, presentation),
        ProgressStyle::Circle | ProgressStyle::Dashboard => {
            draw_progress_ring(ui, rect, &paint, options, presentation)
        }
    }
    if options.show_info && !line && !info {
        crate::tooltip(response, &label)
    } else {
        response
    }
}

/// Resolved colors, dimensions and label for a progress drawing.
struct ProgressPaint<'a> {
    /// Color of the unfinished completion portion.
    foreground: Color32,
    /// Remaining background track.
    trail: Color32,
    /// Color of the successful completion portion.
    success_color: Color32,
    /// Total completion.
    value: f32,
    /// Successful completion within the total.
    success: f32,
    /// Stroke width in points.
    stroke: f32,
    /// Formatted percentage or caller-provided text.
    label: &'a str,
    /// Optional success or failure icon.
    marker: Option<&'a str>,
    /// Paint the label or icon.
    info: bool,
    /// Ordered and bounded gradient stops for a continuous track.
    gradient: &'a [ProgressStop],
    /// Effective component tokens after the instance and provider have been merged.
    tokens: ProgressTokens,
    /// Color used by the indicator for terminal states.
    indicator_color: Option<Color32>,
}

impl ProgressPaint<'_> {
    /// Interpolate between neighboring stops. Example: a two-stop gradient has an equal mix at one half.
    fn gradient_at(&self, position: f32) -> Color32 {
        let index = self
            .gradient
            .partition_point(|stop| stop.offset <= position);
        match (index, self.gradient.len()) {
            (_, 0) => self.foreground,
            (0, _) => self.gradient[0].color,
            (index, len) if index == len => self.gradient[len - 1].color,
            (index, _) => {
                let start = self.gradient[index - 1];
                let end = self.gradient[index];
                start.color.lerp_to_gamma(
                    end.color,
                    (position - start.offset) / (end.offset - start.offset),
                )
            }
        }
    }

    /// Pick the status color for a segment, using the caller's per-step color where specified.
    fn step_color(
        &self,
        index: usize,
        count: usize,
        presentation: ProgressPresentation<'_>,
    ) -> Color32 {
        if index < (self.success * count as f32).round() as usize {
            self.success_color
        } else if index < (self.value * count as f32).round() as usize {
            presentation
                .step_colors
                .get(index)
                .copied()
                .unwrap_or(self.foreground)
        } else {
            self.trail
        }
    }
}

/// Paint a linear track with an optional segmented or animated completion region.
fn draw_progress_line(
    ui: &Ui,
    rect: egui::Rect,
    paint: &ProgressPaint<'_>,
    options: ProgressOptions,
    presentation: ProgressPresentation<'_>,
) {
    use ProgressInfoPosition::*;
    let painter = ui.painter();
    let font = crate::ThemeMetrics::current(ui).font(crate::Size::Middle);
    let label_width = paint.marker.map_or_else(
        || {
            painter
                .layout_no_wrap(paint.label.to_owned(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x
        },
        |_| 14.0,
    );
    let position = presentation.info;
    let (bar_width, bar_left, bar_y) = if !paint.info || position.is_inner() {
        (rect.width(), rect.left(), rect.center().y)
    } else if position == OuterCenter {
        (rect.width(), rect.left(), rect.top() + paint.stroke / 2.0)
    } else {
        let side = label_width + 8.0;
        let left = rect.left() + if position == OuterStart { side } else { 0.0 };
        ((rect.width() - side).max(0.0), left, rect.center().y)
    };
    let bar = egui::Rect::from_min_size(
        egui::pos2(bar_left, bar_y - paint.stroke / 2.0),
        vec2(bar_width, paint.stroke),
    );
    let complete_width = if paint.info && position.is_inner() {
        (bar.width() * paint.value)
            .max(label_width + 8.0)
            .min(bar.width())
    } else {
        bar.width() * paint.value
    };
    if let Some(count) = options.steps.filter(|count| *count > 0) {
        let count = count.min(500);
        let extent = bar.width() / count as f32;
        let gap = presentation.step_gap.max(0.0).min(extent);
        for index in 0..count {
            let cell = egui::Rect::from_min_size(
                bar.min + vec2(index as f32 * extent, 0.0),
                vec2(extent - gap, paint.stroke),
            );
            painter.rect_filled(cell, 0.0, paint.step_color(index, count, presentation));
        }
    } else {
        let radius = if presentation.resolved_line_cap() == ProgressLineCap::Round {
            paint
                .tokens
                .line_border_radius
                .filter(|radius| radius.is_finite() && *radius >= 0.0)
                .unwrap_or(100.0)
                .min(paint.stroke / 2.0)
        } else {
            0.0
        };
        painter.rect_filled(bar, radius, paint.trail);
        let complete = egui::Rect::from_min_size(bar.min, vec2(complete_width, paint.stroke));
        if complete.is_positive() {
            if paint.gradient.is_empty() {
                painter.rect_filled(complete, radius, paint.foreground);
            } else {
                draw_line_gradient(painter, complete, radius, paint);
            }
            if options.status == ProgressStatus::Active
                && paint.value > 0.0
                && crate::ThemeMetrics::current(ui).motion
                && ui.is_rect_visible(bar)
            {
                let elapsed = ui.input(|input| input.time).rem_euclid(1.5) as f32 / 1.5;
                let shine = egui::Rect::from_min_size(
                    complete.min,
                    vec2(complete.width() * elapsed, paint.stroke),
                );
                painter.rect_filled(
                    shine,
                    radius,
                    Color32::from_white_alpha((90.0 * (1.0 - elapsed)) as u8),
                );
                ui.ctx().request_repaint();
            }
        }
        if paint.success > 0.0 {
            let success =
                Rect::from_min_size(bar.min, vec2(bar.width() * paint.success, paint.stroke));
            painter.rect_filled(success, radius, paint.success_color);
        }
    }
    if !paint.info {
        return;
    }
    let (point, align) = match position {
        OuterStart => (rect.left_center(), Align2::LEFT_CENTER),
        OuterCenter => (rect.center_bottom(), Align2::CENTER_BOTTOM),
        OuterEnd => (rect.right_center(), Align2::RIGHT_CENTER),
        InnerStart => (bar.left_center() + vec2(4.0, 0.0), Align2::LEFT_CENTER),
        InnerCenter => (
            bar.left_center() + vec2(complete_width / 2.0, 0.0),
            Align2::CENTER_CENTER,
        ),
        InnerEnd => (
            bar.left_center() + vec2((complete_width - 4.0).max(0.0), 0.0),
            Align2::RIGHT_CENTER,
        ),
    };
    if let Some(marker) = paint.marker {
        let center = point
            + vec2(
                (0.5 - align.x().to_factor()) * label_width,
                if position == OuterCenter { -7.0 } else { 0.0 },
            );
        progress_marker(
            ui,
            marker,
            center,
            14.0,
            paint
                .indicator_color
                .unwrap_or_else(|| Theme::current(ui).text),
            true,
        );
    } else {
        let theme = Theme::current(ui);
        let color = if position.is_inner() {
            let luminance = paint.gradient_at(0.0).intensity();
            if luminance > 0.45 {
                Color32::from_black_alpha(115)
            } else {
                Color32::WHITE
            }
        } else {
            paint.indicator_color.unwrap_or(theme.text)
        };
        let bounds = if position.is_inner() { bar } else { rect };
        painter
            .with_clip_rect(bounds)
            .text(point, align, paint.label, font, color);
    }
}

/// Fill the rounded line with a horizontal gradient. Example: the last pixel uses the final stop.
fn draw_line_gradient(painter: &egui::Painter, rect: Rect, radius: f32, paint: &ProgressPaint<'_>) {
    let radius = radius.min(rect.size().min_elem() / 2.0);
    let samples = (rect.width().ceil() as usize).clamp(12, 384);
    let mut mesh = egui::Mesh::default();
    for sample in 0..=samples {
        let part = sample as f32 / samples as f32;
        let local_x = part * rect.width();
        let edge = (radius - local_x.min(rect.width() - local_x)).max(0.0);
        let inset = radius - (radius * radius - edge * edge).max(0.0).sqrt();
        let x = rect.left() + local_x;
        let color = paint.gradient_at(part);
        append_gradient_pair(
            &mut mesh,
            egui::pos2(x, rect.top() + inset),
            egui::pos2(x, rect.bottom() - inset),
            color,
        );
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Append adjacent sample vertices and connect them to the preceding pair.
fn append_gradient_pair(
    mesh: &mut egui::Mesh,
    first: egui::Pos2,
    second: egui::Pos2,
    color: Color32,
) {
    let index = mesh.vertices.len() as u32;
    mesh.colored_vertex(first, color);
    mesh.colored_vertex(second, color);
    if index > 0 {
        mesh.add_triangle(index - 2, index - 1, index);
        mesh.add_triangle(index, index - 1, index + 1);
    }
}

/// Paint a full or open circular track, keeping the label centered.
fn draw_progress_ring(
    ui: &Ui,
    rect: egui::Rect,
    paint: &ProgressPaint<'_>,
    options: ProgressOptions,
    presentation: ProgressPresentation<'_>,
) {
    use std::f32::consts::{FRAC_PI_2, PI, TAU};
    let radius = (rect.width() - paint.stroke) / 2.0;
    let default_gap = if matches!(options.style, ProgressStyle::Dashboard) {
        75.0
    } else {
        0.0
    };
    let gap = presentation
        .gap_degrees
        .filter(|gap| gap.is_finite())
        .unwrap_or(default_gap)
        .clamp(0.0, 360.0)
        .to_radians();
    let start = if gap == 0.0 {
        -FRAC_PI_2
    } else {
        (match presentation.gap {
            ProgressGap::Top => -FRAC_PI_2,
            ProgressGap::Right => 0.0,
            ProgressGap::Bottom => FRAC_PI_2,
            ProgressGap::Left => PI,
        }) + gap / 2.0
    };
    let sweep = TAU - gap;
    let painter = ui.painter().with_clip_rect(rect);
    let arc = |angle: f32, span: f32, color: Color32, cap: ProgressLineCap| {
        if span <= 0.0 {
            return;
        }
        let segments = ((radius * span / 2.0).ceil() as usize).clamp(1, 240);
        let mut points: Vec<_> = (0..=segments)
            .map(|index| {
                let angle = angle + span * index as f32 / segments as f32;
                rect.center() + vec2(angle.cos(), angle.sin()) * radius
            })
            .collect();
        if span >= TAU {
            points.pop();
            painter.add(egui::Shape::closed_line(
                points,
                Stroke::new(paint.stroke, color),
            ));
        } else {
            let half = paint.stroke * 0.5;
            match cap {
                ProgressLineCap::Round => {
                    painter.circle_filled(points[0], half, color);
                    painter.circle_filled(points[segments], half, color);
                }
                ProgressLineCap::Square => {
                    // Extend along each endpoint tangent, preserving the stroke's rectangular end.
                    let first = points[0] - Vec2::angled(angle + FRAC_PI_2) * half;
                    let last = points[segments] + Vec2::angled(angle + span + FRAC_PI_2) * half;
                    points.insert(0, first);
                    points.push(last);
                }
                ProgressLineCap::Butt => {}
            }
            painter.add(egui::Shape::line(points, Stroke::new(paint.stroke, color)));
        }
    };
    if radius > 0.0 && paint.stroke > 0.0 {
        if let Some(count) = options.steps.filter(|count| *count > 0) {
            let count = count.min(500);
            let extent = sweep / count as f32;
            let gap = (presentation.step_gap.max(0.0) / radius).min(extent);
            for index in 0..count {
                let color = paint.step_color(index, count, presentation);
                arc(
                    start + extent * index as f32,
                    extent - gap,
                    color,
                    ProgressLineCap::Butt,
                );
            }
        } else {
            // The configured arc starts at the cap center. Subtract the cap's
            // extension from incomplete spans so their end tracks the percentage.
            // Ant uses butt caps on the SVG mask, rail and success segment for a gradient ring.
            let cap = if paint.gradient.is_empty() {
                presentation.resolved_line_cap()
            } else {
                ProgressLineCap::Butt
            };
            let end = |portion: f32| {
                if cap == ProgressLineCap::Round && (0.0..1.0).contains(&portion) && portion > 0.0 {
                    (sweep * portion - paint.stroke / (2.0 * radius)).max(f32::EPSILON)
                } else {
                    sweep * portion
                }
            };
            arc(start, sweep, paint.trail, cap);
            if paint.gradient.is_empty() {
                arc(start, end(paint.value), paint.foreground, cap);
            } else if paint.value > 0.0 {
                draw_ring_gradient(&painter, rect, start, sweep, paint);
            }
            arc(start, end(paint.success), paint.success_color, cap);
        }
    }
    if paint.info {
        let text_size = paint
            .tokens
            .circle_text_font_size
            .filter(|size| size.is_finite() && *size >= 0.0)
            .unwrap_or_else(|| rect.width() * 0.15 + 6.0);
        let mut font = ThemeMetrics::current(ui).font(crate::Size::Middle);
        if let Some(marker) = paint.marker {
            // Ant derives the icon's em ratio from the global small font, then applies it to the ring label size.
            let base = font.size;
            let small = ((base * (-0.2_f32).exp()).ceil() / 2.0).floor() * 2.0;
            let size = paint
                .tokens
                .circle_icon_font_size
                .filter(|size| size.is_finite() && *size >= 0.0)
                .unwrap_or(text_size * base / small.max(1.0));
            let color = paint
                .indicator_color
                .unwrap_or_else(|| Theme::current(ui).text);
            if size > 0.0 {
                progress_marker(ui, marker, rect.center(), size, color, false);
            }
        } else {
            let color = paint
                .indicator_color
                .or(paint.tokens.circle_text_color)
                .unwrap_or_else(|| Theme::current(ui).text);
            if text_size > 0.0 {
                font.size = text_size;
                painter.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    paint.label,
                    font,
                    color,
                );
            }
        }
    }
}

/// Fill the completed angular portion. Example: a half-complete ring reaches the midpoint color.
fn draw_ring_gradient(
    painter: &egui::Painter,
    rect: Rect,
    start: f32,
    sweep: f32,
    paint: &ProgressPaint<'_>,
) {
    let outer = rect.width() / 2.0;
    let inner = (outer - paint.stroke).max(0.0);
    let samples = ((outer * sweep * paint.value).ceil() as usize).clamp(12, 384);
    let mut mesh = egui::Mesh::default();
    for sample in 0..=samples {
        let part = paint.value * sample as f32 / samples as f32;
        let direction = Vec2::angled(start + sweep * part);
        let center = rect.center();
        append_gradient_pair(
            &mut mesh,
            center + direction * inner,
            center + direction * outer,
            paint.gradient_at(part),
        );
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// Paint the official success or exception glyph of a progress indicator.
fn progress_marker(
    ui: &Ui,
    marker: &str,
    center: egui::Pos2,
    size: f32,
    color: Color32,
    line: bool,
) {
    let (marker, style) = match (marker, line) {
        ("check", true) => ("check-circle", IconStyle::Filled),
        ("close", true) => ("close-circle", IconStyle::Filled),
        _ => (marker, IconStyle::Outlined),
    };
    if let Some(icon) = OfficialIcon::find(marker, style) {
        icon.paint(
            ui,
            egui::Rect::from_center_size(center, Vec2::splat(size)),
            IconColors {
                primary: color,
                secondary: color,
            },
        );
    }
}
