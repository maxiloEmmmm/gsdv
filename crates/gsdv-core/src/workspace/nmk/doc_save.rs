//! The user's save of a document from the NMK view (TUI and GUI), the same for every level: the
//! node's text is replaced on the head of its repository's spec branch and committed as the
//! user, off the drain. Nothing is written when it is refused. The reload that follows routes
//! the change to the owning M like any direct commit ([`super::doc_route`]). The one writer of
//! [`WorkspaceNodes::doc_saved`].
use super::spec_event::SpecEvent;
use super::*;
use crate::nmk_doc_text;
use crate::nmk_model::NmkRequirement;

/// A document save that ended, e.g. {"/w", "shop#p1/t1", Err("The document changed …")}.
pub struct DocSaved {
    /// Workspace of the document.
    workspace: PathBuf,
    /// The saved node, e.g. "shop#p1/t1/a1b2c3".
    node: String,
    /// The node's text as committed (None: the document says that already), or why not.
    result: Result<Option<String>, String>,
}

/// What a save writes and where, captured in the drain.
struct SaveJob {
    /// The node's document on its spec branch.
    document: super::spec_document::SpecDocument,
    /// The edited node.
    node: NmkRequirement,
    /// The node's text the edit began from.
    base: String,
    /// The new text.
    text: String,
}

/// Commit the job on its spec branch head, again when the branch moved meanwhile. Example: step
/// a1b2c3 "旧" -> "新" on main -> main one commit further, Ok(Some("新")); its text changed on
/// main -> Err.
async fn commit(job: SaveJob) -> Result<Option<String>, String> {
    let document = job.document.path.display().to_string();
    let shown = document.strip_prefix("gsdv-spec/").unwrap_or(&document);
    let message = format!("spec(user): edit {shown}");
    let written = job
        .document
        .rewrite(&message, "this save", |doc| {
            nmk_doc_text::replace(doc, &job.node, &job.base, &job.text)
        })
        .await?;
    let own = nmk_doc_text::own_text(&written.text, &job.node).unwrap_or_default();
    Ok(written.changed.then(|| written.text[own].to_owned()))
}

impl WorkspaceRuntime {
    /// Save `text` as the document of `node`, edited from `base`; the outcome comes back as
    /// [`SpecEvent::DocSaved`]. Example: (0, "shop#p1/t1", "旧", "新") -> committed in the
    /// background; a node no load has -> the save ends at once with the reason.
    pub(super) fn nmk_save_doc(&mut self, index: usize, node: String, base: String, text: String) {
        let workspace = self.slots[index].data.path.clone();
        self.slots[index].nmk.get_or_insert_default().doc_saved = None;
        match self.nmk_save_job(index, &node, base, text) {
            Err(error) => self.nmk_doc_saved(DocSaved {
                workspace,
                node,
                result: Err(error),
            }),
            Ok(job) => {
                let tx = self.app_event_tx.clone();
                crate::task::spawn_on(&self.background_runtime, async move {
                    let result = commit(job).await;
                    (tx)(RuntimeEvent::Spec(SpecEvent::DocSaved(DocSaved {
                        workspace,
                        node,
                        result,
                    })));
                });
            }
        }
    }

    /// Where the save of `node` goes. Example: "shop#p1/t1" -> shop's path, spec branch main,
    /// its checkout; a node deleted meanwhile -> Err.
    fn nmk_save_job(
        &self,
        index: usize,
        node: &str,
        base: String,
        text: String,
    ) -> Result<SaveJob, String> {
        let node = self
            .nmk_spec_node(index, node)
            .cloned()
            .ok_or_else(|| nmk_doc_text::CHANGED.to_owned())?;
        Ok(SaveJob {
            document: self.nmk_spec_document(index, &node)?,
            node,
            base,
            text,
        })
    }

    /// A save ended: the front end takes the outcome, and the documents are read again (a save
    /// refused because the document changed shows the new version that way).
    pub(super) fn nmk_doc_saved(&mut self, saved: DocSaved) {
        let workspace = saved.workspace.clone();
        let Some(view) = self.nmk_view_mut(&workspace) else {
            return;
        };
        view.doc_saved = Some(saved);
        self.mark_render_dirty();
        (self.present)(Presentation::Refresh(workspace));
    }

    /// The outcome of the save of `node` begun from `base`, handed out once: a refusal at once,
    /// a success when the load that has it is in. Example: committed, the tree still at `base`
    /// (or at `base` with the case IDs gsdv wrote meanwhile) -> None; the tree reloaded ->
    /// Some(Ok).
    pub fn nmk_settle_doc(
        &mut self,
        index: usize,
        node: &str,
        base: &str,
    ) -> Option<Result<(), String>> {
        let saved = self.slots[index].nmk.as_ref()?.doc_saved.as_ref()?;
        if saved.node != node {
            return None;
        }
        // Only `written` tells a save that did no more than give the cases their IDs.
        let loaded = |written: &str| {
            self.nmk_doc_text(index, node).is_none_or(|(_, text)| {
                nmk_doc_text::equal(text, written) || !nmk_doc_text::same(text, base)
            })
        };
        if let Ok(Some(written)) = &saved.result
            && !loaded(written)
        {
            return None;
        }
        let saved = self.slots[index].nmk.as_mut()?.doc_saved.take()?;
        Some(saved.result.map(|_| ()))
    }

    /// The node `spec_id` whose document shows with its text as last loaded; None while the
    /// workflow loads, for a node that is gone and for the workspace row. Example: (0,
    /// "shop#p1/t1/a1b2c3") -> (the step, "正文").
    pub fn nmk_doc_text(&self, index: usize, spec_id: &str) -> Option<(&NmkRequirement, &str)> {
        let node = self.nmk_spec_node(index, spec_id)?;
        let target = node.markdown_target()?;
        let tree = self.slots[index].workflow.tree.as_ref()?;
        let text = crate::workflow::workflow_selected_markdown(tree, Some(&target))?;
        Some((node, text))
    }
}
