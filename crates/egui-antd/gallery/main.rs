use egui_antd::gallery::{self as ui, Gallery};

/// Open the interactive component gallery. Example: `cargo run --features gallery --bin antd-gallery`.
fn main() -> eframe::Result {
    let app = match std::env::args().nth(1) {
        Some(slug) if ui::catalog::component(&slug).is_some() => Gallery::for_component(&slug),
        _ => Gallery::new(),
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([740.0, 610.0])
            .with_min_inner_size([390.0, 350.0]),
        ..eframe::NativeOptions::default()
    };
    eframe::run_native(
        "Ant Design for egui",
        options,
        Box::new(move |context| {
            context.egui_ctx.set_theme(egui::Theme::Light);
            ui::configure_gallery_fonts(&context.egui_ctx);
            #[cfg(feature = "devtools")]
            let app = match std::env::var("EGUI_KIT_DEVTOOLS_ADDR") {
                Ok(addr) => app.with_inspector(&context.egui_ctx, addr.parse()?)?,
                Err(std::env::VarError::NotPresent) => app,
                Err(e) => return Err(e.into()),
            };
            Ok(Box::new(app.with_navigation()))
        }),
    )
}
