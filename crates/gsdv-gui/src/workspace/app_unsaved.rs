//! Unsaved documents before something throws them away: quitting gsdv (the close button, Cmd+Q,
//! the Dock) and closing a workspace. One question lists all of them (Markdown documents, Workflow
//! editors and documents of the NMK view); Save goes on once every save is in, and one that
//! fails keeps gsdv, or the workspace, open at its document.
use super::*;

/// One document with unsaved changes, e.g. Markdown(ws7).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Unsaved {
    /// The Markdown document of a workspace.
    Markdown(WorkspaceId),
    /// The Workflow editor (task and step text) of a workspace.
    Workflow(WorkspaceId),
    /// A draft of the NMK view, by workspace and spec ID, e.g. Nmk(ws7, "shop#p1").
    Nmk(WorkspaceId, String),
}

impl Unsaved {
    /// The workspace it is in, e.g. Markdown(ws7) -> ws7.
    fn workspace(&self) -> WorkspaceId {
        match self {
            Self::Markdown(ws) | Self::Workflow(ws) | Self::Nmk(ws, _) => *ws,
        }
    }
}

/// A close that waits for its saves, e.g. {workspace: None, waiting: [Markdown(ws7)]}.
pub(super) struct Closing {
    /// The workspace that closes; None: gsdv quits.
    workspace: Option<WorkspaceId>,
    /// The saves not in yet.
    waiting: Vec<Unsaved>,
}

impl GsdvGuiApp {
    /// The document whose save `event` ends, before the event is handled. A Markdown document of a
    /// spec checkout is saved once its commit is in; a commit that fails calls the close off.
    /// Example: DocumentSaved{ws7, …} -> Some(Markdown(ws7)).
    pub(super) fn save_ended(&mut self, event: &WorkspaceEvent) -> Option<Unsaved> {
        match event {
            WorkspaceEvent::DocumentSaved {
                ws, path, result, ..
            } => {
                let index = self.ctl.workspace.slot_index(*ws)?;
                let commits = self.ctl.spec_checkout_for_path(index, path).is_some();
                (result.is_err() || !commits).then_some(Unsaved::Markdown(*ws))
            }
            WorkspaceEvent::SpecCheckoutCommitted { ws, result, .. } => {
                if result.is_err() {
                    self.closing = None;
                }
                Some(Unsaved::Markdown(*ws))
            }
            WorkspaceEvent::WorkflowStepSaved { ws, .. } => Some(Unsaved::Workflow(*ws)),
            _ => None,
        }
    }

    /// Every unsaved document of `workspace`, or of all of them. Example: a typed README and an
    /// edited step -> [Markdown(ws7), Nmk(ws7, "shop#p1")].
    pub(super) fn unsaved(&self, workspace: Option<WorkspaceId>) -> Vec<Unsaved> {
        let mut found = Vec::new();
        for slot in &self.ctl.workspace.slots {
            if workspace.is_some_and(|ws| ws != slot.id) {
                continue;
            }
            if slot.document.is_dirty() {
                found.push(Unsaved::Markdown(slot.id));
            }
            let flow = &slot.workflow;
            if flow
                .task_editor
                .as_ref()
                .is_some_and(|task| task.is_dirty())
                || flow.editor.as_ref().is_some_and(|step| step.is_dirty())
            {
                found.push(Unsaved::Workflow(slot.id));
            }
            found.extend(
                self.nmk_dirty(slot.id)
                    .map(|node| Unsaved::Nmk(slot.id, node.clone())),
            );
        }
        found
    }

    /// The unsaved documents as the question lists them. Example: ["shop · docs/a.md",
    /// "shop · Root / work / Export"].
    pub(super) fn unsaved_titles(&mut self, workspace: Option<WorkspaceId>) -> Vec<String> {
        let unsaved = self.unsaved(workspace);
        let title = |app: &mut Self, item: Unsaved| {
            let index = app.ctl.workspace.slot_index(item.workspace())?;
            let slot = &app.ctl.workspace.slots[index];
            let name = slot.data.name.clone();
            let document = match item {
                Unsaved::Markdown(_) => display_path(slot.document.path.as_ref()?),
                Unsaved::Workflow(_) => {
                    display_path(&slot.workflow.task_editor.as_ref()?.task_path)
                }
                Unsaved::Nmk(_, node) => app.nmk_draft_title(index, &node),
            };
            Some(format!("{name} · {document}"))
        };
        unsaved
            .into_iter()
            .filter_map(|item| title(self, item))
            .collect()
    }

