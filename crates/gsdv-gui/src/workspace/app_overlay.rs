//! Root-owned overlay order and workspace visibility for the desktop host.
use super::*;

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
    /// Apply a close from a widget or Escape; an event from a replaced instance is stale.
    pub(super) fn close_overlay(&mut self, id: uiloop::OverlayId) {
        let Some((top, kind)) = self.top_input_layer() else {
            return;
        };
        if id != top {
            return;
        }
        match kind {
            LayerKind::Native => {}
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

    /// Project opening order into Ant popup slots, e.g. a confirm above a drawer and its dropdown.
    fn overlay_z_index(&self, id: uiloop::OverlayId) -> i32 {
        let rank = self
            .common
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
        } else if self.common.rail_collapsed {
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
            .common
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
                LayerKind::Native => {}
                LayerKind::LivePanel => self.paint_live_panel_modal(ctx),
                LayerKind::App => self.app_dialog(ctx),
                LayerKind::Quick => self.quick_dialog(ctx),
                LayerKind::Terminal => self.workspace_terminal_overlay(ctx),
                LayerKind::Helix => self.helix_overlay(ctx),
                LayerKind::Notifications => self.notification_overlay(ctx),
                LayerKind::ImageGallery => self.image_gallery_overlay(ctx),
                LayerKind::ExtraTools => self.extra_tools_dialog(ctx),
                LayerKind::Pomodoro => self.paint_pomodoro_overlay(ctx),
                LayerKind::WorkspaceActions => self.fullscreen_workspace_action_overlay(ctx),
                LayerKind::Toast => {}
            }
        }
    }
}

pub(super) use shared::overlay::*;
