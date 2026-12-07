use std::sync::{Arc, Mutex};

use crate::overlays::{release_paint, retain_paint, retained_paint};
use egui::{
    Color32, ColorImage, Context, Id, Painter, Pos2, Rect, TextureHandle, TextureOptions, pos2,
};

/// Backdrop state shared by the render pass and integration screenshot callback.
#[derive(Clone, Default)]
struct Capture {
    /// Start time and logical scale of the screenshot request.
    pending: Option<(f64, f32, Arc<Mutex<Option<Arc<ColorImage>>>>)>,
    /// Blurred texture for the lifetime of this open overlay.
    texture: Option<TextureHandle>,
    /// Whether capture already finished or timed out.
    finished: bool,
}

/// Backdrop paint data for this frame.
pub(crate) struct Backdrop {
    /// Hide overlay painting while capturing the unoccluded viewport.
    pub capturing: bool,
    /// Uploaded blur texture, when ready.
    texture: Option<TextureHandle>,
}

impl Backdrop {
    /// Construct a mask with no captured blur. Example: a dimmed dialog needs no snapshot.
    pub(crate) const NONE: Self = Self {
        capturing: false,
        texture: None,
    };

    /// Composite a captured backdrop beneath the mask. Example: opacity 0 preserves the live background.
    pub(crate) fn paint(&self, painter: &Painter, viewport: Rect, opacity: f32) {
        if let Some(texture) = &self.texture {
            painter.image(
                texture.id(),
                viewport,
                Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
                Color32::WHITE.gamma_multiply(opacity),
            );
        }
    }
}

/// Keep the last blurred texture available during an overlay's exit transition.
pub(crate) fn retained(ctx: &Context, id: Id) -> Backdrop {
    let texture =
        retained_paint::<Capture>(ctx, capture_id(ctx, id)).and_then(|capture| capture.texture);
    Backdrop {
        capturing: false,
        texture,
    }
}

/// Request an unoccluded viewport image once after opening. Example: a screenshot-capable renderer supplies actual backdrop pixels.
pub(crate) fn begin(ctx: &Context, id: Id, blur: bool) -> Backdrop {
    if !blur {
        clear(ctx, id);
        return Backdrop::NONE;
    }
    let key = capture_id(ctx, id);
    let mut capture = retained_paint::<Capture>(ctx, key).unwrap_or_default();
    let now = ctx.input(|input| input.time);
    if !capture.finished && capture.pending.is_none() {
        let inbox = Arc::new(Mutex::new(None));
        capture.pending = Some((now, ctx.pixels_per_point(), inbox.clone()));
        let callback_ctx = ctx.clone();
        ctx.request_screenshot(move |image| {
            *inbox.lock().unwrap_or_else(|error| error.into_inner()) = Some(image);
            callback_ctx.request_repaint();
        });
    }
    if let Some((started, scale, inbox)) = &capture.pending {
        let image = inbox
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .take();
        if let Some(image) = image {
            if let Some(image) = blur_image(&image, *scale) {
                capture.texture =
                    Some(ctx.load_texture("Ant blurred backdrop", image, TextureOptions::LINEAR));
            }
            capture.finished = true;
        } else if now - started >= 0.20 {
            // A renderer without screenshot support should still present the normal mask.
            capture.finished = true;
        } else {
            ctx.request_repaint_after(std::time::Duration::from_millis(16));
        }
    }
    if capture.finished {
        capture.pending = None;
    }
    let backdrop = Backdrop {
        capturing: !capture.finished,
        texture: capture.texture.clone(),
    };
    retain_paint(ctx, key, capture);
    backdrop
}

/// Release pending capture and its texture when the overlay closes.
pub(crate) fn clear(ctx: &Context, id: Id) {
    release_paint::<Capture>(ctx, capture_id(ctx, id));
}

/// Scope the backing texture to the viewport showing the overlay.
fn capture_id(ctx: &Context, id: Id) -> Id {
    id.with(("blurred backdrop", ctx.viewport_id()))
}

/// Approximate a 4-point Gaussian with three separable box passes.
fn blur_image(image: &ColorImage, scale: f32) -> Option<ColorImage> {
    let [width, height] = image.resolution();
    if width == 0 || height == 0 {
        return None;
    }
    // Bound the amount of CPU work and texture memory on high-DPI or large windows.
    let stride = width.max(height).div_ceil(1200).max(1);
    let size = [width.div_ceil(stride), height.div_ceil(stride)];
    let mut pixels = Vec::with_capacity(size[0] * size[1]);
    for y in (0..height).step_by(stride) {
        for x in (0..width).step_by(stride) {
            let center_x = (x + stride / 2).min(width - 1);
            let center_y = (y + stride / 2).min(height - 1);
            pixels.push(image.pixels()[center_y * width + center_x].to_array());
        }
    }
    let mut scratch = vec![[0; 4]; pixels.len()];
    let radius = (3.5 * scale / stride as f32).round().clamp(1.0, 16.0) as usize;
    for _ in 0..3 {
        blur_axis(&pixels, &mut scratch, size[0], size[1], 1, size[0], radius);
        blur_axis(&scratch, &mut pixels, size[1], size[0], size[0], 1, radius);
    }
    let pixels = pixels
        .into_iter()
        .map(|[r, g, b, a]| Color32::from_rgba_premultiplied(r, g, b, a))
        .collect();
    Some(ColorImage::new(size, pixels))
}

/// Average a sliding window along one axis, extending the edge pixels past the texture boundary.
fn blur_axis(
    source: &[[u8; 4]],
    target: &mut [[u8; 4]],
    length: usize,
    lines: usize,
    step: usize,
    next_line: usize,
    radius: usize,
) {
    let window = 2 * radius + 1;
    for line in 0..lines {
        let base = line * next_line;
        let mut total = source[base].map(|value| u32::from(value) * radius as u32);
        for offset in 0..=radius {
            let value = source[base + offset.min(length - 1) * step];
            for channel in 0..4 {
                total[channel] += u32::from(value[channel]);
            }
        }
        for position in 0..length {
            target[base + position * step] = total.map(|value| (value / window as u32) as u8);
            let entering = source[base + (position + radius + 1).min(length - 1) * step];
            let leaving = source[base + position.saturating_sub(radius) * step];
            for channel in 0..4 {
                total[channel] += u32::from(entering[channel]);
                total[channel] -= u32::from(leaving[channel]);
            }
        }
    }
}
