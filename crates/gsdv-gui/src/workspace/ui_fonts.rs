//! What makes the text of the app sharp and of a normal weight: the interface font of the system in
//! front of egui's own, which is a light one, and glyphs fitted to the pixels of a screen that has
//! few of them. What the user picked in the settings is not touched.
use super::bold_fonts::{Face, face, first_installed};
use eframe::egui::{
    self, FontData, FontDefinitions,
    epaint::text::{HintingTarget, SmoothHinting},
};
use std::sync::{Arc, OnceLock};

/// Physical pixels per point under which glyphs are fitted to the pixels. Above it a stem is about
/// three pixels wide and the outline's own proportions read better.
const DENSE: f32 = 1.5;

/// The weight of normal text asked of a variable font.
pub(super) const REGULAR: f32 = 400.0;

/// Interface fonts of the systems, the best first; their bold faces are in the same order in
/// [`super::bold_fonts`].
const LATIN: &[Face] = &[
    face("sfns.ttf"),
    face("segoeui.ttf"),
    face("notosans-regular.ttf"),
    face("notosans[wght].ttf"),
    face("ubuntu-r.ttf"),
    face("ubuntu-regular.ttf"),
    face("ubuntu[wdth,wght].ttf"),
    face("dejavusans.ttf"),
    face("liberationsans-regular.ttf"),
];

/// The interface font installed here, None when the system has none known. Example: Fedora -> Noto
/// Sans; macOS -> SF at weight 400.
pub(super) fn latin() -> Option<Arc<FontData>> {
    static FONT: OnceLock<Option<Arc<FontData>>> = OnceLock::new();
    FONT.get_or_init(|| first_installed(LATIN, REGULAR)).clone()
}

/// What was given to egui and how, kept in its context so that another screen can change it.
#[derive(Clone)]
struct Applied {
    /// The fonts as they were built.
    fonts: Arc<FontDefinitions>,
    /// Their glyphs are fitted to the pixels.
    fitted: bool,
}

/// Where the context keeps [`Applied`].
fn applied_id() -> egui::Id {
    egui::Id::unique("applied-ui-fonts")
}

/// Whether glyphs are fitted to the pixels of a screen with `scale` pixels per point; on a Mac never:
/// text is not hinted there, and the letters of SF stand unevenly on whole pixels. Example: a 27"
/// 2560x1440 at scale 1 -> true; at 2 -> false.
fn fitted(scale: f32, mac: bool) -> bool {
    scale < DENSE && !mac
}

/// [`fitted`] for the screen the window of `ctx` is on.
fn sparse(ctx: &egui::Context) -> bool {
    fitted(ctx.pixels_per_point(), cfg!(target_os = "macos"))
}

/// Use `fonts` from the next frame on, fitted to the screen the window is on.
pub(super) fn apply(ctx: &egui::Context, fonts: FontDefinitions) {
    let applied = Applied {
        fonts: Arc::new(fonts),
        fitted: sparse(ctx),
    };
    give(ctx, applied);
}

/// The window may have moved to a screen of another density: then the glyphs are made anew. Example:
/// from a Mac's own screen (2) to an external one (1) -> once; every other frame -> nothing.
pub(super) fn follow_screen(ctx: &egui::Context) {
    let applied = ctx.data(|data| data.get_temp::<Applied>(applied_id()));
    if let Some(applied) = applied.filter(|applied| applied.fitted != sparse(ctx)) {
        let fitted = !applied.fitted;
        give(ctx, Applied { fitted, ..applied });
    }
}

/// Hand the fonts to egui and remember them.
fn give(ctx: &egui::Context, applied: Applied) {
    let fonts = match applied.fitted {
        true => fit(&applied.fonts),
        false => (*applied.fonts).clone(),
    };
    ctx.data_mut(|data| data.insert_temp(applied_id(), applied));
    ctx.set_fonts(fonts);
}

/// The same fonts with each glyph on whole pixels and its stems fitted to them: egui's default puts
/// glyphs at quarters of a pixel and hints only up and down, so an upright stem of one pixel is
/// spread over two grey ones.
fn fit(fonts: &FontDefinitions) -> FontDefinitions {
    let mut fonts = fonts.clone();
    for data in fonts.font_data.values_mut() {
        let data = Arc::make_mut(data);
        data.tweak.subpixel_binning = Some(false);
        data.tweak.hinting_target = HintingTarget::Smooth(SmoothHinting {
            preserve_linear_metrics: false,
            ..SmoothHinting::default()
        });
    }
    fonts
}

#[cfg(test)]
#[path = "ui_fonts_test.rs"]
mod ui_fonts_test;
