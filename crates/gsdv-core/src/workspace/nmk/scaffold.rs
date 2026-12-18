//! `gsdv nmk spec add-step REPO --coord NODE …` (workspace N): the root, project and task a step
//! in another repository needs are gsdv's to write: the root and project empty, the task with
//! the intent and a References entry citing the coordination node (a document, not a part: the
//! coordination node lists the step, so citing it as a part would make the two parts of each
//! other, and two scaffolded repositories would compete for it); the N writes only the step and
//! the coordination node itself. This module resolves the coordination node into the edit;
//! [`crate::nmk_spec::scaffold`] writes the files.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::WORKSPACE_N;
use crate::nmk_spec::Edit;

/// The name a coordination node's file gives it: a task's `<id>.task-<name>.md`, a project's
/// `<id>.<name>/root.md`. Example: "gsdv-spec/ps/2w35.core/tzqw.task-reconcile.md" (Task) ->
/// Some("reconcile"); "gsdv-spec/ps/2w35.core/root.md" (Project) -> Some("core").
fn coord_name(document: &Path, kind: Kind) -> Option<String> {
    let name = match kind {
        Kind::Task => document
            .file_name()?
            .to_str()?
            .split_once(".task-")?
            .1
            .strip_suffix(".md")?,
        Kind::Project => document.parent()?.file_name()?.to_str()?.split_once('.')?.1,
        _ => return None,
    };
    Some(name.to_owned())
}

impl WorkspaceRuntime {
    /// Fill a scaffold edit from its coordination node: its graph ID, the References entry the
    /// task cites it with (its repository and document, its title), its name for the project
    /// and task, its intent for the task. Only the workspace N scaffolds. Example: see
    /// "ledger-core#2w35/tzqw" (task 对账 in reconcile, 意图：core-move) -> Scaffold { see:
    /// "ledger-core#2w35/tzqw", cite: "ledger-core/gsdv-spec/ps/2w35.core/tzqw.task-reconcile.md
    /// — 对账", name: "reconcile", intent: Some("core-move"), … }.
    pub(super) fn nmk_scaffold_edit(
        &self,
        index: usize,
        actor: &str,
        edit: Edit,
    ) -> Result<Edit, String> {
        let Edit::Scaffold {
            title, body, see, ..
        } = edit
        else {
            return Ok(edit);
        };
        if actor != WORKSPACE_N {
            return Err("--coord is the workspace N's: add steps to your own task with `spec add-step TASK`".into());
        }
        let coord = self.nmk_spec_target(index, &see)?;
        let name = coord_name(&coord.repo_document, coord.kind).ok_or_else(|| {
            format!(
                "--coord {see}: name a coordination task or project, not a {:?}",
                coord.kind
            )
        })?;
        let facts = self.nmk_facts(index);
        let repo = facts
            .repos
            .by_rel(&coord.repo)
            .map(|repo| repo.name.clone())
            .ok_or_else(|| format!("--coord {see}: its repository is not in the workspace"))?;
        let cite = format!(
            "{repo}/{} — {}",
            coord.repo_document.display(),
            coord.label.trim()
        );
        let intent = facts
            .graph
            .find(&coord.spec_id)
            .and_then(|at| facts.graph.intent(at))
            .map(str::to_owned);
        Ok(Edit::Scaffold {
            title,
            body,
            see: coord.spec_id,
            cite,
            name,
            intent,
        })
    }
}
