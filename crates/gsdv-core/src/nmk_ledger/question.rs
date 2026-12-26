//! Questions for the user (待确认) of those who are not in front of the user: gsdv, an M or a K.
//! A Main and an N ask in their own conversation. Each item has one agent that talks it over with
//! the user and answers it ([`Ledger::answerer`]): the N of the document it is about, or its NS's
//! Main when it is about none.
//! An answer or a withdrawal takes it off the pending list and mails the asker when it is an
//! M or a K (a K's on its change).
use super::{AgentRole, Ledger, LedgerError, MAIN_NS, MailKind, main_agent_id};
use super::{at_or_below, doc_parent, document_of, is_k_label, require_text};
use crate::nmk_model::NmkRequirement;
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Who asked, e.g. K {m: "m1", label: "k13"}; a Main and an N never ask here.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Asker {
    /// gsdv itself, e.g. the workspace precondition (gate) or which M gets a document.
    Gsdv,
    /// An M.
    M {
        /// Its agent ID, e.g. "m1".
        id: String,
    },
    /// A K of an M.
    K {
        /// Its M, e.g. "m1".
        m: String,
        /// The K's name, e.g. "k13".
        label: String,
    },
}

impl Asker {
    /// Identity as written in replies and `withdraw`, e.g. K m1/k13 -> "m1:k13", Gsdv -> "gsdv".
    pub fn id(&self) -> String {
        match self {
            Self::Gsdv => "gsdv".to_owned(),
            Self::M { id } => id.clone(),
            Self::K { m, label } => format!("{m}:{label}"),
        }
    }

    /// The M behind it, e.g. K m1/k13 -> Some("m1"), M m2 -> Some("m2"), gsdv -> None.
    pub fn m(&self) -> Option<&str> {
        match self {
            Self::M { id } => Some(id),
            Self::K { m, .. } => Some(m),
            Self::Gsdv => None,
        }
    }
}

/// What kind of item it is, e.g. a plain question of a K.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QKind {
    /// A plain question answered in text.
    Ask,
    /// The workspace precondition: the test-machine lease is not settled. In NS Main, at most
    /// one; settling the lease closes it, not an answer.
    Gate,
    /// Steps no M owns: the answer gives the document and what is under it to an M. gsdv keeps
    /// its text current and takes it back when its reason goes (`which_m.rs`).
    Route {
        /// The repository, project or task the item is about, e.g. "shop#p1/t1".
        node: String,
    },
}

/// Where a question stands, e.g. Pending until it is answered.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum QState {
    /// On the pending list.
    Pending,
    /// Answered in text.
    Answered {
        /// The conclusion sent, e.g. "只要 CSV".
        answer: String,
        /// Unix milliseconds.
        at: u64,
    },
    /// A "which M" item the user wants to leave as it is.
    Rejected {
        /// Why, e.g. "先不拆".
        reason: String,
        /// Unix milliseconds.
        at: u64,
    },
    /// Withdrawn by its asker or its NS's Main.
    Withdrawn {
        /// Why, e.g. "已自行解决".
        reason: String,
        /// Who withdrew it, e.g. "m1:k13".
        by: String,
        /// Unix milliseconds.
        at: u64,
    },
}

/// One question, keyed by its ID in [`Ledger::questions`], e.g. "d155".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// Its NS, e.g. "main".
    pub ns: String,
    /// Who asked.
    pub asker: Asker,
    /// What kind of item it is.
    pub kind: QKind,
    /// The change it is about, e.g. Some("c34"); always set for a K.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// The question.
    pub text: String,
    /// Choices, e.g. ["只要 CSV", "CSV 和 Excel"].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// The asker's recommendation, e.g. Some("只要 CSV").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommend: Option<String>,
    /// Markdown detail shown in the detail panel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    /// Unix milliseconds when it was asked.
    pub at: u64,
    /// Where it stands.
    pub state: QState,
}

/// A question before it gets an ID and an NS, e.g. k13's ask on c34.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QuestionDraft {
    /// Who asks.
    pub asker: Asker,
    /// What kind of item it is.
    pub kind: QKind,
    /// The change it is about; required for a K.
    pub change: Option<String>,
    /// The question.
    pub text: String,
    /// Choices.
    pub options: Vec<String>,
    /// The asker's recommendation.
    pub recommend: Option<String>,
    /// Markdown detail.
    pub detail: Option<String>,
}

impl QuestionDraft {
    /// A plain question with no options, e.g. (M m1, None, "要不要拆两步？").
    pub fn ask(asker: Asker, change: Option<&str>, text: &str) -> Self {
        Self {
            asker,
            kind: QKind::Ask,
            change: change.map(str::to_owned),
            text: text.to_owned(),
            options: Vec::new(),
            recommend: None,
            detail: None,
        }
    }
}

