//! NMK socket commands applied by the UI drain to their originating workspace.

#[path = "app_nmk_agent_settings.rs"]
mod agent_settings;
#[path = "app_nmk_resources.rs"]
mod resources;

use super::*;
use crate::gui::nmk_socket::{Command, Reply, Request};
use serde_json::{Value, json};

impl GsdvGuiApp {
    /// Wait outside the app drain for native delivery. Example: a refused Codex enqueue reaches the caller.
    pub(super) fn reply_to_nmk_request(
        &mut self,
        request: Request,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let send_only = matches!(&request.command, Command::Send { .. });
        self.nmk_delivery_receipts = Some(Vec::new());
        let outcome = self.handle_nmk_request(request);
        let receipts = self.nmk_delivery_receipts.take().unwrap_or_default();
        if outcome.is_err() || receipts.is_empty() {
            let _ = reply.send(outcome);
            return;
        }
        self.background_runtime.spawn(async move {
            let Ok(mut response) = outcome else { return };
            for receipt in receipts {
                let delivery = receipt.result().await;
                if let Err(error) = delivery {
                    if send_only {
                        let _ = reply.send(Err(error));
                        return;
                    }
                    // The mutation was already applied in the reducer. Report it and its delivery
                    // error together so a caller does not accidentally submit the same change again.
                    response["delivered"] = json!(false);
                    response["delivery_error"] = json!(error);
                    let _ = reply.send(Ok(response));
                    return;
                }
            }
            response["delivered"] = json!(true);
            let _ = reply.send(Ok(response));
        });
    }

