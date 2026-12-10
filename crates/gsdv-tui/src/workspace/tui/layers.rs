//! TUI projection of the application's overlay stack. Example: a gallery above an edited form.
use super::*;

impl WorkspaceApp {
    /// Layers understood by the terminal, bottom to top. Example: skip a work warning until rest.
    pub(super) fn tui_layers(
        &self,
    ) -> impl DoubleEndedIterator<Item = (uiloop::OverlayId, LayerKind)> + '_ {
        let workspace = self.current_workspace().map(|workspace| &workspace.path);
        self.common.overlays.iter().filter_map(move |(id, entry)| {
            if entry.owner.is_some() && entry.owner.as_ref() != workspace {
                return None;
            }
            let kind = entry.layer.kind();
            match kind {
                LayerKind::Native | LayerKind::LivePanel | LayerKind::ImageGallery => {
                    Some((id, kind))
                }
                LayerKind::Pomodoro
                    if self.common.runtime_settings.pomodoro_enabled
                        && matches!(
                            self.common.pomodoro.phase,
                            PomodoroPhase::WaitingForRestQuiet
                                | PomodoroPhase::Resting
                                | PomodoroPhase::ReadyToWork
                        ) =>
                {
                    Some((id, kind))
                }
                _ => None,
            }
        })
    }

    /// Top terminal overlay, e.g. a newly opened gallery covers a form.
    pub(in crate::workspace::app) fn tui_input_layer(
        &self,
    ) -> Option<(uiloop::OverlayId, LayerKind)> {
        self.tui_layers().next_back()
    }

    /// Read native TUI controls only when topmost, e.g. a toast does not hide a form.
    pub(super) fn tui_layer(&self) -> Option<&TuiLayer> {
        let (_, LayerKind::Native) = self.tui_input_layer()? else {
            return None;
        };
        match self.layer(LayerKind::Native)? {
            AppLayer::Native(layer) => layer.downcast_ref::<TuiOverlay>().map(|overlay| &overlay.0),
            _ => None,
        }
    }

    /// Read one editable native instance, e.g. paste into its active text field.
    pub(super) fn tui_layer_mut(&mut self, id: uiloop::OverlayId) -> Option<&mut TuiLayer> {
        match &mut self.common.overlays.get_mut(id)?.layer {
            AppLayer::Native(layer) => layer
                .downcast_mut::<TuiOverlay>()
                .map(|overlay| &mut overlay.0),
            _ => None,
        }
    }

    /// Push native controls at their opening position; global settings can cover a workspace menu.
    pub(super) fn open_tui_layer(&mut self, layer: TuiLayer) {
        let global = matches!(
            &layer,
            TuiLayer::Pomodoro
                | TuiLayer::DirectoryPicker(_)
                | TuiLayer::Form(FormDialog {
                    submit: FormSubmit::PomodoroSettings
                        | FormSubmit::NetworkSettings
                        | FormSubmit::CreateDirectoryEntry {
                            owner: directory_picker::Owner::Picker { .. },
                            ..
                        },
                    ..
                })
        );
        let owner = if global {
            None
        } else {
            self.current_workspace().map(|ws| ws.path.clone())
        };
        self.common.overlays.push(ScopedLayer {
            owner,
            layer: AppLayer::Native(Box::new(TuiOverlay(layer))),
        });
    }

    /// Dismiss the quick panels left by a completed action, e.g. after confirming a restart.
    pub(super) fn close_quick_layers(&mut self) {
        while matches!(self.tui_layer(), Some(TuiLayer::Quick(_))) {
            self.close_tui_layer();
        }
    }

    /// Dismiss only the currently focused native instance, e.g. Esc on Pomodoro controls.
    pub(super) fn close_tui_layer(&mut self) {
        if let Some((id, LayerKind::Native)) = self.tui_input_layer() {
            self.common.overlays.remove(id);
        }
    }
}

impl TuiOverlay {
    /// Keep a draft or confirmation pointed at the same workspace when a preceding tab closes.
    /// Example: deleting tab 0 changes a rename form's target from tab 2 to tab 1.
    pub(in crate::workspace::app) fn forget_workspace(&mut self, removed: usize) -> bool {
        let target = match &mut self.0 {
            // Menus capture many actions, including moves across workspaces. A structure change
            // invalidates their choices; reopening rebuilds them from the surviving tabs.
            TuiLayer::Menu(_) | TuiLayer::Quick(_) => return false,
            TuiLayer::Form(form) => match &mut form.submit {
                FormSubmit::AgentText { target, .. } => &mut target.workspace_index,
                FormSubmit::AddAgent { index, .. }
                | FormSubmit::ChangeWorkspace(index)
                | FormSubmit::WorkflowAddProject { index, .. }
                | FormSubmit::WorkflowAddTask { index, .. }
                | FormSubmit::WorkflowAddStep { index, .. } => index,
                _ => return true,
            },
            TuiLayer::Confirm(confirm) => match &mut confirm.action {
                // NMK confirmations use a workspace path; closing a preceding tab cannot retarget them.
                TuiAppAction::ManageNmk(..) => return true,
                TuiAppAction::CloseWorkspace(index)
                | TuiAppAction::RestartAgent { index, .. }
                | TuiAppAction::SwitchAgentKind { index, .. }
                | TuiAppAction::WorkflowMutation { index, .. }
                | TuiAppAction::DestroyWorkflowAgent { index, .. }
                | TuiAppAction::RemoveSubagent { index, .. }
                | TuiAppAction::RemoveColumn { index, .. }
                | TuiAppAction::RemoveRow { index, .. } => index,
                _ => return false,
            },
            _ => return true,
        };
        if *target == removed {
            return false;
        }
        if *target > removed {
            *target -= 1;
        }
        true
    }
}
