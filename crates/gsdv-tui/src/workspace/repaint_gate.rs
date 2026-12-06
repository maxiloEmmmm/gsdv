//! A terminal batch wakes on its event queue and sets deadlines with uiloop.
use super::frontend::FrontendWake;

#[derive(Clone)]
pub(crate) struct RepaintController;
impl RepaintController {
    /// Wake the terminal loop after a background state change.
    pub(crate) fn request_repaint(&self, wake: &FrontendWake) {
        wake.request_repaint();
    }
}
