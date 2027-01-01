//! Starts that wait for a check: until gsdv knows the workspace's test-machine lease choice and
//! the git identity of an M's repositories it can neither start nor refuse an agent, so what
//! asked for it is kept and carried out when the check answers, as if it came then. Of each
//! front end only the last click is kept. The one writer of [`WorkspaceNodes::held`].
use super::action::Origin;
use super::identity::IdentityGate;
use super::*;
use crate::nmk_ledger::{AgentRole, main_agent_id};
use crate::nmk_view::{AgentOp, NmkAction};
use crate::workspace::nmk_entry::EngineStage;
use crate::workspace_env::Gate;

/// Takes the outcome of a click of the Web page, e.g. Err("d9: d9 is no longer pending").
pub type Answer = Box<dyn FnOnce(Result<(), String>) + Send>;

/// Told to the Web page whose waiting click a later one replaced.
const REPLACED: &str = "a later click replaced this one";

/// One start that waits, e.g. {agent: "c-shop", action: OpenAgent("c-shop"), origin: Desktop}.
pub(super) struct HeldStart {
    /// The agent it starts, e.g. "c-shop"; "" for an item whose agent is not known yet.
    agent: String,
    /// What was asked for, e.g. OpenAgent("n3").
    action: NmkAction,
    /// Who asked.
    origin: Origin,
    /// Who takes the outcome; None: a refusal becomes a toast.
    answer: Option<Answer>,
}

/// The waiting starts of one workspace, oldest first.
#[derive(Default)]
pub(super) struct HeldStarts(Vec<HeldStart>);

impl HeldStarts {
    /// Whether a start of agent `id` waits, e.g. "m1" clicked before its repositories were
    /// checked -> true.
    pub(super) fn wants(&self, id: &str) -> bool {
        self.0.iter().any(|held| held.agent == id)
    }
}

/// Give an outcome to who asked: `answer` takes it, without one a refusal becomes a toast.
/// Example: (None, Err("c-shop: …")) -> the toast; (None, Ok) -> nothing.
fn finish(rt: &WorkspaceRuntime, answer: Option<Answer>, result: Result<(), String>) {
    match (answer, result) {
        (Some(answer), result) => answer(result),
        (None, Err(error)) => rt.push_toast(error, ToastLevel::Error),
        (None, Ok(())) => {}
    }
}

