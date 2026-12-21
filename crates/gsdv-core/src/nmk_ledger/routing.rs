//! Where work goes: a changed document is the work trigger, routed to the M owning the node
//! (not through any N); requests without a named M go the same way.
use super::{AgentRole, Ledger, LedgerError, MailKind, require_text};
use crate::nmk_model::NmkTaskKind;

/// Where a document change went, e.g. {m: "m1", change: Some("c34"), seq: 7}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocRoute {
    /// The M whose mailbox got it, e.g. "m1".
    pub m: String,
    /// The open development change of the node it was mailed on, so its K reads it;
    /// None when the node has none yet (the M reads it in full and decides).
    pub change: Option<String>,
    /// Sequence number of the mail, e.g. 7.
    pub seq: u64,
}

impl Ledger {
    /// The M a node's work goes to: the node's owner ([`Ledger::owner_of`]), else the one M
    /// the editing N is bound to. Example: unassigned node edited by n1 bound to m1 -> "m1";
    /// n1 bound to m1 and m2 -> Err(Ambiguous); edited by a Main or an unbound N ->
    /// Err(NoOwner).
    pub fn route(&self, node: &str, editor: &str) -> Result<&str, LedgerError> {
        if let Some(m) = self.owner_of(node) {
            return Ok(m);
        }
        let is_n = self
            .agents
            .get(editor)
            .is_some_and(|agent| agent.role == AgentRole::N);
        let ms = if is_n {
            self.bound_ms(editor)
        } else {
            Vec::new()
        };
        match ms.as_slice() {
            [m] => Ok(m),
            [] => Err(LedgerError::NoOwner(node.to_owned())),
            _ => Err(LedgerError::Ambiguous {
                node: node.to_owned(),
                ms: ms.iter().map(|m| (*m).to_owned()).collect(),
            }),
        }
    }

    /// Mail a changed spec node to its M: on the node's open development change if it has
    /// one (its M stays the owner), else to the routed M in full. Example: n1 edits step s1
    /// (no change yet, n1 -> m1) -> {m1, None, seq}; with open c34 on s1 -> {c34's M, c34}.
    pub fn route_doc_change(
        &mut self,
        node: &str,
        editor: &str,
        text: &str,
        at: u64,
    ) -> Result<DocRoute, LedgerError> {
        require_text(text)?;
        let open = self.changes.iter().find(|(_, change)| {
            change.node == node && change.kind == NmkTaskKind::Development && change.is_open()
        });
        let (m, change) = match open {
            Some((id, change)) => (change.m.clone(), Some(id.clone())),
            None => (self.route(node, editor)?.to_owned(), None),
        };
        let mail = format!("{editor} changed {node}: {text}");
        let seq = self.append_mail(&m, change.as_deref(), MailKind::DocChange, &mail, at)?;
        Ok(DocRoute { m, change, seq })
    }
}