/// Who talks a pending item over with the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answerer {
    /// This agent: an N, or the NS's Main, e.g. "n3".
    Agent(String),
    /// The N of this document, which has none yet, e.g. "shop#p1/t1".
    NewN(String),
}

impl Ledger {
    /// The node a question is about: its "which M" node, else its change's. Example: k13's d155 on
    /// c34 -> "shop#p1/t1/a1"; the lease item -> None.
    pub fn question_node<'a>(&'a self, question: &'a Question) -> Option<&'a str> {
        match &question.kind {
            QKind::Route { node } => Some(node),
            QKind::Ask | QKind::Gate => {
                let change = self.changes.get(question.change.as_deref()?)?;
                Some(&change.node)
            }
        }
    }

    /// Who talks a question over with the user. The items under one task go together: about one step
    /// to that step's N, about several to the task's N, either created when there is none; what an N
    /// of the task or above is talking over already stays with it ([`Ledger::task_talker`]). Any
    /// other item goes to the nearest N at or above its document, else to a new N of it; one without
    /// a document, or with one that is not in the loaded `docs` (None: not loaded yet), to its NS's
    /// Main. Example: d8 on shop#p1/t1/a1 alone -> the N of a1; with d11 on shop#p1/t1/b2 -> both to
    /// the N of shop#p1/t1; the lease item -> Agent("c-main").
    pub fn answerer(&self, question: &Question, docs: Option<&[NmkRequirement]>) -> Answerer {
        let Some(node) = self.question_node(question) else {
            return Answerer::Agent(main_agent_id(&question.ns));
        };
        let listed = |id: &str| docs.is_none_or(|docs| docs.iter().any(|doc| doc.spec_id == id));
        let document = document_of(node);
        if document.contains('/') && listed(document) {
            let (items, mut nodes) = self.task_items(document);
            if let Some(talker) = self.task_talker(document, &items) {
                return Answerer::Agent(talker.to_owned());
            }
            nodes.insert(node);
            let target = if nodes.len() > 1 { document } else { node };
            if nodes.len() > 1 || (target != document && listed(target)) {
                return match self.n_of(target) {
                    Some(n) => Answerer::Agent(n.to_owned()),
                    None => Answerer::NewN(target.to_owned()),
                };
            }
        }
        let mut at = Some(document);
        while let Some(node) = at {
            if let Some(n) = self.n_of(node) {
                return Answerer::Agent(n.to_owned());
            }
            at = doc_parent(node);
        }
        if !listed(document) {
            return Answerer::Agent(main_agent_id(&question.ns));
        }
        Answerer::NewN(document.to_owned())
    }

    /// The pending items about task `task` or a step of it, and the nodes they are about. Example:
    /// d8 and d9 on a1, d11 on b2 -> ([d8, d9, d11], {a1, b2}).
    fn task_items(&self, task: &str) -> (Vec<&str>, BTreeSet<&str>) {
        self.questions
            .iter()
            .filter(|(_, question)| question.state == QState::Pending)
            .filter_map(|(id, question)| Some((id.as_str(), self.question_node(question)?)))
            .filter(|(_, node)| document_of(node) == task)
            .unzip()
    }

    /// The N of `task`, or of a document above it, that is talking one of `items` over with the
    /// user: the others join it, and none goes down to a step's N again. Example: d8 in talk at
    /// the task's n1, d11 answered -> d8 stays with "n1".
    fn task_talker(&self, task: &str, items: &[&str]) -> Option<&str> {
        let mut agents = self.agents.iter();
        let talks = agents.find(|(_, agent)| {
            let above = agent.node.as_deref();
            above.is_some_and(|node| at_or_below(task, node))
                && items.iter().any(|item| agent.told.contains(*item))
        });
        talks.map(|(id, _)| id.as_str())
    }

    /// The agent item `id` is in talk with, e.g. "d8" given to n5 -> Some("n5").
    pub fn talker(&self, id: &str) -> Option<&str> {
        let mut agents = self.agents.iter();
        let talks = agents.find(|(_, agent)| agent.told.contains(id));
        talks.map(|(agent, _)| agent.as_str())
    }

    /// Items `ids` were put before agent `id` in its present session: opening it again does not
    /// bring them again, and nobody else is talking them over any more. Example: ("n3", ["d1",
    /// "d2"]), d1 given to n5 before -> n3 told [d1, d2], n5 nothing.
    pub fn note_told(&mut self, id: &str, ids: Vec<String>) {
        if !self.agents.contains_key(id) {
            return;
        }
        for (other, agent) in &mut self.agents {
            if other == id {
                agent.told.extend(ids.iter().cloned());
            } else {
                agent.told.retain(|item| !ids.contains(item));
            }
        }
    }

