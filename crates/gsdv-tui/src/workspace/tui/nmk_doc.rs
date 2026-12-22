//! The workbench of the document the NMK view's center shows: its text is the node's as last
//! loaded, its save the shared one of the NMK view
//! ([`SaveDoc`](gsdv_core::nmk_view::NmkAction::SaveDoc)). A draft stays when the document
//! changes underneath; it then cannot be saved over the new version.
use super::*;
use gsdv_core::nmk_doc_text;

/// Bring the workbench in line with node `node` of the active workspace and settle its save;
/// returns whether something changed. Example: the save committed and its load is in -> the
/// draft is clean; refused -> the reason shows and the draft stays.
pub(super) fn sync(
    workbenches: &mut MarkdownWorkbenches,
    app: &mut WorkspaceApp,
    node: &str,
) -> bool {
    let index = app.ctl.active_workspace();
    let workspace = app.ctl.workspace.slots[index].data.path.clone();
    let target = MarkdownWorkbenchTarget::Spec {
        workspace: workspace.clone(),
        node: node.to_owned(),
    };
    let mut draft = workbenches
        .items
        .get_mut(nmk::DOC_WORKBENCH)
        .filter(|item| item.target == target && item.dirty());
    if let Some(item) = draft.as_mut()
        && item.saving
        && let Some(result) = app
            .ctl
            .workspace
            .nmk_settle_doc(index, node, &item.saved_text)
    {
        item.saving = false;
        match result {
            Ok(()) => item.saved_text = item.editor.text.clone(),
            Err(error) => item.save_error = Some(error),
        }
    }
    let Some((requirement, text)) = app.ctl.workspace.nmk_doc_text(index, node) else {
        return false;
    };
    let error = draft
        .filter(|item| item.dirty() && !item.saving)
        .and_then(|item| {
            if nmk_doc_text::same(text, &item.saved_text) {
                item.save_error.clone()
            } else {
                let changed = nmk_doc_text::CHANGED;
                Some(i18n::text(app.ctl.app_language, changed).to_owned())
            }
        });
    workbenches.sync(
        nmk::DOC_WORKBENCH.to_owned(),
        target,
        text,
        text,
        true,
        Some(workspace.join(&requirement.document)),
        error.as_deref(),
    )
}
