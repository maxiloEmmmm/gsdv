//! NMK socket commands applied by the UI drain to their originating workspace.
//!
//! Commands only mutate the ledger and queue mailbox entries. Delivery to the
//! native agents happens later, one digest per idle agent (see mailbox).

mod agent_settings;
mod handoff;
mod notify;
mod report;
mod request;
mod show;
mod steps;
mod target;
pub(super) mod wait;

use super::result::Handled;
use super::spec::SpecActor;
use super::*;
use crate::nmk_block::{Blocks, WaitTarget};
use crate::nmk_journal::NmkEvent;
use crate::nmk_mailbox::MailEntry;
use crate::nmk_model::{NmkDecisionKind, NmkTaskKind};
use crate::nmk_scheduler::{self, Pick, ResultRoute};
use crate::nmk_socket::{Command, Reply, Request};
use serde_json::{Value, json};

/// Calls of `show` allowed per agent turn before gsdv rejects polling.
const SHOW_LIMIT: u32 = 3;

/// Rejection of a development dispatch that names no K (D9).
const DEVELOPMENT_NEEDS_TARGET: &str = "development dispatch needs --to K or --new: pick the K from the K portrait in the submit digest (`gsdv nmk show --workers CHANGE` rebuilds it)";

/// What releases a hold waiting for `targets`, for the `depend` / `block` replies (O-53).
/// Example: [Change("c7")] -> "c7 lands"; [Decision("d24")] -> "d24 is answered …"; [c11, c13]
/// -> "all of these happened: c11 lands; c13 lands".
fn wait_event(targets: &[WaitTarget]) -> String {
    let events: Vec<String> = targets
        .iter()
        .map(|target| match target {
            WaitTarget::Change(id) => format!("{id} lands"),
            WaitTarget::Decision(id) => {
                format!("{id} is answered (the answer comes in the release note) or withdrawn")
            }
            WaitTarget::Env { machine, .. } => format!("{machine} is ready for you"),
        })
        .collect();
    match events.as_slice() {
        [one] => one.clone(),
        _ => format!("all of these happened: {}", events.join("; ")),
    }
}

/// What M's `block` on `held` says it waits for: exactly one of `--wait` targets (each an open
/// change or a pending decision, repeats dropped) or `--user` (no targets). Anything else is
/// refused with what to do instead, naming the bad target; nothing is stored then.
/// Example: (["c11", "c13"], false) -> Ok([Change("c11"), Change("c13")]); ([], true) -> Ok([]);
/// ([], false) -> Err("block needs --wait … or --user …"); (["c3"], false) with c3 landed ->
/// Err("--wait c3: c3 has already landed …"); (["k12"], false) -> Err("--wait k12: k12 is a K …").
fn block_targets(
    state: &crate::nmk_model::NmkState,
    held: &str,
    waits: &[String],
    user: bool,
) -> Result<Vec<WaitTarget>, String> {
    const HOW: &str = "Give what it waits for with --wait (repeatable: an open change cN or a pending decision dN; gsdv releases it once all of them landed or were settled). A shared exclusive resource (a device, an environment) is queued with the project's lease entry, not a block. If only the user can do it (plug in a device, sign in), use --user and write in REASON, in plain words, what the user must do: gsdv asks the user through the change's N. REASON is for people only; gsdv reads no IDs from it.";
    match (waits.is_empty(), user) {
        (true, false) => return Err(format!("block needs --wait or --user. {HOW}")),
        (false, true) => {
            return Err(format!("block takes --wait or --user, not both. {HOW}"));
        }
        (true, true) => return Ok(Vec::new()),
        _ => {}
    }
    wait::wait_targets(state, &WaitTarget::Change(held.to_owned()), waits, HOW)
}

