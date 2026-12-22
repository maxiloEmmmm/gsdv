//! An M's declarations: which of its changes each K works on, e.g. "k13 做 c34、c40". gsdv
//! keeps only this; it routes change mail to the K and finds its worktrees. How many K run,
//! and when, is the M's business.
use super::{AgentRole, Ledger, LedgerError};
use std::collections::{BTreeMap, BTreeSet};

/// Whether a K name follows the naming rule, e.g. "k13" -> true, "k" / "worker1" -> false.
pub fn is_k_label(label: &str) -> bool {
    label
        .strip_prefix('k')
        .is_some_and(|serial| !serial.is_empty() && serial.bytes().all(|b| b.is_ascii_digit()))
}

impl Ledger {
    /// Replace what K `k` of M `m` works on; a change moves away from the M's other K, and an
    /// empty list (`--none`) drops the K. Example: ("m1", "k13", [c34, c40]) -> k13 = {c34,
    /// c40}; then ("m1", "k14", [c40]) -> k13 = {c34}, k14 = {c40}; ("m1", "k13", []) -> k13 gone.
    pub fn declare(&mut self, m: &str, k: &str, changes: &[&str]) -> Result<(), LedgerError> {
        self.agent_as(m, AgentRole::M)?;
        if !is_k_label(k) {
            return Err(LedgerError::BadKLabel(k.to_owned()));
        }
        for id in changes {
            let change = self
                .changes
                .get(*id)
                .ok_or_else(|| LedgerError::UnknownChange((*id).to_owned()))?;
            if change.m != m {
                return Err(LedgerError::ChangeOfOtherM {
                    change: (*id).to_owned(),
                    m: change.m.clone(),
                });
            }
            if !change.is_open() {
                return Err(LedgerError::ChangeClosed((*id).to_owned()));
            }
        }
        let wanted: BTreeSet<String> = changes.iter().map(|id| (*id).to_owned()).collect();
        let ks = self.declarations.entry(m.to_owned()).or_default();
        for set in ks.values_mut() {
            set.retain(|id| !wanted.contains(id));
        }
        ks.insert(k.to_owned(), wanted);
        ks.retain(|_, set| !set.is_empty());
        if ks.is_empty() {
            self.declarations.remove(m);
        }
        Ok(())
    }

    /// The K declarations of an M, e.g. "m1" -> {k13: {c34, c40}}; None when it has none.
    pub fn declarations_of(&self, m: &str) -> Option<&BTreeMap<String, BTreeSet<String>>> {
        self.declarations.get(m)
    }

    /// The changes K `k` of M `m` works on, e.g. ("m1", "k13") -> {c34, c40}; empty if none.
    pub fn k_changes(&self, m: &str, k: &str) -> BTreeSet<&str> {
        self.declarations
            .get(m)
            .and_then(|ks| ks.get(k))
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect()
    }

    /// Who works on a change: its K, else its M. Example: c34 of m1 declared to k13 -> "k13";
    /// declared to none -> "m1".
    pub fn worker(&self, change: &str) -> &str {
        self.change_k(change)
            .or_else(|| self.changes.get(change).map(|record| record.m.as_str()))
            .unwrap_or_default()
    }

    /// The K declared on a change by its M, e.g. "c34" -> Some("k13"); undeclared -> None.
    pub fn change_k(&self, change: &str) -> Option<&str> {
        let m = &self.changes.get(change)?.m;
        self.declarations
            .get(m)?
            .iter()
            .find(|(_, set)| set.contains(change))
            .map(|(k, _)| k.as_str())
    }
}
