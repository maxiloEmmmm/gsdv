use std::time::Duration;

use egui::{
    Align, Area, AreaState, Color32, Frame, Key, LayerId, Order, Popup, Pos2, Rect, Response,
    Sense, Stroke, Ui, UiKind, Vec2, emath::RectAlign, vec2,
};

use super::{PopupOptions, PopupTrigger, overlay_frame, overlay_shadow};
use crate::stacking::{self, PopupType};
use crate::{Size, Theme, ThemeMetrics};

/// Interaction and placement details for an anchored overlay.
#[derive(Clone, Copy, Debug)]
pub struct PopupBehavior<'a> {
    /// Trigger actions. An empty slice uses the trigger from `PopupOptions`.
    pub triggers: &'a [PopupTrigger],
    /// Start open when the overlay is first shown without a controlled value.
    pub default_open: bool,
    /// Time from pointer entry to opening.
    pub mouse_enter_delay: Duration,
    /// Time from leaving both anchor and panel to closing.
    pub mouse_leave_delay: Duration,
    /// Try other placements when the requested one leaves the viewport.
    pub auto_adjust_overflow: bool,
    /// Aim the arrow at the center of the trigger on edge alignments.
    pub arrow_point_at_center: bool,
    /// Override the fill, inset, corner radius and shadow of the popup container.
    pub frame: Option<Frame>,
    /// Shadows cast inward from the edges of the popup surface.
    pub inset_shadows: &'a [PopupInsetShadow],
    /// Share one moving Tooltip across anchors. Draw only the currently active anchor for the given ID.
    pub shared_tooltip: Option<egui::Id>,
    /// Give multiple popup behaviors on one anchor distinct visibility state.
    pub id_salt: Option<egui::Id>,
    /// Only to be read: the pointer and its clicks go through the panel, which leaves with the anchor.
    pub passive: bool,
    /// Open at this point instead of beside the whole anchor, for example at the pointer in a drawing.
    pub at: Option<egui::Pos2>,
}

impl Default for PopupBehavior<'_> {
    /// Use the standard Ant delays. Example: entering the trigger opens after 100 ms.
    fn default() -> Self {
        Self {
            triggers: &[],
            default_open: false,
            mouse_enter_delay: Duration::from_millis(100),
            mouse_leave_delay: Duration::from_millis(100),
            auto_adjust_overflow: true,
            arrow_point_at_center: false,
            frame: None,
            inset_shadows: &[],
            shared_tooltip: None,
            id_salt: None,
            passive: false,
            at: None,
        }
    }
}

/// An inward shadow of an anchored popup surface.
#[derive(Clone, Copy, Debug)]
pub struct PopupInsetShadow {
    /// Offset in points. Positive X and Y shade the left and top edges.
    pub offset: Vec2,
    /// The width of the blur transition in points.
    pub blur: f32,
    /// Shadow ink, including opacity.
    pub color: Color32,
}

/// Show a configurable Tooltip. Example: pass `Some(&mut open)` to synchronize visibility with a caller.
pub fn tooltip_with(
    response: Response,
    text: &str,
    fill: Color32,
    options: PopupOptions,
    behavior: PopupBehavior<'_>,
    open: Option<&mut bool>,
) -> Response {
    if text.is_empty() {
        return response;
    }
    tooltip_content_with(
        response,
        text,
        fill,
        options,
        behavior,
        open,
        |ui, foreground| {
            let font = ThemeMetrics::current(ui).font(Size::Middle);
            let line_height = ThemeMetrics::line_height(font.size).round();
            let mut format = egui::TextFormat::simple(font, foreground);
            format.line_height = Some(line_height);
            crate::paint_text_format(ui, text, format);
        },
    )
}

/// How long the pointer rests on something before its [`hint`] shows.
const HINT_DELAY: Duration = Duration::from_millis(400);

/// Help that is only read, for controls that stand close together and for things that are looked at:
/// clicks go through it and it takes its time. Example: `hint(row, "3 steps to do")`.
pub fn hint(response: Response, text: &str) -> Response {
    if text.is_empty() {
        return response;
    }
    hint_with(response, text, None, |ui| {
        let font = ThemeMetrics::current(ui).font(Size::Small);
        crate::paint_text(ui, text, font, Color32::WHITE);
    })
}

