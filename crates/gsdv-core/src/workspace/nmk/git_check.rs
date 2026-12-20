//! The git check every NMK start runs before any M, K or lane job.
//!
//! NMK works on commits only (decision A): no git, no identity or a git older than 2.40 pauses
//! NMK with the reason; N keeps running. Whether a repository has commits and a usable target
//! branch is checked when it is first used (a block item of that change, not a pause; design
//! 2.4).
use super::*;
use crate::nmk_git;
use crate::nmk_model::GIT_ACTOR;
use crate::nmk_startup::{StartupStep, StartupTask};

/// Test seam: while this file exists, the git check holds after announcing itself, so an
/// E2E can see the status line. Example: GSDV_NMK_STARTUP_HOLD_FILE=/tmp/hold.
const HOLD_ENV: &str = "GSDV_NMK_STARTUP_HOLD_FILE";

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

/// Sender of startup progress for one workspace and step, e.g. (Landing, 2, 5, "c70").
pub(super) fn startup_progress(
    tx: EventSink,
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
        (tx)(RuntimeEvent::Startup(path.clone(), Some(task)));
    }
}

/// The check: git version and commit identity, each bounded by [`nmk_git::CHECK_TIMEOUT`]
/// (design 2.4: repositories are checked on first use). Err holds the reason NMK pauses with.
/// Example: no user.email -> Err("gsdv commits accepted changes as you: …").
async fn check(workspace: &Path) -> Result<(), String> {
    let language = crate::data::load_app_language();
    if let Err(problem) = nmk_git::require_version().await {
        return Err(problem.message(language));
    }
    match nmk_git::has_identity(workspace).await {
        Ok(true) => Ok(()),
        Ok(false) => Err(crate::i18n::text(
            language,
            "gsdv commits accepted changes as you: set user.name and user.email in git (git config --global user.name …), then confirm recovery in M.",
        )
        .to_owned()),
        Err(problem) => Err(problem.message(language)),
    }
}

impl WorkspaceRuntime {
    /// Whether the git check passed in this process; starts it otherwise (in the background),
    /// once the engine is engaged. M, K and the lane wait for it. Example: first need -> false.
    pub(super) fn nmk_git_ready(&mut self, index: usize) -> bool {
        let path = self.slots[index].data.path.clone();
        let view = self.slots[index].nmk.get_or_insert_default();
        if view.git_ready {
            return true;
        }
        // Nothing needed NMK yet (or git itself failed): no repository checks.
        if view.git_checking || view.engine() != crate::workspace::nmk_entry::EngineStage::Ready {
            return false;
        }
        view.git_checking = true;
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            startup_progress(tx.clone(), path.clone(), StartupStep::GitCheck)(0, 0, "");
            hold().await;
            let checked = check(&path).await;
            (tx)(RuntimeEvent::GitChecked(path, checked));
        });
        false
    }

    /// Show or clear the startup work of a workspace, e.g. "Landing accepted changes (2/5)".
    pub(super) fn nmk_startup_progress(&mut self, path: &Path, task: Option<StartupTask>) {
        if let Some(view) = self.nmk_view_entry(path) {
            view.startup = task;
        }
    }

    /// Apply the git check: let the waiting work start, or pause NMK with the reason (N keeps
    /// running). Example: no git identity -> paused.
    pub(super) fn nmk_git_checked(&mut self, path: &Path, checked: Result<(), String>) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if let Some(view) = self.nmk_view_mut(path) {
            view.git_checking = false;
            view.startup = None;
        }
        if let Err(reason) = checked {
            log::warn!("NMK paused for {}: {reason}", path.display());
            let manager = self.nmk_pause_manager(index, None);
            self.pause_nmk_environment(index, &manager, GIT_ACTOR, &reason, None);
            return;
        }
        self.nmk_finish_git_start(index);
    }

    /// Open the Git gate after the check, e.g. start queued dispatches on main.
    fn nmk_finish_git_start(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        if let Some(view) = self.nmk_view_mut(&path) {
            view.git_ready = true;
        }
        // The start is one of the moments the shared checkout is looked at, and a deferred
        // check-off is tried.
        self.slots[index].nmk.get_or_insert_default().tick_retry = true;
        // The ledger's worktree entries are trusted only once checked; Ks wait for theirs.
        self.nmk_check_trees(index);
        // Work an older ledger left in mechanisms that no longer exist gets its next step.
        self.nmk_upgrade_suite(index);
        self.nmk_probe_repos(index);
        // Documents still holding `目标分支：` lines get them removed now that git is checked.
        self.nmk_branch_migrate(&path);
        // The test-machine lease gate is checked (once a load is in too).
        self.workspace_env_sync(&path);
        self.nmk_advance_all(index);
        // Recorded gate and landing runs go on before the lane picks its next job (G8).
        self.nmk_verify_resume(index);
        self.nmk_run_merge(index);
        // Managers with work and workers with open assignments start now, in either view.
        self.resume_nmk_workspace(index);
    }
}
