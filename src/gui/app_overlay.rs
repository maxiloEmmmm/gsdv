//! Root-owned overlay order and workspace visibility for the desktop host.
use super::*;

/// Payload for one open instance. Example: App(Help) above a Terminal drawer.
pub(super) enum AppLayer {
    /// Terminal-only menu, entry form or confirmation.
    Tui(Box<tui_runtime::TuiOverlay>),
    /// Application modal and its editable state.
    App(AppDialog),
    /// Child confirmation of the workflow modal.
    Quick(AppDialog),
    /// Reviewer modal and its editable state.
    Reviewer(ReviewerDialog),
    /// Workspace terminal drawer.
    Terminal,
    /// Reviewer editor drawer.
    Helix,
    /// Window-wide notification drawer.
    Notifications,
    /// Window-wide image viewer, shared with the terminal frontend.
    ImageGallery(local_image::ImageGalleryState),
    /// External tools drawer.
    ExtraTools,
    /// Translation preview anchored to the active Agent composer.
    AgentTranslation {
        /// Slot whose draft is being translated, including in Spotlight.
        slot: AgentSlotId,
        /// Pending text, translated response, or backend error.
        message: String,
    },
    /// Window-wide work warning or rest animation.
    Pomodoro(app_pomodoro::PomodoroOverlay),
    /// Foreground live panel in this workspace.
    LivePanel(String),
    /// Shortcut toolbar displayed while Alt is held in the desktop shell.
    WorkspaceActions,
    /// Timed message which passes input to underlying layers.
    Toast(Toast),
}

/// Presentation kind for selecting a renderer and its input behavior.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub(super) enum LayerKind {
    /// Interactive terminal frontend overlay.
    Tui,
    /// Main modal.
    App,
    /// Workflow child modal.
    Quick,
    /// Reviewer modal.
    Reviewer,
    /// Terminal drawer.
    Terminal,
    /// Helix drawer.
    Helix,
    /// Notification drawer.
    Notifications,
    /// Image viewer.
    ImageGallery,
    /// External tools drawer.
    ExtraTools,
    /// Passive translation preview.
    AgentTranslation,
    /// Passive Pomodoro animation.
    Pomodoro,
    /// Live panel using modal placement.
    LivePanel,
    /// Fullscreen actions with pointer interaction and keyboard passthrough.
    WorkspaceActions,
    /// Passive toast.
    Toast,
}

impl AppLayer {
    /// Select the view for this instance, e.g. App(Help) -> App.
    pub(super) fn kind(&self) -> LayerKind {
        match self {
            Self::Tui(_) => LayerKind::Tui,
            Self::App(_) => LayerKind::App,
            Self::Quick(_) => LayerKind::Quick,
            Self::Reviewer(_) => LayerKind::Reviewer,
            Self::Terminal => LayerKind::Terminal,
            Self::Helix => LayerKind::Helix,
            Self::Notifications => LayerKind::Notifications,
            Self::ImageGallery(_) => LayerKind::ImageGallery,
            Self::ExtraTools => LayerKind::ExtraTools,
            Self::AgentTranslation { .. } => LayerKind::AgentTranslation,
            Self::Pomodoro(_) => LayerKind::Pomodoro,
            Self::LivePanel(_) => LayerKind::LivePanel,
            Self::WorkspaceActions => LayerKind::WorkspaceActions,
            Self::Toast(_) => LayerKind::Toast,
        }
    }
}

/// One window-global or workspace-local instance, e.g. a confirmation in workspace A.
pub(super) struct ScopedLayer {
    /// Workspace root for local instances, or None for the whole window / empty window.
    pub(super) owner: Option<PathBuf>,
    /// Instance data, including modal drafts.
    pub(super) layer: AppLayer,
}

/// Identity and input ownership copied before a modal draws mutable business content.
pub(super) struct AppModal {
    /// Stable area identity for this one stack entry.
    id: egui::Id,
    /// Host stack order, also inherited by popups opened inside this modal.
    z: i32,
    /// Only the top interactive instance accepts input.
    active: bool,
}

