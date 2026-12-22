//! Whether the target branches of open changes are behind their remote ([`crate::nmk_remote`]).
//! Each lane with an open change is fetched on the first tick and then every
//! [`fetch_every`]; one found behind is compared again (no network) every [`LOOK_EVERY`], so the
//! mark goes soon after the user pulled. A mark only: gsdv never pulls, pushes or moves a branch.
use super::*;
use crate::nmk_ledger::LaneKey;
use crate::nmk_remote::RemoteStatus;
use std::time::{Duration, Instant};

/// Time between two looks at a branch known to be behind.
const LOOK_EVERY: Duration = Duration::from_secs(30);

/// Time between two fetches of one lane, e.g. `GSDV_NMK_FETCH_SECS=1` in E2E -> 1 s; 10 minutes
/// by default.
fn fetch_every() -> Duration {
    Duration::from_secs(
        std::env::var("GSDV_NMK_FETCH_SECS")
            .ok()
            .and_then(|value| value.trim().parse().ok())
            .unwrap_or(10 * 60),
    )
}

/// What the last look at a lane's remote found.
struct LaneRemote {
    /// The local branch against its remote; None when there is nothing to compare.
    status: Option<RemoteStatus>,
    /// When it was last fetched (or a fetch failed).
    fetched: Instant,
    /// When the two refs were last compared.
    looked: Instant,
}

/// The remotes of one workspace's lanes (runtime state).
#[derive(Default)]
pub struct RemoteWatch {
    /// By lane with an open change, e.g. (svc/a, main) -> 3 behind origin/main.
    lanes: BTreeMap<LaneKey, LaneRemote>,
    /// A look runs in the background.
    looking: bool,
}

/// One lane's look: the lane, whether it was fetched, what the comparison gave.
pub type RemoteLook = (LaneKey, bool, Option<RemoteStatus>);

impl WorkspaceRuntime {
    /// The lane an open change lands in: where its branch was cut, else its node's target.
    /// Example: c34 not declared yet on a step of svc/a -> Some(svc/a · main).
    fn nmk_change_lane(&self, index: usize, change: &crate::nmk_ledger::Change) -> Option<LaneKey> {
        change.base.clone().or_else(|| {
            let node = self.nmk_spec_node(index, &change.node)?;
            self.nmk_node_lane(index, node).ok()
        })
    }

    /// Look at the remotes that are due, in the background and once at a time. Example: first
    /// tick with c34 on main -> `git fetch origin main`, then main against origin/main; no open
    /// change -> nothing runs.
    pub(super) fn nmk_watch_remotes(&mut self, index: usize) {
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let wanted: std::collections::BTreeSet<LaneKey> = ledger
            .changes
            .values()
            .filter(|change| change.is_open())
            .filter_map(|change| self.nmk_change_lane(index, change))
            .collect();
        let fetch_every = fetch_every();
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if view.remotes.looking {
            return;
        }
        view.remotes.lanes.retain(|key, _| wanted.contains(key));
        let lanes = &view.remotes.lanes;
        let due: Vec<(LaneKey, bool)> = wanted
            .into_iter()
            .filter_map(|key| {
                let known = lanes.get(&key);
                let fetch = known.is_none_or(|lane| lane.fetched.elapsed() >= fetch_every);
                let look = known.is_some_and(|lane| {
                    lane.status.as_ref().is_some_and(|status| status.behind > 0)
                        && lane.looked.elapsed() >= LOOK_EVERY
                });
                (fetch || look).then_some((key, fetch))
            })
            .collect();
        if due.is_empty() {
            return;
        }
        view.remotes.looking = true;
        let due: Vec<(LaneKey, bool, PathBuf)> = due
            .into_iter()
            .map(|(key, fetch)| {
                let repo = self.nmk_repo_path(index, &key.repo);
                (key, fetch, repo)
            })
            .collect();
        let path = self.slots[index].data.path.clone();
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let mut looks: Vec<RemoteLook> = Vec::new();
            for (key, fetch, repo) in due {
                let status = crate::nmk_remote::look(&repo, &key.branch, fetch).await;
                looks.push((key, fetch, status));
            }
            (tx)(RuntimeEvent::Remotes(path, looks));
        });
    }

    /// Record a look. Example: main 3 behind origin/main -> the M rows of its open changes show
    /// it; the user pulled -> the mark goes.
    pub(super) fn nmk_remotes_looked(&mut self, path: &Path, looks: Vec<RemoteLook>) {
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        view.remotes.looking = false;
        let now = Instant::now();
        let mut changed = false;
        for (key, fetched, status) in looks {
            let before = view.remotes.lanes.remove(&key);
            changed |= before.as_ref().and_then(|lane| lane.status.as_ref()) != status.as_ref();
            let fetched = match before {
                Some(lane) if !fetched => lane.fetched,
                _ => now,
            };
            let lane = LaneRemote {
                status,
                fetched,
                looked: now,
            };
            view.remotes.lanes.insert(key, lane);
        }
        if changed {
            self.mark_render_dirty();
        }
    }

    /// The hint of each open change whose target branch is behind its remote, naming the
    /// repository unless it is the workspace's own. Example: {"c34": "svc/a：本地 main 落后
    /// origin/main 3 个提交，请先 pull（…）"}.
    pub(super) fn nmk_behind_marks(&self, index: usize) -> BTreeMap<String, String> {
        let (Some(view), Ok(ledger)) = (self.slots[index].nmk.as_ref(), self.nmk_ledger(index))
        else {
            return BTreeMap::new();
        };
        let hints: BTreeMap<&LaneKey, String> = view
            .remotes
            .lanes
            .iter()
            .filter_map(|(key, lane)| {
                let hint = lane.status.as_ref()?.hint(&key.branch)?;
                let repo = key.repo.display().to_string();
                let hint = if repo.is_empty() {
                    hint
                } else {
                    format!("{repo}：{hint}")
                };
                Some((key, hint))
            })
            .collect();
        if hints.is_empty() {
            return BTreeMap::new();
        }
        ledger
            .changes
            .iter()
            .filter(|(_, change)| change.is_open())
            .filter_map(|(id, change)| {
                let hint = hints.get(&self.nmk_change_lane(index, change)?)?;
                Some((id.clone(), hint.clone()))
            })
            .collect()
    }
}

impl RemoteWatch {
    /// Mix what the lanes show into a view key, so a new finding rebuilds the view. Example:
    /// main from 0 to 1 behind -> another key.
    pub(super) fn hash_into(&self, hasher: &mut impl std::hash::Hasher) {
        for (key, lane) in &self.lanes {
            std::hash::Hash::hash(&(key, &lane.status), hasher);
        }
    }
}