    /// Validate the live sender before inspecting its workspace. Example: old token -> rejected.
    pub(super) fn handle_nmk_request(&mut self, req: Request) -> Reply {
        let actor = &req.agent_id;
        let index = self.nmk_validate_caller(&req.workspace, actor, &req.token)?;
        if !self.nmk_node_exists(index, actor) {
            return Err("The calling agent is no longer registered in this workspace".into());
        }
        if let Command::ReportEnvironmentFailure { reason } = &req.command {
            let state = &self.workspaces[index].nmk;
            let manager = state
                .workers
                .get(actor)
                .map(|worker| worker.manager.as_str())
                .or_else(|| state.managers.contains_key(actor).then_some(actor.as_str()))
                .ok_or("Only a worker or manager may report an execution environment failure")?
                .to_owned();
            let reason = reason.trim();
            if reason.is_empty() {
                return Err("An environment failure needs a reason".into());
            }
            self.pause_nmk_environment(index, &manager, actor, reason);
            return Ok(json!({"environment_paused":true}));
        }
        if *self.workspace_store_paused.borrow()
            && !matches!(
                &req.command,
                Command::List | Command::RegisterSession { .. } | Command::ClaudeActivity { .. }
            )
        {
            return Err(crate::gui::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        if self.workspaces[index].nmk.environment_pause.is_some()
            && !matches!(
                &req.command,
                Command::List | Command::RegisterSession { .. } | Command::ClaudeActivity { .. }
            )
        {
            return Err("NMK is paused pending workspace environment confirmation".into());
        }
        match req.command {
            Command::ReportEnvironmentFailure { .. } => {
                unreachable!("handled before the pause gate")
            }
            Command::ClaudeActivity { busy } => {
                self.nmk_claude_activity(&req.workspace, actor, busy);
                Ok(json!({}))
            }
            Command::RegisterSession {
                kind,
                session_id,
                inbox,
            } => {
                self.nmk_register_session(
                    &req.workspace,
                    actor,
                    &req.token,
                    kind,
                    &session_id,
                    inbox.as_deref(),
                );
                Ok(json!({}))
            }
            Command::List => Ok(self.nmk_registry(index, actor)),
            Command::Send { target, text } => {
                if text.trim().is_empty() {
                    return Err("message must contain text".into());
                }
                let state = &self.workspaces[index].nmk;
                if !self.nmk_node_exists(index, &target) || !state.can_send(actor, &target) {
                    return Err("message requires a direct N–M or M–K relationship".into());
                }
                self.nmk_deliver(
                    index,
                    &target,
                    &format!("[NMK message from {actor}]\n{text}"),
                )?;
                Ok(json!({"target": target}))
            }
            Command::Submit { kind, text } => {
                let source = self
                    .nmk_requirements(index)
                    .iter()
                    .find(|n| n.id == *actor)
                    .ok_or("only a requirement agent may submit a change")?
                    .clone();
                let state = &mut self.workspaces[index].nmk;
                let change_id = state.submit_change(&source, kind, &text)?;
                let manager = state.changes[&change_id].manager.clone();
                let message = format!(
                    "[NMK change {change_id} from {actor}; kind={kind}; node={}; document={}]\n{text}",
                    source.path,
                    source.document.display()
                );
                if let Err(error) = self.nmk_deliver(index, &manager, &message) {
                    // Delivery failed before queuing a turn. A retry can submit without creating a phantom change.
                    self.workspaces[index].nmk.changes.remove(&change_id);
                    return Err(error);
                }
                self.mark_workspace_store_dirty();
                Ok(json!({"change_id": change_id, "manager": manager, "source_n": actor}))
            }
            Command::Amend { change_id, text } => {
                let source = self
                    .nmk_requirements(index)
                    .iter()
                    .find(|n| n.id == *actor)
                    .ok_or("Only the originating requirement may amend this change")?;
                let document = source.document.display().to_string();
                let state = &mut self.workspaces[index].nmk;
                let previous = state
                    .changes
                    .get(&change_id)
                    .ok_or("Unknown change")?
                    .clone();
                let amended = state.amend_change(actor, &change_id, &text)?;
                let plan = state.changes[&change_id].plan_round();
                if amended {
                    let message = format!(
                        "[NMK amendment {change_id} from {actor}; document={document}; plan={plan}]\n{text}\nRead the updated document. Reassess existing assignments and shared dependencies. Dispatch work to the affected K and notify anyone whose work or verification depends on this update."
                    );
                    if let Err(error) = self.nmk_deliver(index, &previous.manager, &message) {
                        self.workspaces[index]
                            .nmk
                            .changes
                            .insert(change_id, previous);
                        return Err(error);
                    }
                    self.mark_nmk_topology_dirty(index);
                }
                Ok(json!({"change_id":change_id, "plan":plan, "amended":amended}))
            }
            Command::CreateK { label, provider } => {
                let state = &mut self.workspaces[index].nmk;
                let worker = state.create_worker(actor, label.as_deref().unwrap_or_default())?;
                if let Some(provider) = provider {
                    state.set_provider(&worker, provider);
                }
                self.mark_nmk_topology_dirty(index);
                Ok(json!({"worker_id":worker, "manager":actor}))
            }
            Command::RenameK { worker, label } => {
                self.require_nmk_worker_owner(index, actor, &worker)?;
                let label = label.trim();
                if label.is_empty() {
                    return Err("Name must contain text".into());
                }
                self.workspaces[index]
                    .nmk
                    .workers
                    .get_mut(&worker)
                    .unwrap()
                    .label = label.into();
                self.mark_nmk_topology_dirty(index);
                Ok(json!({"worker_id":worker, "label":label}))
            }
            Command::ParkK { worker } => {
                self.require_nmk_worker_owner(index, actor, &worker)?;
                let workspace = &mut self.workspaces[index];
                if workspace
                    .nmk
                    .changes
                    .values()
                    .any(|change| change.worker_has_open_assignment(&worker))
                {
                    return Err("This worker still has an unfinished assignment".into());
                }
                if workspace
                    .nmk
                    .resources
                    .values()
                    .any(|queue| queue.front().is_some_and(|holder| holder.worker == worker))
                {
                    return Err("Release this worker's exclusive resource before parking it".into());
                }
                workspace.nmk.workers.get_mut(&worker).unwrap().parked = true;
                if let Some(view) = self.nmk_views.get_mut(&workspace.path)
                    && view.selected.as_deref() == Some(&worker)
                {
                    view.selected = None;
                }
                self.stop_nmk_node(index, &worker);
                self.mark_nmk_topology_dirty(index);
                Ok(json!({"worker_id":worker, "parked":true}))
            }
            Command::Dispatch {
                change_id,
                worker,
                text,
                plan,
            } => {
                if text.as_ref().is_some_and(|v| v.trim().is_empty()) {
                    return Err("assignment instructions must contain text".into());
                }
                let state = &mut self.workspaces[index].nmk;
                if let Some(blocker) = state
                    .changes
                    .get(&change_id)
                    .filter(|change| change.manager == *actor)
                    .and_then(|change| state.blocking_change(change, &worker))
                {
                    return Err(format!("This assignment is waiting for {blocker}"));
                }
                let previously_assigned = state
                    .changes
                    .get(&change_id)
                    .is_some_and(|change| change.workers.contains(&worker));
                state.dispatch(actor, &change_id, &worker, plan)?;
                let change = &state.changes[&change_id];
                let parked = state.workers[&worker].parked;
                // Omitted instructions mean the change itself. Retrying a narrower assignment with the same text sends no second turn.
                let instructions = text.as_deref().unwrap_or(&change.text);
                let previous = change.instructions.get(&worker).unwrap_or(&change.text);
                let round = change.plan_round();
                let previous_round = change.dispatch_rounds.get(&worker).copied().unwrap_or(0);
                if parked
                    || !previously_assigned
                    || previous != instructions
                    || round != previous_round
                {
                    let message = format!(
                        "[NMK assignment {change_id} from {actor}; source_n={}; kind={}; plan={round}]\n{instructions}\nSave checkpoints with `gsdv nmk progress {change_id} TEXT --plan {round}`. Report completed work with `gsdv nmk result {change_id} TEXT --plan {round}`.",
                        change.source_n, change.kind
                    );
                    if parked {
                        state.workers.get_mut(&worker).unwrap().parked = false;
                    }
                    let receipt =
                        match self.nmk_deliver_with_queue_reset(index, &worker, &message, parked) {
                            Ok(receipt) => receipt,
                            Err(error) => {
                                if parked {
                                    self.workspaces[index]
                                        .nmk
                                        .workers
                                        .get_mut(&worker)
                                        .unwrap()
                                        .parked = true;
                                }
                                if !previously_assigned {
                                    self.workspaces[index]
                                        .nmk
                                        .changes
                                        .get_mut(&change_id)
                                        .unwrap()
                                        .workers
                                        .remove(&worker);
                                }
                                return Err(error);
                            }
                        };
                    let change = self.workspaces[index]
                        .nmk
                        .changes
                        .get_mut(&change_id)
                        .unwrap();
                    if let Some(text) = text {
                        change.instructions.insert(worker.clone(), text);
                    } else {
                        change.instructions.remove(&worker);
                    }
                    // A fresh assignment invalidates the earlier work report for this particular worker.
                    change.dispatch_rounds.insert(worker.clone(), round);
                    if round != previous_round {
                        change.progress.remove(&worker);
                    }
                    change.results.remove(&worker);
                    if round == 0 && !previously_assigned {
                        self.nmk_retire_dispatched_notice(
                            index,
                            actor,
                            &change_id,
                            receipt.clone(),
                        );
                    }
                    self.nmk_track_assignment(index, &worker, &change_id, round, receipt);
                    self.mark_nmk_topology_dirty(index);
                }
                Ok(json!({"change_id":change_id, "worker_id":worker}))
            }
            Command::ResumeWork { change_id, worker } => {
                let state = &self.workspaces[index].nmk;
                let change = state.changes.get(&change_id).ok_or("Unknown change")?;
                if change.manager != *actor
                    || !state.managers.contains_key(actor)
                    || state
                        .workers
                        .get(&worker)
                        .is_none_or(|k| k.manager != *actor)
                    || !change.workers.contains(&worker)
                {
                    return Err("Only the owning manager may resume its assigned worker".into());
                }
                let round = change.plan_round();
                if let Some(blocker) = state.blocking_change(change, &worker) {
                    return Ok(
                        json!({"change_id":change_id,"worker_id":worker,"resumed":false,"blocked_by":blocker}),
                    );
                }
                let resumed = if change.worker_has_open_assignment(&worker) {
                    let instructions = change.instructions.get(&worker).unwrap_or(&change.text);
                    let message = format!(
                        "[NMK resume {change_id} from {actor}; source_n={}; kind={}; plan={round}]\n{instructions}\nCheck the saved progress and decisions with `gsdv nmk list`. Report completed work with `gsdv nmk result {change_id} TEXT --plan {round}`.",
                        change.source_n, change.kind
                    );
                    self.nmk_resume_assignment(index, &worker, &change_id, round, &message)?
                } else {
                    false
                };
                Ok(json!({"change_id":change_id, "worker_id":worker, "resumed":resumed}))
            }
            Command::WaitForChange {
                change_id,
                blocker,
                worker,
            } => {
                let waiting = self.workspaces[index].nmk.wait_for_change(
                    actor,
                    &change_id,
                    &blocker,
                    worker.as_deref(),
                )?;
                if waiting {
                    if let Some(worker) = worker.as_deref() {
                        self.nmk_forget_delivery(index, worker, &change_id);
                    }
                    self.mark_nmk_topology_dirty(index);
                }
                Ok(json!({"change_id":change_id,"prerequisite":blocker,"waiting":waiting}))
            }
            Command::ReserveResource {
                resource,
                change_id,
                worker,
            } => self.reserve_nmk_resource(index, actor, &resource, &change_id, &worker),
            Command::ReleaseResource { resource, grant } => {
                self.release_nmk_resource(index, actor, &resource, &grant)
            }
            Command::Result {
                change_id,
                text,
                plan,
            } => {
                let state = &mut self.workspaces[index].nmk;
                if let Some(blocker) = state
                    .changes
                    .get(&change_id)
                    .filter(|change| change.workers.contains(actor))
                    .and_then(|change| state.blocking_change(change, actor))
                {
                    return Err(format!("This assignment is waiting for {blocker}"));
                }
                let previous = state
                    .changes
                    .get(&change_id)
                    .and_then(|c| c.results.get(actor))
                    .cloned();
                state.result(actor, &change_id, &text, plan)?;
                if previous.as_deref() != Some(text.as_str()) {
                    let change = &state.changes[&change_id];
                    let manager = change.manager.clone();
                    let round = change.plan_round();
                    let message = format!(
                        "[NMK result {change_id} from {actor}; source_n={}; plan={round}]\n{text}\nCheck this result against the current plan and assignment in `gsdv nmk list`. If it has been superseded or already handled, continue with current work.",
                        change.source_n
                    );
                    if let Err(error) = self.nmk_deliver(index, &manager, &message) {
                        let results = &mut self.workspaces[index]
                            .nmk
                            .changes
                            .get_mut(&change_id)
                            .unwrap()
                            .results;
                        if let Some(previous) = previous {
                            results.insert(actor.clone(), previous);
                        } else {
                            results.remove(actor);
                        }
                        return Err(error);
                    }
                    self.mark_nmk_topology_dirty(index);
                }
                Ok(json!({"change_id":change_id, "worker_id":actor}))
            }
            Command::Progress {
                change_id,
                text,
                plan,
            } => {
                let changed = self.workspaces[index]
                    .nmk
                    .report_progress(actor, &change_id, &text, plan)?;
                if changed {
                    self.mark_workspace_store_dirty();
                }
                Ok(json!({"change_id":change_id, "worker_id":actor, "updated":changed}))
            }
            Command::ReadyForReview {
                change_id,
                summary,
                plan,
            } => {
                let state = &mut self.workspaces[index].nmk;
                if let Some(blocker) = state
                    .changes
                    .get(&change_id)
                    .filter(|change| change.manager == *actor)
                    .and_then(|change| state.blocking_change(change, actor))
                {
                    return Err(format!("This change is waiting for {blocker}"));
                }
                let round = state.ready_for_review(actor, &change_id, &summary, plan)?;
                let source = state.changes[&change_id].source_n.clone();
                let message = format!(
                    "[NMK delivery {change_id}, round {round}, from {actor}]\n{summary}\nShow the delivery to the user in this conversation. After their verdict, run `gsdv nmk accept {change_id} {round}` or `gsdv nmk return {change_id} {round} FEEDBACK`."
                );
                // The badge lives on the change so an offline requirement can be reviewed on first open.
                let delivery = self.nmk_deliver(index, &source, &message);
                self.mark_nmk_topology_dirty(index);
                Ok(
                    json!({"change_id":change_id,"source_n":source,"round":round,"delivered":delivery.is_ok(),"delivery_error":delivery.err()}),
                )
            }
            Command::Accept { change_id, round } => {
                self.resolve_nmk_review(index, actor, &change_id, round, None)?;
                self.notify_nmk_prerequisite_accepted(index, &change_id);
                Ok(json!({"change_id":change_id,"round":round,"status":"accepted"}))
            }
            Command::Return {
                change_id,
                round,
                feedback,
            } => {
                self.resolve_nmk_review(index, actor, &change_id, round, Some(&feedback))?;
                Ok(
                    json!({"change_id":change_id,"round":round,"status":{"returned":{"feedback":feedback}}}),
                )
            }
            Command::Ask {
                change_id,
                question,
            } => {
                let state = &mut self.workspaces[index].nmk;
                let change = state.changes.get(&change_id).ok_or("Unknown change")?;
                if change.workers.contains(actor) {
                    let (id, created) = state.ask_manager(actor, &change_id, &question)?;
                    let saved = &state.manager_questions[&id];
                    let manager = saved.manager.clone();
                    if !created {
                        return Ok(
                            json!({"question_id":id,"change_id":change_id,"manager":manager,
                            "escalated":false,"duplicate":true,"answer":saved.answer}),
                        );
                    }
                    let message = format!(
                        "[NMK execution question {id} about {change_id} from {actor}]\n{question}\nCheck pending_manager_questions in nmk list. Use nmk answer {id} TEXT to record your execution decision. Escalate product or architecture decisions to the source N."
                    );
                    self.mark_workspace_store_dirty();
                    let delivery = self.nmk_deliver(index, &manager, &message);
                    return Ok(
                        json!({"question_id":id,"change_id":change_id,"manager":manager,
                        "escalated":false,"delivered":delivery.is_ok(),"delivery_error":delivery.err()}),
                    );
                }
                let id = state.ask(actor, &change_id, &question)?;
                Ok(self.notify_nmk_decision(index, actor, &id))
            }
            Command::AskSource {
                change_id,
                question,
                plan,
            } => {
                let state = &mut self.workspaces[index].nmk;
                let (id, created) = state.ask_source(actor, &change_id, &question, plan)?;
                if !created {
                    let decision = &state.decisions[&id];
                    return Ok(
                        json!({"decision_id":id, "source_n":decision.source_n, "duplicate":true}),
                    );
                }
                Ok(self.notify_nmk_decision(index, actor, &id))
            }
            Command::Answer { decision_id, text } => {
                if self.workspaces[index]
                    .nmk
                    .manager_questions
                    .contains_key(&decision_id)
                {
                    let state = &mut self.workspaces[index].nmk;
                    if !state.answer_manager_question(actor, &decision_id, &text)? {
                        return Ok(
                            json!({"question_id":decision_id,"answered":true,"duplicate":true}),
                        );
                    }
                    let question = &state.manager_questions[&decision_id];
                    let worker = question.worker.clone();
                    let message = format!(
                        "[NMK execution answer {decision_id} for {}; plan={}]\n{text}",
                        question.change_id, question.plan
                    );
                    self.mark_workspace_store_dirty();
                    // A parked or offline K reads its answer when it next resumes.
                    let delivery = if self.nmk_host_running(index, &worker) {
                        self.nmk_deliver(index, &worker, &message).map(|_| true)
                    } else {
                        Ok(false)
                    };
                    return Ok(json!({"question_id":decision_id,"answered":true,
                        "delivered":matches!(delivery,Ok(true)),"delivery_error":delivery.err()}));
                }
                self.answer_nmk_decision(index, actor, &decision_id, &text)?;
                Ok(json!({"decision_id":decision_id, "answered":true}))
            }
            Command::Withdraw {
                decision_id,
                reason,
            } => {
                let source =
                    self.workspaces[index]
                        .nmk
                        .withdraw_decision(actor, &decision_id, &reason)?;
                if let Some(source) = source {
                    self.mark_nmk_topology_dirty(index);
                    // Closure is durable even if the requirement session is offline.
                    let _ = self.nmk_deliver(
                        index,
                        &source,
                        &format!("[NMK decision {decision_id} withdrawn by {actor}]\n{reason}\nThis question no longer needs an answer."),
                    );
                }
                Ok(json!({"decision_id":decision_id, "withdrawn":true}))
            }
        }
    }

    /// Wake affected managers after N accepts a prerequisite. Example: c2 accepted -> c1's M rechecks K2.
    fn notify_nmk_prerequisite_accepted(&mut self, index: usize, blocker: &str) {
        use std::fmt::Write as _;
        let state = &self.workspaces[index].nmk;
        let mut managers = BTreeMap::<String, String>::new();
        for (id, change) in &state.changes {
            if change.accepted() {
                continue;
            }
            let plan = change.plan_round();
            for (agent, dependency) in &change.dependencies {
                if dependency.plan == plan && dependency.blocker == blocker {
                    let message = managers.entry(change.manager.clone()).or_insert_with(|| {
                        format!("[NMK prerequisite {blocker} accepted]\nRead its current source document and the current plan. Resume the original assignment with resume-work or replan affected assignments.\n")
                    });
                    let _ = writeln!(message, "{id} plan {plan}: {agent}");
                }
            }
        }
        for (manager, message) in managers {
            if let Err(error) = self.nmk_deliver(index, &manager, &message) {
                self.push_toast(format!("{manager}: {error}"), theme::danger());
            }
        }
    }

    /// Publish a recorded question to its source. Example: an offline N sees it when opened.
    fn notify_nmk_decision(&mut self, index: usize, actor: &str, id: &str) -> Value {
        let decision = &self.workspaces[index].nmk.decisions[id];
        let source = decision.source_n.clone();
        let recipient = decision.recipient();
        let message = format!(
            "[NMK decision {id} about {} from {actor}; reply_to={recipient}]\n{}\nVerify this decision is pending in `gsdv nmk list`. Ask the user in this conversation, then relay their answer with `gsdv nmk answer {id} TEXT`.",
            decision.change_id, decision.question
        );
        let delivery = self.nmk_deliver(index, &source, &message);
        self.mark_nmk_topology_dirty(index);
        json!({"decision_id":id, "source_n":source, "delivered":delivery.is_ok(), "delivery_error":delivery.err()})
    }

    /// Check membership in the current projection. Example: deleting a workflow node revokes its sending identity.
    pub(super) fn nmk_node_exists(&self, index: usize, agent: &str) -> bool {
        let state = &self.workspaces[index].nmk;
        state.managers.contains_key(agent)
            || state.workers.contains_key(agent)
            || self.nmk_requirements(index).iter().any(|n| n.id == agent)
    }

    /// Check that the caller manages this worker. Example: m2 cannot park a worker owned by m1.
    fn require_nmk_worker_owner(
        &self,
        index: usize,
        actor: &str,
        worker: &str,
    ) -> Result<(), String> {
        let state = &self.workspaces[index].nmk;
        if state.managers.contains_key(actor)
            && state
                .workers
                .get(worker)
                .is_some_and(|worker| worker.manager == actor)
        {
            Ok(())
        } else {
            Err("Only its manager may manage this worker".into())
        }
    }

    /// Show workspace relationships and recorded outcomes. Example: a K learns the source N of its change.
    fn nmk_registry(&self, index: usize, actor: &str) -> Value {
        let workspace = &self.workspaces[index];
        let state = &workspace.nmk;
        let requirements: Vec<_> = self.nmk_requirements(index).iter().map(|n| json!({
            "id":n.id, "label":n.label, "path":n.path, "document":n.document, "parent":n.parent, "has_children":n.has_children, "completed":n.completed,
            "manager":state.manager_for(&n.id), "provider":state.provider(&n.id, workspace.agent_kind),
        })).collect();
        let plans: BTreeMap<_, _> = state
            .changes
            .iter()
            .map(|(id, change)| (id, change.plan_round()))
            .collect();
        let pending_decisions: Vec<_> = state
            .decisions
            .iter()
            .filter(|(_, decision)| state.decision_pending(decision))
            .map(|(id, _)| id)
            .collect();
        let running_workers: Vec<_> = state
            .workers
            .keys()
            .filter(|worker| self.nmk_host_running(index, worker))
            .collect();
        let manager_questions: BTreeMap<_, _> = state
            .manager_questions
            .iter()
            .filter(|(_, question)| question.manager == actor || question.worker == actor)
            .collect();
        let pending_manager_questions: Vec<_> = manager_questions
            .iter()
            .filter(|(_, question)| state.manager_question_pending(question))
            .map(|(id, _)| *id)
            .collect();
        json!({"agent_id":actor, "requirements":requirements, "managers":state.managers,
            "workers":state.workers, "running_workers":running_workers, "changes":state.changes, "plans":plans,
            "resources":state.resources,
            "decisions":state.decisions, "pending_decisions":pending_decisions,
            "manager_questions":manager_questions, "pending_manager_questions":pending_manager_questions,
            "storage_paused":*self.workspace_store_paused.borrow(),
            "environment_pause":state.environment_pause})
    }

    /// Apply a human verdict and return it to the original manager, e.g. c1 round 2 -> accepted.
    pub(super) fn resolve_nmk_review(
        &mut self,
        index: usize,
        origin: &str,
        change_id: &str,
        round: u64,
        feedback: Option<&str>,
    ) -> Result<(), String> {
        let state = &mut self.workspaces[index].nmk;
        state.review_change(origin, change_id, round, feedback)?;
        let manager = state.changes[change_id].manager.clone();
        let verdict = match feedback {
            Some(note) => format!(
                "Returned for rework. Replan this change using the user's feedback:\n{note}"
            ),
            None => "Accepted by the user.".to_owned(),
        };
        let message =
            format!("[NMK human review {change_id}, round {round}, from {origin}]\n{verdict}");
        if let Err(error) = self.nmk_deliver(index, &manager, &message) {
            // No input reached the manager's queue. Keep this round actionable for a retry.
            self.workspaces[index]
                .nmk
                .changes
                .get_mut(change_id)
                .and_then(|change| change.reviews.last_mut())
                .expect("validated review round")
                .status = crate::gui::nmk_model::NmkReviewStatus::Pending;
            return Err(error);
        }
        self.mark_nmk_topology_dirty(index);
        Ok(())
    }

    /// Answer from the original requirement. Example: K1's direct question sends the answer to K1.
    pub(super) fn answer_nmk_decision(
        &mut self,
        index: usize,
        origin: &str,
        id: &str,
        text: &str,
    ) -> Result<(), String> {
        if text.trim().is_empty() {
            return Err("answer must contain text".into());
        }
        let state = &mut self
            .workspaces
            .get_mut(index)
            .ok_or("unknown workspace")?
            .nmk;
        let decision = state.decisions.get(id).ok_or("unknown decision")?;
        if decision.source_n != origin {
            return Err("only the decision's originating requirement may answer".into());
        }
        if let Some(previous) = &decision.answer {
            return if previous == text {
                Ok(())
            } else {
                Err("the decision already has a different answer".into())
            };
        }
        let recipient = decision.recipient().to_owned();
        let direct = decision.worker_plan.is_some();
        let requester = decision.worker.as_deref().unwrap_or(&decision.manager);
        let message = format!(
            "[NMK answer {id} about {}; source_n={origin}; requester={requester}]\nQuestion: {}\nAnswer: {text}",
            decision.change_id, decision.question
        );
        state.answer(origin, id, text)?;
        if let Err(error) = self.nmk_deliver(index, &recipient, &message)
            && !direct
        {
            self.workspaces[index]
                .nmk
                .decisions
                .get_mut(id)
                .unwrap()
                .answer = None;
            return Err(error);
        }
        // A stopped K can recover the answer through the registry when M resumes the assignment.
        self.mark_nmk_topology_dirty(index);
        Ok(())
    }
}
