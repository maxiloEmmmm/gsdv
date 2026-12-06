use super::frontend::FrontendWake;
pub use gsdv_core::workspace::palette::*;
/// Apply a workspace theme, e.g. choosing Light updates terminal colors.
pub fn set_mode(_: &FrontendWake, mode: ThemeMode) {
    gsdv_core::workspace::palette::set_mode(mode);
}
