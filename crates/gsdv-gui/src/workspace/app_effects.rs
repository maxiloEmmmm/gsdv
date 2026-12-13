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
        let mut images_changed = false;
        for effect in self.ctl.take_effects() {
            match effect {
                Effect::ImageReady(path) => {
                    if let Some(decoded) = self.ctl.local_images.ready(&path) {
                        self.local_image_textures.upload(ctx, path, decoded);
                    }
                    images_changed = true;
                }
                Effect::ImageEvicted(path) => {
                    self.local_image_textures.remove(&path);
                    images_changed = true;
                }
                Effect::LoadDocument {
                    ws,
                    path,
                    absolute,
                    collapsed,
                } => self.spawn_document_load_task(ws, path, absolute, collapsed),
                Effect::DocumentReset(ws) => {
                    self.docs.remove(&ws);
                    self.pending_markdown_reparse.remove(&ws);
                    self.pending_markdown_outline_collapse.remove(&ws);
                }
                Effect::NmkNotice {
                    path,
                    message,
                    kind: NmkNoticeKind::EntryError,
                } => {
                    self.ctl.overlays.push(ScopedLayer {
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
                    self.ctl
                        .push_toast(format!("NMK · {name}: {message}"), ToastLevel::Error);
                }
                Effect::Theme(mode) => theme::set_mode(ctx, mode),
                // The store deadline is already in `next_update_delay`, which batch_end and
                // finish_update_frame hand to the event loop: no second wake-up path.
                Effect::WakeAfter(_) => {}
                Effect::CheckChartFiles(mode) => self.chart_deps.check(mode),
                Effect::WorkspaceOpened(_) => {
                    self.spawn_runtime_fonts_apply_task(self.font_settings.clone())
                }
                Effect::WorkspaceReset(ws) | Effect::WorkspaceClosed { ws, .. } => {
                    self.outline_tree_rects.remove(&ws);
                    self.docs.remove(&ws);
                    self.outline_favorites_only.remove(&ws);
                    self.pending_markdown_reparse.remove(&ws);
                    self.pending_markdown_outline_collapse.remove(&ws);
                }
                Effect::NmkModels(path) => {
                    if let Some(ws) = self.ctl.current_workspace().filter(|ws| ws.path == path) {
                        self.ctl
                            .set_active_app_dialog(Some(AppDialog::NmkWorkspaceModels {
                                path,
                                models: ws.nmk.models.clone(),
                                defaults: self.ctl.workspace.nmk_defaults.clone(),
                                column_text: String::new(),
                            }));
                    }
                }
            }
        }
        if images_changed {
            // Rendered Markdown holds texture references: re-decorate every document and the panel.
            for index in 0..self.ctl.workspace.slots.len() {
                self.decorate_document_images(index);
            }
            self.live_panel_view
                .decorate_markdown_images(local_image::LocalImages {
                    store: &self.ctl.local_images,
                    textures: &self.local_image_textures,
                });
        }
    }
}