impl AppModal {
    /// Use action-only dismissal for business dialogs. Example: Cancel -> DialogAction.
    pub(super) fn actions_only() -> egui_antd::DialogOptions<'static> {
        egui_antd::DialogOptions {
            close_label: None,
            mask_closable: false,
            ..Default::default()
        }
    }

    /// Show the modal and report whether it remains open. Example: gallery close -> false.
    pub(super) fn show(
        self,
        ctx: &egui::Context,
        title: &str,
        size: Vec2,
        options: egui_antd::DialogOptions<'_>,
        content: impl FnOnce(&mut Ui),
    ) -> bool {
        let mut open = true;
        let options = egui_antd::DialogOptions {
            size: size.x,
            centered: true,
            keyboard: false,
            mask_closable: options.mask_closable && self.active,
            close_label: options.close_label,
            close_disabled: !self.active,
            // Routes unmount in the drain. Skip retained exit snapshots when the host removes a layer.
            modal_motion: false,
            restore_focus: false,
            ..options
        };
        egui_antd::with_popup_z_index(ctx, egui_antd::PopupType::Modal, self.z, || {
            egui_antd::modal_with(ctx, self.id, &mut open, title, options, |ui| {
                // The Ant header and body share their parent Ui. Resizing that parent
                // rewinds its cursor into the header; allocate a separate bounded body.
                let chrome = if title.is_empty() { 42.0 } else { 80.0 };
                let height = (size.y.min(ctx.content_rect().height() - 16.0) - chrome).max(1.0);
                let body_size = Vec2::new(ui.available_width(), height);
                ui.allocate_ui_with_layout(body_size, Layout::top_down(Align::Min), |body| {
                    body.set_min_size(body_size);
                    if !self.active {
                        body.disable();
                    }
                    content(body);
                });
            });
        });
        open
    }
}

impl GsdvGuiApp {
    /// Find the presented instance of a kind, e.g. Quick in the active workspace.
    pub(super) fn visible_layer(
        &self,
        kind: LayerKind,
    ) -> Option<(uiloop::OverlayId, &ScopedLayer)> {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        self.overlays.top_matching(|entry| {
            entry.layer.kind() == kind
                && (entry.owner.is_none() || entry.owner.as_ref() == workspace)
        })
    }

    /// Read the active instance payload, e.g. a Help dialog.
    pub(super) fn layer(&self, kind: LayerKind) -> Option<&AppLayer> {
        self.visible_layer(kind).map(|(_, entry)| &entry.layer)
    }

    /// Address a close event to the exact instance visible at click time.
    pub(super) fn layer_id(&self, kind: LayerKind) -> Option<uiloop::OverlayId> {
        self.visible_layer(kind).map(|(id, _)| id)
    }

    /// Insert a window-wide instance, e.g. a timed toast.
    pub(super) fn push_global_layer(&mut self, layer: AppLayer) -> uiloop::OverlayId {
        self.overlays.push(ScopedLayer { owner: None, layer })
    }

