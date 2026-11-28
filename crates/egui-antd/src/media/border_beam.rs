use std::{f32::consts::FRAC_PI_2, time::Duration};

use egui::{Color32, CornerRadius, Id, InnerResponse, Pos2, Rect, Response, Ui, Vec2, vec2};

use crate::{Theme, ThemeMetrics};

/// One color position along the visible part of a beam.
#[derive(Clone, Copy, Debug)]
pub struct BorderBeamStop {
    /// Percent measured from the bright head toward the fading tail.
    pub percent: f32,
    /// Color at this position.
    pub color: Color32,
}

/// Solid color or an ordered set of gradient stops for BorderBeam.
#[derive(Clone, Copy, Debug)]
pub enum BorderBeamColor<'a> {
    /// One color across the body of the beam.
    Solid(Color32),
    /// Stop positions from zero to one hundred.
    Gradient(&'a [BorderBeamStop]),
}

/// Optional appearance overrides for one beam.
#[derive(Clone, Copy, Debug, Default)]
pub struct BorderBeamItem<'a> {
    /// Solid or gradient color.
    pub color: Option<BorderBeamColor<'a>>,
    /// Width of the painted border in points.
    pub line_width: Option<f32>,
    /// Distance outside the decorated rectangle, in points.
    pub outset: Option<f32>,
    /// Length of the beam in points.
    pub size: Option<f32>,
}

/// Geometry and motion settings for the beams around a surface.
#[derive(Clone, Copy, Debug)]
pub struct BorderBeamOptions<'a> {
    /// Default appearance for each beam.
    pub beam: BorderBeamItem<'a>,
    /// Beam count when there are no explicit items.
    pub count: usize,
    /// Per-beam appearance. The slice length determines the count.
    pub items: Option<&'a [BorderBeamItem<'a>]>,
    /// Time needed to finish one traversal.
    pub duration: Duration,
    /// Run the animation or hold the current position.
    pub animated: bool,
    /// Fade the beam in and run it only while the pointer is over the surface.
    pub show_on_hover: bool,
    /// Corner radius of the decorated rectangle.
    pub radius: f32,
    /// Individual corner radii. When set, these take precedence over the uniform radius.
    pub corners: Option<CornerRadius>,
}

impl Default for BorderBeamOptions<'_> {
    /// Use one moving beam with a six-second traversal.
    fn default() -> Self {
        Self {
            beam: BorderBeamItem::default(),
            count: 1,
            items: None,
            duration: Duration::from_secs(6),
            animated: true,
            show_on_hover: false,
            radius: 8.0,
            corners: None,
        }
    }
}

/// Draw a bordered surface decorated by a beam. Example: false holds its current phase.
pub fn border_beam<R>(
    ui: &mut Ui,
    animated: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let id = ui.next_auto_id();
    border_beam_with(
        ui,
        id,
        BorderBeamOptions {
            animated,
            ..Default::default()
        },
        content,
    )
}

/// Paint evenly spaced beams along a surface and preserve its content response.
/// Example: two items give two beams with independently overridable colors.
pub fn border_beam_with<R>(
    ui: &mut Ui,
    id: Id,
    options: BorderBeamOptions<'_>,
    content: impl FnOnce(&mut Ui) -> R,
) -> InnerResponse<R> {
    let theme = Theme::current(ui);
    let corners = options.corners.unwrap_or_else(|| options.radius.into());
    let response = crate::surface::themed_surface_frame(&theme)
        .corner_radius(corners)
        .show(ui, content);
    border_beam_on(ui, id, &response.response, options);
    response
}

/// Decorate the bounds of an existing Card or custom container.
/// Example: `border_beam_on(ui, id, &card.response, options)` adds a beam to the existing card.
pub fn border_beam_on(ui: &Ui, id: Id, target: &Response, options: BorderBeamOptions<'_>) {
    let theme = Theme::current(ui);
    let corners = options.corners.unwrap_or_else(|| options.radius.into());
    let rect = target.rect;
    let count = options.items.map_or(options.count.max(1), <[_]>::len);
    if !rect.is_positive()
        || !ui.is_rect_visible(rect)
        || count == 0
        || !ThemeMetrics::current(ui).motion
    {
        return;
    }
    let hovered = !options.show_on_hover || target.container_contains_pointer();
    let running = options.animated && hovered;
    let offset = beam_phase(ui, id, options.duration, running);
    let opacity = if options.show_on_hover {
        ui.ctx().animate_bool_with_time_and_easing(
            id.with("beam hover opacity"),
            hovered,
            0.2,
            hover_opacity,
        )
    } else {
        1.0
    };
    if opacity == 0.0 {
        return;
    }
    let default_stops = [
        BorderBeamStop {
            percent: 0.0,
            color: theme.primary.normal,
        },
        BorderBeamStop {
            percent: 100.0,
            color: theme.primary.hover,
        },
    ];
    for index in 0..count {
        let item = options
            .items
            .and_then(|items| items.get(index))
            .copied()
            .unwrap_or_default();
        let width = item
            .line_width
            .or(options.beam.line_width)
            .unwrap_or(1.0)
            .max(0.0);
        let outset = item
            .outset
            .or(options.beam.outset)
            .filter(|value| value.is_finite())
            .unwrap_or(1.0);
        let size = item.size.or(options.beam.size).unwrap_or(100.0).max(0.0);
        let color = item
            .color
            .or(options.beam.color)
            .unwrap_or(BorderBeamColor::Gradient(&default_stops));
        let margin = outset - width / 2.0;
        let centerline = rect.expand(margin);
        if width.is_finite() && width > 0.0 && centerline.is_positive() && centerline.is_finite() {
            let phase = (offset + index as f32 / count as f32).fract();
            let radii = [corners.nw, corners.ne, corners.se, corners.sw].map(|radius| {
                if radius == 0 {
                    0.0
                } else {
                    (f32::from(radius) + margin).max(0.0)
                }
            });
            let path = RoundedPerimeter::new(centerline, radii);
            paint_beam(
                ui,
                &path,
                phase,
                size.min(path.length),
                width,
                color,
                opacity,
            );
        }
    }
    if running {
        ui.ctx().request_repaint();
    }
}

