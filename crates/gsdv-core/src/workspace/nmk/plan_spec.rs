//! The documents a K works from: when its M declares a change to it, gsdv records the commit
//! of the step's spec branch it had loaded (`SpecFacts::spec_heads`) as the current plan's
//! snapshot; later edits still reach the M as document changes, and the M decides whether the
//! K follows them. A new record also gets its keep-alive ref, so a rewritten branch (`git pull
//! --rebase`) does not lose the commit.
use super::*;
use crate::nmk_ledger::SpecSnapshot;

impl WorkspaceRuntime {
    /// Record the snapshot of `change_id`'s current plan, when the step's repository is read
    /// from a spec checkout and the snapshot is new. Example: c31 plan 0 at spec 3f2a ->
    /// plan_specs {0: 3f2a} and refs/nmk/snap/c31/0/<repo-key> -> 3f2a.
    pub(super) fn nmk_record_plan_spec(&mut self, index: usize, change_id: &str) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let Some(change) = ledger.changes.get(change_id) else {
            return;
        };
        let plan = change.plan_round();
        let Some(node) = self.nmk_spec_node(index, &change.node) else {
            return;
        };
        let facts = self.nmk_facts(index);
        let Some(commit) = facts.spec_heads.get(&node.repo) else {
            return;
        };
        let spec = SpecSnapshot {
            commit: commit.clone(),
            repo: node.repo.clone(),
            document: node.repo_document.clone(),
            references: Vec::new(),
        };
        if change.plan_specs.get(&plan) == Some(&spec) {
            return;
        }
        let repo = self.nmk_repo_path(index, &spec.repo);
        let key = self.nmk_repo_key(index, &spec.repo);
        let commit = spec.commit.clone();
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        if let Some(change) = ledger.changes.get_mut(change_id) {
            change.plan_specs.insert(plan, spec);
        }
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            if let Err(error) =
                crate::nmk_snapshot_ref::keep(&repo, &change, plan, &key, &commit).await
            {
                log::warn!(
                    "NMK could not keep the spec snapshot {commit} of {change} plan {plan}: {error:#}"
                );
            }
        });
    }
}
