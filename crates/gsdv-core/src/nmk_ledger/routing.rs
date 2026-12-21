//! Where work goes: a changed document is the work trigger, routed to the M owning the node
//! (not through any N); requests without a named M go the same way.
use super::{AgentRole, Asker, Ledger, LedgerError, MAIN_NS, MailKind, QKind, QState, Question};
use super::{main_agent_id, require_text};
use crate::nmk_model::NmkTaskKind;

/// Editor name of a document change gsdv found in a load rather than made for an agent: a
/// direct commit on the spec branch, e.g. "git changed shop#p1/t1: …".
pub const GIT_EDITOR: &str = "git";

/// What became of a changed document: mailed to its M, or a 待确认 asking which M.
/// Example: an unowned node edited by n1 bound to m1 and m2 -> Asked("d7").
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocOutcome {
    /// Mailed to the M.
    Mailed(DocRoute),
    /// No M owns it: the question (new, or the one already pending for the node) asking which.
    Asked(String),
}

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

    /// Route a changed node ([`Ledger::route_doc_change`]); when no M owns it and the editor's
    /// bindings give none, ask the editor's NS (NS Main for a direct commit) which M, so the
    /// change is never dropped. Example: unowned node edited by n1 bound to m1 -> Mailed(m1);
    /// bound to m1 and m2 -> Asked("d7") in n1's NS; the same node again -> Asked("d7") with
    /// the second text added.
    pub fn route_or_ask(
        &mut self,
        node: &str,
        editor: &str,
        text: &str,
        at: u64,
    ) -> Result<DocOutcome, LedgerError> {
        match self.route_doc_change(node, editor, text, at) {
            Ok(route) => Ok(DocOutcome::Mailed(route)),
            Err(LedgerError::NoOwner(_) | LedgerError::Ambiguous { .. }) => self
                .ask_route(node, editor, text, at)
                .map(DocOutcome::Asked),
            Err(error) => Err(error),
        }
    }

    /// The pending "which M" question of a node, e.g. "shop#p1/t1" -> Some("d7").
    pub fn route_question(&self, node: &str) -> Option<&str> {
        self.questions
            .iter()
            .find(|(_, q)| {
                q.state == QState::Pending
                    && matches!(&q.kind, QKind::Route { node: asked, .. } if asked == node)
            })
            .map(|(id, _)| id.as_str())
    }

    /// Ask which M gets a changed node, in the editor's NS (an agent's) or NS Main; a pending
    /// question for the node takes the new text as another line instead. Example: ("shop#p1",
    /// "n1", "导出改成 CSV") -> "d7": "文档 shop#p1 变了 … 交给哪个 M？" with the change as
    /// its detail.
    fn ask_route(
        &mut self,
        node: &str,
        editor: &str,
        text: &str,
        at: u64,
    ) -> Result<String, LedgerError> {
        require_text(text)?;
        if let Some(id) = self.route_question(node).map(str::to_owned) {
            if let Some(question) = self.questions.get_mut(&id) {
                let detail = question.detail.get_or_insert_with(String::new);
                detail.push('\n');
                detail.push_str(text);
            }
            return Ok(id);
        }
        let ns = self
            .agents
            .get(editor)
            .map_or_else(|| MAIN_NS.to_owned(), |agent| agent.ns.clone());
        let options: Vec<String> = self
            .agents
            .iter()
            .filter(|(_, agent)| agent.role == AgentRole::M && agent.ns == ns)
            .map(|(id, _)| id.clone())
            .collect();
        let bound = self.bound_ms(editor).join("、");
        let why = if bound.is_empty() {
            "没有 M 负责它".to_owned()
        } else {
            format!("没有 M 负责它，{editor} 绑定了多个 M（{bound}）")
        };
        self.serials.question += 1;
        let id = format!("d{}", self.serials.question);
        self.questions.insert(
            id.clone(),
            Question {
                ns,
                asker: Asker::Gsdv,
                kind: QKind::Route {
                    node: node.to_owned(),
                    editor: editor.to_owned(),
                },
                change: None,
                text: format!(
                    "文档 {node} 变了，{why}：交给哪个 M？（回答 M 的 ID；之后这个节点和它下面的文档都归这个 M）"
                ),
                options,
                recommend: None,
                detail: Some(text.to_owned()),
                at,
                state: QState::Pending,
            },
        );
        Ok(id)
    }

    /// Answer a "which M" question with M `m` of its NS: the node is assigned to it, the
    /// question closes and the parked change is mailed. Example: ("d7", "m2") for shop#p1 ->
    /// doc_owner shop#p1 = m2, mail to m2; ("d7", "n1") -> Err(WrongRole), d7 stays pending.
    pub(super) fn settle_route(
        &mut self,
        id: &str,
        m: &str,
        at: u64,
    ) -> Result<DocRoute, LedgerError> {
        let question = self
            .questions
            .get(id)
            .ok_or_else(|| LedgerError::UnknownQuestion(id.to_owned()))?;
        let QKind::Route { node, editor } = question.kind.clone() else {
            return Err(LedgerError::NotProposal(id.to_owned()));
        };
        let ns = question.ns.clone();
        let text = question.detail.clone().unwrap_or_else(|| node.clone());
        if self.agent_as(m, AgentRole::M)?.ns != ns {
            return Err(LedgerError::CrossNs {
                n: main_agent_id(&ns),
                m: m.to_owned(),
            });
        }
        self.assign(&node, m)?;
        let route = self.route_doc_change(&node, &editor, &text, at)?;
        self.close_question(
            id,
            QState::Answered {
                answer: m.to_owned(),
                at,
            },
        );
        Ok(route)
    }

    /// After `assign NODE M`: settle the pending "which M" questions of the node and the nodes
    /// under it, each mailing its parked change to the node's owner now. Example: assign
    /// shop#p1 m2 with d7 pending on shop#p1/t1 -> [("d7", route to m2)].
    pub fn settle_routes_under(&mut self, node: &str, at: u64) -> Vec<(String, DocRoute)> {
        let under = |asked: &str| {
            asked == node
                || asked
                    .strip_prefix(node)
                    .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('#'))
        };
        let pending: Vec<(String, String)> = self
            .questions
            .iter()
            .filter(|(_, q)| q.state == QState::Pending)
            .filter_map(|(id, q)| match &q.kind {
                QKind::Route { node: asked, .. } if under(asked) => {
                    Some((id.clone(), asked.clone()))
                }
                _ => None,
            })
            .collect();
        let mut settled = Vec::new();
        for (id, asked) in pending {
            let Some(m) = self.owner_of(&asked).map(str::to_owned) else {
                continue;
            };
            if let Ok(route) = self.settle_route(&id, &m, at) {
                settled.push((id, route));
            }
        }
        settled
    }
}
