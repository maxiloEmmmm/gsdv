//! When verification evidence ([`crate::nmk_evidence`]) and what gsdv said in dialogues
//! ([`crate::nmk_say`]) expire: on the first tick of a running
//! NMK and then once an hour per workspace, deleted in the background.
use super::*;
use crate::nmk_journal::{self, NmkEvent};
use std::time::{Duration, Instant};

/// Time between two sweeps of one workspace.
const EVERY: Duration = Duration::from_secs(60 * 60);

impl WorkspaceRuntime {
    /// Sweep the workspace's expired evidence and `say` files when a sweep is due. Example: c1 landed 8 days ago
    /// -> evidence/c1 goes, journal `evidence_swept {"changes": ["c1"]}`; nothing expired -> no
    /// file is touched.
    pub(super) fn nmk_sweep_evidence(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if view.evidence_swept.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        view.evidence_swept = Some(Instant::now());
        let Ok(ledger) = self.nmk_ledger(index) else {
            return;
        };
        let expired = crate::nmk_evidence::expired(ledger, crate::file_sink::now_ms());
        let Some(dir) = crate::nmk_worktree::workspace_dir(&path) else {
            return;
        };
        crate::task::spawn_on(&self.background_runtime, async move {
            crate::nmk_say::sweep(&dir).await;
            crate::nmk_evidence::sweep_ran(&dir).await;
            crate::verify::sweep_rooms().await;
            if expired.is_empty() {
                return;
            }
            let gone = crate::nmk_evidence::sweep(&dir, &expired).await;
            if !gone.is_empty() {
                nmk_journal::record(
                    &path,
                    NmkEvent::EvidenceSwept,
                    serde_json::json!({"changes": gone}),
                );
            }
        });
    }
}
