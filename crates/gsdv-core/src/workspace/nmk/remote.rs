//! Read-only remote status of each lane (O-64, G12=b). At moments gsdv already has — a
//! dispatch, a delivery shown to N, an N opened, an accept, a branch move found by a
//! spec load — it fetches the lane's remote in the background (`nmk_remote::fetch`); the result
//! comes back as an event and is the only writer of `WorkspaceNodes::remotes`. A local target
//! branch behind its remote is shown (dispatch reply, accept reply, the N of each delivery
//! waiting there, the overview's attention list); a failed fetch shows nothing and is journaled.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::LaneKey;
use crate::nmk_remote::{Fetched, RemoteStatus};
use serde_json::json;

impl WorkspaceRuntime {
    /// Fetch one lane's remote in the background, unless a fetch of it is running.
    /// Example: dispatch of c39 on (core/orbit-api, main) -> `git fetch origin main` once.
    pub(super) fn nmk_fetch_lane(&mut self, index: usize, key: &LaneKey) {
        let path = self.slots[index].data.path.clone();
        let repo = self.nmk_repo_path(index, &key.repo);
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if !view.fetching.insert(key.clone()) {
            return;
        }
        let tx = self.app_event_tx.clone();
        let key = key.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let fetched = crate::nmk_remote::fetch(&repo, &key.branch).await;
            (tx)(RuntimeEvent::RemoteFetched(path, key, fetched));
        });
    }

    /// 变更的车道：切出时记下的，否则按它的 step 现在解析。Example: c88 -> svc/a · release/3.2。
    pub(super) fn nmk_change_lane(
        &self,
        index: usize,
        change: &crate::nmk_model::NmkChange,
    ) -> Option<LaneKey> {
        change.base.clone().or_else(|| {
            let node = self.nmk_requirement(index, change.target())?;
            self.nmk_node_lane(index, node).ok()
        })
    }

    /// The lane of a change by its ID (`nmk_change_lane`): where its branch was cut, else where
    /// its step lands. Example: "c39" -> (core/orbit-api, main).
    pub(super) fn nmk_lane_of(&self, index: usize, change_id: &str) -> Option<LaneKey> {
        let change = self.slots[index].data.nmk.changes.get(change_id)?;
        self.nmk_change_lane(index, change)
    }

    /// Fetch the remote of a change's lane. Example: c37 shown to its N -> its lane is fetched.
    pub(super) fn nmk_fetch_change(&mut self, index: usize, change_id: &str) {
        if let Some(key) = self.nmk_lane_of(index, change_id) {
            self.nmk_fetch_lane(index, &key);
        }
    }

    /// Fetch the remote of the lane an N's node lands in, when it has one (the workspace N has
    /// none). Example: opening the gy4g task N -> (core/orbit-api, main) is fetched.
    pub(super) fn nmk_fetch_node(&mut self, index: usize, id: &str) {
        let Some(key) = self
            .nmk_requirement(index, id)
            .and_then(|node| self.nmk_node_lane(index, node).ok())
        else {
            return;
        };
        self.nmk_fetch_lane(index, &key);
    }

    /// The 「落后」 hint of a lane from its last fetch; None when not behind or unknown.
    /// Example: (core/orbit-api, main) 3 behind -> "本地 main 落后 origin/main 3 个提交，请先 pull（…）".
    pub(super) fn nmk_remote_hint(&self, index: usize, key: &LaneKey) -> Option<String> {
        self.nmk_view(&self.slots[index].data.path)?
            .remotes
            .get(key)?
            .hint(&key.branch)
    }

    /// Every lane's 「落后」 hint for the overview, as (lane, hint), e.g. ("core/orbit-api · main",
    /// "本地 main 落后 origin/main 3 个提交…").
    pub fn nmk_remote_hints(&self, path: &Path) -> Vec<(String, String)> {
        self.nmk_view(path)
            .map(|view| {
                view.remotes
                    .iter()
                    .filter_map(|(key, status)| Some((key.to_string(), status.hint(&key.branch)?)))
                    .collect()
            })
            .unwrap_or_default()
    }

    /// Apply a fetch result (the only writer of the lane's remote status). A new 「落后」 state
    /// is journaled and told to the N of each delivery waiting for a verdict on the lane (once
    /// per remote head: the same text is not sent twice); a delivery shown after that carries
    /// the unchanged state in its own text (O-68, [`Self::nmk_review_remote_note`]). A failure,
    /// or a remote without the branch (journaled `ok`, `remote: "none"`), removes the status
    /// quietly and is journaled once per new outcome.
    /// Example: origin/main got 1ac6326 -> journal `remote_fetch {behind: 1}`, c37's N reads
    /// 「[目标分支落后远端] 本地 main 落后 origin/main 1 个提交…」.
    pub(super) fn nmk_remote_fetched(&mut self, path: &Path, key: LaneKey, fetched: Fetched) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        view.fetching.remove(&key);
        let status = match fetched {
            Fetched::NoRemote => {
                if view.remotes.remove(&key).is_some() {
                    self.mark_nmk_topology_dirty(index);
                }
                return;
            }
            Fetched::NoBranch(tracking) => {
                // A branch only the user's machine has (not pushed yet): a normal state with
                // nothing to be behind, not a failure.
                let row = json!({"lane": key.to_string(), "ok": true, "remote": "none",
                    "tracking": tracking});
                return self.nmk_fetch_uncompared(
                    index,
                    path,
                    key,
                    Fetched::NoBranch(tracking),
                    row,
                );
            }
            Fetched::Failed(reason) => {
                let row = json!({"lane": key.to_string(), "ok": false, "error": reason});
                return self.nmk_fetch_uncompared(index, path, key, Fetched::Failed(reason), row);
            }
            Fetched::Compared(status) => status,
        };
        view.fetch_outcomes.remove(&key);
        let previous = view.remotes.insert(key.clone(), status.clone());
        if previous.as_ref() == Some(&status) {
            return;
        }
        nmk_journal::record(
            path,
            NmkEvent::RemoteFetch,
            json!({"lane": key.to_string(), "ok": true, "tracking": status.tracking,
                "behind": status.behind, "ahead": status.ahead, "remote_head": status.remote_head}),
        );
        self.mark_nmk_topology_dirty(index);
        let Some(hint) = status.hint(&key.branch) else {
            return;
        };
        let waiting: Vec<(String, String, u64, u64)> = self.slots[index]
            .data
            .nmk
            .changes
            .iter()
            .filter(|(_, change)| change.base.as_ref() == Some(&key))
            .filter_map(|(id, change)| {
                let review = change.pending_review()?;
                Some((
                    id.clone(),
                    change.source_n.clone(),
                    review.round,
                    change.plan_round(),
                ))
            })
            .collect();
        for (change, source, round, plan) in waiting {
            let text = behind_note(&status, &key, &hint, &change, round);
            self.nmk_notify(
                index,
                &source,
                None,
                MailEntry::new(Some((&change, plan)), text),
            );
        }
    }

    /// A fetch that compared nothing (failed, or the remote has no such branch): the lane loses
    /// its remote status (no 「落后」 hint) and `row` is journaled once per new outcome.
    /// Example: dev never pushed, fetched twice -> one `remote_fetch {ok: true, remote: "none"}`.
    fn nmk_fetch_uncompared(
        &mut self,
        index: usize,
        path: &Path,
        key: LaneKey,
        outcome: Fetched,
        row: serde_json::Value,
    ) {
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let removed = view.remotes.remove(&key).is_some();
        if view.fetch_outcomes.get(&key) != Some(&outcome) {
            nmk_journal::record(path, NmkEvent::RemoteFetch, row);
            view.fetch_outcomes.insert(key, outcome);
        }
        if removed {
            self.mark_nmk_topology_dirty(index);
        }
    }

    /// The 「落后」 note a delivery carries when it is shown to its N (O-68): read from the
    /// lane's last fetch (`remotes`, written only by [`Self::nmk_remote_fetched`]), so a lane
    /// already behind when the delivery comes says so in the delivery itself; the fetch the
    /// delivery starts only speaks again if the remote moved meanwhile. Empty when not behind.
    /// Example: c40 round 1 while main is 1 behind origin/main -> "\n[目标分支落后远端] 本地 main
    /// 落后 origin/main 1 个提交…c40 第 1 轮交付的试用目录基于本地的 main…".
    pub(super) fn nmk_review_remote_note(
        &self,
        index: usize,
        change_id: &str,
        round: u64,
    ) -> String {
        let Some(key) = self.nmk_lane_of(index, change_id) else {
            return String::new();
        };
        let Some(status) = self
            .nmk_view(&self.slots[index].data.path)
            .and_then(|view| view.remotes.get(&key))
        else {
            return String::new();
        };
        status
            .hint(&key.branch)
            .map(|hint| format!("\n{}", behind_note(status, &key, &hint, change_id, round)))
            .unwrap_or_default()
    }
}

/// What the N of a delivery on a lane behind its remote reads (O-64 / O-68).
/// Example: (origin/main at 7447f40, main, c40, round 1) -> 「[目标分支落后远端] 本地 main 落后
/// origin/main 1 个提交…（远端 origin/main 在 7447f40…）。c40 第 1 轮交付的试用目录基于本地的 main…」.
fn behind_note(
    status: &RemoteStatus,
    key: &LaneKey,
    hint: &str,
    change: &str,
    round: u64,
) -> String {
    let remote = status.remote_head.chars().take(12).collect::<String>();
    format!(
        "[目标分支落后远端] {hint}（远端 {} 在 {remote}）。{change} 第 {round} 轮交付的试用目录基于本地的 {}，不含远端这些提交：请用户先 pull，gsdv 会按 pull 后的 {} 重建试用目录，再请用户试用、验收。",
        status.tracking, key.branch, key.branch
    )
}
