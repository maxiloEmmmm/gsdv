//! Where a document goes: a changed one is the work trigger, routed to the M owning its node (not
//! through any N); and the NS a node belongs to, the one rule for every list, tab and item.
use super::{AgentRole, Ledger, LedgerError, MailKind};
use super::{at_or_below, doc_parent, document_of, require_text};

/// Editor name of a document change gsdv found in a load rather than made for an agent: a
/// direct commit on the spec branch, e.g. "git changed shop#p1/t1: …".
pub const GIT_EDITOR: &str = "git";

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
    /// n1 bound to m1 and m2, or edited by a Main or an unbound N -> None.
    pub fn route(&self, node: &str, editor: &str) -> Option<&str> {
        if let Some(m) = self.owner_of(node) {
            return Some(m);
        }
        let is_n = self
            .agents
            .get(editor)
            .is_some_and(|agent| agent.role == AgentRole::N);
        match self.bound_ms(editor).as_slice() {
            [m] if is_n => Some(m),
            _ => None,
        }
    }

    /// Mail a changed spec node to its M: on the node's open development change if it has
    /// one (its M stays the owner), else to the routed M in full; None when it has no M. A step
    /// that goes to the editing N's M is that M's from then on.
    /// Example: n1 edits step s1 (no change yet, n1 -> m1) -> {m1, None, seq}, s1 belongs to m1;
    /// with open c34 on s1 -> {c34's M, c34}; no M -> None, nothing mailed.
    pub fn route_doc_change(
        &mut self,
        node: &str,
        editor: &str,
        text: &str,
        at: u64,
    ) -> Result<Option<DocRoute>, LedgerError> {
        require_text(text)?;
        let open = self
            .changes
            .iter()
            .find(|(_, change)| change.node == node && change.is_open())
            .map(|(id, change)| (change.m.clone(), Some(id.clone())));
        let routed = open.or_else(|| Some((self.route(node, editor)?.to_owned(), None)));
        let Some((m, change)) = routed else {
            return Ok(None);
        };
        let step = document_of(node) != node && self.doc_seen.contains_key(node);
        if step && change.is_none() && self.owner_of(node).is_none() {
            self.assign(node, &m, at)?;
        }
        let mail = format!("{editor} changed {node}: {text}");
        let seq = self.append_mail(&m, change.as_deref(), MailKind::DocChange, &mail, at)?;
        Ok(Some(DocRoute { m, change, seq }))
    }

    /// The NS a node belongs to: its M's; without an M the NS that wrote its document last, else
    /// that of the nearest document above it. Example: shop#p1 owned by m2 of "search" ->
    /// Some("search"); a task c-ops wrote, no M -> Some("ops"); a document nobody here wrote ->
    /// None. A removed NS has no documents.
    pub fn ns_home(&self, node: &str) -> Option<&str> {
        if let Some(agent) = self.owner_of(node).and_then(|m| self.agents.get(m)) {
            return Some(&agent.ns);
        }
        let mut at = Some(node);
        while let Some(id) = at {
            let ns = self.doc_seen.get(id).and_then(|seen| seen.ns.as_deref());
            if let Some(ns) = ns.filter(|ns| self.ns.contains_key(*ns)) {
                return Some(ns);
            }
            at = doc_parent(id);
        }
        None
    }

    /// The NS a node is listed in: its own ([`Ledger::ns_home`]); one nobody claimed is the only
    /// NS's when there is just one, and with several nobody's, as are those of a removed NS. Example:
    /// a direct commit's new task without an M -> Some("main"), with search beside it -> None.
    pub fn ns_of(&self, node: &str) -> Option<&str> {
        self.ns_home(node).or_else(|| {
            let mut ns = self.ns.keys();
            let only = ns.next().filter(|_| ns.next().is_none())?;
            (!self.left_behind(node)).then_some(only.as_str())
        })
    }

    /// NS `ns` takes the document of `node` when it is nobody's: an agent of it writes it or sends its
    /// work out, or the user opens its N there. Example: ("shop#p1/t1/a1", "search"), its task claimed
    /// by nobody -> the task is search's; one of main -> nothing.
    pub fn claim(&mut self, node: &str, ns: &str) {
        let document = document_of(node);
        if self.ns_home(document).is_some() {
            return;
        }
        // What an M of a removed NS had of it is over.
        let agents = &self.agents;
        self.doc_owner
            .retain(|at, m| !at_or_below(at, document) || agents.contains_key(m));
        if let Some(seen) = self.doc_seen.get_mut(document) {
            seen.ns = Some(ns.to_owned());
        }
    }

    /// The documents whose N an older gsdv created without claiming them are its NS's. Example: n3 of
    /// shop#p1/t1 in search, the task nobody's -> search's.
    pub(super) fn claim_for_ns(&mut self) {
        let ns = self.agents.values();
        let ns = ns.filter_map(|n| Some((n.node.clone()?, n.ns.clone())));
        for (node, ns) in ns.collect::<Vec<_>>() {
            self.claim(&node, &ns);
        }
    }
}