/// A [`hint`] with its own content, at a point instead of beside the widget when `at` is given; labels in
/// it are white, weak ones grey. Example: a formula -> its source and "click to copy".
pub fn hint_with(
    response: Response,
    description: &str,
    at: Option<egui::Pos2>,
    content: impl FnOnce(&mut Ui),
) -> Response {
    let behavior = PopupBehavior {
        mouse_enter_delay: HINT_DELAY,
        mouse_leave_delay: Duration::ZERO,
        passive: true,
        at,
        ..Default::default()
    };
    tooltip_content_with(
        response,
        description,
        Color32::from_gray(46),
        PopupOptions::default(),
        behavior,
        None,
        |ui, foreground| {
            let visuals = ui.visuals_mut();
            visuals.override_text_color = Some(foreground);
            visuals.weak_text_color = Some(foreground.gamma_multiply(0.65));
            content(ui);
        },
    )
}

/// Draw rich Tooltip content with a plain-text accessibility description.
/// Example: render an icon next to the shortcut text using the supplied foreground color.
pub fn tooltip_content_with(
    response: Response,
    description: &str,
    fill: Color32,
    options: PopupOptions,
    behavior: PopupBehavior<'_>,
    open: Option<&mut bool>,
    content: impl FnOnce(&mut Ui, Color32),
) -> Response {
    if !description.is_empty() && response.ctx.has_accesskit_node(response.id) {
        response
            .ctx
            .accesskit_node_builder(response.id, |node| node.set_description(description));
    }
    let foreground = Color32::WHITE;
    let frame = behavior.frame.unwrap_or_else(|| {
        Frame::new()
            .fill(fill)
            .inner_margin(egui::Margin::symmetric(8, 6))
            .corner_radius(6)
            .shadow(overlay_shadow())
    });
    show(
        &response,
        options,
        behavior,
        open,
        frame,
        PopupType::Tooltip,
        true,
        |ui| {
            ui.set_max_width(ui.spacing().tooltip_width);
            ui.set_min_height(20.0);
            content(ui, foreground);
        },
    );
    response
}

/// Show an interactive Popover. Example: a hover panel can contain a button that calls `ui.close()`.
pub fn popover_on<R>(
    ui: &Ui,
    anchor: &Response,
    options: PopupOptions,
    behavior: PopupBehavior<'_>,
    open: Option<&mut bool>,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    popover_of_type(
        ui,
        anchor,
        options,
        behavior,
        open,
        PopupType::Popover,
        true,
        content,
    )
}

/// Draw the anchored card with its component's stacking priority. Example: Popconfirm uses its own priority.
pub(super) fn popover_of_type<R>(
    ui: &Ui,
    anchor: &Response,
    options: PopupOptions,
    behavior: PopupBehavior<'_>,
    open: Option<&mut bool>,
    popup_type: PopupType,
    trigger_enabled: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    show(
        anchor,
        options,
        behavior,
        open,
        behavior
            .frame
            .unwrap_or_else(|| overlay_frame(&Theme::current(ui)).inner_margin(12)),
        popup_type,
        trigger_enabled,
        content,
    )
}

/// Interaction state retained between calls for an anchor.
#[derive(Clone, Default)]
struct State {
    /// Whether the layer was open on the last pass.
    open: bool,
    /// A click or controlled visibility retains the panel when the pointer leaves.
    pinned: bool,
    /// Pointer presence after the enter and leave delays.
    hover: crate::hover_delay::HoverDelay,
    /// Whether dismissal suppressed hover and focus until their trigger is entered again.
    dismissed: bool,
    /// Previous panel bounds used when crossing from the trigger into the popup.
    panel: Option<Rect>,
    /// Global pointer position captured on a secondary click.
    context_point: Option<Pos2>,
}

