//! Who opened a turn, when the input route alone cannot tell (O-22 / O-24). The user pressed
//! Enter while the agent was busy: Codex either queues that message for the next turn or steers
//! it into the running one. A command that needs a user-opened turn (an N's `submit`, a plain
//! agent's `gsdv spec` write) then asks the provider's record once: a prompt typed after that
//! Enter (not a gsdv envelope) means the user's message is part of this turn. The command runs
//! again with the answer; nothing is polled.
use super::*;
use crate::nmk_socket::{Command, Progress, Reply, Request};
use tokio::sync::oneshot::Sender;

impl WorkspaceRuntime {
    /// Hold a command whose turn would be refused as not user-opened while the provider's
    /// record is read; returns the command when it can run now.
    /// Example: step N submits in a digest turn the user steered "提交开发吧" into -> None now,
    /// then [`Self::nmk_turn_checked`] runs it again.
    pub(super) fn nmk_turn_check(
        &mut self,
        request: Request,
        reply: Sender<Reply>,
        progress: Progress,
    ) -> Option<(Request, Sender<Reply>, Progress)> {
        let Some(index) = self.slot_index_by_path(&request.workspace) else {
            return Some((request, reply, progress));
        };
        let actor = request.agent_id.as_str();
        let probe = match &request.command {
            Command::AgentAddStep { .. } | Command::AgentSubmit { .. } => {
                self.spec_agent_queued_probe(&request.workspace, actor)
            }
            // A step with a submit permission (O-46) needs no look at the provider's record.
            Command::Submit { kind, .. }
                if *kind == crate::nmk_model::NmkTaskKind::Development
                    && self.slots[index].data.nmk.submit_grant(actor).is_some() =>
            {
                None
            }
            Command::Submit { .. } => self.nmk_steer_probe(index, actor),
            // A prepare turn the user may have steered a message into (O-24).
            command if self.nmk_prepare_guarded(index, actor, command) => {
                self.nmk_steer_probe(index, actor)
            }
            _ => None,
        };
        let Some((session, after)) = probe else {
            return Some((request, reply, progress));
        };
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let prompts = crate::codex_turns::prompts_since(&session, after).await;
            (tx)(RuntimeEvent::TurnChecked(
                Box::new(request),
                reply,
                progress,
                prompts,
            ));
        });
        None
    }

    /// The Codex session and Enter time to look up for an N command that needs a user-opened
    /// turn (a submit, a change in a prepare turn) that is not (yet) known as user-opened, but
    /// the user pressed Enter during this turn after the last digest.
    /// Example: Enter at 12:49 during the 12:46 digest turn -> Some((thread, 12:49)).
    fn nmk_steer_probe(
        &self,
        index: usize,
        actor: &str,
    ) -> Option<(String, chrono::DateTime<chrono::Utc>)> {
        let live = self
            .nmk_view(&self.slots[index].data.path)?
            .live
            .get(actor)?;
        if self.nmk_user_turn(index, actor) || live.kind != AgentKind::Codex {
            return None;
        }
        let queued = live.queued_enter_at?;
        if live
            .delivered_at
            .is_some_and(|delivered| delivered >= queued)
        {
            return None;
        }
        let session = self.slots[index]
            .data
            .nmk
            .session(actor, AgentKind::Codex)?
            .to_owned();
        Some((session, live.queued_enter_wall?))
    }

    /// Apply the provider's record and run the held command again: a prompt typed after the
    /// Enter makes this turn the user's (an N) or confirms `ok` (a plain agent). The queued
    /// Enter is used up either way, so the second run does not look again.
    /// Example: ["提交开发吧"] -> the N's submit goes through.
    pub(super) fn nmk_turn_checked(
        &mut self,
        request: Request,
        reply: Sender<Reply>,
        progress: Progress,
        prompts: Vec<String>,
    ) {
        let workspace = request.workspace.clone();
        let actor = request.agent_id.clone();
        // An N's command (a submit, a change in a prepare turn); otherwise a plain agent's.
        if !matches!(
            request.command,
            Command::AgentAddStep { .. } | Command::AgentSubmit { .. }
        ) {
            if let Some(live) = self.nmk_live_mut(&workspace, &actor) {
                live.queued_enter_at = None;
                live.queued_enter_wall = None;
                if !prompts.is_empty() {
                    live.user_enter_at = Some(Instant::now());
                }
            }
        } else {
            self.spec_agent_queued_checked(&workspace, &actor, prompts.first().map(String::as_str));
        }
        crate::nmk_journal::record(
            &workspace,
            crate::nmk_journal::NmkEvent::TurnCheck,
            serde_json::json!({"agent": actor, "user_prompts": prompts.len()}),
        );
        self.reply_to_nmk_request(request, reply, progress);
    }
}
