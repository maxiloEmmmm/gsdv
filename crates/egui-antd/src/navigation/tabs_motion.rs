use std::sync::Arc;

use egui::{
    Align, Color32, Context, Id, LayerId, Rect, Ui,
    epaint::{ClippedShape, Primitive},
    layers::ShapeIdx,
};

use crate::overlays::{
    capture_shapes, css_bezier, release_paint, replay_shapes, retain_paint, retained_paint,
    shape_count,
};

/// Duration of the Ant Design panel transition.
pub(super) const PANEL_FADE_SECONDS: f64 = 0.3;

/// Paint captured for the entering tab and the tab leaving beneath it.
#[derive(Clone)]
struct PanelTransition {
    /// Key of the last visible panel.
    active: Id,
    /// Screen position from which this frame's shapes were captured.
    origin: egui::Pos2,
    /// Unfaded shapes of the most recent active panel.
    current: Arc<[ClippedShape]>,
    /// Last view of the previous panel, kept for the duration of the fade.
    outgoing: Option<PanelDeparture>,
}

/// Retained panel shapes sampled after the panel loses selection.
#[derive(Clone)]
struct PanelDeparture {
    /// Position of the outgoing panel when it was drawn.
    origin: egui::Pos2,
    /// Shapes painted during the tab's final active frame.
    shapes: Arc<[ClippedShape]>,
    /// Frame time when the next tab became active.
    started: f64,
}

/// Draw the active panel and cross-fade the previous drawing for 300 ms.
/// Example: switching panels keeps only the new panel's controls available.
pub(super) fn draw_panel<R>(ui: &mut Ui, id: Id, active: Id, draw: impl FnOnce(&mut Ui) -> R) -> R {
    let layer = ui.layer_id();
    let origin = ui.available_rect_before_wrap().min;
    let now = ui.input(|input| input.time);
    let mut outgoing = retained_paint::<PanelTransition>(ui.ctx(), id).and_then(|previous| {
        if previous.active == active {
            previous.outgoing
        } else {
            Some(PanelDeparture {
                origin: previous.origin,
                shapes: previous.current,
                started: now,
            })
        }
    });
    let mut opacity = 1.0;
    if let Some(departure) = &outgoing {
        let elapsed = ((now - departure.started) / PANEL_FADE_SECONDS) as f32;
        if elapsed < 1.0 {
            opacity = css_bezier(elapsed.clamp(0.0, 1.0), 0.25, 0.1, 0.25, 1.0);
            let mut painter = ui.painter().clone();
            painter.set_opacity(1.0 - opacity);
            replay_shapes(&painter, &departure.shapes, origin - departure.origin);
            ui.ctx().request_repaint();
        } else {
            outgoing = None;
        }
    }
    let first = shape_count(ui.ctx(), layer);
    let output = draw(ui);
    let current = capture_shapes(ui.ctx(), layer, first);
    retain_paint(
        ui.ctx(),
        id,
        PanelTransition {
            active,
            origin,
            current,
            outgoing,
        },
    );
    if opacity < 1.0 {
        fade_shapes(ui.ctx(), layer, first, opacity);
    }
    output
}

/// Drop the stored panel drawing when cross-fade is disabled or the selection is cleared.
pub(super) fn release_panel(ctx: &Context, id: Id) {
    release_paint::<PanelTransition>(ctx, id);
}

/// Visibility animation for the Tabs dropdown.
#[derive(Clone, Copy, Default)]
pub(super) struct TabsPopupMotion {
    /// Fraction visible when the current transition began.
    from: f32,
    /// Whether the target is fully visible.
    open: bool,
    /// Frame time at the last visibility change.
    started: f64,
}

impl TabsPopupMotion {
    /// Continue from the current opacity when the popup reopens mid-exit.
    pub(super) fn update(&mut self, now: f64, open: bool, enabled: bool) -> f32 {
        if !enabled || self.open != open {
            *self = Self {
                from: if enabled {
                    self.value(now)
                } else {
                    f32::from(open)
                },
                open,
                started: now,
            };
        }
        self.value(now)
    }

    /// Apply the official slide transition's 200 ms opacity and timing curve.
    fn value(self, now: f64) -> f32 {
        let target = f32::from(self.open);
        let distance = (target - self.from).abs();
        if distance == 0.0 {
            return target;
        }
        let fraction = ((now - self.started) as f32 / (0.2 * distance)).clamp(0.0, 1.0);
        if fraction == 1.0 {
            return target;
        }
        let eased = if self.open {
            css_bezier(fraction, 0.23, 1.0, 0.32, 1.0)
        } else {
            css_bezier(fraction, 0.755, 0.05, 0.855, 0.06)
        };
        egui::lerp(self.from..=target, eased)
    }
}

