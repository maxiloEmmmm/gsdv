//! The N of a document (a repository, project or task): one each, created the moment the user opens
//! the document in tab N ([`crate::nmk_ledger::Ledger::open_n_of`]), without a proposal.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;

impl WorkspaceRuntime {
    /// The N of document `node`, created when it has none; `ns` is the NS it was opened in.
    /// Example: (0, "main", "shop#p1/t1") the first time -> "n3", named after the task; again ->
    /// "n3"; a step -> Err: it is written in its task's N.
    pub fn nmk_n_of(&mut self, index: usize, ns: &str, node: &str) -> Result<String, String> {
        let known = self.nmk_ledger(index)?.n_of(node).map(str::to_owned);
        if let Some(id) = known {
            return Ok(id);
        }
        let title = match self.nmk_spec_node(index, node) {
            Some(doc) if matches!(doc.kind, Kind::Repo | Kind::Project | Kind::Task) => {
                doc.title().to_owned()
            }
            Some(_) => return Err("only a repository, project or task has an N".to_owned()),
            None => return Err("not in the loaded documents".to_owned()),
        };
        self.nmk_ledger_mut(index)?
            .open_n_of(node, &title, ns)
            .map_err(|error| error.to_string())
    }
}
