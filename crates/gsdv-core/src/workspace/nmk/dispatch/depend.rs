//! K's `depend`: its current work waits for other changes to land or pending decisions to be
//! settled (O-25, O-53). The K names only what it waits for; with nothing named it waits for
//! the open changes of its step's unfinished prerequisites (`前置`), which gsdv knows.
use super::*;

/// How a K waits, for refusals of `depend`.
const DEPEND_HOW: &str = "Usage: `gsdv nmk depend [ID...]`, each ID an open change cN or a pending decision dN your work needs; without IDs, the open changes of your step's unfinished prerequisites.";

impl WorkspaceRuntime {
    /// Hold the K's work on its assignment until every target landed or was settled; a second
    /// `depend` adds to the same hold. Example: k3 on c12 `depend d4 c7` -> {"held":"k3",
    /// "waits_for":[d4, c7]}; k3 `depend` on a step whose 前置 part has c2 open -> waits for c2.
    pub(super) fn nmk_depend(
        &mut self,
        index: usize,
        actor: &str,
        fixes: Vec<String>,
        change: Option<String>,
        plan: Option<u64>,
    ) -> Reply {
        let (change_id, plan) = self.nmk_worker_target(index, actor, change, plan)?;
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(&change_id).ok_or("Unknown change")?;
        change.check_worker_plan(&change_id, actor, plan)?;
        if state.active_assignment(actor) != Some(change_id.as_str()) {
            return Err("depend requires your active assignment".into());
        }
        let manager = change.manager.clone();
        let fixes = if fixes.is_empty() {
            self.nmk_prereq_waits(index, &change_id)?
        } else {
            fixes
        };
        let state = &self.slots[index].data.nmk;
        state.check_block_work(&manager, &change_id, Some(actor), &fixes.join(" "))?;
        // Open changes or pending decisions only, no cycle through the one wait graph.
        let targets = wait::wait_targets(
            state,
            &WaitTarget::Change(change_id.clone()),
            &fixes,
            &format!("{DEPEND_HOW} End this turn and ask M (`gsdv nmk ask`) when unsure."),
        )?;
        let action = crate::nmk_block::BlockedAction::Work {
            agent: actor.to_owned(),
        };
        // No reason text: 「等 d28 答复」 leads its label (O-60). gsdv continues the work once the
        // last change landed (O-25) or decision was settled (O-53).
        self.nmk_hold_waiting(
            index,
            &change_id,
            action.clone(),
            "",
            super::block::HoldWait::Add(targets),
        );
        let state = &self.slots[index].data.nmk;
        let (reason, waits) = state
            .changes
            .get(&change_id)
            .and_then(|change| change.blocks.held(&action))
            .map(|block| (block.reason_line(state), block.waits_for.clone()))
            .unwrap_or_default();
        let next = format!(
            "End this turn; gsdv continues your work once {}.",
            wait_event(&waits)
        );
        Ok(
            json!({"change_id": change_id, "held": actor, "reason": reason, "waits_for": waits, "next": next}),
        )
    }

    /// The open changes implementing the unfinished prerequisites (`前置`) of a change's step,
    /// or of a node above it: what `depend` with no ID waits for. Refused when there is none,
    /// or when an unfinished prerequisite has no open change to wait for.
    /// Example: c12 on a step after part pkg#a1b2, c6 developing it -> Ok(["c6"]); no 前置 ->
    /// Err("… no unfinished prerequisite …").
    fn nmk_prereq_waits(&self, index: usize, change_id: &str) -> Result<Vec<String>, String> {
        let none = || {
            format!(
                "your step has no unfinished prerequisite: name what you wait for. {DEPEND_HOW}"
            )
        };
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id).ok_or("Unknown change")?;
        let node = self
            .nmk_requirement(index, change.target())
            .ok_or_else(none)?;
        let facts = self.nmk_facts(index);
        let graph = &facts.graph;
        let at = graph.find(&node.spec_id).ok_or_else(none)?;
        let parts: BTreeSet<&str> = graph
            .waits(at)
            .iter()
            .filter(|wait| !graph.done(wait.from))
            .map(|wait| graph.nodes[wait.from].id.as_str())
            .collect();
        if parts.is_empty() {
            return Err(none());
        }
        let mut waits = Vec::new();
        let mut uncovered = Vec::new();
        for part in &parts {
            let one = BTreeSet::from([*part]);
            let open: Vec<String> = state
                .changes
                .iter()
                .filter(|(id, _)| state.wait_target(id).is_some())
                .filter(|(_, other)| self.nmk_within_parts(index, other.target(), &one))
                .map(|(id, _)| id.clone())
                .collect();
            if open.is_empty() {
                uncovered.push(*part);
            }
            waits.extend(open);
        }
        if !uncovered.is_empty() {
            return Err(format!(
                "prerequisite {} has no open change to wait for yet: ask M (`gsdv nmk ask`)",
                uncovered.join(", ")
            ));
        }
        Ok(waits)
    }
}
