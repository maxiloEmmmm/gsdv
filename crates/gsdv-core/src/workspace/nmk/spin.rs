//! The anti-spin mark (docs/nmk-v2.md §11): each agent process's [`TurnLoop`] gets its turn
//! edges, its input and its write commands; when the rule says it loops, the process is marked
//! 疑似空转 (shown on the M row, journaled) and never stopped — an M carries its K. Progress or a
//! fed quiet turn clears the mark.
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_turn_loop::{TurnLoop, TurnVerdict};
use std::hash::{Hash, Hasher};

/// The turn bookkeeping of a fresh process: its launch (role prompt or resume) feeds the first
/// turn. Example: launched(); turn_start(); turn_end() -> Quiet.
pub(super) fn launched() -> TurnLoop {
    let mut turns = TurnLoop::default();
    turns.input();
    turns
}

/// Fingerprint of a write command as sent, K name included, e.g. (`declare k13 c34`, None)
/// -> a stable u64; the same command again -> the same value.
pub(super) fn fingerprint(command: &crate::nmk_cli::Command, k: Option<&str>) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    serde_json::to_string(command)
        .unwrap_or_default()
        .hash(&mut hasher);
    k.hash(&mut hasher);
    hasher.finish()
}

impl WorkspaceRuntime {
    /// A turn edge of agent `id`: a start opens a turn, an end judges it and sets or clears
    /// the mark. Example: the third unfed turn in a row without a new command ends -> m1
    /// marked 疑似空转 3, a `spin` journal row.
    pub(super) fn nmk_spin_turn(&mut self, path: &Path, id: &str, busy: bool) {
        let Some(node) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
        else {
            return;
        };
        if busy {
            node.turns.turn_start();
            return;
        }
        let verdict = node.turns.turn_end();
        let mark = match verdict {
            TurnVerdict::Loop(turns) => Some(turns),
            TurnVerdict::Progress | TurnVerdict::Quiet => None,
        };
        let newly = mark.is_some() && node.spin.is_none();
        node.spin = mark;
        if newly {
            crate::nmk_journal::record(
                path,
                NmkEvent::Spin,
                serde_json::json!({"agent": id, "turns": mark}),
            );
        }
    }

    /// A write command from agent `id`'s process (a K's too): new work in this turn when it
    /// was not sent since the last input. Example: `declare k13 c34` -> progress; the same in
    /// the next unfed turn -> nothing new.
    pub(super) fn nmk_spin_command(&mut self, path: &Path, id: &str, fingerprint: u64) {
        if let Some(node) = self
            .nmk_view_mut(path)
            .and_then(|view| view.live.get_mut(id))
        {
            node.turns.command(fingerprint);
        }
    }
}
