//! Removing an NS and bringing it back. What lives in it goes out of the ledger's working maps into
//! one record, [`RemovedNs`]: every list, count, nudge and lookup reads those maps, so none of them
//! has to know about removed NS. Its documents' owners and marks, its bindings, closed changes,
//! answered questions and mail stay where they are; they name an agent or NS that is not there
//! ([`Ledger::owner_entry`], [`Ledger::ns_home`]), until it comes back.
use super::{Agent, Change, Ledger, LedgerError, Ns, QKind, QState, Worktree, doc_parent};
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_block::WaitTarget;
use crate::nmk_model::NmkRequirement;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// An NS the user removed, by its ID in [`Ledger::removed_ns`], e.g. "main" -> {Main, c-main and m1, c3
/// halted}.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RemovedNs {
    /// Its name and place, as it had them.
    pub ns: Ns,
    /// Its Main conversation, N and M, with their sessions.
    pub agents: BTreeMap<String, Agent>,
    /// Its changes that had stopped with their documents; its closed ones stay as history.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub changes: BTreeMap<String, Change>,
    /// The worktrees of those changes: they stay on disk.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub worktrees: BTreeMap<String, Worktree>,
    /// Unix milliseconds when it was removed.
    pub at: u64,
}

/// The first few of `ids` for a refusal, e.g. 7 changes -> "c1、c2、c3、c4、c5 等 7 个".
fn some_of(ids: &[&str]) -> String {
    match ids.len() {
        0..=5 => ids.join("、"),
        all => format!("{} 等 {all} 个", ids[..5].join("、")),
    }
}

impl Ledger {
    /// What stands in the way of removing NS `ns`, in words, None when nothing does: it is the only
    /// one, a change of it goes on or lands, one of another NS waits for a change of it, a question
    /// of it is not answered, or a step of its documents was begun and is not finished. Example: c3 in
    /// development and d4 pending -> Some("还有在途变更 c3；还有没答的待确认 d4"); a change that
    /// stopped with its document -> None.
    pub fn keeps_ns(&self, ns: &str, docs: &[NmkRequirement]) -> Option<String> {
        if self.ns.len() == 1 {
            return Some("这是最后一个 NS".to_owned());
        }
        let mut why = Vec::new();
        let own = |id: &str| self.changes.get(id).is_some_and(|change| change.ns == ns);
        let landing: Vec<&str> = self
            .changes
            .iter()
            .filter(|(id, change)| {
                change.ns == ns
                    && (self.landing(id)
                        || change.tick_pending
                        || change.is_open() && change.verify.is_some())
            })
            .map(|(id, _)| id.as_str())
            .collect();
        if !landing.is_empty() {
            why.push(format!("{} 正在验证或合入", some_of(&landing)));
        }
        let going: Vec<&str> = self
            .changes
            .iter()
            .filter(|(id, change)| {
                change.ns == ns
                    && change.is_open()
                    && change.paused_at.is_none()
                    && !landing.contains(&id.as_str())
            })
            .map(|(id, _)| id.as_str())
            .collect();
        if !going.is_empty() {
            why.push(format!("还有在途变更 {}", some_of(&going)));
        }
        let waiting: Vec<&str> = self
            .changes
            .iter()
            .filter(|(_, change)| change.ns != ns && change.is_open())
            .filter(|(_, change)| {
                let mut waits = change.blocks.iter().flat_map(|block| &block.waits_for);
                waits.any(|target| {
                    matches!(target, WaitTarget::Change(id) if own(id)) && !self.wait_done(target)
                })
            })
            .map(|(id, _)| id.as_str())
            .collect();
        if !waiting.is_empty() {
            why.push(format!("别的 NS 的 {} 在等它的变更", some_of(&waiting)));
        }
        let asked: Vec<&str> = self
            .pending(Some(ns))
            .into_iter()
            .filter(|(_, question)| !self.passes_on(&question.kind, ns))
            .map(|(id, _)| id)
            .collect();
        if !asked.is_empty() {
            why.push(format!("还有没答的待确认 {}", some_of(&asked)));
        }
        let begun = docs.iter().filter(|doc| {
            doc.kind == Kind::Step
                && !doc.completed
                && self.active(&doc.spec_id)
                && self.ns_home(&doc.spec_id) == Some(ns)
        });
        let begun: Vec<&str> = begun.map(|doc| doc.title()).collect();
        if !begun.is_empty() {
            let steps = some_of(&begun);
            why.push(format!("还有开始了、没做完的 step：{steps}"));
        }
        (!why.is_empty()).then(|| why.join("；"))
    }

