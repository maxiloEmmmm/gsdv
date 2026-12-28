//! What is done to one agent ([`AgentOp`]), by the user from its row or by saved role settings:
//! restart it in its recorded session, start it over in a new one, or stop it. An M with open
//! changes needs the user's confirmation first (its K stop with it), as `m stop` does.
use super::*;
use crate::nmk_ledger::AgentRole;
use crate::nmk_view::{AgentOp, Center};

impl WorkspaceRuntime {
    /// Run `op` on agent `id` of the workspace at `index`; `confirmed` says the user saw what it
    /// ends. Example: (0, "n1", Restart, false) -> n1 resumes its session in a new process;
    /// (0, "m1", Stop, false) with c34 open -> Err naming c34, m1 keeps running; (0, "n1",
    /// NewSession, true) -> n1's session is forgotten and a new one starts.
    pub(super) fn nmk_agent_op(
        &mut self,
        index: usize,
        id: &str,
        op: AgentOp,
        confirmed: bool,
    ) -> Result<(), String> {
        let role = self
            .nmk_ledger(index)?
            .agents
            .get(id)
            .ok_or("no such agent in this workspace's ledger")?
            .role;
        if !confirmed {
            if op == AgentOp::NewSession {
                return Err("a new session needs your confirmation".to_owned());
            }
            // Starting an M that does not run ends nothing.
            let ends = op == AgentOp::Stop || self.nmk_agent_running(index, id);
            if role == AgentRole::M && ends {
                let open = self.nmk_open_changes(index, id)?;
                if !open.is_empty() {
                    return Err(format!(
                        "{} still open, its K stop with it: confirm first",
                        open.join(", ")
                    ));
                }
            }
        }
        match op {
            AgentOp::Restart => self.nmk_replace(index, id, false),
            AgentOp::NewSession => self.nmk_replace(index, id, true),
            AgentOp::Stop if role == AgentRole::M => self
                .nmk_stop_m(index, id, true, "stopped by user")
                .map(|_| ()),
            AgentOp::Stop => {
                self.nmk_stop_process(index, id, "stopped by user");
                Ok(())
            }
        }
    }

    /// End agent `id`'s process and start it again once that is gone, in its recorded session
    /// or (`fresh`) a new one; it stays in the center if it was there. What would refuse the
    /// launch refuses before anything stops. Example: (0, "m1", true) with k13 on c34 -> m1's
    /// session forgotten, a new process whose inbox has the Resume mail "k13 → c34".
    fn nmk_replace(&mut self, index: usize, id: &str, fresh: bool) -> Result<(), String> {
        self.nmk_may_launch(index, id)?;
        let shown = self.slots[index]
            .nmk
            .as_ref()
            .is_some_and(|view| view.center.agent() == Some(id));
        let reason = if fresh { "new session" } else { "restarted" };
        self.nmk_stop_process(index, id, reason);
        if fresh {
            self.nmk_ledger_mut(index)?
                .forget_sessions(id)
                .map_err(|error| error.to_string())?;
        }
        self.launch_nmk_agent(index, id, None)?;
        if shown {
            self.nmk_show(index, Center::Agent(id.to_owned()));
        }
        Ok(())
    }
}
