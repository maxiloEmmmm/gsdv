//! Workflow activity shown on its Step, Task and Project titles.
use egui::{Color32, Context, Galley};
use std::{sync::Arc, time::Duration};

/// Sweep the gradient rightward over stationary glyphs, e.g. a color travels 72 points in 0.9 s.
pub(super) fn paint(ctx: &Context, title: &mut Arc<Galley>, dark: bool) {
    let palette = if dark {
        [
            Color32::from_rgb(108, 197, 255),
            Color32::from_rgb(196, 155, 255),
            Color32::from_rgb(255, 139, 179),
            Color32::from_rgb(255, 196, 108),
            Color32::from_rgb(93, 218, 179),
        ]
    } else {
        [
            Color32::from_rgb(18, 95, 181),
            Color32::from_rgb(113, 54, 183),
            Color32::from_rgb(184, 38, 108),
            Color32::from_rgb(159, 78, 8),
            Color32::from_rgb(0, 119, 107),
        ]
    };
    let phase = ctx.input(|input| (input.time / 0.9).fract() as f32);
    for row in &mut Arc::make_mut(title).rows {
        let visuals = &mut Arc::make_mut(&mut row.row).visuals;
        for vertex in &mut visuals.mesh.vertices[visuals.glyph_vertex_range.clone()] {
            let position = (vertex.pos.x / 72.0 - phase).rem_euclid(1.0) * palette.len() as f32;
            let index = position.floor() as usize % palette.len();
            vertex.color = palette[index]
                .lerp_to_gamma(palette[(index + 1) % palette.len()], position.fract());
        }
    }
    ctx.request_repaint_after(Duration::from_secs_f64(1.0 / 60.0));
}
