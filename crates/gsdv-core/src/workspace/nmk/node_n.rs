//! The N of a document (a repository, project, task or step): one each, created the moment the user opens
//! the document in tab N ([`crate::nmk_ledger::Ledger::open_n_of`]), without a proposal.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;

impl WorkspaceRuntime {
    /// The N of document `node`, created when it has none; `ns` is the NS it was opened in.
    /// Example: (0, "main", "shop#p1/t1") the first time -> "n3", named after the task; again ->
    /// "n3"; the same for a step, whose text is in its task's file.
    pub fn nmk_n_of(&mut self, index: usize, ns: &str, node: &str) -> Result<String, String> {
        let known = self.nmk_ledger(index)?.n_of(node).map(str::to_owned);
        if let Some(id) = known {
            return Ok(id);
        }
        let title = match self.nmk_spec_node(index, node) {
            Some(doc) if doc.kind != Kind::Workspace => doc.title().to_owned(),
            Some(_) => return Err("the workspace has no N: its NS's main dialogue".to_owned()),
            None => return Err("not in the loaded documents".to_owned()),
        };
        self.nmk_ledger_mut(index)?
            .open_n_of(node, &title, ns)
            .map_err(|error| error.to_string())
    }
}
