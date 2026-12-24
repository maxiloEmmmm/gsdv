//! Engagement of one workspace's NMK engine: the git version check runs the first time NMK is
//! needed (opening the N:M:K view, or a ledger with work when the workspace opens). The engine does not depend on the view; the runtime is its single owner.
use crate::nmk_git::GitProblem;
use tokio::runtime::Handle;

/// How far the NMK engine of a workspace has come in this process.
/// Example: the first F8 -> `Checking`, then `Ready`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum EngineStage {
    /// Nothing needed NMK yet (or the last check failed): no git check, no agents.
    #[default]
    Off,
    /// The git version check is running; callers wait for it.
    Checking,
    /// Git is usable: the runtime may load spec checkouts and start agents.
    Ready,
}

/// Why the engine was asked for, answered once the check is over.
pub enum EngineWaiter {
    /// The user opened the N:M:K view; the view switches only when git is usable.
    OpenView,
    /// The workspace opened with work its M should be doing: they come back once the engine is
    /// ready; the view stays as it is.
    Resume,
}

/// Engine stage plus the callers waiting for the pending check.
#[derive(Default)]
pub struct NmkEntry {
    /// Current stage; only [`NmkEntry::finish`] moves it out of `Checking`.
    stage: EngineStage,
    /// A fresh token also distinguishes a closed and reopened workspace at the same path.
    pending: Option<u128>,
    /// Callers waiting for the pending check, in arrival order.
    waiters: Vec<EngineWaiter>,
    /// The last check failed, e.g. git is too old.
    failed: bool,
}

impl NmkEntry {
    /// The engine stage, read by views and the runtime.
    /// Example: never engaged -> `EngineStage::Off`.
    pub fn stage(&self) -> EngineStage {
        self.stage
    }

    /// Whether nobody asked for the engine yet. Example: never engaged -> true; checking, ready or
    /// refused by the last check -> false.
    pub fn idle(&self) -> bool {
        self.stage == EngineStage::Off && !self.failed
    }

    /// Ask for the engine: Ready hands the waiter back to run now; otherwise it waits for the
    /// check, which starts if none is running. Example: two F8 presses while Off -> one check.
    pub fn request(
        &mut self,
        waiter: EngineWaiter,
        runtime: &Handle,
        complete: impl FnOnce(u128, Result<(), GitProblem>) + Send + 'static,
    ) -> Option<EngineWaiter> {
        if self.stage == EngineStage::Ready {
            return Some(waiter);
        }
        self.waiters.push(waiter);
        if self.stage == EngineStage::Off {
            let generation = rand::random();
            self.pending = Some(generation);
            self.stage = EngineStage::Checking;
            crate::task::spawn_on(runtime, async move {
                complete(generation, crate::nmk_git::require_version().await)
            });
        }
        None
    }

    /// The user went back to Agents while the check ran: a late success must not switch the
    /// view. Other waiters keep waiting. Example: F8 twice quickly -> stays on Agents.
    pub fn leave_view(&mut self) {
        self.waiters
            .retain(|waiter| !matches!(waiter, EngineWaiter::OpenView));
    }

    /// Apply the matching result: Ready on success, Off on failure (the next need checks
    /// again). Returns the waiters to answer, or None for a stale result.
    /// Example: old git -> (Err(TooOld), [OpenView]) and the stage is Off again.
    pub fn finish(
        &mut self,
        generation: u128,
        result: Result<(), GitProblem>,
    ) -> Option<(Result<(), GitProblem>, Vec<EngineWaiter>)> {
        if self.pending != Some(generation) {
            return None;
        }
        self.pending = None;
        self.failed = result.is_err();
        self.stage = if result.is_ok() {
            EngineStage::Ready
        } else {
            EngineStage::Off
        };
        Some((result, std::mem::take(&mut self.waiters)))
    }
}
