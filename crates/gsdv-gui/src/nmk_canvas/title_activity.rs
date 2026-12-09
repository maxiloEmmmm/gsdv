//! Workflow activity shown on its Step, Task and Project titles.
use egui::{Color32, Context, Galley, Id};
use std::{sync::Arc, time::Duration};

/// Gradient refresh interval: ~15 fps keeps the sweep smooth without a 60 fps window loop.
const TICK_SECONDS: f64 = 1.0 / 15.0;
/// One full gradient cycle, e.g. a color travels 72 points in 0.9 s.
const CYCLE_SECONDS: f64 = 0.9;
/// Horizontal distance one palette cycle spans.
const CYCLE_POINTS: f32 = 72.0;

/// Recolored copy of one active title, kept in egui temp memory between frames.
#[derive(Clone)]
struct Tinted {
    /// Layout the copy was made from (shared with egui's galley cache); a new layout restarts.
    source: Arc<Galley>,
    /// Owned recolored galley; once the last frame's shapes are dropped it is unique again,
    /// so the next tick recolors it in place instead of copying.
    tinted: Arc<Galley>,
    /// Tick the colors were computed for.
    tick: u64,
    /// Theme the colors were computed for.
    dark: bool,
}

/// Sweep the gradient rightward over stationary glyphs, recoloring at most once per tick.
///
/// `id` must be stable per painted title, e.g. `Id::unique(("nmk-title", step_id))`.
/// Example: two frames inside the same 1/15 s tick reuse one recolored galley.
pub(super) fn paint(ctx: &Context, id: Id, title: &mut Arc<Galley>, dark: bool) {
    let time = ctx.input(|input| input.time);
    let tick = (time / TICK_SECONDS) as u64;
    // Take the entry out so its galley is not shared with egui memory while recoloring.
    let cached = ctx.data_mut(|data| data.remove_temp::<Option<Tinted>>(id).flatten());
    let mut entry = match cached {
        Some(entry) if Arc::ptr_eq(&entry.source, title) => entry,
        _ => Tinted {
            source: Arc::clone(title),
            tinted: Arc::clone(title),
            tick: u64::MAX,
            dark,
        },
    };
    if entry.tick != tick || entry.dark != dark {
        let phase = ((tick as f64 * TICK_SECONDS) / CYCLE_SECONDS).fract() as f32;
        recolor(Arc::make_mut(&mut entry.tinted), phase, dark);
        entry.tick = tick;
        entry.dark = dark;
    }
    *title = Arc::clone(&entry.tinted);
    ctx.data_mut(|data| data.insert_temp(id, Some(entry)));
    let until_next_tick = TICK_SECONDS - time.rem_euclid(TICK_SECONDS);
    ctx.request_repaint_after(Duration::from_secs_f64(until_next_tick));
}

/// Writes the gradient colors at `phase` (0..1 of a cycle) into the glyph vertices.
///
/// Example: phase 0 -> the glyph at x = 0 takes the first palette color.
fn recolor(title: &mut Galley, phase: f32, dark: bool) {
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
    for row in &mut title.rows {
        let visuals = &mut Arc::make_mut(&mut row.row).visuals;
        for vertex in &mut visuals.mesh.vertices[visuals.glyph_vertex_range.clone()] {
            let position =
                (vertex.pos.x / CYCLE_POINTS - phase).rem_euclid(1.0) * palette.len() as f32;
            let index = position.floor() as usize % palette.len();
            vertex.color = palette[index]
                .lerp_to_gamma(palette[(index + 1) % palette.len()], position.fract());
        }
    }
}
