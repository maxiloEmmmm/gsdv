//! The git identity gate of an M: before it starts, `user.name` and `user.email` must resolve in
//! every repository it will commit in (its open changes' and the documents' it owns). Checks run
//! in the background; a repository found without them is asked again on each tick, so setting
//! them is enough and the held M starts by itself.
use super::*;
use std::collections::BTreeSet;

/// What gsdv knows of the repositories' git identity (runtime state, asked again each start).
#[derive(Default)]
pub struct IdentityState {
    /// By repository (relative path): None when commits work, else the reason and the fix, e.g.
    /// {"": None, "svc/a": Some("/w/svc/a 没有设置 git 的 user.name…")}.
    repos: BTreeMap<PathBuf, Option<String>>,
    /// A check runs; its result starts the next one if needed.
    checking: bool,
    /// M the user or a main dialogue asked to start before their repositories were checked,
    /// e.g. {"m1"}.
    waiting: BTreeSet<String>,
}

/// Whether an M may start.
pub(super) enum IdentityGate {
    /// Every repository it commits in has an identity.
    Open,
    /// A repository was not checked yet.
    Unknown,
    /// Commits would fail: the reason and the fix, one part per repository.
    Missing(String),
}

impl WorkspaceRuntime {
    /// The repositories M `m` will commit in, relative to the workspace: those of its open
    /// changes and of the documents it owns. Example: m1 with c34 in svc/a and owner of web#p1
    /// -> {"svc/a", "web"}; an M with neither -> {}.
    fn nmk_m_repos(&self, index: usize, m: &str) -> BTreeSet<PathBuf> {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return BTreeSet::new();
        };
        let facts = self.nmk_facts(index);
        let changes = ledger
            .changes
            .values()
            .filter(|change| change.m == m && change.is_open())
            .filter_map(|change| self.nmk_change_repo(index, change));
        let owned = ledger
            .doc_owner
            .iter()
            .filter(|(_, owner)| owner.as_str() == m)
            .filter_map(|(node, _)| Some(self.nmk_spec_node(index, node)?.repo.clone()));
        changes
            .chain(owned)
            .filter(|repo| facts.repos.by_rel(repo).is_some())
            .collect()
    }

    /// Whether M `m` may start as far as git identity goes. Example: svc/a without user.email ->
    /// Missing("/w/svc/a 没有设置 git 的 user.email…").
    pub(super) fn nmk_identity_gate(&self, index: usize, m: &str) -> IdentityGate {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return IdentityGate::Unknown;
        };
        let mut reasons = Vec::new();
        let mut unknown = false;
        for repo in self.nmk_m_repos(index, m) {
            match view.identity.repos.get(&repo) {
                Some(None) => {}
                Some(Some(reason)) => reasons.push(reason.clone()),
                None => unknown = true,
            }
        }
        if !reasons.is_empty() {
            IdentityGate::Missing(reasons.join("；"))
        } else if unknown {
            IdentityGate::Unknown
        } else {
            IdentityGate::Open
        }
    }

    /// Start M `m` once its repositories are checked (someone asked for it now). Example: `m
    /// start m1` right after its first change in svc/a -> it starts when svc/a's check is back.
    pub(super) fn nmk_start_when_checked(&mut self, index: usize, m: &str) {
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.identity.waiting.insert(m.to_owned());
        }
        self.nmk_check_identity(index);
    }

    /// Check, in the background and once at a time, every repository an M that may run commits
    /// in and that is not known to have an identity. Example: first ledger pass with c34 in
    /// svc/a -> svc/a is asked; all known good -> nothing runs.
    pub(super) fn nmk_check_identity(&mut self, index: usize) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        if view.identity.checking {
            return;
        }
        let ask: BTreeSet<PathBuf> = ledger
            .agents
            .iter()
            .filter(|(id, agent)| {
                agent.role == crate::nmk_ledger::AgentRole::M
                    && (!agent.stopped_by_main || view.identity.waiting.contains(*id))
            })
            .flat_map(|(id, _)| self.nmk_m_repos(index, id))
            .filter(|repo| !matches!(view.identity.repos.get(repo), Some(None)))
            .collect();
        if ask.is_empty() {
            return;
        }
        let ask: Vec<(PathBuf, PathBuf)> = ask
            .into_iter()
            .map(|repo| (self.nmk_repo_path(index, &repo), repo))
            .collect();
        let path = self.slots[index].data.path.clone();
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.identity.checking = true;
        }
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut found = Vec::new();
            for (dir, repo) in ask {
                found.push((repo, crate::nmk_identity::problem(&dir).await));
            }
            (tx)(RuntimeEvent::Identity(path, found));
        });
    }

    /// Record a check: a changed answer brings the M in line again (a held one starts, a new
    /// problem shows) and the starts that waited for it go on. Example: user.name set after a
    /// refusal -> m1 starts without a restart of gsdv; the same answer again -> nothing.
    pub(super) fn nmk_identity_checked(
        &mut self,
        path: &Path,
        found: Vec<(PathBuf, Option<String>)>,
    ) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        view.identity.checking = false;
        let mut changed = false;
        for (repo, problem) in found {
            let before = view.identity.repos.insert(repo, problem.clone());
            changed |= before != Some(problem);
        }
        let waiting = std::mem::take(&mut view.identity.waiting);
        for m in waiting {
            if let Err(error) = self.nmk_ensure_running(index, &m) {
                self.push_toast(format!("{m}: {error}"), ToastLevel::Error);
            }
        }
        if changed {
            self.nmk_reconcile_again(index);
            self.mark_render_dirty();
        }
    }

    /// Each M held or about to fail for a missing identity, with the reason; one its main
    /// dialogue stopped is left out. Example: {"m1": "/w 没有设置 git 的 user.name…"}.
    pub(super) fn nmk_identity_marks(&self, index: usize) -> BTreeMap<String, String> {
        let none_missing = self.slots[index]
            .nmk
            .as_ref()
            .is_none_or(|view| view.identity.repos.values().all(Option::is_none));
        let Ok(ledger) = self.nmk_ledger(index) else {
            return BTreeMap::new();
        };
        if none_missing {
            return BTreeMap::new();
        }
        ledger
            .agents
            .iter()
            .filter(|(_, agent)| {
                agent.role == crate::nmk_ledger::AgentRole::M && !agent.stopped_by_main
            })
            .filter_map(|(id, _)| match self.nmk_identity_gate(index, id) {
                IdentityGate::Missing(reason) => Some((id.clone(), reason)),
                IdentityGate::Open | IdentityGate::Unknown => None,
            })
            .collect()
    }
}

impl IdentityState {
    /// Mix the known answers into a view key, so a new answer rebuilds the view. Example: svc/a
    /// from missing to set -> another key.
    pub(super) fn hash_into(&self, hasher: &mut impl std::hash::Hasher) {
        std::hash::Hash::hash(&self.repos, hasher);
    }
}