/// Process trigger input and draw the popup frame. Example: hover stays active over its rendered panel.
fn show<R>(
    anchor: &Response,
    options: PopupOptions,
    behavior: PopupBehavior<'_>,
    controlled: Option<&mut bool>,
    frame: Frame,
    popup_type: PopupType,
    trigger_enabled: bool,
    content: impl FnOnce(&mut Ui) -> R,
) -> Option<R> {
    let ctx = &anchor.ctx;
    let tooltip = matches!(popup_type, PopupType::Tooltip);
    let base = behavior
        .shared_tooltip
        .filter(|_| tooltip)
        .unwrap_or_else(|| Popup::default_response_id(anchor));
    let base = behavior.id_salt.map_or(base, |salt| base.with(salt));
    let id = base.with(match popup_type {
        PopupType::Tooltip => "tooltip",
        PopupType::Popconfirm => "popconfirm",
        _ => "popover",
    });
    let layer = LayerId::new(Order::Foreground, id);
    let state_id = id.with("visibility");
    let kept = ctx.data_mut(|data| data.remove_temp::<State>(state_id));
    if behavior.passive && kept.is_none() && !anchor.contains_pointer() {
        return None;
    }
    let mut state = kept.unwrap_or_else(|| State {
        pinned: controlled
            .as_deref()
            .copied()
            .unwrap_or(behavior.default_open),
        ..Default::default()
    });
    if let Some(&external) = controlled.as_deref() {
        // A caller closing the overlay must win over the current hover or focus.
        if external != state.open {
            state.dismissed = !external;
            state.pinned = external;
            state.hover.set(false);
            state.context_point = None;
        }
    }
    let triggers = if behavior.triggers.is_empty() {
        std::slice::from_ref(&options.trigger)
    } else {
        behavior.triggers
    };
    let accepts = |trigger: PopupTrigger| trigger_enabled && triggers.contains(&trigger);
    let (now, point, escape, outside_press) = ctx.input(|input| {
        (
            input.time,
            input.pointer.hover_pos(),
            input.key_pressed(Key::Escape),
            input.pointer.any_pressed(),
        )
    });
    // Tooltip hover still explains a disabled control. Its click and focus remain unavailable.
    let over_anchor = (tooltip || anchor.enabled()) && anchor.contains_pointer();
    let over_panel = !behavior.passive
        && point.is_some_and(|point| {
            state.panel.is_some_and(|rect| rect.contains(point))
                || ctx
                    .layer_id_at(point)
                    .is_some_and(|hit| stacking::is_descendant(ctx, hit, layer))
        });
    let hover_input = accepts(PopupTrigger::Hover) && (over_anchor || over_panel);
    let focus_input = accepts(PopupTrigger::Focus) && anchor.enabled() && anchor.has_focus();
    state.dismissed &= hover_input || focus_input;
    if anchor.enabled() && accepts(PopupTrigger::Click) && anchor.clicked() {
        state.pinned = !state.open;
        state.dismissed = state.open;
        state.context_point = None;
    }
    if anchor.enabled() && accepts(PopupTrigger::ContextMenu) && anchor.secondary_clicked() {
        state.pinned = true;
        state.dismissed = false;
        state.context_point = point;
    }
    if state.open
        && (escape
            || (trigger_enabled && state.pinned && outside_press && !over_anchor && !over_panel))
    {
        if escape && !tooltip {
            // Keep Escape from also closing a containing modal in this frame.
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        }
        state.dismiss();
    }
    state.hover.update(
        ctx,
        now,
        hover_input && !state.dismissed,
        behavior.mouse_enter_delay,
        behavior.mouse_leave_delay,
    );
    let mut open = state.pinned || (!state.dismissed && (state.hover.hovered || focus_input));
    if open {
        stacking::register(ctx, layer, Some(anchor.layer_id), popup_type);
    }
    let anchor_rect = ctx
        .layer_transform_to_global(anchor.layer_id)
        .map_or(anchor.interact_rect, |transform| {
            transform * anchor.interact_rect
        });
    // (From the middle of the pointer's picture.)
    let pointed = |at| Rect::from_center_size(at, Vec2::splat(20.0));
    let anchor_rect = behavior.at.map_or(anchor_rect, pointed);
    let target = state.context_point.map_or(anchor_rect, Rect::from_pos);
    let painted = open.then(|| {
        let previous_size = AreaState::load(ctx, id).map_or(Vec2::ZERO, |area| area.rect().size());
        let (mut position, placement) =
            popup_position(target, previous_size, ctx.content_rect(), options, behavior);
        if tooltip && behavior.shared_tooltip.is_some() {
            let duration = if state.open && ThemeMetrics::current_context(ctx).motion {
                0.18
            } else {
                0.0
            };
            position.x = ctx.animate_value_with_time(id.with("x"), position.x, duration);
            position.y = ctx.animate_value_with_time(id.with("y"), position.y, duration);
        }
        // Ant applies its own flips and shifts. Area's clamp would move edge placements again
        // and invalidate autoAdjustOverflow=false, so use the viewport only as a clip rect.
        let area = Area::new(id)
            .order(Order::Foreground)
            .kind(if tooltip {
                UiKind::Tooltip
            } else {
                UiKind::Popup
            })
            .movable(false)
            .interactable(!behavior.passive)
            .sense(Sense::hover())
            .accessibility_parent(anchor.id)
            .constrain(false)
            .fixed_pos(position)
            .sizing_pass(!state.open)
            .show(ctx, |ui| {
                if behavior.inset_shadows.is_empty() {
                    return frame
                        .show(ui, |ui| stacking::scoped_parent(ctx, layer, || content(ui)))
                        .inner;
                }
                let mut prepared = frame.begin(ui);
                let inset = prepared.content_ui.painter().add(egui::Shape::Noop);
                let result =
                    stacking::scoped_parent(ctx, layer, || content(&mut prepared.content_ui));
                let rect = frame.widget_rect(prepared.content_ui.min_rect());
                if ui.is_rect_visible(rect) {
                    prepared.content_ui.painter().set(
                        inset,
                        popup_inset_shadows(rect, frame.corner_radius, behavior.inset_shadows),
                    );
                }
                prepared.end(ui);
                result
            });
        let actual_size = area.response.rect.size();
        if previous_size != actual_size {
            ctx.request_repaint();
        }
        if options.arrow && state.context_point.is_none() && state.open {
            paint_anchored_arrow(anchor_rect, &area.response, placement, frame.fill);
        }
        if area.response.should_close() || (escape && state.open) {
            open = false;
        }
        area
    });
    if painted.is_some() && !open {
        state.dismiss();
        ctx.request_repaint();
    }
    state.open = open;
    state.panel = painted
        .as_ref()
        .filter(|_| open)
        .map(|popup| popup.response.rect);
    if let Some(controlled) = controlled {
        *controlled = open;
    }
    ctx.data_mut(|data| data.insert_temp(state_id, state));
    painted.map(|popup| popup.inner)
}