    /// Replace a singleton in its scope, e.g. open a new Help instance or close the drawer.
    pub(super) fn set_layer(&mut self, kind: LayerKind, layer: Option<AppLayer>) {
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
    pub(super) fn clear_layer_kind(&mut self, kind: LayerKind) {
        self.overlays.retain(|_, entry| entry.layer.kind() != kind);
    }

    /// Pick the last visible interactive instance, e.g. skip a toast above a confirmation.
    pub(super) fn top_input_layer(&self) -> Option<(uiloop::OverlayId, LayerKind)> {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        self.overlays
            .top_matching(|entry| {
                !matches!(
                    entry.layer.kind(),
                    LayerKind::Pomodoro
                        | LayerKind::Toast
                        | LayerKind::AgentTranslation
                        | LayerKind::WorkspaceActions
                ) && (entry.owner.is_none() || entry.owner.as_ref() == workspace)
            })
            .map(|(id, entry)| (id, entry.layer.kind()))
    }

    /// Apply a close from a widget or Escape; an event from a replaced instance is stale.
    pub(super) fn close_overlay(&mut self, id: uiloop::OverlayId) {
        let Some((top, kind)) = self.top_input_layer() else {
            return;
        };
        if id != top {
            return;
        }
        match kind {
            LayerKind::Tui => {
                self.overlays.remove(id);
            }
            LayerKind::LivePanel => self.hide_live_panel_modal(),
            LayerKind::App => self.set_active_app_dialog(None),
            LayerKind::Quick => self.set_workflow_quick_overlay_dialog(None),
            LayerKind::Reviewer => self.set_active_reviewer_dialog(None),
            LayerKind::Notifications => self.close_notifications_restoring_route(),
            LayerKind::ImageGallery => self.close_image_gallery(id),
            LayerKind::ExtraTools => self.close_extra_tools(),
            LayerKind::Terminal | LayerKind::Helix => self.set_layer(kind, None),
            LayerKind::Pomodoro
            | LayerKind::AgentTranslation
            | LayerKind::WorkspaceActions
            | LayerKind::Toast => {}
        }
    }

    /// Project opening order into Ant popup slots, e.g. a confirm above a drawer and its dropdown.
    fn overlay_z_index(&self, id: uiloop::OverlayId) -> i32 {
        let rank = self
            .overlays
            .iter()
            .position(|(entry, _)| entry == id)
            .unwrap_or_default();
        1000 + rank as i32 * 200
    }

    /// Bind a modal to the host stack before drawing it. Example: Quick above Workflow.
    pub(super) fn ant_modal(&self, id: uiloop::OverlayId) -> AppModal {
        AppModal {
            id: egui::Id::unique(("gsdv-dialog", id)),
            z: self.overlay_z_index(id),
            active: self.top_input_layer().is_some_and(|(top, _)| top == id),
        }
    }

    /// Dock a drawer between the workspace rail and footer. Example: terminal -> finite PTY viewport.
    pub(super) fn workspace_drawer(
        &mut self,
        ctx: &egui::Context,
        kind: LayerKind,
        content: impl FnOnce(&mut Self, &mut Ui),
    ) {
        let Some(id) = self.layer_id(kind) else {
            return;
        };
        let screen = ctx.content_rect();
        let rail_width = if self.app_fullscreen && kind != LayerKind::ExtraTools {
            0.0
        } else if self.rail_collapsed {
            COMPACT_WORKSPACE_RAIL_WIDTH
        } else {
            WORKSPACE_RAIL_WIDTH
        };
        let size = Vec2::new(
            (screen.width() - rail_width).max(1.0),
            (screen.height() - BOTTOM_BAR_HEIGHT).max(1.0),
        );
        let bounds = Rect::from_min_size(egui::pos2(screen.right() - size.x, screen.top()), size);
        let active = self.top_input_layer() == Some((id, kind));
        let mut open = true;
        let options = egui_antd::DialogOptions {
            size: size.x,
            mask: false,
            mask_closable: false,
            keyboard: false,
            close_label: None,
            restore_focus: false,
            // Terminal cells are live and may fill the entire viewport; avoid copying their shapes.
            drawer_motion: false,
            ..Default::default()
        };
        let presentation = egui_antd::DrawerPresentation {
            container: Some(bounds),
            style: egui_antd::DrawerStyle {
                body_padding: Some(Margin::same(10)),
                ..Default::default()
            },
            ..Default::default()
        };
        egui_antd::with_popup_z_index(
            ctx,
            egui_antd::PopupType::Drawer,
            self.overlay_z_index(id),
            || {
                egui_antd::drawer_presented(
                    ctx,
                    egui::Id::unique(("gsdv-drawer", id)),
                    &mut open,
                    "",
                    egui_antd::DrawerPlacement::Right,
                    options,
                    presentation,
                    |ui| {
                        if !active {
                            ui.disable();
                        }
                        content(self, ui);
                    },
                );
            },
        );
    }

    /// Paint visible interactive layers in their opening order, e.g. drawer then confirmation.
    pub(super) fn paint_layers(&mut self, ctx: &egui::Context) {
        let workspace = self.current_workspace().map(|ws| &ws.path);
        // Copy only the discriminants; Leave editable modal payloads on their owning instances.
        let kinds: Vec<_> = self
            .overlays
            .iter()
            .filter_map(|(_, entry)| {
                let kind = entry.layer.kind();
                (kind != LayerKind::Toast
                    && (entry.owner.is_none() || entry.owner.as_ref() == workspace))
                    .then_some(kind)
            })
            .collect();
        for kind in kinds {
            match kind {
                LayerKind::Tui => {}
                LayerKind::LivePanel => self.paint_live_panel_modal(ctx),
                LayerKind::App => self.app_dialog(ctx),
                LayerKind::Quick => self.quick_dialog(ctx),
                LayerKind::Reviewer => self.reviewer_dialog(ctx),
                LayerKind::Terminal => self.workspace_terminal_overlay(ctx),
                LayerKind::Helix => self.reviewer_helix_overlay(ctx),
                LayerKind::Notifications => self.notification_overlay(ctx),
                LayerKind::ImageGallery => self.image_gallery_overlay(ctx),
                LayerKind::ExtraTools => self.extra_tools_dialog(ctx),
                LayerKind::AgentTranslation => self.agent_input_translation_popup(ctx),
                LayerKind::Pomodoro => self.paint_pomodoro_overlay(ctx),
                LayerKind::WorkspaceActions => self.fullscreen_workspace_action_overlay(ctx),
                LayerKind::Toast => {}
            }
        }
    }
}
