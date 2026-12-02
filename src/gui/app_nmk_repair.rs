//! Startup checks of a workspace's NMK trees, run once per gsdv process before any agent or
//! integration job: the one-time line-ending repair (I-29) and the own-work check of every
//! open change (I-36). Their progress shows in the status area while agents wait.
use super::*;
use crate::gui::nmk_integration::Landed;
use crate::gui::nmk_journal::NmkEvent;
use crate::gui::nmk_mailbox::MailEntry;
use crate::gui::nmk_model::{GSDV_ACTOR, NmkMergeStatus, NmkState};
use crate::gui::nmk_own_work::{Candidate, Fixed};
use crate::gui::nmk_repair::Repaired;
use crate::gui::nmk_startup::{StartupStep, StartupTask};
use crate::gui::{nmk_journal, nmk_own_work, nmk_repair, nmk_worktree};
use serde_json::json;
use std::collections::BTreeSet;

/// Test seam: while this file exists, startup checks hold after announcing their first step,
/// so an E2E can see the status line. Example: GSDV_NMK_STARTUP_HOLD_FILE=/tmp/hold.
const HOLD_ENV: &str = "GSDV_NMK_STARTUP_HOLD_FILE";

/// What the startup checks found, e.g. no repair needed and c70/k8 rebuilt.
#[derive(Debug)]
pub(crate) struct StartupChecked {
    /// Line-ending repair per tree; None when the store already had the mark.
    eol: Option<Vec<Repaired>>,
    /// Own-work check: rebuilt changes, or why one could not be checked.
    own: Vec<Result<Fixed, String>>,
}

