//! The looks at what changes outside gsdv: local branch heads (no fetch) and the `docs/` folders.
//! - `docs/` folders, every [`DOCS_LOOK_EVERY`] on the tick: a file written, changed or deleted in a
//!   repository, committed or not, starts the documents load, which lists it.
//! - Spec branches, every [`SPEC_LOOK_EVERY`] on the tick: a head that is not the loaded one (a
//!   commit made outside gsdv, a pull) starts the normal documents load, which mails the change
//!   to its M; nothing moved, nothing is loaded.
//! - Lanes, on demand: a documents load and a `continue` ask for it. A head that moved makes that
//!   lane's trial worktree stale, so the lane rebuilds it on the new head.
use super::*;
use crate::nmk_ledger::LaneKey;
use std::time::{Duration, Instant};

/// Time between two looks at a workspace's spec branches.
const SPEC_LOOK_EVERY: Duration = Duration::from_secs(30);

/// Time between two looks at a workspace's `docs/` folders: only names, sizes and times are read.
const DOCS_LOOK_EVERY: Duration = Duration::from_secs(3);

/// The looks at one workspace's `docs/` folders (runtime state).
#[derive(Default)]
pub struct DocsWatch {
    /// When the last look started; None before the first.
    looked: Option<Instant>,
    /// A look runs in the background.
    looking: bool,
}

/// The looks at one workspace's spec branches (runtime state).
#[derive(Default)]
pub struct SpecWatch {
    /// When the last look started; None before the first.
    looked: Option<Instant>,
    /// A look runs in the background.
    looking: bool,
    /// Per repository the (branch, head) last seen here, so a head the load cannot take (edits
    /// in the way, no spec on it) is asked for once, e.g. {"svc/a": ("main", "1b42…")}.
    seen: BTreeMap<PathBuf, (String, String)>,
}

/// One repository's spec branch and its head, e.g. ("svc/a", "main", "1b42…").
pub type SpecHead = (PathBuf, String, String);

/// What one look found: the head of each lane's branch now (None: gone or git failed), e.g.
/// [(svc/a · main, Some("1b42…"))].
#[derive(Debug)]
pub struct RepoProbe {
    /// Lane and its branch head.
    heads: Vec<(LaneKey, Option<String>)>,
}

