//! Which documents are being worked on. A document starts inactive: it is written and talked about,
//! its M sees it but gets no mail and starts nothing. The user says to begin (or not to) for a
//! step, task, project or repository; that holds for everything under it, also what comes later,
//! until the user says otherwise. A step also needs an acceptance case: without one nobody can tell
//! when it is done, so it waits ([`Ledger::idle`]) until one is written.
use super::{Ledger, MailKind, QState, at_or_below, doc_parent};
use crate::nmk_model::NmkRequirement;
use crate::nmk_spec::JOINT_CASE;

/// Why nobody may begin work on a document.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Idle {
    /// The user has not said to begin.
    NotBegun,
    /// The user has, but the step has no acceptance case yet.
    NoCase,
    /// The step does the joint acceptance ([`Ledger::joint`]), but no case of it says what to try
    /// with the other parts.
    NoJointCase,
}

/// An open change that stopped with its document, e.g. {change: "c1", withdrawn: ["d5"]}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Halted {
    /// The change.
    pub change: String,
    /// Its pending questions, now withdrawn.
    pub withdrawn: Vec<String>,
}

impl Ledger {
    /// Why work on document `doc` may not begin, None when it may: the user has not begun it, or it
    /// is a step without an acceptance case. Every place that hands work out asks this. A change
    /// open already goes on, also when the cases were removed since. Example: a1 with a case under an
    /// active task -> None; without -> Some(NoCase); a1 with c3 open and its cases gone -> None.
    pub fn idle(&self, doc: &NmkRequirement) -> Option<Idle> {
        if !self.active(&doc.spec_id) {
            return Some(Idle::NotBegun);
        }
        self.lacks(doc)
    }

    /// The case step `doc` has to have before work on it begins, None when it has it or a change is
    /// open already. Example: a1 without a case -> Some(NoCase); a1 that waits for b2, with cases but
    /// none of the joint acceptance -> Some(NoJointCase).
    fn lacks(&self, doc: &NmkRequirement) -> Option<Idle> {
        let lacks = match () {
            () if doc.lacks_case => Idle::NoCase,
            () if !doc.joint_case && self.joint.contains_key(&doc.spec_id) => Idle::NoJointCase,
            () => return None,
        };
        (!self.working_on(&doc.spec_id)).then_some(lacks)
    }

    /// Whether a change on `node` is open, e.g. c3 on a1 in development -> true.
    fn working_on(&self, node: &str) -> bool {
        self.changes
            .values()
            .any(|change| change.is_open() && change.node == node)
    }

    /// Refuse to begin `doc` while it is [`idle`](Ledger::idle). Example: a step without a case ->
    /// Err("shop#p1/t1/a1「导出」还没有验收 case，gsdv 不开工：…").
    pub fn refuse_idle(&self, doc: &NmkRequirement) -> Result<(), String> {
        match self.idle(doc) {
            None => Ok(()),
            Some(Idle::NotBegun) => self.refuse_inactive(&doc.spec_id),
            Some(Idle::NoCase) => Err(format!(
                "{}「{}」还没有验收 case，gsdv 不开工：由文档的 N 和用户补上，补好后有信来，不用 ask 催",
                doc.spec_id,
                doc.title()
            )),
            Some(Idle::NoJointCase) => Err(format!(
                "{}「{}」负责联合验收，还没有「{JOINT_CASE}」开头的 case，gsdv 不开工：由文档的 N 和用户补上，补好后有信来，不用 ask 催",
                doc.spec_id,
                doc.title()
            )),
        }
    }

    /// The unticked steps at or under `node` that cannot be begun for want of a case, each in words
    /// ([`Idle::NoCase`], [`Idle::NoJointCase`]). Err when that is all of them: then there is nothing
    /// to begin. Example: a task with 「导出」 (a case) and 「重试」 (none) -> Ok(["「重试」还没有验收
    /// case"]); with 「重试」 alone -> Err("「重试」还没有验收 case，不能激活；先写上再激活"); a task
    /// without steps -> Ok([]).
    pub fn without_case(&self, node: &str, docs: &[NmkRequirement]) -> Result<Vec<String>, String> {
        let steps: Vec<&NmkRequirement> = docs
            .iter()
            .filter(|doc| {
                doc.kind == crate::data::WorkflowAgentTargetKind::Step
                    && !doc.completed
                    && at_or_below(&doc.spec_id, node)
            })
            .collect();
        let titles = |want: Idle| -> String {
            let of = steps.iter().filter(|step| self.lacks(step) == Some(want));
            of.map(|step| format!("「{}」", step.title())).collect()
        };
        let count = steps.iter().filter(|step| self.lacks(step).is_some());
        let all = !steps.is_empty() && count.count() == steps.len();
        let words = [
            (Idle::NoCase, "还没有验收 case".to_owned()),
            (
                Idle::NoJointCase,
                format!("负责联合验收，还没有「{JOINT_CASE}」开头的 case"),
            ),
        ];
        let without: Vec<String> = words
            .into_iter()
            .map(|(want, lacks)| (titles(want), lacks))
            .filter(|(titles, _)| !titles.is_empty())
            .map(|(titles, lacks)| format!("{titles}{lacks}"))
            .collect();
        match all {
            true => Err(format!("{}，不能激活；先写上再激活", without.join("；"))),
            false => Ok(without),
        }
    }

    /// Whether the user has begun `node`: what was last said for it or the nearest
    /// document above it. A change goes on or stops by this alone; whether work may begin is
    /// [`idle`](Ledger::idle). Example: {"shop#p1/t1": true} and "shop#p1/t1/a1b2c3" -> true; nothing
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

    /// Whether `node` is begun with everything under it, so beginning it again starts nothing new.
    /// Example: "shop#p1/t1" begun, a1 under it left alone -> false; a1 begun again -> true.
    pub fn all_active(&self, node: &str) -> bool {
        let mut said = self.doc_active.iter();
        self.active(node) && said.all(|(id, on)| *on || !at_or_below(id, node))
    }

    /// The user begins `node` and everything under it, or leaves it alone; what was said below it
    /// before no longer counts. What begins is listed again. Example: ("shop#p1/t1", true) with a1
    /// left alone -> a1 too.
    pub fn set_active(&mut self, node: &str, on: bool) {
        self.doc_active.retain(|id, _| !at_or_below(id, node));
        if self.active(node) != on {
            self.doc_active.insert(node.to_owned(), on);
        }
        if on {
            self.list_again(node, true, None);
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