/// Previous render clock and normalized position of one animated surface.
#[derive(Clone, Copy)]
struct BeamPhase {
    /// Last clock sampled for this surface.
    time: f64,
    /// Portion of the border traveled.
    portion: f32,
    /// Whether the preceding interval ran.
    running: bool,
}

/// Advance from the previous time only while the animation is running.
fn beam_phase(ui: &Ui, id: Id, duration: Duration, running: bool) -> f32 {
    let time = ui.input(|input| input.time);
    let seconds = if duration.is_zero() {
        6.0
    } else {
        duration.as_secs_f64()
    };
    ui.data_mut(|data| {
        let state = data.get_temp_mut_or(
            id.with("beam phase"),
            BeamPhase {
                time,
                portion: 0.0,
                running,
            },
        );
        if state.running && running {
            state.portion =
                (state.portion + ((time - state.time).max(0.0) / seconds).fract() as f32).fract();
        }
        state.time = time;
        state.running = running;
        state.portion
    })
}

/// Evaluate CSS's default `ease` curve. Example: halfway through fading in is about 80% opaque.
fn hover_opacity(fraction: f32) -> f32 {
    crate::overlays::css_bezier(fraction, 0.25, 0.1, 0.25, 1.0)
}

/// Clockwise rounded rectangle parameterized by distance.
struct RoundedPerimeter {
    /// Centers of the quarter circles, beginning at top left.
    centers: [Pos2; 4],
    /// Radius of each quarter circle, beginning at top left.
    radii: [f32; 4],
    /// Straight segment lengths in clockwise order, beginning at the top.
    straight: [f32; 4],
    /// Distance from the path start to each corner's end.
    corner_ends: [f32; 4],
    /// Length of a complete circuit.
    length: f32,
}

/// Outward normal of each straight edge, beginning at the top.
const SIDE_NORMALS: [Vec2; 4] = [
    vec2(0.0, -1.0),
    vec2(1.0, 0.0),
    vec2(0.0, 1.0),
    vec2(-1.0, 0.0),
];

impl RoundedPerimeter {
    /// Clamp radii together so neighboring arcs cannot overlap on a shared side.
    fn new(rect: Rect, radii: [f32; 4]) -> Self {
        let dimensions = [rect.width(), rect.height(), rect.width(), rect.height()];
        let scale = (0..4).fold(1.0_f32, |scale, side| {
            scale.min(
                dimensions[side] / (radii[side] + radii[(side + 1) % 4]).max(f32::MIN_POSITIVE),
            )
        });
        let radii = radii.map(|radius| radius * scale);
        let [nw, ne, se, sw] = radii;
        let centers = [
            rect.left_top() + vec2(nw, nw),
            rect.right_top() + vec2(-ne, ne),
            rect.right_bottom() - vec2(se, se),
            rect.left_bottom() + vec2(sw, -sw),
        ];
        let straight = std::array::from_fn(|side| {
            (dimensions[side] - radii[side] - radii[(side + 1) % 4]).max(0.0)
        });
        let mut length = 0.0;
        let corner_ends = std::array::from_fn(|side| {
            length += straight[side] + radii[(side + 1) % 4] * FRAC_PI_2;
            length
        });
        Self {
            centers,
            radii,
            straight,
            corner_ends,
            length,
        }
    }