/// Draw fading nested rings between the surface outline and the displaced inner edge.
fn popup_inset_shadows(
    rect: Rect,
    corners: egui::CornerRadius,
    shadows: &[PopupInsetShadow],
) -> egui::Shape {
    let radius = f32::from(corners.nw.min(corners.ne).min(corners.se).min(corners.sw))
        .min(rect.width().min(rect.height()) * 0.5);
    if !rect.is_positive() {
        return egui::Shape::Noop;
    }
    let rim = inset_ring(rect, radius);
    let mut mesh = egui::Mesh::default();
    for shadow in shadows.iter().rev() {
        if !shadow.offset.is_finite() || !shadow.blur.is_finite() {
            continue;
        }
        let blur = shadow.blur.clamp(1.0, 128.0);
        let offset = shadow.offset.clamp(Vec2::splat(-128.0), Vec2::splat(128.0));
        let outer = mesh.vertices.len() as u32;
        let segments = rim.len() as u32;
        let reach = blur + offset.abs().max_elem();
        let depth = reach.min(rect.width().min(rect.height()) * 0.5);
        let inner_edge = inset_ring(rect.shrink(depth), (radius - depth).max(0.0));
        for level in 0..=6 {
            let distance = depth * (level as f32 / 6.0);
            let inner = inset_ring(rect.shrink(distance), (radius - distance).max(0.0));
            for ((edge, inner_edge), vertex) in rim.iter().zip(inner_edge).zip(inner) {
                let inward = (inner_edge - *edge).normalized();
                let displaced = offset.dot(inward);
                let edge_alpha = ((blur * 0.5 + displaced - distance) / blur).clamp(0.0, 1.0);
                let opacity = edge_alpha * edge_alpha * (3.0 - 2.0 * edge_alpha);
                mesh.colored_vertex(vertex, shadow.color.gamma_multiply(opacity));
            }
            if level > 0 {
                let start = outer + (level - 1) * segments;
                for segment in 0..segments {
                    let next = (segment + 1) % segments;
                    mesh.add_triangle(start + segment, start + next, start + segments + next);
                    mesh.add_triangle(
                        start + segment,
                        start + segments + next,
                        start + segments + segment,
                    );
                }
            }
        }
    }
    egui::Shape::mesh(mesh)
}

