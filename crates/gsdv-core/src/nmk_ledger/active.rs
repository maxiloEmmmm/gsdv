//! Which documents are being worked on. A document starts inactive: it is written and talked about,
//! its M sees it but gets no mail and starts nothing. The user says to begin (or not to) for a
//! step, task, project or repository; that holds for everything under it, also what comes later,
//! until the user says otherwise.
use super::{Ledger, MailKind, QState, at_or_below, doc_parent};

/// An open change that stopped with its document, e.g. {change: "c1", withdrawn: ["d5"]}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halted {
    /// The change.
    pub change: String,
    /// Its pending questions, now withdrawn.
    pub withdrawn: Vec<String>,
}

impl Ledger {
    /// Whether work on `node` may begin and go on: what the user last said for it or the nearest
    /// document above it. Example: {"shop#p1/t1": true} and "shop#p1/t1/a1b2c3" -> true; nothing
    /// said -> false.
    pub fn active(&self, node: &str) -> bool {
        let mut at = Some(node);
        while let Some(id) = at {
            if let Some(active) = self.doc_active.get(id) {
                return *active;
            }
            at = doc_parent(id);
        }
        false
    }

    /// The user begins `node` and everything under it, or leaves it alone; what was said below it
    /// before no longer counts. Example: ("shop#p1/t1", true) with a1 left alone -> a1 too.
    pub fn set_active(&mut self, node: &str, on: bool) {
        self.doc_active.retain(|id, _| !at_or_below(id, node));
        if self.active(node) != on {
            self.doc_active.insert(node.to_owned(), on);
        }
    }

    /// Refuse work on a document the user has not begun. Example: inactive "shop#p1/t1/a1" ->
    /// Err("shop#p1/t1/a1 未激活：…").
    pub fn refuse_inactive(&self, node: &str) -> Result<(), String> {
        match self.active(node) {
            true => Ok(()),
            false => Err(format!(
                "{node} 未激活：可以看、可以在设计时考虑到，但不能开工。用户说开始做时 gsdv 会来信，不用 ask 催"
            )),
        }
    }

    /// Whether [`Ledger::follow_active`] has something to do.
    pub fn active_differs(&self) -> bool {
        self.changes.values().any(|change| {
            change.is_open() && change.paused_at.is_none() != self.active(&change.node)
        })
    }

    /// Bring the open changes in line with their documents: one whose document is inactive stops
    /// (its branch and work stay, its pending questions are withdrawn, its M reads why when it is
    /// among the `running`; one that does not run has no K to stop), one whose document is active
    /// again goes on. Returns those that stopped now. Example: c1 of m1 developed by k01, d5
    /// pending on it, its step left alone -> [{c1, [d5]}], one mail on c1.
    pub fn follow_active(&mut self, running: &[String], at: u64) -> Vec<Halted> {
        let mut halted = Vec::new();
        let open: Vec<String> = self
            .changes
            .iter()
            .filter(|(_, change)| change.is_open())
            .map(|(id, _)| id.clone())
            .collect();
        for id in open {
            let change = &self.changes[&id];
            let active = self.active(&change.node);
            if active || change.paused_at.is_some() {
                if let Some(change) = self.changes.get_mut(&id).filter(|_| active) {
                    change.paused_at = None;
                }
                continue;
            }
            let (m, node) = (change.m.clone(), change.node.clone());
            let withdrawn: Vec<String> = self
                .questions
                .iter()
                .filter(|(_, one)| {
                    one.state == QState::Pending && one.change.as_deref() == Some(id.as_str())
                })
                .map(|(question, _)| question.clone())
                .collect();
            for question in &withdrawn {
                let state = QState::Withdrawn {
                    reason: format!("{node} 未激活：开始做以后还需要就重新 ask"),
                    by: "gsdv".to_owned(),
                    at,
                };
                self.close_question(question, state);
            }
            if running.contains(&m) {
                let mut text = format!(
                    "{node} 现在未激活，{id} 停手：不要再改代码、ask 或 result，分支和做到一半的东西都留着。用户说开始做时 gsdv 会来信，再接着做。"
                );
                if !withdrawn.is_empty() {
                    let ids = withdrawn.join("、");
                    text.push_str(&format!(
                        "\n收回了它的问题：{ids}；到时候还需要就重新 ask。"
                    ));
                }
                if let Err(error) = self.append_mail(&m, Some(&id), MailKind::Paused, &text, at) {
                    log::warn!("{id} stopped, its M was not told: {error}");
                }
            }
            if let Some(change) = self.changes.get_mut(&id) {
                change.paused_at = Some(at);
            }
            halted.push(Halted {
                change: id,
                withdrawn,
            });
        }
        halted
    }
}
