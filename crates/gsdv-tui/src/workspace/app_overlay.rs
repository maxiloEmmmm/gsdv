//! Root-owned overlay order and workspace visibility for the desktop host.
use super::*;

impl WorkspaceApp {
    /// Apply a close from a widget or Escape; an event from a replaced instance is stale.
    pub(super) fn close_overlay(&mut self, id: uiloop::OverlayId) {
        let Some((top, kind)) = self.top_input_layer() else {
            return;
        };
        if id != top {
            return;
        }
        match kind {
            LayerKind::Native => {
                self.common.overlays.remove(id);
            }
            LayerKind::LivePanel => self.hide_live_panel_modal(),
            LayerKind::App => self.set_active_app_dialog(None),
            LayerKind::Quick => self.set_workflow_quick_overlay_dialog(None),
            LayerKind::Notifications => self.close_notifications_restoring_route(),
            LayerKind::ImageGallery => self.close_image_gallery(id),
            LayerKind::ExtraTools => self.close_extra_tools(),
            LayerKind::Terminal | LayerKind::Helix => self.set_layer(kind, None),
            LayerKind::Pomodoro | LayerKind::WorkspaceActions | LayerKind::Toast => {}
        }
    }
}

pub(super) use shared::overlay::*;
