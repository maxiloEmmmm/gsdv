//! Probe of the egui mechanism behind inline formulas (run by
//! `tests/e2e/third_party/egui_strut_fallback.sh`).
//!
//! The app gives every typeset inline formula one placeholder character in a
//! font family without fonts; a Lowest-priority glyph rasterizer gives it an
//! advance equal to the requested font size, so the font size is the
//! formula's width. This probe lays out `a<char>b` with eframe's system font
//! provider installed, exactly as the native app has it, and prints the
//! advance of the placeholder for:
//!
//! - U+0091 (the app's strut, a C1 control): egui never asks font providers
//!   about control characters, so it reaches the rasterizer;
//! - U+FFFC (OBJECT REPLACEMENT CHARACTER, the first design): the system font
//!   provider finds it in a system font, so the rasterizer is never asked
//!   and the advance is that font's (0 on macOS).
//!
//! Usage: `egui_strut_probe [width]` -> lines `U+0091 advance=<pt> requested=<pt>`
//! and `U+FFFC advance=<pt> requested=<pt>`.

use eframe::egui::{self, Color32, FontId, TextFormat, text::LayoutJob};
use gsdv_gui::math_strut::{STRUT_CHAR, strut_family, strut_rasterizer, strut_width};
use std::sync::Arc;

/// Lays out `a<chr>b` with `chr` in the strut family at font size `width`
/// and returns `chr`'s advance in points.
/// Example: `advance(&ctx, '\u{91}', 37.25)` -> `37.25`.
fn advance(ctx: &egui::Context, chr: char, width: f32) -> f32 {
    let mut found = None;
    let mut output = ctx.run_ui(Default::default(), |ui| {
        let mut job = LayoutJob::default();
        job.append(
            "a",
            0.0,
            TextFormat::simple(FontId::proportional(15.0), Color32::WHITE),
        );
        job.append(
            &chr.to_string(),
            0.0,
            TextFormat {
                font_id: FontId::new(width, strut_family()),
                line_height: Some(20.0),
                ..Default::default()
            },
        );
        job.append(
            "b",
            0.0,
            TextFormat::simple(FontId::proportional(15.0), Color32::WHITE),
        );
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        found = galley
            .rows
            .iter()
            .flat_map(|row| row.glyphs.iter())
            .find(|glyph| glyph.chr == chr)
            .map(|glyph| glyph.advance_width);
    });
    // No renderer: the glyph atlas updates are not uploaded anywhere.
    output.textures_delta.clear();
    found.unwrap_or(f32::NAN)
}

/// Prints the advances of U+0091 and U+FFFC. Example: `egui_strut_probe 37.25`.
fn main() {
    let width = strut_width(
        std::env::args()
            .nth(1)
            .and_then(|arg| arg.parse().ok())
            .unwrap_or(37.25),
    );
    let ctx = egui::Context::default();
    ctx.add_font_provider(Arc::new(
        egui_system_font_provider::SystemFontProvider::new(),
    ));
    ctx.add_glyph_rasterizer(strut_rasterizer());
    for (name, chr) in [("U+0091", STRUT_CHAR), ("U+FFFC", '\u{FFFC}')] {
        println!(
            "{name} advance={:.4} requested={width:.4}",
            advance(&ctx, chr, width)
        );
    }
}