/// Sample a rounded rectangular ring clockwise. Example: radius zero repeats the rectangle's corners.
fn inset_ring(rect: Rect, radius: f32) -> [Pos2; 36] {
    std::array::from_fn(|index| {
        let corner = index / 9;
        let center = match corner {
            0 => rect.right_top() + vec2(-radius, radius),
            1 => rect.right_bottom() - Vec2::splat(radius),
            2 => rect.left_bottom() + vec2(radius, -radius),
            _ => rect.left_top() + Vec2::splat(radius),
        };
        let angle = (corner as f32 - 1.0 + (index % 9) as f32 / 8.0) * std::f32::consts::FRAC_PI_2;
        center + Vec2::angled(angle) * radius
    })
}

impl State {
    /// Close and clear timed state. Example: Escape while hovering waits for a new entry.
    fn dismiss(&mut self) {
        self.pinned = false;
        self.hover.set(false);
        self.dismissed = true;
        self.context_point = None;
    }
}

/// Place a measured panel within the Ant visible area. Example: top-left at the top-right corner flips to bottom-right.
fn popup_position(
    anchor: Rect,
    size: Vec2,
    viewport: Rect,
    options: PopupOptions,
    behavior: PopupBehavior<'_>,
) -> (Pos2, RectAlign) {
    let mut placement = options.placement;
    let arrow_width = if options.arrow { 16.0 } else { 0.0 };
    let mut target = placement.parent;
    let mut offset = placement.gap_vector() * (4.0 + arrow_width * 0.5);
    let shifts = match placement {
        RectAlign::TOP | RectAlign::BOTTOM => [Some(24.0 + arrow_width), Some(0.0)],
        RectAlign::LEFT | RectAlign::RIGHT => [Some(0.0), Some(16.0 + arrow_width)],
        _ => [None, None],
    };
    if options.arrow && behavior.arrow_point_at_center {
        match placement {
            RectAlign::TOP_START
            | RectAlign::BOTTOM_START
            | RectAlign::TOP_END
            | RectAlign::BOTTOM_END => {
                offset.x = target.x().to_sign() * 20.0;
                target.0[0] = Align::Center;
            }
            RectAlign::LEFT_START
            | RectAlign::RIGHT_START
            | RectAlign::LEFT_END
            | RectAlign::RIGHT_END => {
                offset.y = target.y().to_sign() * 16.0;
                target.0[1] = Align::Center;
            }
            _ => {}
        }
    }
    let mut position = placement
        .child
        .anchor_size(target.pos_in_rect(&anchor) + offset, size)
        .min;
    if !behavior.auto_adjust_overflow {
        return (position, placement);
    }
    let initial_area = visible_panel_area(position, size, viewport);
    for axis in [1, 0] {
        let child_align = placement.child.0[axis];
        let start = position[axis];
        let from_start = child_align == Align::Max && start < viewport.min[axis];
        let from_end = child_align == Align::Min && start + size[axis] > viewport.max[axis];
        if !(from_start || from_end) || shifts[axis].is_some_and(|distance| distance > 0.0) {
            continue;
        }
        let mut flipped = position;
        flipped[axis] = if child_align == target.0[axis] {
            let delta = size[axis] - anchor.size()[axis];
            start + child_align.to_sign() * delta
        } else if from_start {
            anchor.max[axis] - offset[axis]
        } else {
            anchor.min[axis] - size[axis] - offset[axis]
        };
        // Compare to the initial area for each axis. This lets both axes flip when the
        // first flip still leaves a corner entirely outside the visible viewport.
        if visible_panel_area(flipped, size, viewport) >= initial_area {
            position = flipped;
            offset[axis] = -offset[axis];
            placement = if axis == 0 {
                placement.flipped_x()
            } else {
                placement.flipped_y()
            };
        }
    }
    for (axis, distance) in shifts.into_iter().enumerate() {
        let Some(distance) = distance else { continue };
        let start = position[axis];
        let end = start + size[axis];
        if start < viewport.min[axis] {
            position[axis] += viewport.min[axis] - start
                + offset[axis]
                + (anchor.max[axis] - viewport.min[axis] - distance).min(0.0);
        }
        if end > viewport.max[axis] {
            position[axis] += viewport.max[axis] - end
                + offset[axis]
                + (anchor.min[axis] - viewport.max[axis] + distance).max(0.0);
        }
    }
    (position, placement)
}