    /// Agent `id` starts a new session, which knows no item yet. Example: "n3" told [d1] -> [].
    pub fn forget_told(&mut self, id: &str) {
        if let Some(agent) = self.agents.get_mut(id) {
            agent.told.clear();
        }
    }

    /// The NS a question lands in, after checking the asker and its change. Example: K m1/k13
    /// on c34 (declared to k13) -> m1's NS; a K without a change -> Err(AskerNeedsChange);
    /// gsdv -> the change's NS, else "main".
    fn question_ns(&self, asker: &Asker, change: Option<&str>) -> Result<String, LedgerError> {
        if let Some(id) = change {
            let owner = &self
                .changes
                .get(id)
                .ok_or_else(|| LedgerError::UnknownChange(id.to_owned()))?
                .m;
            if asker.m().is_some_and(|m| m != owner) {
                return Err(LedgerError::ChangeOfOtherM {
                    change: id.to_owned(),
                    m: owner.clone(),
                });
            }
        }
        match asker {
            Asker::Gsdv => Ok(change
                .and_then(|id| self.changes.get(id))
                .map_or_else(|| MAIN_NS.to_owned(), |c| c.ns.clone())),
            Asker::M { id } => Ok(self.agent_as(id, AgentRole::M)?.ns.clone()),
            Asker::K { m, label } => {
                if !is_k_label(label) {
                    return Err(LedgerError::BadKLabel(label.clone()));
                }
                let ns = self.agent_as(m, AgentRole::M)?.ns.clone();
                let change = change.ok_or(LedgerError::AskerNeedsChange)?;
                if !self.k_changes(m, label).contains(change) {
                    return Err(LedgerError::NotDeclared {
                        k: asker.id(),
                        change: change.to_owned(),
                    });
                }
                Ok(ns)
            }
        }
    }

    /// Put a question on the pending list and return its ID. Example: k13 of m1 asks on c34
    /// -> "d1" in m1's NS; a blank text -> Err(EmptyText).
    pub fn ask(&mut self, draft: QuestionDraft, at: u64) -> Result<String, LedgerError> {
        require_text(&draft.text)?;
        let ns = self.question_ns(&draft.asker, draft.change.as_deref())?;
        self.serials.question += 1;
        let id = format!("d{}", self.serials.question);
        self.questions.insert(
            id.clone(),
            Question {
                ns,
                asker: draft.asker,
                kind: draft.kind,
                change: draft.change,
                text: draft.text,
                options: draft.options,
                recommend: draft.recommend,
                detail: draft.detail,
                at,
                state: QState::Pending,
            },
        );
        Ok(id)
    }

    /// Pending questions, of one NS or all, oldest first, e.g. Some("main") -> [d1, d4].
    pub fn pending(&self, ns: Option<&str>) -> Vec<(&str, &Question)> {
        let mut list: Vec<(&str, &Question)> = self
            .questions
            .iter()
            .filter(|(_, q)| q.state == QState::Pending)
            .filter(|(_, q)| ns.is_none_or(|ns| q.ns == ns))
            .map(|(id, q)| (id.as_str(), q))
            .collect();
        list.sort_by_key(|(id, _)| super::serial_of(id));
        list
    }

    /// The pending gate item, e.g. Some("d3") while the test-machine lease is not settled.
    pub fn pending_gate(&self) -> Option<&str> {
        self.questions
            .iter()
            .find(|(_, q)| q.kind == QKind::Gate && q.state == QState::Pending)
            .map(|(id, _)| id.as_str())
    }

    /// Raise the workspace's gate item in NS Main, once: a pending one is returned as it is.
    /// Example: lease not settled -> "d3"; again, also after a restart -> "d3".
    pub fn raise_gate(&mut self, at: u64) -> Result<String, LedgerError> {
        if let Some(id) = self.pending_gate() {
            return Ok(id.to_owned());
        }
        let mut draft = QuestionDraft::ask(
            Asker::Gsdv,
            None,
            "测试机租约还没定：这个工作区要不要用测试机，怎么用？",
        );
        draft.kind = QKind::Gate;
        draft.detail = Some(
            "定下来之前只有 Main 的主对话能用，其他 NS 的主对话、N 和 M 都不启动。\n\
             可以只在本机测试；或用 gsdv 的租约（机器登记在 .gsdv/machines.json）；\
             或用工作区 Makefile 自己的租约目标。定好后 gsdv 自动移除这一项。"
                .to_owned(),
        );
        self.ask(draft, at)
    }

    /// A pending question, e.g. "d155" -> Ok; answered -> Err(QuestionClosed).
    pub fn pending_question(&self, id: &str) -> Result<&Question, LedgerError> {
        let question = self
            .questions
            .get(id)
            .ok_or_else(|| LedgerError::UnknownQuestion(id.to_owned()))?;
        if question.state != QState::Pending {
            return Err(LedgerError::QuestionClosed(id.to_owned()));
        }
        Ok(question)
    }