impl WorkspaceRuntime {
    /// Read the heads of the workspace's spec branches when a look is due, in the background and
    /// once at a time; while a documents load runs, the next tick asks again. The caller checked
    /// that NMK runs here. Example: 30 s after the last look -> `rev-parse` of main in each
    /// repository.
    pub(super) fn nmk_watch_specs(&mut self, index: usize) {
        if self.slots[index].workflow.loading {
            return;
        }
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let watch = &mut view.specs;
        if watch.looking
            || watch
                .looked
                .is_some_and(|at| at.elapsed() < SPEC_LOOK_EVERY)
        {
            return;
        }
        watch.looking = true;
        watch.looked = Some(Instant::now());
        let branches = view.facts.spec_branches.clone();
        let repos: Vec<(PathBuf, String, PathBuf)> = branches
            .iter()
            .map(|(rel, branch)| (rel.clone(), branch.clone(), self.nmk_repo_path(index, rel)))
            .collect();
        let path = self.slots[index].data.path.clone();
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut heads: Vec<SpecHead> = Vec::new();
            for (rel, branch, repo) in repos {
                // A branch that is gone or a git that failed says nothing about the documents.
                if let Ok(Some(head)) = crate::nmk_trunk::branch_head(&repo, &branch).await {
                    heads.push((rel, branch, head));
                }
            }
            (tx)(RuntimeEvent::SpecHeads(path, heads));
        });
    }

    /// Look at the `docs/` folders of the workspace's repositories when a look is due, in the
    /// background and once at a time. Example: 3 s after the last look -> [("svc/a", its stamp)].
    pub(super) fn nmk_watch_docs(&mut self, index: usize) {
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let watch = &mut view.docs;
        let recent = watch
            .looked
            .is_some_and(|at| at.elapsed() < DOCS_LOOK_EVERY);
        if watch.looking || recent {
            return;
        }
        watch.looking = true;
        watch.looked = Some(Instant::now());
        let repos: Vec<PathBuf> = view.facts.spec_branches.keys().cloned().collect();
        let specs: Vec<(PathBuf, PathBuf)> = repos
            .into_iter()
            .map(|rel| {
                let folder = self.nmk_repo_path(index, &rel);
                (rel, folder.join(crate::workflow::GSDV_SPEC_DIR))
            })
            .collect();
        let path = self.slots[index].data.path.clone();
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let stamps = crate::task::spawn_blocking(move || {
                specs
                    .into_iter()
                    .map(|(rel, spec)| (rel, crate::workflow_docs::stamp(&spec)))
                    .collect()
            })
            .await;
            (tx)(RuntimeEvent::DocFolders(path, stamps.unwrap_or_default()));
        });
    }

    /// A look at the `docs/` folders finished: load the documents again when a repository has others
    /// than the installed load saw; while a load runs the next look compares. Example: an N wrote
    /// docs/a.md -> a load, the file is listed; as loaded -> nothing.
    pub(super) fn nmk_docs_looked(&mut self, path: &Path, stamps: Vec<(PathBuf, u64)>) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let slot = &mut self.slots[index];
        if let Some(view) = slot.nmk.as_mut() {
            view.docs.looking = false;
        }
        let Some(tree) = slot
            .workflow
            .tree
            .as_ref()
            .filter(|_| !slot.workflow.loading)
        else {
            return;
        };
        let trees = std::iter::once(tree).chain(&tree.sub_workflows);
        let changed = trees.filter(|tree| !tree.is_virtual()).any(|tree| {
            let now = stamps.iter().find(|(rel, _)| *rel == tree.repo_path);
            now.is_some_and(|(_, stamp)| *stamp != tree.docs_stamp)
        });
        if changed {
            (self.present)(Presentation::Refresh(path.to_owned()));
        }
    }

    /// Record a look and start one documents load when a spec branch moved past the loaded
    /// commit. A repository without a loaded spec only has its head recorded at the first look.
    /// Example: the user committed a step on main in a terminal -> a load, its M gets the mail;
    /// the same heads as loaded -> nothing.
    pub(super) fn nmk_specs_looked(&mut self, path: &Path, heads: Vec<SpecHead>) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let loading = self.slots[index].workflow.loading;
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        view.specs.looking = false;
        if loading {
            // That load may have the new heads already: the next look compares with it.
            return;
        }
        let mut moved = false;
        for (rel, branch, head) in heads {
            // Another branch became the spec branch meanwhile: its own load follows.
            if view.facts.spec_branches.get(&rel) != Some(&branch) {
                continue;
            }
            let loaded = view.facts.spec_heads.get(&rel);
            let now = (branch, head);
            let seen = view.specs.seen.get(&rel);
            let known = loaded.is_some() || seen.is_some_and(|(branch, _)| *branch == now.0);
            moved |= known && loaded != Some(&now.1) && seen != Some(&now);
            view.specs.seen.insert(rel, now);
        }
        if moved {
            (self.present)(Presentation::Refresh(path.to_owned()));
        }
    }

    /// Look at every lane's branch head in the background, once at a time.
    /// Example: the user ran `git pull --rebase` on main -> that lane's trial follows.
    pub(super) fn nmk_probe_repos(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let lanes: Vec<(LaneKey, PathBuf)> = ledger
            .lanes
            .iter()
            .map(|lane| (lane.key.clone(), self.nmk_repo_path(index, &lane.key.repo)))
            .collect();
        if lanes.is_empty() {
            return;
        }
        let line = self.nmk_line(index);
        if line.probing {
            return;
        }
        line.probing = true;
        let sink = self.nmk_line_sink();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut heads = Vec::new();
            for (key, repo) in lanes {
                let head = crate::nmk_trunk::branch_head(&repo, &key.branch)
                    .await
                    .ok()
                    .flatten();
                heads.push((key, head));
            }
            sink(line::LineDone::Probe(path, RepoProbe { heads }));
        });
    }

    /// Record a look: moved branch heads go into the lanes (a moved head makes that lane's
    /// trial stale) and the lanes run. Example: main moved -> lane rebuild.
    pub(super) fn nmk_repos_probed(&mut self, path: &Path, probe: RepoProbe) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        self.nmk_line(index).probing = false;
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let moved: Vec<(LaneKey, String)> = probe
            .heads
            .into_iter()
            .filter_map(|(key, head)| Some((key, head?)))
            .filter(|(key, head)| ledger.lane(key).is_none_or(|lane| &lane.head != head))
            .collect();
        if moved.is_empty() {
            return;
        }
        if let Ok(ledger) = self.nmk_ledger_mut(index) {
            for (key, head) in moved {
                ledger.lane_mut(&key).head = head;
            }
        }
        self.nmk_run_merge(index);
    }
}
