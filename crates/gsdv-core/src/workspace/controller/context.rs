//! Native window operations captured when a frontend attaches.
use crate::workspace::remote::RemoteClipboard;
use std::sync::Arc;
/// Writes decoded pixels to the native clipboard. Example: remote PNG -> desktop clipboard.
pub type CopyImage = Arc<dyn Fn(&image::RgbaImage) + Send + Sync>;
/// Native operations the frontend fills in at attach; jobs clone it to wake or copy later.
///
/// Example: GUI attach -> `repaint` wakes egui, `copy` writes the window clipboard.
#[derive(Clone)]
pub struct FrontendPort {
    /// Schedule a frame on the native event loop.
    pub repaint: Arc<dyn Fn() + Send + Sync>,
    /// Copy a value to the native clipboard.
    pub copy: Arc<dyn Fn(String) + Send + Sync>,
    /// Put an image on the native clipboard; `None` when the frontend cannot (TUI).
    pub copy_image: Option<CopyImage>,
    /// Clipboard owner for remote PNG attachments.
    pub clipboard: RemoteClipboard,
}
impl FrontendPort {
    /// Port of a controller with no frontend attached yet: every operation is a no-op.
    ///
    /// Example: a controller built in a test -> `request_repaint()` does nothing.
    pub fn detached() -> Self {
        Self {
            repaint: Arc::new(|| {}),
            copy: Arc::new(|_| {}),
            copy_image: None,
            clipboard: RemoteClipboard::Window,
        }
    }
    /// Wake after a background completion. Example: decode done -> one frame.
    pub fn request_repaint(&self) {
        (self.repaint)()
    }
    /// Copy a selected session, path or terminal text. Example: session id -> clipboard.
    pub fn copy_text(&self, text: String) {
        (self.copy)(text)
    }
}
