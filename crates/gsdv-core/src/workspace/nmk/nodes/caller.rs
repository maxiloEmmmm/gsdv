//! Which agent a process belongs to: the nearest ancestor that is an agent process this gsdv
//! started. The socket reads the ancestors ([`crate::hook::peer_ancestry`]); here they are
//! only compared in memory. A process whose starting command exited has no such ancestor.
use super::super::*;
use crate::nmk_socket::{Reply, Request};
use crate::process_ancestry::ProcId;

/// A command held until every opening agent terminal reported its process, e.g. the
/// SessionStart hook of a Claude whose `TerminalSpawned` is still queued.
pub(in crate::workspace::nmk) struct Waiting {
    /// The command.
    request: Request,
    /// Its process and ancestors, nearest first.
    peer: Vec<ProcId>,
    /// Where its reply goes.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

impl WorkspaceRuntime {
    /// The agent whose process is the nearest in `peer`: its workspace's rail position and ID.
    /// Pid and start time must both match, so a reused pid names nobody. Example: [cli, sh,
    /// codex] with m1's process = codex -> Some((0, "m1")); a plain agent's shell -> None.
    pub fn nmk_agent_of(&self, peer: &[ProcId]) -> Option<(usize, String)> {
        peer.iter().find_map(|process| {
            self.slots.iter().enumerate().find_map(|(index, slot)| {
                let live = &slot.nmk.as_ref()?.live;
                live.iter()
                    .find(|(_, node)| {
                        node.host.as_ref().and_then(|host| host.child_process()) == Some(*process)
                    })
                    .map(|(id, _)| (index, id.clone()))
            })
        })
    }

    /// Whether some agent's terminal is still opening, so its process is not known yet.
    /// Example: between the launch of m1 and its `TerminalSpawned` -> true.
    pub(in crate::workspace::nmk) fn nmk_opening(&self) -> bool {
        self.slots
            .iter()
            .filter_map(|slot| slot.nmk.as_ref())
            .any(|view| view.live.values().any(|node| node.host.is_none()))
    }

    /// Hold a command whose caller may be an opening agent; [`Self::nmk_retry_waiting`] runs it.
    /// Example: m1's first hook before `TerminalSpawned` -> held, then recorded for m1.
    pub(in crate::workspace::nmk) fn nmk_wait_for_caller(
        &mut self,
        request: Request,
        peer: Vec<ProcId>,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        self.nmk_waiting.push(Waiting {
            request,
            peer,
            reply,
        });
    }

    /// After each event: run the held commands once their caller is known or no terminal is
    /// opening any more. Example: `TerminalSpawned` of m1 -> its held hook runs; the launch
    /// failed -> a held command is refused.
    pub(in crate::workspace::nmk) fn nmk_retry_waiting(&mut self) {
        // A command that still has to wait comes back through `nmk_wait_for_caller`.
        for held in std::mem::take(&mut self.nmk_waiting) {
            self.nmk_request(held.request, held.peer, held.reply);
        }
    }
}