impl WorkspaceRuntime {
    /// Apply a command and answer its caller at once; delivery is asynchronous by design.
    /// Example: dispatch -> {"queued":true} even while the target K is busy.
    pub(super) fn reply_to_nmk_request(
        &mut self,
        request: Request,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        // Any write over the socket means the agent's turn did something with the protocol;
        // reads and provider signals do not (O-29: a K's quiet turn is reported to its M).
        if !matches!(
            request.command,
            Command::Show { .. }
                | Command::Rules
                | Command::RegisterSession { .. }
                | Command::ClaudeActivity { .. }
                | Command::ClaudePrompt { .. }
        ) {
            // The breaker tells a new command from a repeat by the whole command's hash.
            let fingerprint = serde_json::to_vec(&request.command)
                .map_or(0, |bytes| xxhash_rust::xxh3::xxh3_64(&bytes));
            self.nmk_note_protocol_call(
                &request.workspace,
                &request.agent_id,
                &request.token,
                fingerprint,
            );
        }
        // A turn the user may have opened by a queued or steered message is looked up in the
        // provider's record first (O-22 / O-24), then the command comes back.
        let Some((request, reply)) = self.nmk_turn_check(request, reply) else {
            return;
        };
        // A plain agent's first submit waits for the NMK engine's git check, then comes back.
        let Some((request, reply)) = self.spec_agent_engage(request, reply) else {
            return;
        };
        // The K portrait is built in the background; its reply follows from NmkProfiled.
        if let Command::Show {
            change_id: Some(change),
            workers: true,
        } = &request.command
        {
            let change = change.clone();
            self.nmk_show_workers(&request, &change, reply);
            return;
        }
        // Every command except reads and provider signals is journaled with its outcome.
        let journal = (!matches!(
            request.command,
            Command::Show { .. }
                | Command::EnvShow { .. }
                | Command::Rules
                | Command::RegisterSession { .. }
                | Command::ClaudeActivity { .. }
                | Command::ClaudePrompt { .. }
        ))
        .then(|| {
            let command = serde_json::to_value(&request.command).unwrap_or_default();
            (request.workspace.clone(), request.agent_id.clone(), command)
        });
        let result = match self.handle_nmk_request(request) {
            Handled::Now(result) => result,
            Handled::Env(path, begin) => {
                let command = journal
                    .map(|(_, agent, command)| json!({"agent": agent, "command": command}))
                    .unwrap_or_default();
                self.nmk_env_spawn(path, begin, command, reply);
                return;
            }
            Handled::Submit(job) => {
                self.nmk_check_submission(job, reply);
                return;
            }
            Handled::Spec(job) => {
                self.nmk_execute_spec(job, journal, reply);
                return;
            }
            Handled::Check(path, begin) => {
                // Journaled and answered once the branch check is done.
                let command = journal.map(|(_, _, command)| command).unwrap_or_default();
                self.nmk_result_spawn(path, begin, command, reply);
                return;
            }
        };
        if let Some((path, agent, command)) = journal {
            crate::nmk_journal::record(
                &path,
                NmkEvent::Cmd,
                json!({"agent": agent, "command": command, "ok": result.is_ok(),
                    "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
            );
        }
        let _ = reply.send(result);
    }

    /// Validate the live sender before inspecting its workspace. Example: old token -> rejected.
    pub(super) fn handle_nmk_request(&mut self, req: Request) -> Handled {
        match self.nmk_command(req) {
            Ok(handled) => handled,
            Err(error) => Handled::Now(Err(error)),
        }
    }

    /// Apply one command: a reply now, or a `result` whose branch is checked first.
    fn nmk_command(&mut self, req: Request) -> Result<Handled, String> {
        if matches!(
            req.command,
            Command::AgentAddStep { .. } | Command::AgentSubmit { .. }
        ) {
            // A plain agent: its own capability and the user's `ok`, not an NMK node token.
            return self.spec_agent_command(req);
        }
        let actor = req.agent_id.as_str();
        let index = self.nmk_validate_caller(&req.workspace, actor, &req.token)?;
        if !self.nmk_node_exists(index, actor) {
            return Err("The calling agent is no longer registered in this workspace".into());
        }
        // The workspace N has no node: it creates documents and hands them over (2.12).
        if actor == crate::nmk_model::WORKSPACE_N
            && matches!(
                req.command,
                Command::Submit { .. }
                    | Command::Accept { .. }
                    | Command::Return { .. }
                    | Command::Amend { .. }
                    | Command::Notify { .. }
                    | Command::StartSteps { .. }
            )
        {
            return Err(crate::nmk_model::WORKSPACE_N_NO_NODE.into());
        }
        let passive = matches!(
            &req.command,
            Command::Show { .. }
                | Command::EnvShow { .. }
                | Command::Rules
                | Command::RegisterSession { .. }
                | Command::ClaudeActivity { .. }
                | Command::ClaudePrompt { .. }
                | Command::Halt { .. }
                | Command::Notify { .. }
        );
        if !passive && *self.workspace_store_paused.borrow() {
            return Err(crate::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        if !passive && self.slots[index].data.nmk.environment_pause.is_some() {
            return Err("NMK is paused pending workspace environment confirmation".into());
        }
        // A spec write (edit, add-step, init, add-project, add-task) commits in the background.
        // Every command takes effect at once; an N acts within the user's intent by itself.
        let command = match super::prepare::spec_command(req.command) {
            Ok((named, edit, why)) => {
                return self
                    .nmk_spec_job(index, SpecActor::Node(actor), &named, edit, why.as_deref())
                    .map(Handled::Spec);
            }
            Err(command) => command,
        };
        let reply = match command {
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
            Command::ClaudeActivity { busy } => {
                self.nmk_claude_activity(&req.workspace, actor, busy);
                Ok(json!({}))
            }
            Command::ClaudePrompt { session_id, prompt } => {
                if self.slots[index].data.nmk.session(actor, AgentKind::Claude)
                    == Some(session_id.as_str())
                {
                    let _ = prompt;
                    self.nmk_claude_activity(&req.workspace, actor, true);
                }
                Ok(json!({}))
            }
            Command::Show { change_id, .. } => {
                self.nmk_count_show(index, actor)?;
                self.nmk_show(index, actor, change_id.as_deref())
            }
            Command::Rules => self.nmk_rules(index, actor),
            Command::Halt { reason } => self.nmk_halt(index, actor, &reason),
            Command::Submit { kind, text } => {
                let source = self.nmk_submit_source(index, actor, kind)?;
                if kind == NmkTaskKind::Development {
                    // Cases are read from the step's repository on its spec branch.
                    let branch = self.nmk_spec_branch(index, &source.repo)?;
                    let repo = self.nmk_repo_path(index, &source.repo);
                    return Ok(Handled::Submit(super::spec::SubmitJob {
                        workspace: req.workspace,
                        actor: req.agent_id,
                        token: req.token,
                        text,
                        node: source,
                        repo,
                        branch,
                        agent: None,
                    }));
                }
                self.nmk_submit(index, actor, kind, &text)
            }
            Command::StartSteps { parts } => {
                self.nmk_start_task_steps(index, actor, actor, parts)
                    .map(|result| json!(result))
            }
            Command::Notify { text, to } => self.nmk_notify_descendants(index, actor, &text, &to),
            Command::AgentAddStep { .. } | Command::AgentSubmit { .. } => {
                unreachable!("plain agent commands are handled before node validation")
            }
            Command::SpecEdit { .. }
            | Command::SpecAddStep { .. }
            | Command::SpecInit { .. }
            | Command::SpecAddProject { .. }
            | Command::SpecAddTask { .. } => {
                unreachable!("spec commands are handled before the command match")
            }
            Command::Amend { change_id, text } => self.nmk_amend(index, actor, &change_id, &text),
            Command::Accept { change_id, round } => {
                let lane = self.nmk_lane_of(index, &change_id);
                // O-64: before the change lands, say when the local target branch is behind its
                // remote (last fetch), and fetch again.
                let remote = lane.as_ref().and_then(|lane| self.nmk_remote_hint(index, lane));
                self.resolve_nmk_review(index, actor, &change_id, round, None)?;
                if let Some(lane) = lane {
                    self.nmk_fetch_lane(index, &lane);
                }
                let mut reply = json!({"change_id": change_id, "round": round, "accepted": true});
                if let Some(hint) = remote {
                    reply["remote"] = json!(hint);
                }
                Ok(reply)
            }
            Command::Return {
                change_id,
                round,
                feedback,
            } => self
                .resolve_nmk_review(index, actor, &change_id, round, Some(&feedback))
                .map(|worker| {
                    json!({"change_id": change_id, "round": round, "returned": true, "redispatched": worker})
                }),
            Command::Answer { id, text } => {
                if self.slots[index]
                    .data
                    .nmk
                    .manager_questions
                    .contains_key(&id)
                {
                    self.nmk_answer(index, actor, &id, &text)
                } else {
                    self.answer_nmk_decision(index, actor, &id, &text)?;
                    Ok(json!({"decision_id":id, "answered":true}))
                }
            }
            Command::Dispatch {
                change_id,
                text,
                plan,
                to,
                new,
                label,
                provider,
            } => {
                let worker = self
                    .nmk_resolve_worker(index, actor, &change_id, plan, to, new, label, provider)?;
                self.nmk_assign(index, actor, &change_id, &worker, text, Some(plan), actor)
            }
            Command::Review {
                change_id,
                summary,
                plan,
            } => self.nmk_review(index, actor, &change_id, &summary, plan),
            Command::Escalate {
                change_id,
                question,
            } => {
                let id = self.slots[index]
                    .data
                    .nmk
                    .ask(actor, &change_id, &question)?;
                Ok(self.notify_nmk_decision(index, actor, &id))
            }
            Command::Report {
                change_id,
                step,
                text,
            } => self.nmk_report(index, actor, &change_id, &step, &text),
            Command::Handoff { node, text } => self.nmk_handoff(index, actor, &node, &text),
            Command::Request { node, text } => self.nmk_request(index, actor, &node, &text),
            Command::HandoffWithdraw { node } => self.nmk_handoff_withdraw(index, actor, &node),
            Command::Withdraw {
                decision_id,
                reason,
            } => self.nmk_withdraw(index, actor, &decision_id, &reason),
            Command::Cancel { change_id, reason } => {
                self.nmk_cancel(index, actor, &change_id, &reason)
            }
            Command::Await { change_id } => self.nmk_await(index, actor, &change_id),
            Command::Block {
                change_id,
                reason,
                worker,
                waits,
                user,
            } => {
                // Validated by the ledger; the item itself is made like every other hold.
                let state = &self.slots[index].data.nmk;
                state.check_block_work(actor, &change_id, worker.as_deref(), &reason)?;
                // `--wait` targets wait like `depend`: gsdv continues the hold once the last one
                // landed or was settled (O-53). `--user` becomes a question to the user through
                // the change's N and the hold waits for its answer. A re-block replaces the hold
                // wholly.
                let mut targets = block_targets(state, &change_id, &waits, user)?;
                if user {
                    let asked = self.slots[index].data.nmk.ask_user_for_manager(
                        actor,
                        &change_id,
                        &reason,
                    )?;
                    self.notify_nmk_decision(index, actor, &asked);
                    targets.push(WaitTarget::Decision(asked));
                }
                let agent = worker.unwrap_or_else(|| actor.to_owned());
                let action = crate::nmk_block::BlockedAction::Work {
                    agent: agent.clone(),
                };
                // The questions an earlier `--user` of this hold relayed to the user.
                let relayed = self.nmk_relayed_questions(index, actor, &change_id, &action);
                self.nmk_hold_waiting(
                    index,
                    &change_id,
                    action.clone(),
                    reason.trim(),
                    super::block::HoldWait::Set(targets),
                );
                let waits = self.slots[index]
                    .data
                    .nmk
                    .changes
                    .get(&change_id)
                    .and_then(|change| change.blocks.held(&action))
                    .map(|block| block.waits_for.clone())
                    .unwrap_or_default();
                // Replaced wholly: a relayed question the hold no longer waits for is withdrawn
                // (after the hold changed, so withdrawing it does not release the hold).
                for id in relayed {
                    if !waits.contains(&WaitTarget::Decision(id.clone())) {
                        self.nmk_withdraw(
                            index,
                            actor,
                            &id,
                            "M 改了这项等待，不再需要用户做这件事",
                        )?;
                    }
                }
                let next = if user {
                    format!(
                        "gsdv asked the user through the change's N and releases it once {}.",
                        wait_event(&waits)
                    )
                } else {
                    format!("gsdv releases it once {}.", wait_event(&waits))
                };
                Ok(
                    json!({"change_id":change_id,"held":agent,"waits_for":waits,"user":user,"next":next}),
                )
            }
            Command::BlockHold {
                change_id,
                hold,
                waits,
            } => self.nmk_block_hold(index, actor, &change_id, &hold, &waits),
            Command::DependDecision { decision_id, waits } => {
                self.nmk_depend_decision(index, actor, &decision_id, &waits)
            }
            Command::Tell {
                to,
                text,
                change_id,
            } => self.nmk_tell(index, actor, &to, &text, change_id.as_deref()),
            Command::Progress {
                change_id,
                text,
                plan,
            } => {
                let changed = self.slots[index]
                    .data
                    .nmk
                    .report_progress(actor, &change_id, &text, plan)?;
                if changed {
                    self.mark_workspace_store_dirty();
                }
                Ok(json!({"change_id":change_id,"updated":changed}))
            }
            Command::Depend {
                fix,
                change_id,
                plan,
            } => {
                let state = &mut self.slots[index].data.nmk;
                let change = state.changes.get(&change_id).ok_or("Unknown change")?;
                change.check_worker_plan(&change_id, actor, Some(plan))?;
                if state.active_assignment(actor) != Some(change_id.as_str()) {
                    return Err("depend requires your active assignment".into());
                }
                let manager = change.manager.clone();
                // A change to land, or a decision still open (O-53); a settled one has nothing
                // left to wait for.
                let target = state
                    .wait_target(&fix)
                    .ok_or_else(|| state.wait_refusal(&fix))?;
                // The one cycle check of the wait graph (a change waits for its holds' targets).
                wait::cycle_refusal(
                    state,
                    &WaitTarget::Change(change_id.clone()),
                    std::slice::from_ref(&target),
                    "End this turn and ask M (`gsdv nmk ask`) how to break it.",
                )?;
                let action = crate::nmk_block::BlockedAction::Work {
                    agent: actor.to_owned(),
                };
                state.check_block_work(&manager, &change_id, Some(actor), &fix)?;
                // A hold on its targets (no reason text: 「等 d28 答复」 leads its label, O-60); a
                // second `depend` on the same held work adds to them. gsdv continues it once the
                // last fix landed (O-25) or decision was settled (O-53).
                self.nmk_hold_waiting(
                    index,
                    &change_id,
                    action.clone(),
                    "",
                    super::block::HoldWait::Add(target),
                );
                let (reason, waits) = self.slots[index]
                    .data
                    .nmk
                    .changes
                    .get(&change_id)
                    .and_then(|change| change.blocks.held(&action))
                    .map(|block| {
                        (
                            block.reason_line(&self.slots[index].data.nmk),
                            block.waits_for.clone(),
                        )
                    })
                    .unwrap_or_default();
                let next = format!(
                    "End this turn; gsdv continues your work once {}.",
                    wait_event(&waits)
                );
                Ok(
                    json!({"change_id": change_id, "held": actor, "reason": reason, "waits_for": waits, "next": next}),
                )
            }
            Command::EnvShow { machine } => self.nmk_env_show(index, machine.as_deref()),
            Command::EnvUse { machine } => return self.nmk_env_use(index, actor, &machine),
            Command::EnvSet {
                machine,
                component,
                deploy,
                probe,
                vars,
            } => self.nmk_env_set(index, actor, &machine, component, (deploy, probe), vars),
            Command::Result {
                change_id,
                text,
                plan,
                cases,
            } => {
                return Ok(
                    match self.nmk_result(index, actor, &change_id, &text, plan, cases)? {
                        Some(begin) => Handled::Check(req.workspace.clone(), begin),
                        None => {
                            Handled::Now(Ok(json!({"change_id": change_id, "duplicate": true})))
                        }
                    },
                );
            }
            Command::Ask {
                change_id,
                question,
                plan,
            } => self.nmk_ask_manager(index, actor, &change_id, &question, plan),
            Command::AskUser {
                question,
                options,
                recommend,
                detail,
            } => {
                if crate::nmk_model::NmkRole::of(actor) != Some(crate::nmk_model::NmkRole::N) {
                    return Err("ask-user is for an N; K asks its M with `ask`, M asks the change's N with `escalate`".into());
                }
                let (id, created) = self.slots[index]
                    .data
                    .nmk
                    .ask_user(actor, &question, options, recommend, detail)?;
                if created {
                    let detail = self.slots[index].data.nmk.decisions[&id].detail.is_some();
                    crate::nmk_journal::record(
                        &self.slots[index].data.path,
                        NmkEvent::AskUser,
                        json!({"agent": actor, "decision": id, "question": question, "detail": detail}),
                    );
                    self.mark_nmk_topology_dirty(index);
                    Ok(json!({"decision_id": id,
                        "next": "It is in the user's list now. When the user answers in this conversation, write the conclusion into the document (spec edit --why) if it changes it, then run `gsdv nmk answer DECISION TEXT`; whatever waits for it goes on then."}))
                } else {
                    Ok(json!({"decision_id": id, "duplicate": true}))
                }
            }
            Command::Continue { change_id } => self.nmk_continue_by_n(index, actor, &change_id),
        };
        Ok(Handled::Now(reply))
    }

    /// Close a decision `actor` may withdraw, tell the N it was addressed to (not when the N
    /// withdraws its own question to the user) and release the holds waiting for it (O-53).
    /// Example: m1 withdraws d1 -> {"decision_id":"d1","withdrawn":true}; n-a's N reads
    /// "decision d1 withdrawn by m1: …".
    pub(super) fn nmk_withdraw(
        &mut self,
        index: usize,
        actor: &str,
        decision_id: &str,
        reason: &str,
    ) -> Reply {
        let source = self.slots[index]
            .data
            .nmk
            .withdraw_decision(actor, decision_id, reason)?;
        if let Some(source) = source {
            self.mark_nmk_topology_dirty(index);
            if source != actor {
                self.nmk_notify(
                    index,
                    &source,
                    None,
                    MailEntry::new(
                        None,
                        format!("decision {decision_id} withdrawn by {actor}: {reason}. It no longer needs an answer."),
                    )
                    .about(crate::nmk_mailbox::Question::Withdrawn(
                        decision_id.to_owned(),
                    )),
                );
            }
            // Holds waiting for it go on now, told it was withdrawn (O-53).
            self.nmk_release_decision_waiters(index, decision_id);
        }
        Ok(json!({"decision_id":decision_id, "withdrawn":true}))
    }

    /// The pending questions M `actor`'s `block --user` relayed to the user for the hold on
    /// `action` of `change_id` (its waits that are such questions).
    /// Example: c10's k1 hold waiting for [c1, d4] with d4 relayed by m1 -> ["d4"].
    fn nmk_relayed_questions(
        &self,
        index: usize,
        actor: &str,
        change_id: &str,
        action: &crate::nmk_block::BlockedAction,
    ) -> Vec<String> {
        let state = &self.slots[index].data.nmk;
        let Some(block) = state
            .changes
            .get(change_id)
            .and_then(|change| change.blocks.held(action))
        else {
            return Vec::new();
        };
        block
            .waits_for
            .iter()
            .filter_map(|target| match target {
                WaitTarget::Decision(id) => Some(id),
                WaitTarget::Change(_) | WaitTarget::Env { .. } => None,
            })
            .filter(|id| {
                state.decisions.get(*id).is_some_and(|decision| {
                    decision.kind == NmkDecisionKind::User
                        && decision.manager == actor
                        && decision.pending()
                })
            })
            .cloned()
            .collect()
    }

    /// Count `show` calls in the current turn, e.g. the 4th call -> rejected with a nudge.
    pub(super) fn nmk_count_show(&mut self, index: usize, actor: &str) -> Result<(), String> {
        let path = self.slots[index].data.path.clone();
        let Some(live) = self.nmk_live_mut(&path, actor) else {
            return Ok(());
        };
        live.show_calls += 1;
        if live.show_calls > SHOW_LIMIT {
            return Err(format!(
                "show was called {SHOW_LIMIT} times this turn. Stop polling: act on what you have, end the turn, and let gsdv wake you (M: `gsdv nmk await CHANGE`)."
            ));
        }
        Ok(())
    }

    /// Stop the workspace for an environment failure, e.g. k2 reports ENOSPC.
    fn nmk_halt(&mut self, index: usize, actor: &str, reason: &str) -> Reply {
        let state = &self.slots[index].data.nmk;
        if !state.workers.contains_key(actor) && !state.managers.contains_key(actor) {
            return Err("Only a worker or manager may halt the workspace".into());
        }
        let manager = self.nmk_pause_manager(index, Some(actor));
        let reason = reason.trim();
        if reason.is_empty() {
            return Err("halt needs a reason".into());
        }
        // The caller keeps running until its turn ends, so this reply reaches its transcript.
        self.pause_nmk_environment(index, &manager, actor, reason, Some(actor));
        Ok(json!({"environment_paused":true,
            "next":"Recorded. End this turn now; gsdv stops your session when the turn ends. The user resumes the workspace; you will be told when that happens. Do not run halt again for this failure."}))
    }

    /// The node a submit of `actor` is for: an N's own node; development only from a step.
    /// Example: a step N, Development -> Ok(its step); a task N, Development -> Err.
    pub(super) fn nmk_submit_source(
        &self,
        index: usize,
        actor: &str,
        kind: NmkTaskKind,
    ) -> Result<crate::nmk_model::NmkRequirement, String> {
        let source = self
            .nmk_requirements(index)
            .iter()
            .find(|n| n.id == actor)
            .ok_or("only a requirement agent may submit a change")?
            .clone();
        if kind == NmkTaskKind::Development && source.kind != data::WorkflowAgentTargetKind::Step {
            return Err("开发变更由 step 的 N 提交".into());
        }
        Ok(source)
    }

    /// Open a change for the source N after validation and route it by its intent: development
    /// wakes the intent's M, smoke and research go to one of its Ks; without an intent the
    /// change waits for one at its anchor (see [`Self::nmk_held_reply`]). It takes effect at once:
    /// the N submits within the user's intent by itself.
    /// Example: a step under dark-mode -> {"change_id":"c7","manager":"m2",…}; one under a
    /// project without an intent -> {"change_id":"c8","manager":null,"held":{…}}.
    pub(super) fn nmk_submit(
        &mut self,
        index: usize,
        actor: &str,
        kind: NmkTaskKind,
        text: &str,
    ) -> Reply {
        let source = self.nmk_submit_source(index, actor, kind)?;
        let (change_id, route) = self.nmk_open_change(index, &source, kind, text)?;
        if kind == NmkTaskKind::Development {
            self.nmk_use_submit_grant(index, actor, &change_id);
        }
        match route {
            super::route::Route::Held { anchor, n } => {
                Ok(self.nmk_held_reply(index, &change_id, actor, &anchor, &n))
            }
            super::route::Route::Intent(_) => self.nmk_deliver_submit(index, &change_id, actor),
        }
    }

    /// Record a document edit and wake M once, e.g. c4 plan 0 -> plan 1.
    pub(super) fn nmk_amend(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        text: &str,
    ) -> Reply {
        let document = self
            .nmk_requirements(index)
            .iter()
            .find(|n| n.id == actor)
            .ok_or("Only the originating requirement may amend this change")?
            .document
            .display()
            .to_string();
        let state = &mut self.slots[index].data.nmk;
        let amended = state.amend_change(actor, change_id, text)?;
        let change = &state.changes[change_id];
        let plan = change.plan_round();
        let manager = change.manager.clone();
        let workers: Vec<String> = change.workers.iter().cloned().collect();
        // A change held for its intent has no M yet: the amend goes with its submit on release.
        if amended && manager.is_empty() {
            self.mark_nmk_topology_dirty(index);
        } else if amended {
            self.mark_nmk_topology_dirty(index);
            // Old-plan work is retired: Ks move on to their next queued work (this change's
            // unfinished work stays on its branch and comes back with the redispatch), and a
            // superseded review leaves the trial worktree.
            for worker in workers {
                self.nmk_advance_queue(index, &worker);
            }
            self.nmk_run_merge(index);
            self.nmk_notify(
                index,
                &manager,
                None,
                MailEntry::new(
                    Some((change_id, plan)),
                    format!("amend {change_id} plan {plan} from {actor}; document={document}\n{text}\nOlder-plan work is stale; redispatch the affected K with --plan {plan}."),
                ),
            );
        }
        Ok(json!({"change_id":change_id, "plan":plan, "amended":amended}))
    }

    /// Pick or create the K for a dispatch: `--to K`, `--new`, or (smoke / research only) gsdv's
    /// pick. Example: development without --to / --new -> rejected; smoke -> the last K on the leaf.
    #[allow(clippy::too_many_arguments)]
    fn nmk_resolve_worker(
        &mut self,
        index: usize,
        manager: &str,
        change_id: &str,
        plan: u64,
        to: Option<String>,
        new: bool,
        label: Option<String>,
        provider: Option<AgentKind>,
    ) -> Result<String, String> {
        let state = &mut self.slots[index].data.nmk;
        let change = state.change_of_manager(manager, change_id)?;
        let development = change.kind == NmkTaskKind::Development;
        // A stale plan must not leave a new K behind.
        if new && change.plan_round() != plan {
            return Err("Read the current document and pass its plan to dispatch".into());
        }
        let worker = match to {
            Some(_) if new => return Err("--to and --new exclude each other".into()),
            None if new => state.create_worker(manager, label.as_deref().unwrap_or(""))?,
            None if development => return Err(DEVELOPMENT_NEEDS_TARGET.into()),
            Some(worker) => {
                state.worker_of_manager(manager, &worker)?;
                if let Some(reason) = state.unhealthy.get(&worker) {
                    // Only the user clears a tripped breaker, by restarting the K from its menu.
                    return Err(format!(
                        "{worker} is stopped by the repeat breaker ({reason}); pick another K"
                    ));
                }
                worker
            }
            None => match nmk_scheduler::pick_worker(state, manager, change_id) {
                Pick::Existing(worker) => worker,
                Pick::New => state.create_worker(manager, label.as_deref().unwrap_or(""))?,
            },
        };
        if let Some(label) = label.map(|l| l.trim().to_owned()).filter(|l| !l.is_empty()) {
            state.workers.get_mut(&worker).unwrap().label = label;
        }
        if let Some(provider) = provider {
            state.set_dispatch_provider(&worker, provider);
        }
        Ok(worker)
    }

    /// Assign one K: ledger, then hand it over now when it is the K's active work (unpark,
    /// worktree, one mailbox entry), else leave it in the K's queue behind the active one.
    /// `by` sent it: the change's M, or gsdv for its own re-dispatch (O-67), which the
    /// announcement signs and the journal records.
    /// Example: m1, c4, k2, "fix focus", plan 1, by m1 -> k2 wakes with the assignment; k2 busy
    /// on c3 -> {"queued_behind":"c3"}; c37 plan 1 by gsdv -> "assignment c37 plan 1 from gsdv".
    #[allow(clippy::too_many_arguments)]
    pub(super) fn nmk_assign(
        &mut self,
        index: usize,
        manager: &str,
        change_id: &str,
        worker: &str,
        instructions: String,
        plan: Option<u64>,
        by: &str,
    ) -> Reply {
        if instructions.trim().is_empty() {
            return Err("assignment instructions must contain text".into());
        }
        let old_workers = self.slots[index]
            .data
            .nmk
            .changes
            .get(change_id)
            .filter(|change| change.kind == NmkTaskKind::Development)
            .map(|change| {
                change
                    .workers
                    .iter()
                    .filter(|old| old.as_str() != worker)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        if old_workers.len() > 1 {
            return Err("This legacy change has multiple branches; finish its existing deliveries before reassignment".into());
        }
        if let Some(old) = old_workers.first() {
            let path = &self.slots[index].data.path;
            if self
                .nmk_view(path)
                .is_some_and(|view| view.worktree_pending.contains(old))
            {
                return Err(
                    "The previous K's worktree is being updated; retry after it is ready".into(),
                );
            }
        }
        let state = &mut self.slots[index].data.nmk;
        if let Some(blocker) = state
            .changes
            .get(change_id)
            .and_then(|change| state.blocking_change(change, worker))
        {
            return Err(format!(
                "This assignment is held: {blocker}. It goes on once that hold is released."
            ));
        }
        // A redispatch of work the K already holds keeps its place in the queue.
        let open_before = state
            .changes
            .get(change_id)
            .is_some_and(|change| change.worker_has_open_assignment(worker));
        // The previous K stops only if it is working on this change right now; one busy with
        // another change keeps going (B12).
        let old_active = old_workers.first().is_some_and(|old| {
            state
                .workers
                .get(old)
                .and_then(|k| k.active.as_ref())
                .is_some_and(|active| active.change == change_id)
        });
        state.dispatch(manager, change_id, worker, plan)?;
        if let Some(old) = old_workers.first() {
            state.reassign_branch(change_id, old, worker);
            if old_active {
                self.stop_nmk_node(index, old);
                self.nmk_advance_queue(index, old);
            }
        }
        // The plan's spec snapshot, at its first dispatch (O-54).
        let round = self.slots[index].data.nmk.changes[change_id].plan_round();
        self.nmk_record_plan_spec(index, change_id, round);
        let state = &mut self.slots[index].data.nmk;
        let seq = (!open_before).then(|| state.next_dispatch_seq());
        let change = state.changes.get_mut(change_id).unwrap();
        let round = change.plan_round();
        let previous_round = change.dispatch_rounds.insert(worker.to_owned(), round);
        if previous_round != Some(round) {
            change.progress.remove(worker);
        }
        if let Some(seq) = seq {
            change.dispatch_seq.insert(worker.to_owned(), seq);
        }
        change.instructions.insert(worker.to_owned(), instructions);
        if by == manager {
            change.dispatchers.remove(worker);
        } else {
            change.dispatchers.insert(worker.to_owned(), by.to_owned());
        }
        change.results.remove(worker);
        change.merges.remove(worker);
        let development = change.kind == NmkTaskKind::Development;
        // The repository whose uncommitted paths the K is told about.
        let repo = self
            .nmk_change_repo(index, &self.slots[index].data.nmk.changes[change_id])
            .map(Path::to_path_buf);
        // The change's branch for this K, made from the target branch head when its tree gets it.
        let branch = self.nmk_assign_branch(index, change_id, worker);
        if by != manager {
            // M's own dispatches are its `dispatch` command rows; this one is gsdv's (O-67).
            crate::nmk_journal::record(
                &self.slots[index].data.path,
                crate::nmk_journal::NmkEvent::Redispatch,
                json!({"agent": worker, "change": change_id, "plan": round, "by": by,
                    "manager": manager}),
            );
        }
        let state = &mut self.slots[index].data.nmk;
        let next = state.active_marker(worker);
        let holding = state.workers[worker].active.clone();
        let mut response = json!({"change_id":change_id, "worker_id":worker, "plan":round,
            "queued":true, "branch":branch});
        if development
            && let Some(hint) = repo
                .as_deref()
                .and_then(|repo| self.nmk_dirty_hint(index, repo))
        {
            response["shared_uncommitted"] = json!(hint);
        }
        // O-64: the K's branch is cut from the local target branch; say when it is behind its
        // remote (last fetch) and fetch again for the next look.
        if let Some(lane) = self.nmk_lane_of(index, change_id) {
            if let Some(hint) = self.nmk_remote_hint(index, &lane) {
                response["remote"] = json!(hint);
            }
            self.nmk_fetch_lane(index, &lane);
        }
        let now = next.as_ref().is_some_and(|next| next.change == change_id)
            && (holding
                .as_ref()
                .is_some_and(|held| held.change == change_id)
                || self.nmk_can_switch(index, worker));
        if now {
            self.slots[index]
                .data
                .nmk
                .workers
                .get_mut(worker)
                .unwrap()
                .active = next;
            self.nmk_announce(index, manager, worker, change_id);
        } else {
            // Handed over when the K's current work is delivered (and its turn is over).
            let behind = next
                .filter(|next| next.change != change_id)
                .or(holding)
                .map(|active| active.change);
            response["queued_behind"] = json!(behind);
        }
        for old in old_workers {
            self.nmk_advance_queue(index, &old);
        }
        self.mark_nmk_topology_dirty(index);
        Ok(response)
    }

    /// Publish M's delivery to the source N, e.g. c4 round 2 -> N shows it to the user.
    fn nmk_review(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        summary: &str,
        plan: u64,
    ) -> Reply {
        let state = &mut self.slots[index].data.nmk;
        if let Some(blocker) = state
            .changes
            .get(change_id)
            .filter(|change| change.manager == actor)
            .and_then(|change| state.blocking_change(change, actor))
        {
            return Err(format!(
                "This change is held: {blocker}. It goes on once its N continues it."
            ));
        }
        if let Some((worker, _)) = state.changes.get(change_id).and_then(|change| {
            change
                .merges
                .iter()
                .find(|(_, status)| **status == crate::nmk_model::NmkMergeStatus::Queued)
        }) {
            return Err(format!(
                "gsdv is still putting {worker}'s branch in the trial worktree. Run `gsdv nmk await {change_id}` and end the turn; you are woken when it is there."
            ));
        }
        let round = state.ready_for_review(actor, change_id, summary, Some(plan))?;
        let source = self.nmk_publish_review(index, change_id, round, actor, summary);
        Ok(json!({"change_id":change_id,"source_n":source,"round":round}))
    }

    /// Accept a delivery whose cases all passed ([`super::auto_accept`]), hand it to M to read
    /// its diff (only tests changed, or a `--note` case), or queue it for the source N, e.g.
    /// "delivery c4 round 1 from m1".
    fn nmk_publish_review(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        from: &str,
        summary: &str,
    ) -> String {
        let state = &mut self.slots[index].data.nmk;
        state.awaits.remove(change_id);
        let source = state.changes[change_id].source_n.clone();
        // Every case has passing evidence: gsdv accepts it; the N only reads one line.
        match super::auto_accept::evidence(&self.slots[index].data.nmk, change_id) {
            Ok(super::auto_accept::Decider::Gsdv) => {
                if self.nmk_auto_accept(index, change_id, round) {
                    self.mark_nmk_topology_dirty(index);
                    return source;
                }
            }
            Ok(super::auto_accept::Decider::Manager(why)) => {
                self.nmk_manager_review(index, change_id, round, &why);
                return source;
            }
            Err(_) => {}
        }
        let state = &self.slots[index].data.nmk;
        // Same text as N's catch-up digest, so a delivery reaches N exactly once.
        let mut entry = crate::nmk_digest::review_entry(state, change_id, round, from, summary);
        // O-68: a lane already behind its remote says so in the delivery itself (outside the
        // hash: the catch-up copy without it is the same delivery).
        entry
            .text
            .push_str(&self.nmk_review_remote_note(index, change_id, round));
        self.nmk_notify(index, &source, None, entry);
        // O-64: a delivery shown to N is a moment to look at the remote (its N hears if behind).
        self.nmk_fetch_change(index, change_id);
        self.mark_nmk_topology_dirty(index);
        source
    }

    /// Register M's wake-up on a change, e.g. c4 already has every result -> ready now.
    fn nmk_await(&mut self, index: usize, actor: &str, change_id: &str) -> Reply {
        let state = &mut self.slots[index].data.nmk;
        let change = state.change_of_manager(actor, change_id)?;
        let current = change.current_workers();
        let reported: BTreeMap<_, _> = current
            .iter()
            .filter_map(|worker| change.results.get(*worker).map(|text| (*worker, text)))
            .collect();
        if !current.is_empty() && reported.len() == current.len() {
            return Ok(json!({"change_id":change_id,"ready":true,"results":reported}));
        }
        state.awaits.insert(change_id.to_owned());
        self.mark_workspace_store_dirty();
        Ok(json!({"change_id":change_id,"awaiting":true,
            "next":"End this turn now. gsdv wakes you when a result on this change arrives."}))
    }

    /// Deliver a K-bound note and copy it to the ledger, e.g. k2 -> k3 without waking m1.
    fn nmk_tell(
        &mut self,
        index: usize,
        actor: &str,
        to: &str,
        text: &str,
        change_id: Option<&str>,
    ) -> Reply {
        if text.trim().is_empty() {
            return Err("message must contain text".into());
        }
        let state = &mut self.slots[index].data.nmk;
        // An M names whose K or change it is (one M per intent line; gsdv routes, not the Ms).
        if state.managers.contains_key(actor) {
            if state.workers.contains_key(to) {
                state.worker_of_manager(actor, to)?;
            }
            if let Some(id) = change_id {
                state.change_of_manager(actor, id)?;
            }
        }
        if !state.can_tell(actor, to) {
            return Err("tell goes from M to its own K, or from K to a peer K of the same M. Use result or ask to reach M.".into());
        }
        if state.workers.get(to).is_some_and(|k| k.parked) {
            return Err(format!("{to} is parked; dispatch new work to start it"));
        }
        let scope = change_id
            .map(|id| {
                state
                    .changes
                    .get(id)
                    .map(|change| (id, change.plan_round()))
                    .ok_or("Unknown change")
            })
            .transpose()?;
        // A held K that gave up its worktree stays down: the note waits in its mailbox (G3=a).
        let deferred = (!state.worktrees.contains_key(to))
            .then(|| nmk_scheduler::worker_holds(state, to))
            .flatten()
            .map(|holds| {
                format!(
                    "{to} gave up its worktree while held ({}); it reads this once released",
                    holds
                        .first()
                        .map(|block| block.reason.lines().next().unwrap_or_default())
                        .unwrap_or_default()
                )
            });
        let seq = state.log_note(actor, to, change_id, text);
        self.mark_workspace_store_dirty();
        let about = change_id
            .map(|id| format!(" about {id}"))
            .unwrap_or_default();
        self.nmk_notify(
            index,
            to,
            Some(actor),
            MailEntry::new(scope, format!("note from {actor}{about}\n{text}")),
        );
        let mut reply = json!({"to":to,"logged":seq});
        if let Some(deferred) = deferred {
            reply["deferred"] = json!(deferred);
        }
        Ok(reply)
    }

    /// Apply the deterministic result route, e.g. 2 of 2 results -> one entry to M.
    pub(super) fn nmk_route_result(
        &mut self,
        index: usize,
        change_id: &str,
        worker: &str,
    ) -> &'static str {
        let state = &self.slots[index].data.nmk;
        let Some(change) = state.changes.get(change_id) else {
            return "dropped";
        };
        let plan = change.plan_round();
        let manager = change.manager.clone();
        let result = change.results.get(worker).cloned().unwrap_or_default();
        match nmk_scheduler::route_result(state, change_id, worker) {
            ResultRoute::AutoReview => {
                let summary = format!("{worker} delivered.\n{result}");
                let Ok(round) = self.slots[index].data.nmk.ready_for_review(
                    &manager,
                    change_id,
                    &summary,
                    Some(plan),
                ) else {
                    return "wait";
                };
                self.nmk_publish_review(index, change_id, round, &manager, &summary);
                "review"
            }
            ResultRoute::WakeManager => {
                let text = format!(
                    "result {change_id} plan {plan} ({}):\n[{worker}] {result}\nSummarize with `gsdv nmk review {change_id} SUMMARY --plan {plan}`, or redispatch gaps.",
                    change.kind
                );
                self.slots[index].data.nmk.awaits.remove(change_id);
                self.nmk_notify(
                    index,
                    &manager,
                    Some(worker),
                    MailEntry::new(Some((change_id, plan)), text),
                );
                "manager"
            }
            ResultRoute::Wait => "wait",
        }
    }

    /// Store a K's execution question and wake M, e.g. retrying the same question returns q1.
    fn nmk_ask_manager(
        &mut self,
        index: usize,
        actor: &str,
        change_id: &str,
        question: &str,
        plan: u64,
    ) -> Reply {
        let state = &mut self.slots[index].data.nmk;
        state
            .changes
            .get(change_id)
            .ok_or("Unknown change")?
            .check_worker_plan(change_id, actor, Some(plan))?;
        let (id, created) = state.ask_manager(actor, change_id, question)?;
        let saved = &state.manager_questions[&id];
        let manager = saved.manager.clone();
        if !created {
            return Ok(json!({"question_id":id,"duplicate":true,"answer":saved.answer}));
        }
        self.mark_workspace_store_dirty();
        self.nmk_notify(
            index,
            &manager,
            Some(actor),
            MailEntry::new(
                Some((change_id, plan)),
                format!("question {id} on {change_id} plan {plan} from {actor}\n{question}\nAnswer with `gsdv nmk answer {id} TEXT`; escalate only what the documents leave open."),
            ),
        );
        Ok(json!({"question_id":id,"manager":manager}))
    }

    /// Answer a q* (M) or d* (N), e.g. m1 answers q2 -> k2 gets the answer.
    fn nmk_answer(&mut self, index: usize, actor: &str, id: &str, text: &str) -> Reply {
        let state = &mut self.slots[index].data.nmk;
        if !state.manager_questions.contains_key(id) {
            self.answer_nmk_decision(index, actor, id, text)?;
            return Ok(json!({"decision_id":id, "answered":true}));
        }
        if !state.answer_manager_question(actor, id, text)? {
            return Ok(json!({"question_id":id,"answered":true,"duplicate":true}));
        }
        let question = &state.manager_questions[id];
        let worker = question.worker.clone();
        let scope = (question.change_id.clone(), question.plan);
        self.mark_workspace_store_dirty();
        self.nmk_notify(
            index,
            &worker,
            Some(actor),
            MailEntry::new(
                Some((&scope.0, scope.1)),
                format!("answer {id} for {} plan {}\n{text}", scope.0, scope.1),
            ),
        );
        Ok(json!({"question_id":id,"answered":true}))
    }

    /// Publish a recorded question to its source. Example: an offline N sees it when opened.
    fn notify_nmk_decision(&mut self, index: usize, actor: &str, id: &str) -> Value {
        let decision = &self.slots[index].data.nmk.decisions[id];
        let source = decision.source_n.clone();
        // Same text as N's catch-up digest, so a question reaches N exactly once.
        let state = &self.slots[index].data.nmk;
        if let Some(entry) = crate::nmk_digest::decision_entry(id, decision, state) {
            self.nmk_notify(index, &source, Some(actor), entry);
        }
        self.mark_nmk_topology_dirty(index);
        json!({"decision_id":id, "source_n":source})
    }

    /// Check membership in the current projection. Example: deleting a workflow node revokes its sending identity.
    pub fn nmk_node_exists(&self, index: usize, agent: &str) -> bool {
        let state = &self.slots[index].data.nmk;
        state.managers.contains_key(agent)
            || state.workers.contains_key(agent)
            || self.nmk_requirements(index).iter().any(|n| n.id == agent)
    }

    /// Apply a human verdict. Accept: ledger, then the change joins the land queue and is
    /// squashed into the trunk. Return: the change
    /// leaves the trial worktree, its branch stays; same K redispatched when the round had
    /// one K, else M is woken. Example: c1 round 2 returned -> k2 plan 3 on nmk/c1.
    pub(super) fn resolve_nmk_review(
        &mut self,
        index: usize,
        origin: &str,
        change_id: &str,
        round: u64,
        feedback: Option<&str>,
    ) -> Result<Option<String>, String> {
        let state = &mut self.slots[index].data.nmk;
        state.review_change(origin, change_id, round, feedback)?;
        state.awaits.remove(change_id);
        self.mark_nmk_topology_dirty(index);
        let Some(feedback) = feedback else {
            // Accepted: the change goes into the trunk now; a development change with nothing
            // to squash still lands as its step's check-off.
            self.nmk_queue_land(index, change_id);
            return Ok(None);
        };
        // Returned: the change leaves the trial worktree; its other deliveries stay.
        self.nmk_run_merge(index);
        Ok(self.nmk_after_return(index, change_id, round, feedback, origin))
    }

    /// Route a returned round: one K -> the same K on the new plan (queued behind its current
    /// work) with the feedback verbatim; several Ks -> M replans. `origin` is the N, or gsdv
    /// when the delivery stopped applying. Example: c1 round 2 returned -> k2 plan 3.
    pub(super) fn nmk_after_return(
        &mut self,
        index: usize,
        change_id: &str,
        round: u64,
        feedback: &str,
        origin: &str,
    ) -> Option<String> {
        let state = &self.slots[index].data.nmk;
        let change = state.changes.get(change_id)?;
        let manager = change.manager.clone();
        let plan = change.plan_round();
        let redispatch = nmk_scheduler::return_worker(change)
            .filter(|worker| state.workers.contains_key(worker))
            .map(|worker| {
                let previous = change
                    .instructions
                    .get(&worker)
                    .unwrap_or(&change.text)
                    .clone();
                (worker, previous)
            });
        if let Some((worker, previous)) = redispatch {
            let by = if origin == crate::nmk_model::GSDV_ACTOR {
                format!("Returned by gsdv (round {round}).")
            } else if origin == manager {
                format!("Returned by {manager} after reading the diff (round {round}):")
            } else {
                format!("Returned by the user (round {round}). Their feedback, verbatim:")
            };
            let instructions = format!("{by}\n{feedback}\n\nOriginal assignment:\n{previous}");
            // gsdv re-dispatches by itself (O-67): the K reads it from gsdv, not from its M.
            if self
                .nmk_assign(
                    index,
                    &manager,
                    change_id,
                    &worker,
                    instructions,
                    Some(plan),
                    crate::nmk_model::GSDV_ACTOR,
                )
                .is_ok()
            {
                return Some(worker);
            }
        }
        self.nmk_notify(
            index,
            &manager,
            // gsdv itself is no sender the repeat breaker could stop.
            (origin != crate::nmk_model::GSDV_ACTOR).then_some(origin),
            MailEntry::new(
                Some((change_id, plan)),
                format!("returned {change_id} round {round} by {origin}; replan as plan {plan}\n{feedback}"),
            ),
        );
        None
    }

    /// Answer from the original requirement, then release the holds that wait for this decision
    /// with the answer (O-53), in the same step. Example: K1's direct question sends the answer
    /// to K1; d24 answered -> k2 and k3, held by `depend d24`, continue with it.
    pub(super) fn answer_nmk_decision(
        &mut self,
        index: usize,
        origin: &str,
        id: &str,
        text: &str,
    ) -> Result<(), String> {
        let answered = self.answer_nmk_decision_to_asker(index, origin, id, text)?;
        if answered {
            self.nmk_release_decision_waiters(index, id);
        }
        Ok(())
    }

    /// Record the answer and send it to whoever asked: true when it was recorded now (false
    /// for a repeat of the same answer). Example: K1's direct question sends the answer to K1.
    fn answer_nmk_decision_to_asker(
        &mut self,
        index: usize,
        origin: &str,
        id: &str,
        text: &str,
    ) -> Result<bool, String> {
        let state = &mut self.slots[index].data.nmk;
        let decision = state.decisions.get(id).ok_or("unknown decision")?;
        if decision.source_n == origin && decision.answer.as_deref() == Some(text) {
            return Ok(false);
        }
        // The N's own question to the user: nobody else asked it; what waits on it goes on.
        if decision.kind == NmkDecisionKind::User && decision.manager.is_empty() {
            state.answer(origin, id, text)?;
            self.mark_nmk_topology_dirty(index);
            return Ok(true);
        }
        if decision.kind == NmkDecisionKind::Request {
            // The answer goes back to the requesting N; offline it reads it on its next start.
            let requester = decision.manager.clone();
            state.answer(origin, id, text)?;
            self.mark_nmk_topology_dirty(index);
            if let Some(entry) = crate::nmk_digest::request_answer_entry(
                id,
                &self.slots[index].data.nmk.decisions[id],
            ) {
                self.nmk_notify(index, &requester, Some(origin), entry);
            }
            return Ok(true);
        }
        let recipient = decision.recipient().to_owned();
        let scope = decision
            .worker_plan
            .map(|plan| (decision.change_id.clone(), plan));
        let asked = match decision.kind {
            NmkDecisionKind::Report => "Report",
            NmkDecisionKind::User => "Asked the user",
            _ => "Question",
        };
        let message = format!(
            "answer {id} about {} from {origin}\n{asked}: {}\nAnswer: {text}",
            decision.change_id, decision.question
        );
        state.answer(origin, id, text)?;
        self.mark_nmk_topology_dirty(index);
        self.nmk_notify(
            index,
            &recipient,
            Some(origin),
            MailEntry::new(scope.as_ref().map(|(c, p)| (c.as_str(), *p)), message),
        );
        Ok(true)
    }
}
