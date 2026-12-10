use super::*;
/// Shared overlay operations for a workspace event loop.
pub trait OverlayActions: WorkspaceHost {
    /// Find the presented instance of a kind, e.g. Quick in the active workspace.
    fn visible_layer(&self, kind: LayerKind) -> Option<(uiloop::OverlayId, &ScopedLayer)> {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        self.overlays.top_matching(|entry| {
            entry.layer.kind() == kind
                && (entry.owner.is_none() || entry.owner.as_ref() == workspace)
        })
    }
    /// Read the active instance payload, e.g. a Help dialog.
    fn layer(&self, kind: LayerKind) -> Option<&AppLayer> {
        self.visible_layer(kind).map(|(_, entry)| &entry.layer)
    }
    /// Address a close event to the exact instance visible at click time.
    fn layer_id(&self, kind: LayerKind) -> Option<uiloop::OverlayId> {
        self.visible_layer(kind).map(|(id, _)| id)
    }
    /// Insert a window-wide instance, e.g. a timed toast.
    fn push_global_layer(&mut self, layer: AppLayer) -> uiloop::OverlayId {
        self.overlays.push(ScopedLayer { owner: None, layer })
    }
    /// Replace a singleton in its scope, e.g. open a new Help instance or close the drawer.
    fn set_layer(&mut self, kind: LayerKind, layer: Option<AppLayer>) {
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
    /// Layers in scope that take this frontend's input, bottom to top.
    ///
    /// A layer counts when it is window-wide or owned by the current workspace and its kind is in
    /// the frontend mask; Pomodoro counts only while the enabled clock is in a rest phase.
    /// Example: TUI with a form under a gallery -> `[(7, Native), (9, ImageGallery)]`.
    fn input_layers_in_scope(
        &self,
    ) -> impl DoubleEndedIterator<Item = (uiloop::OverlayId, LayerKind)> + '_ {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        let mask = self.input_layers;
        let resting = self.runtime_settings.pomodoro_enabled
            && matches!(
                self.pomodoro.phase,
                PomodoroPhase::WaitingForRestQuiet
                    | PomodoroPhase::Resting
                    | PomodoroPhase::ReadyToWork
            );
        self.overlays.iter().filter_map(move |(id, entry)| {
            if entry.owner.is_some() && entry.owner.as_ref() != workspace {
                return None;
            }
            let kind = entry.layer.kind();
            (mask.has(kind) && (kind != LayerKind::Pomodoro || resting)).then_some((id, kind))
        })
    }
    /// Pick the last visible interactive instance, e.g. skip a toast above a confirmation.
    fn top_input_layer(&self) -> Option<(uiloop::OverlayId, LayerKind)> {
        self.input_layers_in_scope().next_back()
    }
    /// Apply a close from a widget or Escape; an event from a replaced instance is stale.
    ///
    /// Example: Escape on the topmost Help dialog (id 9) -> `close_overlay(9)` removes it.
    fn close_overlay(&mut self, id: uiloop::OverlayId) {
        let Some((top, kind)) = self.top_input_layer() else {
            return;
        };
        if id != top {
            return;
        }
        match kind {
            LayerKind::Native => {
                self.overlays.remove(id);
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
    /// Drop the layers of a closing workspace and retarget App dialogs that name a rail index.
    ///
    /// Native payloads are frontend-typed: the frontend retargets them on `WorkspaceClosed`.
    /// Example: closing index 0 -> a rename dialog for index 2 now targets index 1.
    fn forget_workspace_overlays(&mut self, removed: usize, path: &Path) {
        self.overlays.retain_mut(|_, entry| {
            if entry.owner.as_deref() == Some(path) {
                return false;
            }
            if let AppLayer::App(dialog) = &mut entry.layer
                && let Some(target) = dialog.workspace_target_mut()
            {
                if *target == removed {
                    return false;
                }
                if *target > removed {
                    *target -= 1;
                }
            }
            true
        });
    }
}
impl<H: WorkspaceHost> OverlayActions for H {}
