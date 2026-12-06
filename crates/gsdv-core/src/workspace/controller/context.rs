//! Window wake and desktop clipboard callbacks for workspace jobs.
use std::sync::Arc;
/// Native operations captured when a window attaches.
#[derive(Clone)]
pub struct FrontendWake {
    /// Schedule a frame on the native event loop.
    pub repaint: Arc<dyn Fn() + Send + Sync>,
    /// Copy a value to the native clipboard.
    pub copy: Arc<dyn Fn(String) + Send + Sync>,
}
impl FrontendWake {
    /// Wake after a background completion.
    pub fn request_repaint(&self) {
        (self.repaint)()
    }
    /// Copy a selected session, path or terminal text.
    pub fn copy_text(&self, text: String) {
        (self.copy)(text)
    }
}