    /// The answer Discard or Save to the question; `index` is the workspace that closes (None: gsdv
    /// quits). Example: (None, true) -> every document is saved, the window closes once they are
    /// in; (Some(1), false) -> the edits of workspace 1 are dropped and it closes.
    pub(super) fn close_unsaved(&mut self, index: Option<usize>, save: bool) {
        let workspace = match index {
            Some(index) => match self.ctl.workspace.slots.get(index) {
                Some(slot) => Some(slot.id),
                None => return,
            },
            None => None,
        };
        let unsaved = self.unsaved(workspace);
        for item in &unsaved {
            if save {
                self.save_unsaved(item);
            } else {
                self.discard_unsaved(item);
            }
        }
        self.closing = Some(Closing {
            workspace,
            waiting: if save { unsaved } else { Vec::new() },
        });
        self.settle_closing(None);
    }

    /// Start the save of one document, e.g. Workflow(ws7) -> its task file is written.
    fn save_unsaved(&mut self, item: &Unsaved) {
        let Some(index) = self.ctl.workspace.slot_index(item.workspace()) else {
            return;
        };
        match item {
            Unsaved::Markdown(_) => self.ctl.save_document(index),
            Unsaved::Workflow(_) => {
                self.ctl
                    .save_workflow_step(index, None, WorkflowTargetOpenMode::Workspace);
            }
            Unsaved::Nmk(ws, node) => self.nmk_save_draft(&(*ws, node.clone())),
        }
    }

    /// Drop the edits of one document, e.g. Markdown(ws7) -> the text last read or written.
    fn discard_unsaved(&mut self, item: &Unsaved) {
        let Some(index) = self.ctl.workspace.slot_index(item.workspace()) else {
            return;
        };
        let slot = &mut self.ctl.workspace.slots[index];
        match item {
            Unsaved::Markdown(_) => {
                slot.document.text.clone_from(&slot.document.saved_text);
                slot.document.invalidate_dirty();
            }
            Unsaved::Workflow(_) => {
                if let Some(task) = &mut slot.workflow.task_editor {
                    task.task_text.clone_from(&task.saved_task_text);
                }
                if let Some(step) = &mut slot.workflow.editor {
                    step.step_text.clone_from(&step.saved_step_text);
                }
            }
            Unsaved::Nmk(ws, node) => {
                self.nmk_drafts.remove(&(*ws, node.clone()));
            }
        }
    }

    /// Go on with the close that waits, after the save of `saved` came back or an event of the NMK
    /// view was handled. Example: the last one saved -> the window closes; one still unsaved ->
    /// nothing closes and its workspace shows.
    pub(super) fn settle_closing(&mut self, saved: Option<Unsaved>) {
        let Some(mut closing) = self.closing.take() else {
            return;
        };
        let unsaved = self.unsaved(closing.workspace);
        closing.waiting.retain(|item| match item {
            Unsaved::Nmk(ws, node) => self.nmk_saving(&(*ws, node.clone())),
            other => saved.as_ref() != Some(other),
        });
        if let Some(left) = unsaved.iter().find(|item| !closing.waiting.contains(item)) {
            if let Some(index) = self.ctl.workspace.slot_index(left.workspace()) {
                self.ctl.switch_workspace(index);
            }
        } else if !closing.waiting.is_empty() {
            self.closing = Some(closing);
        } else if let Some(ws) = closing.workspace {
            if let Some(index) = self.ctl.workspace.slot_index(ws) {
                self.ctl.close_workspace(index);
            }
        } else if let Some(ctx) = &self.egui_ctx {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }
}
