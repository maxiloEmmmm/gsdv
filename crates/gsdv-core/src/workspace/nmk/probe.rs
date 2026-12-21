//! The on-demand look at each lane's branch head (no timer): a documents load and a `continue`
//! ask for it; nothing polls. A head that moved (the user committed, pulled or rebased) makes
//! that lane's trial worktree stale, so the lane rebuilds it on the new head.
use super::*;
use crate::nmk_ledger::LaneKey;

/// What one look found: the head of each lane's branch now (None: gone or git failed), e.g.
/// [(svc/a · main, Some("1b42…"))].
#[derive(Debug)]
pub struct RepoProbe {
    /// Lane and its branch head.
    heads: Vec<(LaneKey, Option<String>)>,
}

impl WorkspaceRuntime {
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
