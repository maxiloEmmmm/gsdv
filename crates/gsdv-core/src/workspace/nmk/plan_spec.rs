//! The documents a K works from: when its M declares a change to it, gsdv records the commit
//! of the step's spec branch it had loaded (`SpecFacts::spec_heads`) as the current plan's
//! snapshot, and the same for every coordination node whose References reach the step, walked
//! up (O-59), each at its own repository's loaded commit; later edits still reach the M as
//! document changes, and the M decides whether the K follows them. A new record also gets its
//! keep-alive refs (one per repository), so a rewritten branch (`git pull --rebase`) does not
//! lose the commits.
use super::*;
use crate::nmk_ledger::{Ledger, MailKind, SpecReference, SpecSnapshot};
use crate::nmk_model::NmkRequirement;
use std::collections::BTreeSet;

/// Whether a document change of `change_id`, mailed at or after `since`, is newer than the
/// snapshot its K works by. Example: snapshot taken at 10, the step edited at 20 -> true;
/// `declare` again at 30 -> false.
pub(super) fn snapshot_outdated(ledger: &Ledger, change_id: &str, since: u64) -> bool {
    let Some(change) = ledger.changes.get(change_id) else {
        return false;
    };
    let Some(taken) = change
        .plan_specs
        .get(&change.plan_round())
        .map(|spec| spec.at)
    else {
        return false;
    };
    ledger.mail.iter().any(|mail| {
        mail.change.as_deref() == Some(change_id)
            && mail.kind == MailKind::DocChange
            && mail.at >= since
            && mail.at > taken
    })
}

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
        // A coordination node in a repository read from its directory has no commit: left out.
        let references = self
            .nmk_coordination_above(index, node)
            .into_iter()
            .filter_map(|above| {
                Some(SpecReference {
                    node: above.spec_id.clone(),
                    commit: facts.spec_heads.get(&above.repo)?.clone(),
                    repo: above.repo.clone(),
                    document: above.repo_document.clone(),
                })
            })
            .collect();
        let spec = SpecSnapshot {
            commit: commit.clone(),
            at: crate::file_sink::now_ms(),
            repo: node.repo.clone(),
            document: node.repo_document.clone(),
            references,
        };
        let same = change.plan_specs.get(&plan).is_some_and(|known| {
            known.commit == spec.commit
                && known.document == spec.document
                && known.references == spec.references
        });
        if same {
            return;
        }
        // One keep-alive ref per repository: the step's and those of its coordination nodes.
        let mut keeps: Vec<(PathBuf, String, String)> = Vec::new();
        for (repo, commit) in std::iter::once((&spec.repo, &spec.commit)).chain(
            spec.references
                .iter()
                .map(|reference| (&reference.repo, &reference.commit)),
        ) {
            let key = self.nmk_repo_key(index, repo);
            if keeps.iter().all(|(_, _, seen)| *seen != key) {
                keeps.push((self.nmk_repo_path(index, repo), commit.clone(), key));
            }
        }
        let Ok(ledger) = self.nmk_ledger_mut(index) else {
            return;
        };
        if let Some(change) = ledger.changes.get_mut(change_id) {
            change.plan_specs.insert(plan, spec);
        }
        let change = change_id.to_owned();
        crate::task::spawn_on(&self.background_runtime, async move {
            for (repo, commit, key) in keeps {
                if let Err(error) =
                    crate::nmk_snapshot_ref::keep(&repo, &change, plan, &key, &commit).await
                {
                    log::warn!(
                        "NMK could not keep the spec snapshot {commit} of {change} plan {plan} in {}: {error:#}",
                        repo.display()
                    );
                }
            }
        });
    }

    /// The coordination nodes above `step`: those whose References list it, or list a node
    /// above it (a tree parent or another coordination node), walked up to the top over the
    /// loaded reference graph; each once, a reference cycle ends. Tree parents themselves are
    /// not coordination nodes and are left out.
    /// Example: step 3538f0 of orbit-common, listed by task orbit-api#cmyr/bftc -> [bftc row].
    fn nmk_coordination_above(&self, index: usize, step: &NmkRequirement) -> Vec<&NmkRequirement> {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return Vec::new();
        };
        let rows = &view.requirements;
        let graph = &view.facts.graph;
        let mut seen = BTreeSet::from([step.id.as_str()]);
        let mut found = Vec::new();
        let mut stack = vec![step];
        while let Some(node) = stack.pop() {
            let parent = node
                .parent
                .as_deref()
                .and_then(|parent| rows.iter().find(|row| row.id == parent))
                .map(|row| (row, false));
            let referrers = graph
                .find(&node.spec_id)
                .filter(|_| !node.spec_id.is_empty())
                .map(|at| graph.referrers(at))
                .unwrap_or_default()
                .iter()
                .filter_map(|&at| {
                    let spec_id = &graph.nodes[at].id;
                    rows.iter().find(|row| &row.spec_id == spec_id)
                })
                .map(|row| (row, true));
            for (above, coordination) in parent.into_iter().chain(referrers) {
                if seen.insert(above.id.as_str()) {
                    if coordination {
                        found.push(above);
                    }
                    stack.push(above);
                }
            }
        }
        found
    }
}
