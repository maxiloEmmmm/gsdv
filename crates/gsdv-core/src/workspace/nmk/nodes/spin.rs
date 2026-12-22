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

    /// A sub-agent (a K) of M `id` finished: Claude reports SubagentStop with the sub-agent's
    /// agent_id and then wakes the M with its result, a turn gsdv sees no input for. That wake
    /// is input. Example: k13 ends, m1's next turn only reads its inbox -> not counted as empty.
    pub(in crate::workspace::nmk) fn nmk_spin_input(&mut self, index: usize, id: &str) {
        if let Some(live) = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.live.get_mut(id))
            .filter(|live| live.role == AgentRole::M)
        {
            live.turns.input();
        }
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
}