    /// Check that agent `by` may settle `id` now: pending, and `by` is its NS's Main or the N of a
    /// document it is about or below. Example: ("n3" of shop#p1/t1, d155 on shop#p1/t1/a1) -> Ok;
    /// ("n4" of shop#p1/t2, d155) and (c-search, d155 of main) -> Err(NotYours).
    pub(super) fn check_answerer(&self, by: &str, id: &str) -> Result<&Question, LedgerError> {
        let question = self.pending_question(id)?;
        let agent = self
            .agents
            .get(by)
            .ok_or_else(|| LedgerError::UnknownAgent(by.to_owned()))?;
        let own = match (&agent.node, self.question_node(question)) {
            _ if agent.role == AgentRole::Main => agent.ns == question.ns,
            (Some(document), Some(node)) => at_or_below(node, document),
            _ => false,
        };
        if !own {
            return Err(LedgerError::NotYours {
                question: id.to_owned(),
                by: match self.answerer(question, None) {
                    Answerer::Agent(id) => id,
                    Answerer::NewN(_) => main_agent_id(&question.ns),
                },
            });
        }
        Ok(question)
    }

    /// Close a question. Example: ("d155", Answered) -> off the pending list, and told to no one
    /// any more.
    pub(super) fn close_question(&mut self, id: &str, state: QState) {
        let Some(question) = self.questions.get_mut(id) else {
            return;
        };
        question.state = state;
        for agent in self.agents.values_mut() {
            agent.told.remove(id);
        }
    }

    /// Mail a closed question's outcome to its asker: an M in its mailbox, a K on its change;
    /// gsdv gets none. Example: k13's d155 -> mail on c34 -> Some(seq).
    fn tell_asker(
        &mut self,
        id: &str,
        kind: MailKind,
        text: &str,
        at: u64,
    ) -> Result<Option<u64>, LedgerError> {
        let Some(question) = self.questions.get(id) else {
            return Ok(None);
        };
        let (m, change) = match &question.asker {
            Asker::Gsdv => return Ok(None),
            Asker::M { id } => (id.clone(), None),
            Asker::K { m, .. } => (m.clone(), question.change.clone()),
        };
        self.append_mail(&m, change.as_deref(), kind, text, at)
            .map(Some)
    }

    /// Agent `by` answers a question in text: it closes and the answer is mailed to its asker
    /// ([`Ledger::check_answerer`] says who may). Example: ("n3", "d155", "只要 CSV") asked by k13 on c34 -> mail on c34 "d155
    /// answered: 只要 CSV"; a "which M" item -> Err(NeedsVerdict), it is answered through
    /// [`Ledger::answer_which_m`].
    pub fn answer(
        &mut self,
        by: &str,
        id: &str,
        text: &str,
        at: u64,
    ) -> Result<Option<u64>, LedgerError> {
        require_text(text)?;
        let question = self.check_answerer(by, id)?;
        match &question.kind {
            QKind::Route { .. } => {
                return Err(LedgerError::NeedsVerdict(id.to_owned()));
            }
            QKind::Ask => {}
            QKind::Gate => return Err(LedgerError::GateOpen(id.to_owned())),
        }
        let mail = format!("{id} answered: {text}\nQuestion: {}", question.text);
        self.close_question(
            id,
            QState::Answered {
                answer: text.to_owned(),
                at,
            },
        );
        self.tell_asker(id, MailKind::Answer, &mail, at)
    }

    /// Withdraw a pending question, by its asker or its NS's Main; when the Main does it the
    /// asker is told by mail; the gate item only gsdv withdraws.
    /// Example: ("d155", "m1:k13", "已解决") -> closed, no mail;
    /// ("d155", "c-main", "不做了") -> closed, mail on c34; ("d155", "m2", …) -> Err(NotAsker).
    pub fn withdraw(
        &mut self,
        id: &str,
        by: &str,
        reason: &str,
        at: u64,
    ) -> Result<Option<u64>, LedgerError> {
        require_text(reason)?;
        let question = self.pending_question(id)?;
        let asker = question.asker.id();
        if question.kind == QKind::Gate && by != asker {
            return Err(LedgerError::GateOpen(id.to_owned()));
        }
        if by != asker && by != main_agent_id(&question.ns) {
            return Err(LedgerError::NotAsker {
                question: id.to_owned(),
                by: by.to_owned(),
            });
        }
        let mail = format!(
            "{id} withdrawn by {by}: {reason}\nQuestion: {}",
            question.text
        );
        self.close_question(
            id,
            QState::Withdrawn {
                reason: reason.to_owned(),
                by: by.to_owned(),
                at,
            },
        );
        if by == asker {
            return Ok(None);
        }
        self.tell_asker(id, MailKind::Withdrawn, &mail, at)
    }
}
