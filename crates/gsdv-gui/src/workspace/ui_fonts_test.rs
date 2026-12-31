use super::*;

/// 只在像素少的屏幕上让字对齐像素（Mac 上从不），换屏时重做一次，字体本身不变。
#[test]
fn glyphs_are_fitted_only_on_sparse_screens() {
    assert!(fitted(1.0, false) && fitted(1.25, false));
    assert!(!fitted(1.5, false) && !fitted(2.0, false) && !fitted(1.0, true));

    let ctx = egui::Context::default();
    let mac = cfg!(target_os = "macos");
    let now = |ctx: &egui::Context| {
        ctx.data(|data| data.get_temp::<Applied>(applied_id()))
            .expect("applied")
            .fitted
    };
    apply(&ctx, FontDefinitions::default());
    assert_eq!(now(&ctx), !mac, "scale 1");
    let frame = |ctx: &egui::Context, scale: f32| {
        ctx.set_pixels_per_point(scale);
        for _ in 0..2 {
            let mut output = ctx.run_ui(Default::default(), |ui| follow_screen(ui.ctx()));
            output.textures_delta.clear();
        }
    };
    frame(&ctx, 2.0);
    assert!(!now(&ctx), "a dense screen");
    frame(&ctx, 1.0);
    assert_eq!(now(&ctx), !mac, "back");

    let fonts = FontDefinitions::default();
    let fit = fit(&fonts);
    assert_eq!(fit.families, fonts.families);
    assert!(
        fit.font_data
            .values()
            .all(|data| data.tweak.subpixel_binning == Some(false))
    );
}