    /// Whether a pending item of NS `ns` is only there because it is the oldest one, so that it goes
    /// to the next: the test-machine lease, and the M of a document nobody claimed.
    fn passes_on(&self, kind: &QKind, ns: &str) -> bool {
        match kind {
            QKind::Gate => true,
            QKind::Route { node } => self.ns_home(node) != Some(ns),
            QKind::Ask => false,
        }
    }

    /// Remove NS `ns` at `at` with everything that lives in it; returns its agents, for the caller to
    /// stop. Err names what stands in the way ([`Ledger::keeps_ns`]). Example: ("main", …) next to
    /// ops -> ["c-main", "m1"], its documents nobody's, ops the oldest; the last NS -> Err.
    pub fn remove_ns(
        &mut self,
        ns: &str,
        docs: &[NmkRequirement],
        at: u64,
    ) -> Result<Vec<String>, String> {
        if !self.ns.contains_key(ns) {
            return Err(LedgerError::UnknownNs(ns.to_owned()).to_string());
        }
        if let Some(why) = self.keeps_ns(ns, docs) {
            return Err(why);
        }
        let Some(record) = self.ns.remove(ns) else {
            return Ok(Vec::new());
        };
        let agents: BTreeMap<String, Agent> =
            self.agents.extract_if(.., |_, one| one.ns == ns).collect();
        let changes: BTreeMap<String, Change> = self
            .changes
            .extract_if(.., |_, one| one.ns == ns && one.is_open())
            .collect();
        let worktrees = self
            .worktrees
            .extract_if(.., |id, _| changes.contains_key(id))
            .collect();
        let gone = agents.keys().cloned().collect();
        let removed = RemovedNs {
            ns: record,
            agents,
            changes,
            worktrees,
            at,
        };
        self.removed_ns.insert(ns.to_owned(), removed);
        let oldest = self.oldest_ns().to_owned();
        for question in self.questions.values_mut() {
            if question.ns == ns && question.state == QState::Pending {
                question.ns.clone_from(&oldest);
            }
        }
        Ok(gone)
    }

    /// The removed NS with this ID or name, e.g. "Main" -> Some("main"); one that is there -> None.
    pub(super) fn removed_named(&self, name: &str) -> Option<&str> {
        let name = name.trim();
        let called = |(id, one): &(&String, &RemovedNs)| {
            id.as_str() == name || super::name::same(&one.ns.label, name)
        };
        let id = self.removed_ns.iter().find(called).map(|(id, _)| id);
        id.map(String::as_str)
    }

    /// Bring removed NS `ns` back as it was. A change of it whose step another NS works on by now is
    /// cancelled: one step has one open change. Example: "main" -> c-main and m1 with their
    /// sessions, its documents, c3 still halted.
    pub(super) fn restore_ns(&mut self, ns: &str, at: u64) {
        let Some(removed) = self.removed_ns.remove(ns) else {
            return;
        };
        let taken: Vec<String> = removed
            .changes
            .iter()
            .filter(|(_, own)| {
                let mut others = self.changes.values();
                others.any(|other| other.is_open() && other.node == own.node)
            })
            .map(|(id, _)| id.clone())
            .collect();
        self.ns.insert(ns.to_owned(), removed.ns);
        self.agents.extend(removed.agents);
        self.changes.extend(removed.changes);
        self.worktrees.extend(removed.worktrees);
        for id in taken {
            let why = "它的 NS 移除期间，别的 NS 开了这个 step 的变更";
            if let Err(error) = self.cancel_change(&id, super::Asker::Gsdv.id().as_str(), why, at) {
                log::warn!("{id} came back with its NS and could not be cancelled: {error}");
            }
        }
    }

    /// Whether `node` is a document of a removed NS, by its M or by who wrote it last: until another
    /// NS claims it, nobody lists it. Example: shop#p1 of m1, NS main removed -> true for shop#p1/t1.
    pub(super) fn left_behind(&self, node: &str) -> bool {
        let gone = |m: &String| {
            let mut removed = self.removed_ns.values();
            removed.any(|one| one.agents.contains_key(m))
        };
        let its = |at: &str| {
            let wrote = self.doc_seen.get(at).and_then(|seen| seen.ns.as_ref());
            self.doc_owner.get(at).is_some_and(gone)
                || wrote.is_some_and(|ns| self.removed_ns.contains_key(ns))
        };
        !self.removed_ns.is_empty()
            && std::iter::successors(Some(node), |at| doc_parent(at)).any(its)
    }
}