/// Popup drawing captured before applying the custom opacity.
#[derive(Clone)]
struct PopupPaint {
    /// Original popup layer above the tab strip.
    layer: LayerId,
    /// Shapes and clips emitted by the popup content and frame.
    shapes: Arc<[ClippedShape]>,
    /// Edge nearest the trigger, kept fixed through the animation.
    origin_y: f32,
}

/// Retain the hit-free drawing and apply the current opacity to this frame.
/// Example: at zero opacity the menu remains layout-ready for keyboard navigation.
pub(super) fn present(
    ui: &mut Ui,
    id: Id,
    first: usize,
    anchor: Align,
    opacity: f32,
    motion: bool,
) {
    let ctx = ui.ctx();
    if !motion {
        release(ctx, id);
        return;
    }
    let layer = ui.layer_id();
    let shapes = capture_shapes(ctx, layer, first);
    let bounds = ui.min_rect();
    let origin_y = egui::lerp(bounds.top()..=bounds.bottom(), anchor.to_factor());
    if opacity < 1.0 {
        ctx.graphics_mut(|graphics| {
            if let Some(list) = graphics.get_mut(layer) {
                for index in first..list.next_idx().0 {
                    list.reset_shape(ShapeIdx(index));
                }
            }
        });
        draw_popup_frame(ctx, layer, &shapes, origin_y, opacity);
    }
    retain_paint(
        ctx,
        id,
        PopupPaint {
            layer,
            shapes,
            origin_y,
        },
    );
}

/// Fade the last rendered menu without keeping its controls registered.
/// Example: Escape keeps a fading menu above the tab bar while removing its hit targets.
pub(super) fn draw_exit(ctx: &Context, id: Id, parent: LayerId, opacity: f32, motion: bool) {
    if !motion || opacity == 0.0 {
        release(ctx, id);
    } else if let Some(paint) = retained_paint::<PopupPaint>(ctx, id) {
        crate::stacking::register(
            ctx,
            paint.layer,
            Some(parent),
            crate::stacking::PopupType::Tabs,
        );
        draw_popup_frame(ctx, paint.layer, &paint.shapes, paint.origin_y, opacity);
    }
}

/// Remove a completed or unmounted popup snapshot. Example: the bar expands and all tabs fit.
pub(super) fn release(ctx: &Context, id: Id) {
    release_paint::<PopupPaint>(ctx, id);
}

/// Scale the rendered mesh around the popup's anchor edge without changing layout.
/// Example: 0.5 opacity displays a menu at 90% of its height.
fn draw_popup_frame(
    ctx: &Context,
    layer: LayerId,
    shapes: &[ClippedShape],
    origin_y: f32,
    opacity: f32,
) {
    if opacity <= 0.0 || shapes.is_empty() {
        return;
    }
    let scale = 0.8 + 0.2 * opacity;
    let scale_y = |y: f32| origin_y + (y - origin_y) * scale;
    let painter = ctx.layer_painter(layer);
    for output in ctx.tessellate(shapes.to_vec(), ctx.pixels_per_point()) {
        if let Primitive::Mesh(mut mesh) = output.primitive {
            for vertex in &mut mesh.vertices {
                vertex.pos.y = scale_y(vertex.pos.y);
                vertex.color = vertex.color.gamma_multiply(opacity);
            }
            let mut clip: Rect = output.clip_rect;
            clip.min.y = scale_y(clip.min.y);
            clip.max.y = scale_y(clip.max.y);
            painter.with_clip_rect(clip).add(mesh);
        }
    }
}

/// Fade the shapes created since a layer index. Example: opacity zero hides the entering panel.
fn fade_shapes(ctx: &Context, layer: LayerId, first: usize, opacity: f32) {
    ctx.graphics_mut(|graphics| {
        if let Some(list) = graphics.get_mut(layer) {
            for index in first..list.next_idx().0 {
                list.mutate_shape(ShapeIdx(index), |entry| {
                    epaint_opacity(&mut entry.shape, opacity);
                });
            }
        }
    });
}

/// Fade paint colors while preserving epaint's deferred text color.
fn epaint_opacity(shape: &mut egui::Shape, opacity: f32) {
    egui::epaint::shape_transform::adjust_colors(shape, move |color| {
        if *color != Color32::PLACEHOLDER {
            *color = color.gamma_multiply(opacity);
        }
    });
}
