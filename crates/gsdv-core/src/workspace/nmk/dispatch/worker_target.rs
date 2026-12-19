//! Which assignment a K command acts on. gsdv knows it: the change it handed the K and that
//! change's current plan, so a K names neither; one it names is checked as before.
use super::*;

impl WorkspaceRuntime {
    /// The change and plan a K's `result` / `ask` / `depend` acts on: `change` or the change
    /// gsdv handed the K; `plan` or that change's current plan, unless the assignment of the
    /// current plan still waits in the K's mailbox (the K has not read it: its work may follow
    /// an older plan). Plan checks stay with the command (`check_worker_plan`).
    /// Example: k2 holding c4 at plan 1, read -> ("c4", 1); (Some("c4"), Some(0)) -> ("c4", 0),
    /// refused later as stale; c4 plan 1 queued in k2's mailbox, no plan -> Err("… your next
    /// message …"); k2 handed nothing, no change -> Err.
    pub(super) fn nmk_worker_target(
        &self,
        index: usize,
        actor: &str,
        change: Option<String>,
        plan: Option<u64>,
    ) -> Result<(String, u64), String> {
        let state = &self.slots[index].data.nmk;
        let change = match change {
            Some(change) => change,
            None => state
                .workers
                .get(actor)
                .and_then(|worker| worker.active.as_ref())
                .map(|active| active.change.clone())
                .ok_or("gsdv has handed you no assignment; end this turn")?,
        };
        if let Some(plan) = plan {
            return Ok((change, plan));
        }
        let current = state
            .changes
            .get(&change)
            .ok_or("Unknown change")?
            .plan_round();
        let unread = self
            .nmk_view(&self.slots[index].data.path)
            .and_then(|view| view.mailboxes.get(actor))
            .is_some_and(|mailbox| mailbox.holds_assignment(&change));
        if unread {
            return Err(format!(
                "the assignment of {change} plan {current} has not reached you yet: end this turn, it is your next message"
            ));
        }
        Ok((change, current))
    }
}