/// Return the visible part of a measured panel. Example: a 20×20 panel clipped by 5 points exposes 300 square points.
fn visible_panel_area(position: Pos2, size: Vec2, viewport: Rect) -> f32 {
    let visible = Rect::from_min_size(position, size)
        .intersect(viewport)
        .size()
        .max(Vec2::ZERO);
    visible.x * visible.y
}

/// Paint the rounded Ant arrow on the panel edge. Example: top-start places its center 20 points from the left.
fn paint_anchored_arrow(anchor: Rect, response: &Response, placement: RectAlign, fill: Color32) {
    let panel = response.rect;
    let vertical = placement.gap_vector().y != 0.0;
    let (center, tangent, outward) = if vertical {
        let x = match placement {
            RectAlign::TOP_START | RectAlign::BOTTOM_START => panel.left() + 20.0,
            RectAlign::TOP_END | RectAlign::BOTTOM_END => panel.right() - 20.0,
            _ => (anchor.left().max(panel.left()) + anchor.right().min(panel.right())) * 0.5,
        };
        let direction = -placement.gap_vector().y;
        let edge = if direction > 0.0 {
            panel.bottom()
        } else {
            panel.top()
        };
        (
            Pos2::new(
                x.clamp(
                    panel.left() + 8.0,
                    (panel.right() - 8.0).max(panel.left() + 8.0),
                ),
                edge,
            ),
            vec2(1.0, 0.0),
            vec2(0.0, direction),
        )
    } else {
        let y = match placement {
            RectAlign::LEFT_START | RectAlign::RIGHT_START => panel.top() + 16.0,
            RectAlign::LEFT_END | RectAlign::RIGHT_END => panel.bottom() - 16.0,
            _ => (anchor.top().max(panel.top()) + anchor.bottom().min(panel.bottom())) * 0.5,
        };
        let direction = -placement.gap_vector().x;
        let edge = if direction > 0.0 {
            panel.right()
        } else {
            panel.left()
        };
        (
            Pos2::new(
                edge,
                y.clamp(
                    panel.top() + 8.0,
                    (panel.bottom() - 8.0).max(panel.top() + 8.0),
                ),
            ),
            vec2(0.0, 1.0),
            vec2(direction, 0.0),
        )
    };
    // Interpolate the rounded tip's arc so it reads like the browser arrow at native scale.
    let points = [
        (-8.0, 0.0),
        (-1.4, 5.8),
        (-0.7, 6.25),
        (0.0, 6.4),
        (0.7, 6.25),
        (1.4, 5.8),
        (8.0, 0.0),
    ]
    .into_iter()
    .map(|(cross, away)| center + tangent * cross + outward * away)
    .collect();
    response
        .ctx
        .layer_painter(response.layer_id)
        .add(egui::Shape::convex_polygon(points, fill, Stroke::NONE));
}
