//! Whether a plain agent's turn carries the user's `ok`, when the input route alone cannot tell
//! (O-22 / O-24). The user pressed Enter while the agent was busy: Codex either queues that
//! message for the next turn or steers it into the running one. A plain agent's `gsdv spec`
//! write then asks the provider's record once: a prompt typed after that Enter (not a gsdv
//! envelope) is the user's message in this turn. The command runs again with the answer;
//! nothing is polled. NMK nodes need none of this: their commands take effect at once.
use super::*;
use crate::nmk_socket::{Command, Progress, Reply, Request};
use tokio::sync::oneshot::Sender;

impl WorkspaceRuntime {
    /// Hold a plain agent's spec write whose `ok` the input route could not see while the
    /// provider's record is read; returns the command when it can run now.
    /// Example: `gsdv spec add-step` in a turn the user steered "ok" into -> None now, then
    /// [`Self::nmk_turn_checked`] runs it again.
    pub(super) fn nmk_turn_check(
        &mut self,
        request: Request,
        reply: Sender<Reply>,
        progress: Progress,
    ) -> Option<(Request, Sender<Reply>, Progress)> {
        let actor = request.agent_id.as_str();
        let probe = match &request.command {
            Command::AgentAddStep { .. } | Command::AgentSubmit { .. } => {
                self.spec_agent_queued_probe(&request.workspace, actor)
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

    /// Apply the provider's record and run the held command again: a prompt typed after the
    /// Enter confirms the plain agent's `ok`. The queued Enter is used up either way, so the
    /// second run does not look again. Example: ["ok"] -> the agent's add-step goes through.
    pub(super) fn nmk_turn_checked(
        &mut self,
        request: Request,
        reply: Sender<Reply>,
        progress: Progress,
        prompts: Vec<String>,
    ) {
        let workspace = request.workspace.clone();
        let actor = request.agent_id.clone();
        self.spec_agent_queued_checked(&workspace, &actor, prompts.first().map(String::as_str));
        crate::nmk_journal::record(
            &workspace,
            crate::nmk_journal::NmkEvent::TurnCheck,
            serde_json::json!({"agent": actor, "user_prompts": prompts.len()}),
        );
        self.reply_to_nmk_request(request, reply, progress);
    }
}
