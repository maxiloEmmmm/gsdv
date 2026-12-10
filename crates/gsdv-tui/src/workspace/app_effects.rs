//! Terminal execution of the effects core transitions leave behind.
//!
//! Runs in the TUI loop right after each event and once per batch and frame, so no
//! frame is drawn between a core transition and its terminal tail.

use super::*;
use shared::{Effect, NmkNoticeKind};

impl WorkspaceApp {
    /// Apply every pending core effect to the terminal state, oldest first.
    ///
    /// Example: `NmkNotice("/r", "git too old")` while `/r` is open -> dismissable confirm layer.
    pub(super) fn apply_effects(&mut self, ctx: &FrontendWake) {
        for effect in self.common.take_effects() {
            match effect {
                // The TUI paints no toasts: both kinds get the same dismissable notice; the
                // Agents view goes on behind it.
                Effect::NmkNotice {
                    path,
                    message,
                    kind: NmkNoticeKind::EntryError | NmkNoticeKind::EngineUnavailable,
                } => {
                    if self.common.workspace.slot_index_by_path(&path).is_some() {
                        self.common.overlays.push(ScopedLayer {
                            owner: Some(path),
                            layer: tui_runtime::TuiOverlay::nmk_entry_error(message),
                        });
                    }
                }
                Effect::NmkModels(path) => self.open_nmk_settings_table(&path),
                Effect::Theme(mode) => theme::set_mode(ctx, mode),
                // TuiLoop::batch_end registers pending deadlines with uiloop.
                Effect::WakeAfter(_) => {}
                Effect::CheckChartFiles(mode) => self.chart_deps.check(mode),
                Effect::WorkspaceClosed { position, .. } => {
                    // Index-addressed native forms and confirmations follow the closed tab.
                    self.common
                        .overlays
                        .retain_mut(|_, entry| match &mut entry.layer {
                            AppLayer::Native(layer) => layer
                                .downcast_mut::<tui_runtime::TuiOverlay>()
                                .is_none_or(|overlay| overlay.forget_workspace(position)),
                            _ => true,
                        });
                }
                Effect::LoadDocument {
                    ws,
                    path,
                    absolute,
                    collapsed,
                } => self.spawn_document_load_task(ws, path, absolute, collapsed),
                // The terminal derives nothing per workspace or image that outlives a frame;
                // it paints pixels straight from the core cache.
                Effect::WorkspaceOpened(_)
                | Effect::WorkspaceReset(_)
                | Effect::DocumentReset(_)
                | Effect::ImageReady(_)
                | Effect::ImageEvicted(_) => {}
            }
        }
    }
}
