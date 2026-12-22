//! Questions for the user (待确认): asked by gsdv, a Main, an M or a K, never by an N. The
//! user clicks one to make it its NS's focus; only the focus is answered, by the NS's Main.
//! An answer or a withdrawal takes it off the pending list and mails the asker when it is an
//! M or a K (a K's on its change).
use super::{AgentRole, Ledger, LedgerError, MAIN_NS, MailKind, Proposal, main_agent_id};
use super::{is_k_label, require_text};
use serde::{Deserialize, Serialize};

/// Who asked, e.g. K {m: "m1", label: "k13"}; an N never asks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "role", rename_all = "snake_case")]
pub enum Asker {
    /// gsdv itself, e.g. the workspace precondition (gate) or which M gets a document.
    Gsdv,
    /// An NS's Main conversation (proposals, stop confirmations).
    Main {
        /// Its agent ID, e.g. "c-main".
        id: String,
    },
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
            Self::Main { id } | Self::M { id } => id.clone(),
            Self::K { m, label } => format!("{m}:{label}"),
        }
    }

    /// The M behind it, e.g. K m1/k13 -> Some("m1"), M m2 -> Some("m2"), Main -> None.
    pub fn m(&self) -> Option<&str> {
        match self {
            Self::M { id } => Some(id),
            Self::K { m, .. } => Some(m),
            Self::Gsdv | Self::Main { .. } => None,
        }
    }
}

/// What kind of item it is, e.g. a proposal the user confirms or rejects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum QKind {
    /// A plain question answered in text.
    Ask,
    /// A Main's proposal: confirmed or rejected.
    Proposal {
        /// What takes effect on confirmation.
        proposal: Proposal,
    },
    /// Stopping an M with open changes: confirmed (forced) or rejected.
    ConfirmStopM {
        /// The M, e.g. "m1".
        m: String,
    },
    /// The workspace precondition: the test-machine lease is not settled. In NS Main, at most
    /// one; settling the lease closes it, not an answer.
    Gate,
    /// A changed document no M owns: the answer names the M that gets it (and the node from
    /// then on), e.g. node "shop#p1/t1", edited by "n1".
    Route {
        /// The changed node, e.g. "shop#p1/t1".
        node: String,
        /// Who changed it, e.g. "n1"; "git" for a direct commit.
        editor: String,
    },
}

/// Where a question stands, e.g. Pending until the focus is answered.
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
    /// A proposal or stop the user confirmed.
    Confirmed {
        /// Unix milliseconds.
        at: u64,
    },
    /// A proposal or stop the user rejected.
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
    /// The NS whose Main handles it, e.g. "main".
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

impl Ledger {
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
            Asker::Main { id } => Ok(self.agent_as(id, AgentRole::Main)?.ns.clone()),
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

    /// The user clicked a pending question: it becomes its NS's focus, replacing any earlier
    /// one (which stays pending). Example: click d150 then d155 -> focus d155; returns "main".
    pub fn focus(&mut self, id: &str) -> Result<String, LedgerError> {
        let question = self.pending_question(id)?;
        let ns = question.ns.clone();
        if let Some(record) = self.ns.get_mut(&ns) {
            record.focus = Some(id.to_owned());
        }
        Ok(ns)
    }

    /// A pending question, e.g. "d155" -> Ok; answered -> Err(QuestionClosed).
    fn pending_question(&self, id: &str) -> Result<&Question, LedgerError> {
        let question = self
            .questions
            .get(id)
            .ok_or_else(|| LedgerError::UnknownQuestion(id.to_owned()))?;
        if question.state != QState::Pending {
            return Err(LedgerError::QuestionClosed(id.to_owned()));
        }
        Ok(question)
    }

    /// Check that NS `ns`'s Main may settle `id` now: pending, in that NS and its focus.
    /// Example: ("main", "d150") while the focus is d155 -> Err(NotFocus).
    pub(super) fn check_focus(&self, ns: &str, id: &str) -> Result<&Question, LedgerError> {
        let question = self.pending_question(id)?;
        if question.ns != ns {
            return Err(LedgerError::WrongNs {
                question: id.to_owned(),
                ns: question.ns.clone(),
            });
        }
        let focus = self.ns.get(ns).and_then(|record| record.focus.clone());
        if focus.as_deref() != Some(id) {
            return Err(LedgerError::NotFocus {
                question: id.to_owned(),
                focus,
            });
        }
        Ok(question)
    }

    /// Close a question: record its state and drop it as its NS's focus. Example: ("d155",
    /// Answered) -> off the pending list, focus None.
    pub(super) fn close_question(&mut self, id: &str, state: QState) {
        let Some(question) = self.questions.get_mut(id) else {
            return;
        };
        question.state = state;
        if let Some(ns) = self.ns.get_mut(&question.ns)
            && ns.focus.as_deref() == Some(id)
        {
            ns.focus = None;
        }
    }

    /// Mail a closed question's outcome to its asker: an M in its mailbox, a K on its change;
    /// gsdv and a Main get none. Example: k13's d155 -> mail on c34 -> Some(seq).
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
            Asker::Gsdv | Asker::Main { .. } => return Ok(None),
            Asker::M { id } => (id.clone(), None),
            Asker::K { m, .. } => (m.clone(), question.change.clone()),
        };
        self.append_mail(&m, change.as_deref(), kind, text, at)
            .map(Some)
    }

    /// NS `ns`'s Main answers its focus in text: the question closes and the answer is mailed
    /// to its asker; a "which M" question takes the M's ID ([`Ledger::settle_route`]).
    /// Example: ("main", "d155", "只要 CSV") asked by k13 on c34 -> mail on c34 "d155
    /// answered: 只要 CSV"; ("main", "d7", "m2") for Route {shop#p1} -> mail to m2; a proposal
    /// -> Err(NeedsVerdict).
    pub fn answer(
        &mut self,
        ns: &str,
        id: &str,
        text: &str,
        at: u64,
    ) -> Result<Option<u64>, LedgerError> {
        require_text(text)?;
        let question = self.check_focus(ns, id)?;
        match &question.kind {
            QKind::Proposal { .. } | QKind::ConfirmStopM { .. } => {
                return Err(LedgerError::NeedsVerdict(id.to_owned()));
            }
            QKind::Route { .. } => {
                return self
                    .settle_route(id, text.trim(), at)
                    .map(|route| Some(route.seq));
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