    /// Resolve the point and outward normal for a distance, wrapping at the seam.
    fn sample(&self, distance: f32) -> (Pos2, Vec2) {
        let mut distance = distance.rem_euclid(self.length);
        for (side, normal) in SIDE_NORMALS.iter().copied().enumerate() {
            if distance <= self.straight[side] {
                let start = self.centers[side] + normal * self.radii[side];
                return (start + vec2(-normal.y, normal.x) * distance, normal);
            }
            distance -= self.straight[side];
            let corner = (side + 1) % 4;
            let radius = self.radii[corner];
            let length = radius * FRAC_PI_2;
            if distance <= length && length > 0.0 {
                let angle = (side as f32 - 1.0) * FRAC_PI_2 + distance / radius;
                let normal = Vec2::angled(angle);
                return (self.centers[corner] + normal * radius, normal);
            }
            distance -= length;
        }
        let normal = SIDE_NORMALS[0];
        (self.centers[0] + normal * self.radii[0], normal)
    }
}

/// Draw a beam as a colored strip, reserving its last thirty percent for a transparent tail.
fn paint_beam(
    ui: &Ui,
    path: &RoundedPerimeter,
    phase: f32,
    size: f32,
    width: f32,
    color: BorderBeamColor<'_>,
    opacity: f32,
) {
    if size <= 0.0 {
        return;
    }
    let head = phase * path.length + size * 0.1;
    let segments = (size.ceil() as usize).clamp(1, 600);
    let mut joins = [None; 4];
    for (side, end) in path.corner_ends.iter().enumerate() {
        let corner = (side + 1) % 4;
        if path.radii[corner] == 0.0 {
            let fraction = (head - end).rem_euclid(path.length) / size;
            if fraction <= 1.0 {
                // The miter fills the square corner where regular samples would cut it diagonally.
                joins[side] = Some((
                    fraction,
                    path.centers[corner],
                    SIDE_NORMALS[side] + SIDE_NORMALS[corner],
                ));
            }
        }
    }
    joins.sort_by(|left, right| {
        let fraction = |join: &Option<(f32, Pos2, Vec2)>| {
            join.map_or(f32::INFINITY, |(fraction, _, _)| fraction)
        };
        fraction(left).total_cmp(&fraction(right))
    });
    let mut corners = joins.into_iter().flatten().peekable();
    let mut mesh = egui::Mesh::default();
    let mut previous_join = f32::NEG_INFINITY;
    let join_padding = width * 0.5 / size;
    for index in 0..=segments {
        let fraction = index as f32 / segments as f32;
        while let Some((position, center, normal)) = corners.next_if(|join| join.0 <= fraction) {
            beam_vertex(
                &mut mesh,
                center,
                normal,
                width,
                beam_color(color, position).gamma_multiply(opacity),
            );
            previous_join = position;
        }
        let near_join = fraction - previous_join <= join_padding
            || corners
                .peek()
                .is_some_and(|join| join.0 - fraction <= join_padding);
        if near_join && index > 0 && index < segments {
            // A normal sample inside the miter would fold the inner edge and double-paint the corner.
            continue;
        }
        let (center, normal) = path.sample(head - size * fraction);
        beam_vertex(
            &mut mesh,
            center,
            normal,
            width,
            beam_color(color, fraction).gamma_multiply(opacity),
        );
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Append two edge vertices and attach the strip to the preceding pair.
fn beam_vertex(mesh: &mut egui::Mesh, center: Pos2, normal: Vec2, width: f32, color: Color32) {
    let offset = normal * (width * 0.5);
    let first = mesh.vertices.len() as u32;
    mesh.colored_vertex(center + offset, color);
    mesh.colored_vertex(center - offset, color);
    if first > 0 {
        mesh.add_triangle(first - 2, first - 1, first);
        mesh.add_triangle(first - 1, first, first + 1);
    }
}

/// Resolve one sample and apply the tail opacity.
fn beam_color(color: BorderBeamColor<'_>, fraction: f32) -> Color32 {
    let position = (fraction / 0.7 * 100.0).min(100.0);
    let color = match color {
        BorderBeamColor::Solid(color) => color,
        BorderBeamColor::Gradient(stops) => {
            let lower = stops
                .iter()
                .filter(|stop| {
                    stop.percent.is_finite() && stop.percent.clamp(0.0, 100.0) <= position
                })
                .max_by(|a, b| a.percent.total_cmp(&b.percent));
            let upper = stops
                .iter()
                .filter(|stop| {
                    stop.percent.is_finite() && stop.percent.clamp(0.0, 100.0) > position
                })
                .min_by(|a, b| a.percent.total_cmp(&b.percent));
            match (lower, upper) {
                (Some(lower), Some(upper)) => {
                    let start = lower.percent.clamp(0.0, 100.0);
                    let end = upper.percent.clamp(0.0, 100.0);
                    lower
                        .color
                        .lerp_to_gamma(upper.color, (position - start) / (end - start))
                }
                (Some(stop), None) | (None, Some(stop)) => stop.color,
                _ => Color32::TRANSPARENT,
            }
        }
    };
    color.gamma_multiply(0.95 * ((1.0 - fraction) / 0.3).clamp(0.0, 1.0))
}
