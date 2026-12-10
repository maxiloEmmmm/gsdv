//! The on-demand look at the repositories NMK works in (no timer): each lane's branch head and
//! the uncommitted paths of each repository directory. The start, the end of an N turn and a
//! continue ask for it; nothing polls. A repository directory's current branch no longer
//! matters (design 2.4), so nothing here pauses NMK.
use super::*;
use crate::nmk_model::LaneKey;
use crate::{nmk_branch, nmk_trunk};

/// What one look found.
#[derive(Debug)]
pub struct RepoProbe {
    /// Head of each lane's branch now (None: the branch is gone or git failed), e.g.
    /// (svc/a · main, Some("1b42…")).
    heads: Vec<(LaneKey, Option<String>)>,
    /// Uncommitted paths per repository directory (relative to the workspace), e.g.
    /// svc/a -> ["notes.md"].
    dirty: BTreeMap<PathBuf, Vec<String>>,
}

impl<D: Default> WorkspaceRuntime<D> {
    /// Repositories NMK has work in: every lane's and every open change's, e.g. {"", "svc/a"}.
    fn nmk_busy_repos(&self, index: usize) -> BTreeSet<PathBuf> {
        let state = &self.slots[index].data.nmk;
        let mut repos: BTreeSet<PathBuf> = state
            .lanes
            .iter()
            .map(|lane| lane.key.repo.clone())
            .collect();
        for (id, change) in &state.changes {
            if change.accepted() && !state.landing(id) {
                continue;
            }
            match &change.base {
                Some(base) => {
                    repos.insert(base.repo.clone());
                }
                None => {
                    if let Some(node) = self.nmk_requirement(index, change.target()) {
                        repos.insert(node.repo.clone());
                    }
                }
            }
        }
        repos
    }

    /// Look at every lane's branch head and every busy repository's uncommitted paths in the
    /// background. Example: the user committed on main in svc/a -> that lane's trial follows.
    pub(super) fn nmk_probe_repos(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let lanes: Vec<(LaneKey, PathBuf)> = self.slots[index]
            .data
            .nmk
            .lanes
            .iter()
            .map(|lane| (lane.key.clone(), self.nmk_repo_path(index, &lane.key.repo)))
            .collect();
        let repos: Vec<(PathBuf, PathBuf)> = self
            .nmk_busy_repos(index)
            .into_iter()
            .map(|rel| {
                let abs = self.nmk_repo_path(index, &rel);
                (rel, abs)
            })
            .collect();
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.probing || view.git_checking {
            return;
        }
        view.probing = true;
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut heads = Vec::new();
            for (key, repo) in lanes {
                let head = nmk_trunk::branch_head(&repo, &key.branch)
                    .await
                    .ok()
                    .flatten();
                heads.push((key, head));
            }
            let mut dirty = BTreeMap::new();
            for (rel, repo) in repos {
                let paths = nmk_trunk::status(&repo).await.unwrap_or_default();
                if !paths.is_empty() {
                    dirty.insert(rel, paths);
                }
            }
            (tx)(RuntimeEvent::ReposProbed(path, RepoProbe { heads, dirty }));
        });
    }

    /// Record a look: uncommitted paths for the hints, moved branch heads for the lanes (a
    /// moved head makes that lane's trial stale). Example: main moved -> lane rebuild.
    pub(super) fn nmk_repos_probed(&mut self, path: &Path, probe: RepoProbe) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if let Some(view) = self.nmk_view_mut(path) {
            view.probing = false;
            view.repo_dirty = probe.dirty;
        }
        let state = &mut self.slots[index].data.nmk;
        let mut moved = false;
        for (key, head) in probe.heads {
            let Some(head) = head else {
                continue;
            };
            let lane = state.lane_mut(&key);
            if lane.head != head {
                lane.head = head;
                moved = true;
            }
        }
        if moved {
            self.mark_workspace_store_dirty();
            self.nmk_run_merge(index);
        }
    }

    /// Hint for a development submit or dispatch: the repository directory has uncommitted
    /// paths that Ks do not see (E9). Example: svc/a with notes.md -> "svc/a has 1 uncommitted …".
    pub(super) fn nmk_dirty_hint(&self, index: usize, repo: &Path) -> Option<String> {
        let view = self.nmk_view(&self.slots[index].data.path)?;
        let dirty = view.repo_dirty.get(repo)?;
        let name = if repo.as_os_str().is_empty() {
            "The workspace repository".to_owned()
        } else {
            format!("Repository {}", repo.display())
        };
        Some(format!(
            "{name} has {} uncommitted paths ({}); Ks work from the target branch head and do not see them until they are committed.",
            dirty.len(),
            nmk_branch::sample(dirty)
        ))
    }
}