impl WorkspaceRuntime {
    /// Whether a check still has to answer before agent `id` can start or be refused. Example:
    /// n1 before the first lease check -> true; the lease unsettled, or c-main -> false; m1
    /// whose repository was not asked for a git identity yet -> true.
    pub(crate) fn nmk_start_waits(&self, index: usize, id: &str) -> bool {
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return false;
        };
        let Ok(ledger) = self.nmk_ledger(index) else {
            return false;
        };
        let role = ledger.agents.get(id).map(|agent| agent.role);
        let Some(role) = role.filter(|_| view.engine() == EngineStage::Ready) else {
            return false;
        };
        match view.lease_gate {
            Gate::Unchecked => id != main_agent_id(ledger.oldest_ns()),
            Gate::Discussing => false,
            Gate::Passed => {
                role == AgentRole::M
                    && matches!(self.nmk_identity_gate(index, id), IdentityGate::Unknown)
            }
        }
    }

    /// Apply `action`, or keep it while the agent it starts waits for a check; `answer` takes the
    /// outcome, without one a refusal becomes a toast. Example: OpenAgent("c-shop"), then
    /// OpenAgent("c-ops") before the lease check answered -> it passes, c-ops opens, c-shop does not.
    pub(super) fn nmk_act(
        &mut self,
        path: &Path,
        action: NmkAction,
        origin: Origin,
        answer: Option<Answer>,
    ) {
        if let Some(index) = self.slot_index_by_path(path) {
            // Whose the item is follows from the documents, which are read before the lease check
            // answers: until then the click itself waits.
            if matches!(action, NmkAction::Pending(_)) && self.nmk_gate_unchecked(index) {
                self.nmk_drop_held(index, REPLACED, |held| held.origin == origin);
                let held = HeldStart {
                    agent: String::new(),
                    action,
                    origin,
                    answer,
                };
                return self.nmk_hold_start(index, held);
            }
            // From here on it is a click on that agent: it may have to wait like any other.
            if let Some(agent) = self.nmk_named_agent(index, &action) {
                return match agent {
                    Ok(id) => self.nmk_act(path, NmkAction::OpenAgent(id), origin, answer),
                    Err(error) => finish(self, answer, Err(error)),
                };
            }
            if action.opens() {
                self.nmk_drop_held(index, REPLACED, |held| held.origin == origin);
            }
            if let Some(agent) = self.nmk_agent_waited_for(index, &action) {
                return self.nmk_hold_start(
                    index,
                    HeldStart {
                        agent,
                        action,
                        origin,
                        answer,
                    },
                );
            }
        }
        let result = self.nmk_apply(path, action, origin);
        finish(self, answer, result);
    }

    /// Whether the first lease check, which follows the first load of the documents, is still to
    /// come. Example: right after the NMK view opened -> true.
    pub(super) fn nmk_gate_unchecked(&self, index: usize) -> bool {
        self.slots[index].nmk.as_ref().is_some_and(|view| {
            view.engine() == EngineStage::Ready && view.lease_gate == Gate::Unchecked
        })
    }

    /// The agent a click on a document or a 待确认 item opens, created when it is a document's
    /// first N; None for an action that is no such click. Example: Pending("d1") -> Some(Ok("n3"));
    /// Pending("d9") answered already -> Some(Err("d9: d9 is no longer pending")).
    pub(crate) fn nmk_named_agent(
        &mut self,
        index: usize,
        action: &NmkAction,
    ) -> Option<Result<String, String>> {
        let (what, agent) = match action {
            NmkAction::OpenNode { ns, node } => (node, self.nmk_n_of(index, ns, node)),
            NmkAction::Pending(id) => (id, self.nmk_pending_agent(index, id)),
            _ => return None,
        };
        Some(agent.map_err(|error| format!("{what}: {error}")))
    }

    /// Start agent `id`, shown nowhere, once the checks answered (no click asked for it).
    /// Example: `m start m1` right after its first change in svc/a -> it starts when svc/a's
    /// check is back.
    pub(crate) fn nmk_start_when_checked(&mut self, index: usize, id: &str) {
        self.nmk_hold_command(index, id, NmkAction::OpenAgent(id.to_owned()));
    }

    /// Restart agent `id` for changed settings, now or once the check it needs answered; one that
    /// may not start now keeps its process and a toast says why. Example: m1 of a repository
    /// without a git identity -> a toast, m1 keeps running with the older settings.
    pub(super) fn nmk_restart_when_checked(&mut self, index: usize, id: &str) {
        let action = NmkAction::Agent {
            id: id.to_owned(),
            op: AgentOp::Restart,
            confirmed: true,
        };
        if self.nmk_start_waits(index, id) {
            return self.nmk_hold_command(index, id, action);
        }
        let path = self.slots[index].data.path.clone();
        if let Err(error) = self.nmk_apply(&path, action, Origin::Command) {
            self.push_toast(error, ToastLevel::Error);
        }
    }

    /// Keep what gsdv itself does to agent `id` until its check answers; it takes the place of an
    /// earlier one for the same agent. Example: (0, "m1", restart) after `m start m1` -> the
    /// restart alone.
    fn nmk_hold_command(&mut self, index: usize, id: &str, action: NmkAction) {
        self.nmk_drop_held(index, REPLACED, |held| {
            held.origin == Origin::Command && held.agent == id
        });
        self.nmk_hold_start(
            index,
            HeldStart {
                agent: id.to_owned(),
                action,
                origin: Origin::Command,
                answer: None,
            },
        );
    }

    /// A check answered: carry out what waited; an M that waits for its identity check is kept
    /// again. Nothing goes on before the lease check. Example: it passes with a click on NS shop
    /// kept -> c-shop starts and shows; the lease is not settled -> the refusal.
    pub(super) fn nmk_resume_held(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        if view.lease_gate == Gate::Unchecked {
            return;
        }
        for held in std::mem::take(&mut view.held.0) {
            self.nmk_act(&path, held.action, held.origin, held.answer);
        }
    }

    /// Give up the waiting starts `which` picks; the Web page is told `why`. Example: the lease
    /// check could not read AGENTS.md -> the page's click is refused with that.
    pub(super) fn nmk_drop_held(
        &mut self,
        index: usize,
        why: &str,
        which: impl Fn(&HeldStart) -> bool,
    ) {
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        for held in view.held.0.extract_if(.., |held| which(held)) {
            if let Some(answer) = held.answer {
                answer(Err(why.to_owned()));
            }
        }
    }

    /// Agents `ids` are gone with their NS: their starts that wait are over. Example: m1 clicked
    /// before the lease check, its NS removed -> the click's sender gets a refusal.
    pub(super) fn nmk_drop_starts_of(&mut self, index: usize, ids: &[String]) {
        self.nmk_drop_held(index, "its NS was removed", |held| {
            ids.contains(&held.agent)
        });
    }

    /// Keep one start; an M's repositories are asked for now.
    /// Example: m1, stopped by its main dialogue, clicked -> svc/a is asked for its identity.
    fn nmk_hold_start(&mut self, index: usize, held: HeldStart) {
        self.slots[index]
            .nmk
            .get_or_insert_default()
            .held
            .0
            .push(held);
        self.nmk_check_identity(index);
    }

    /// The agent `action` would start that waits for a check; None when the action can go on.
    /// Example: OpenAgent("c-shop") before the lease check -> Some("c-shop"); c-shop runs
    /// already -> None; a restart ends the process first, so it waits also for a running m1.
    fn nmk_agent_waited_for(&self, index: usize, action: &NmkAction) -> Option<String> {
        let (agent, replaces) = match action {
            NmkAction::OpenAgent(id) => (id.clone(), false),
            NmkAction::Agent {
                id,
                op: AgentOp::Restart | AgentOp::NewSession,
                ..
            } => (id.clone(), true),
            _ => return None,
        };
        let waits = (replaces || !self.nmk_agent_running(index, &agent))
            && self.nmk_start_waits(index, &agent);
        waits.then_some(agent)
    }
}
