//! The spin breaker of an M ([`crate::nmk_turn_loop`]): turns that bring nothing in and do
//! nothing new mark the M 疑似空转. It only marks: its K run inside its process, so gsdv never
//! stops it for this; a turn with progress clears the mark.
use super::*;
use crate::nmk_turn_loop::TurnVerdict;

impl WorkspaceRuntime {
    /// Feed a turn edge of M `id` to its breaker: a start opens a turn, an end judges it.
    /// Example: the third empty turn in a row ends -> m1 marked 疑似空转 (journal `spin`); a
    /// turn that sends a new command -> the mark goes.
    pub(super) fn nmk_spin_edge(&mut self, index: usize, id: &str, busy: bool) {
        let path = self.slots[index].data.path.clone();
        let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.role == AgentRole::M)
        else {
            return;
        };
        if busy {
            live.turns.turn_start();
            return;
        }
        let fields = match live.turns.turn_end() {
            TurnVerdict::Loop(turns) if !live.spinning => {
                live.spinning = true;
                serde_json::json!({"agent": id, "turns": turns})
            }
            TurnVerdict::Progress if live.spinning => {
                live.spinning = false;
                serde_json::json!({"agent": id, "cleared": true})
            }
            _ => return,
        };
        crate::nmk_journal::record(&path, NmkEvent::Spin, fields);
        self.mark_render_dirty();
    }

    /// A write command from M `id`'s process (its own or a K's with `--as`), hashed whole for
    /// the breaker. Example: `--as k13 result c34 "done"` -> m1's turn did something new; the
    /// same command again after no new input -> nothing new.
    pub(in crate::workspace::nmk) fn nmk_spin_command(
        &mut self,
        index: usize,
        id: &str,
        fingerprint: u64,
    ) {
        if let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.role == AgentRole::M)
        {
            live.turns.command(fingerprint);
        }
    }

    /// Whether M `id` of the workspace at `index` is marked 疑似空转 (its process still runs),
    /// e.g. for `status`. Example: (0, "m1") after three empty turns -> true; not running ->
    /// false.
    pub fn nmk_spinning(&self, index: usize, id: &str) -> bool {
        self.slots
            .get(index)
            .and_then(|slot| slot.nmk.as_ref())
            .and_then(|view| view.live.get(id))
            .is_some_and(|live| live.spinning)
    }
}
