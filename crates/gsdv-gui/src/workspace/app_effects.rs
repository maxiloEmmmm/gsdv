//! Desktop execution of the effects core transitions leave behind.
//!
//! Runs in the AppEvent drain right after each event and once at frame end, so no
//! frame is painted between a core transition and its desktop tail.

use super::*;
use shared::{Effect, NmkNoticeKind};

impl GsdvGuiApp {
    /// Apply every pending core effect to the desktop state, oldest first.
    ///
    /// Example: `NmkModels("/r")` while `/r` is active -> NMK model dialog opens.
    pub(super) fn apply_effects(&mut self, ctx: &egui::Context) {
        for effect in self.common.take_effects() {
            match effect {
                Effect::NmkNotice {
                    path,
                    message,
                    kind: NmkNoticeKind::EntryError,
                } => {
                    self.common.overlays.push(ScopedLayer {
                        owner: Some(path),
                        layer: AppLayer::App(AppDialog::Message {
                            title: "NMK".into(),
                            message,
                        }),
                    });
                }
                Effect::NmkNotice {
                    path,
                    message,
                    kind: NmkNoticeKind::EngineUnavailable,
                } => {
                    let name = path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_default();
                    self.push_toast(format!("NMK · {name}: {message}"), ToastLevel::Error);
                }
                Effect::Theme(mode) => theme::set_mode(ctx, mode),
                Effect::WakeAfter(delay) => self.schedule_timed_update(ctx, delay),
                Effect::CheckChartFiles(mode) => self.chart_deps.check(mode),
                Effect::WorkspaceOpened(_) => {
                    self.spawn_runtime_fonts_apply_task(ctx, self.font_settings.clone())
                }
                Effect::WorkspaceReset(ws) | Effect::WorkspaceClosed { ws, .. } => {
                    self.outline_tree_rects.remove(&ws);
                    self.docs.remove(&ws);
                    self.outline_favorites_only.remove(&ws);
                    self.pending_markdown_reparse.remove(&ws);
                    self.pending_markdown_outline_collapse.remove(&ws);
                }
                Effect::NmkModels(path) => {
                    if let Some(ws) = self.current_workspace().filter(|ws| ws.path == path) {
                        self.set_active_app_dialog(Some(AppDialog::NmkWorkspaceModels {
                            path,
                            models: ws.nmk.models.clone(),
                            defaults: self.common.workspace.nmk_defaults.clone(),
                            column_text: String::new(),
                        }));
                    }
                }
            }
        }
    }
}
