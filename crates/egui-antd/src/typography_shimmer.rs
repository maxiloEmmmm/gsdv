use std::{sync::Arc, time::Duration};

use egui::{Color32, Response, Role, Sense, Ui, WidgetInfo, text::LayoutJob};

use crate::{TextKind, ThemeMetrics, display::typography_format};

/// Timing of the Typography shimmer.
#[derive(Clone, Copy, Debug)]
pub struct TypographyShimmer {
    /// Time it takes the highlight to travel across the text.
    pub sweep: Duration,
    /// Pause before the next sweep.
    pub wait: Duration,
}

impl Default for TypographyShimmer {
    /// Use a one-second sweep and pause, as in the Ant Design Thinking example.
    fn default() -> Self {
        Self {
            sweep: Duration::from_secs(1),
            wait: Duration::from_secs(1),
        }
    }
}

/// Draw a text block with a highlight clipped to its glyphs.
/// Example: `typography_shimmer(ui, TextKind::Body, "Thinking…", Default::default())`.
pub fn typography_shimmer(
    ui: &mut Ui,
    kind: TextKind,
    text: &str,
    options: TypographyShimmer,
) -> Response {
    let format = typography_format(ui, kind);
    let color = format.color;
    let mut job = LayoutJob::single_section(text.to_owned(), format);
    if ui.layout().main_dir().is_vertical() || ui.layout().main_wrap() {
        job.wrap.max_width = ui.available_width().max(1.0);
    }
    let mut galley = ui.painter().layout_job(job);
    let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Label, response.enabled(), text));
    if !ui.is_rect_visible(rect) || galley.is_empty() {
        return response;
    }
    if ThemeMetrics::current(ui).motion && !options.sweep.is_zero() && rect.width() > 0.0 {
        let sweep = options.sweep.as_secs_f64();
        let cycle = sweep + options.wait.as_secs_f64();
        let time = ui.input(|input| input.time);
        let start = ui.data_mut(|data| {
            *data.get_temp_mut_or_insert_with(response.id.with("shimmer start"), || time)
        });
        let phase = (time - start).max(0.0).rem_euclid(cycle);
        if phase < sweep {
            let left = ((phase / sweep) as f32 * 1.4 - 0.4) * rect.width();
            let width = 0.4 * rect.width();
            // Recolor only glyph vertices. Code backgrounds and text decoration
            // keep their original colors and stay in the same draw call.
            for placed in &mut Arc::make_mut(&mut galley).rows {
                let row = Arc::make_mut(&mut placed.row);
                let glyphs = row.visuals.glyph_vertex_range.clone();
                for vertex in &mut row.visuals.mesh.vertices[glyphs] {
                    let position = (placed.pos.x + vertex.pos.x - left) / width;
                    if (0.0..=1.0).contains(&position) {
                        let opacity = shimmer_opacity(position);
                        vertex.color = color.lerp_to_gamma(Color32::WHITE, opacity);
                    }
                }
            }
            ui.ctx().request_repaint_after_secs(1.0 / 60.0);
        } else {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(cycle - phase));
        }
    }
    ui.painter().galley(rect.min, galley, color);
    response
}

/// Evaluate the official five-stop highlight. Example: the middle stop is white.
fn shimmer_opacity(position: f32) -> f32 {
    let distance = position.min(1.0 - position);
    if distance < 0.25 {
        distance * 3.2
    } else {
        0.8 + (distance - 0.25) * 0.8
    }
}
