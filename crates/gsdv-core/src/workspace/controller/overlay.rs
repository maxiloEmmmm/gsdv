use super::*;
/// Shared overlay operations for a workspace event loop.
pub trait OverlayActions: WorkspaceHost {
    /// Find the presented instance of a kind, e.g. Quick in the active workspace.
    fn visible_layer(
        &self,
        kind: LayerKind,
    ) -> Option<(uiloop::OverlayId, &ScopedLayer<Self::Overlay>)> {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        self.overlays.top_matching(|entry| {
            entry.layer.kind() == kind
                && (entry.owner.is_none() || entry.owner.as_ref() == workspace)
        })
    }
    /// Read the active instance payload, e.g. a Help dialog.
    fn layer(&self, kind: LayerKind) -> Option<&AppLayer<Self::Overlay>> {
        self.visible_layer(kind).map(|(_, entry)| &entry.layer)
    }
    /// Address a close event to the exact instance visible at click time.
    fn layer_id(&self, kind: LayerKind) -> Option<uiloop::OverlayId> {
        self.visible_layer(kind).map(|(id, _)| id)
    }
    /// Insert a window-wide instance, e.g. a timed toast.
    fn push_global_layer(&mut self, layer: AppLayer<Self::Overlay>) -> uiloop::OverlayId {
        self.overlays.push(ScopedLayer { owner: None, layer })
    }
    /// Replace a singleton in its scope, e.g. open a new Help instance or close the drawer.
    fn set_layer(&mut self, kind: LayerKind, layer: Option<AppLayer<Self::Overlay>>) {
        if let Some(id) = self.layer_id(kind) {
            self.overlays.remove(id);
        }
        if let Some(layer) = layer {
            debug_assert_eq!(kind, layer.kind());
            let owner = match kind {
                LayerKind::Notifications
                | LayerKind::ExtraTools
                | LayerKind::ImageGallery
                | LayerKind::Pomodoro
                | LayerKind::WorkspaceActions
                | LayerKind::Toast => None,
                _ => self.current_workspace().map(|ws| ws.path.clone()),
            };
            self.overlays.push(ScopedLayer { owner, layer });
        }
    }
    /// Drop all instances of one kind, e.g. dismiss workspace terminal drawers for spotlight.
    fn clear_layer_kind(&mut self, kind: LayerKind) {
        self.overlays.retain(|_, entry| entry.layer.kind() != kind);
    }
    /// Pick the last visible interactive instance, e.g. skip a toast above a confirmation.
    fn top_input_layer(&self) -> Option<(uiloop::OverlayId, LayerKind)> {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        self.overlays
            .top_matching(|entry| {
                !matches!(
                    entry.layer.kind(),
                    LayerKind::Pomodoro | LayerKind::Toast | LayerKind::WorkspaceActions
                ) && (entry.owner.is_none() || entry.owner.as_ref() == workspace)
            })
            .map(|(id, entry)| (id, entry.layer.kind()))
    }
}
impl<H: WorkspaceHost> OverlayActions for H {}