/// Wait while the hold file of [`HOLD_ENV`] exists (at most 60 s); no-op without it.
async fn hold() {
    let Some(file) = std::env::var_os(HOLD_ENV) else {
        return;
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while Path::new(&file).exists() && Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Sender of startup progress for one workspace and step, e.g. (OwnWork, 2, 5, "k8 c70").
pub(super) fn startup_progress(
    tx: AppEventSender,
    path: PathBuf,
    step: StartupStep,
) -> impl Fn(usize, usize, &str) + Send + Sync {
    move |done, total, item| {
        let task = StartupTask {
            step,
            item: item.to_owned(),
            done,
            total,
        };
        let _ = tx.send(AppEvent::NmkStartup(path.clone(), Some(task)));
    }
}

/// Changes of Ks to check: every open (or landing) change with a delivery, and every tree
/// that holds an open change. Example: k8's tree on c70 plus c70's delivery -> one candidate.
fn own_work_candidates(state: &NmkState) -> (Vec<Candidate>, BTreeSet<String>) {
    let open: BTreeSet<String> = state
        .changes
        .iter()
        .filter(|(_, change)| !change.accepted() || change.landing)
        .map(|(id, _)| id.clone())
        .collect();
    let mut candidates: Vec<Candidate> = Vec::new();
    for id in &open {
        for (worker, delivery) in &state.changes[id].deliveries {
            candidates.push(Candidate {
                change: id.clone(),
                worker: worker.clone(),
                tree: None,
                delivery: Some((delivery.base.clone(), delivery.head.clone())),
            });
        }
    }
    for (worker, tree) in &state.worktrees {
        let Some(change) = tree.change.as_ref().filter(|c| open.contains(*c)) else {
            continue;
        };
        match candidates
            .iter_mut()
            .find(|c| &c.change == change && &c.worker == worker)
        {
            Some(found) => found.tree = Some(tree.path.clone()),
            None => candidates.push(Candidate {
                change: change.clone(),
                worker: worker.clone(),
                tree: Some(tree.path.clone()),
                delivery: None,
            }),
        }
    }
    (candidates, open)
}

impl GsdvGuiApp {
    /// Whether this process checked the workspace's trees; starts the checks otherwise (in the
    /// background: they read every tree on disk). Example: first visit after start -> false.
    pub(super) fn nmk_trees_ready(&mut self, index: usize) -> bool {
        let workspace = &mut self.workspaces[index];
        let checked = self.nmk_views.get(&workspace.path);
        if checked.is_some_and(|view| view.trees_checked) {
            return true;
        }
        if checked.is_some_and(|view| view.repairing) {
            return false;
        }
        let path = workspace.path.clone();
        let Some(dir) = nmk_worktree::workspace_dir(&path) else {
            workspace.nmk.trees_byte_exact = true;
            self.nmk_views.entry(path).or_default().trees_checked = true;
            return true;
        };
        let eol = !workspace.nmk.trees_byte_exact;
        let (candidates, open) = own_work_candidates(&workspace.nmk);
        self.nmk_views.entry(path.clone()).or_default().repairing = true;
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
            let first = if eol {
                StartupStep::EolRepair
            } else {
                StartupStep::OwnWork
            };
            startup_progress(tx.clone(), path.clone(), first)(0, 0, "");
            hold().await;
            let eol = if eol {
                let progress = startup_progress(tx.clone(), path.clone(), StartupStep::EolRepair);
                Some(nmk_repair::repair(&dir, &progress).await)
            } else {
                None
            };
            let own = match nmk_worktree::repo_root(&path).await {
                Some(repo) => {
                    let progress = startup_progress(tx.clone(), path.clone(), StartupStep::OwnWork);
                    // No tree is created, switched or removed meanwhile.
                    let _trees = nmk_worktree::lock_trees().await;
                    nmk_own_work::scan(&repo, &dir, candidates, &open, &progress).await
                }
                None => Vec::new(),
            };
            let _ = tx.send(AppEvent::NmkTreesRepaired(
                path,
                StartupChecked { eol, own },
            ));
        });
        false
    }

    /// Show or clear the startup work of a workspace, e.g. "Checking each change's patch (2/5)".
    pub(super) fn nmk_startup_progress(&mut self, path: &Path, task: Option<StartupTask>) {
        self.nmk_views.entry(path.to_owned()).or_default().startup = task;
    }

    /// Record the checks and let the waiting work start, e.g. k1: 3 files back to LF.
    pub(super) fn nmk_trees_repaired(&mut self, path: &Path, checked: StartupChecked) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        if let Some(view) = self.nmk_views.get_mut(path) {
            view.repairing = false;
            view.trees_checked = true;
            view.startup = None;
        }
        if let Some(results) = checked.eol {
            self.nmk_eol_repaired(index, &results);
        }
        for fixed in checked.own {
            match fixed {
                Ok(fixed) => self.nmk_own_work_fixed(index, fixed),
                Err(error) => log::warn!("NMK could not check own work of {error}"),
            }
        }
        if index == self.active_workspace() {
            self.enter_nmk_workspace();
        }
        self.nmk_advance_all(index);
        self.nmk_run_merge(index);
    }

    /// Log and journal the line-ending repair and mark the store, e.g. k1: 3 files.
    fn nmk_eol_repaired(&mut self, index: usize, results: &[Repaired]) {
        let path = self.workspaces[index].path.clone();
        for result in results {
            if let Some(error) = &result.error {
                log::warn!("NMK could not check {} for CRLF: {error}", result.tree);
            } else if !result.files.is_empty() {
                log::info!(
                    "NMK restored LF in {} files of {}: {}",
                    result.files.len(),
                    result.tree,
                    result.files.join(", ")
                );
            }
        }
        nmk_journal::record(
            &path,
            NmkEvent::EolRepair,
            json!({"trees": results.iter().map(|r| json!({"tree": r.tree,
                "files": r.files, "error": r.error})).collect::<Vec<_>>()}),
        );
        // Marked even when a tree failed: blocking NMK forever is worse, and the log says which.
        self.workspaces[index].nmk.trees_byte_exact = true;
        self.mark_workspace_store_dirty();
    }

    /// Record a change whose work held other deliveries' content: the tree and delivery now
    /// sit on the rebuilt work. A delivery whose patch changed leaves review and goes back to
    /// its K; otherwise the K is told what changed in its tree.
    /// Example: c70/k8 held c71's files, patch unchanged -> bases moved, k8 told.
    fn nmk_own_work_fixed(&mut self, index: usize, fixed: Fixed) {
        let path = self.workspaces[index].path.clone();
        let (change_id, worker) = (fixed.change.clone(), fixed.worker.clone());
        let Some(first) = fixed
            .work
            .as_ref()
            .or(fixed.delivery.as_ref().map(|(stripped, _)| stripped))
        else {
            return;
        };
        let patch_changed = fixed.delivery.as_ref().is_some_and(|(_, same)| !same);
        nmk_journal::record(
            &path,
            NmkEvent::StripForeign,
            json!({"agent": worker, "change": change_id, "foreign": first.foreign,
                "dropped": first.dropped, "contested": first.contested, "backup": first.backup,
                "tree": fixed.work.is_some(), "delivery": fixed.delivery.is_some(),
                "patch_changed": patch_changed}),
        );
        let contested = if first.contested.is_empty() {
            String::new()
        } else {
            format!(
                " These files hold both its own edits and theirs, kept as they were; keep only the {change_id} part: {}.",
                first.contested.join(", ")
            )
        };
        let text = format!(
            "gsdv found other deliveries in {worker}'s work on {change_id} ({}), merged in by an older gsdv on a conflict; they would have shipped as {change_id}. gsdv took them out ({} files) and kept {worker}'s own edits; the work as it was is kept at {}.{contested}",
            first.foreign.join(", "),
            first.dropped.len(),
            first.backup
        );
        log::warn!("NMK {text}");
        let state = &mut self.workspaces[index].nmk;
        if let Some(stripped) = &fixed.work
            && let Some(tree) = state.worktrees.get_mut(&worker)
            && tree.change.as_deref() == Some(change_id.as_str())
        {
            tree.base = stripped.base.clone();
        }
        if let Some((stripped, _)) = &fixed.delivery
            && let Some(delivery) = state
                .changes
                .get_mut(&change_id)
                .and_then(|change| change.deliveries.get_mut(&worker))
        {
            delivery.base = stripped.base.clone();
            delivery.head = stripped.head.clone();
        }
        self.mark_workspace_store_dirty();
        let Some(change) = self.workspaces[index].nmk.changes.get(&change_id) else {
            return;
        };
        let plan = change.plan_round();
        let landing = change.landing;
        let in_integration = matches!(
            change.merges.get(&worker),
            Some(NmkMergeStatus::Integrated { .. } | NmkMergeStatus::Waiting { .. })
        );
        if patch_changed || !first.contested.is_empty() {
            if landing {
                // Accepted with their content in it: it must not land; the round is returned.
                self.nmk_landed(index, &change_id, Landed::Conflict(text));
                return;
            }
            if in_integration {
                self.nmk_bounce(index, &change_id, &worker, &text, &text);
                return;
            }
        }
        let state = &mut self.workspaces[index].nmk;
        // M sees it as a CC in its next digest; the K hears it only while it works on it.
        state.log_note(GSDV_ACTOR, &worker, Some(&change_id), &text);
        if state.active_assignment(&worker) == Some(change_id.as_str()) {
            let entry = MailEntry::new(Some((&change_id, plan)), text);
            self.nmk_notify(index, &worker, None, entry);
        }
    }
}
