use super::*;
use crate::workspace::nmk_entry::{EngineStage, EngineWaiter};
use crate::{
    nmk_canvas::{self, NmkCanvasAction, StepsOutcome},
    nmk_journal::NmkEvent,
    nmk_model::{Effort, NmkDefaults, NmkRequirement, NmkRole, NmkWorkspaceModels, WorkspaceMode},
    nmk_native_delivery::{NativeAddress, NativeDelivery, clear_codex_queue},
};
mod environment;
mod input;
mod terminal;
mod workspace_n;
pub use input::NmkInput;
pub use terminal::{UNDELIVERED, worktree_wait_status};

/// Which settings change restarted a node (O-63 / O-70); written as the `scope` of its `stop`
/// row and named in the note a cut-off turn gets back.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::workspace::nmk) enum SettingsChange {
    /// The NMK settings (shared models, efforts, providers) were saved.
    Workspace,
    /// The node's own model, model provider or CLI was set from its menu.
    Node,
}

impl SettingsChange {
    /// The journal's `scope`, e.g. Node -> "node".
    pub(in crate::workspace::nmk) fn as_str(self) -> &'static str {
        match self {
            Self::Workspace => "workspace",
            Self::Node => "node",
        }
    }

    /// The note re-sent first to an agent whose turn this change cut off.
    /// Example: Node -> 「上一轮因这个节点的设置变更被结束…」.
    pub(in crate::workspace::nmk) fn note(self) -> &'static str {
        match self {
            Self::Workspace => {
                "上一轮因 NMK 设置变更被结束（gsdv 按新设置重启了进程）：接着做被打断的事；先看台账与工作区现状，已经成功的命令不要重复。"
            }
            Self::Node => {
                "上一轮因这个节点的设置变更被结束（用户改了它的模型 / provider，gsdv 按新设置重启了进程）：接着做被打断的事；先看台账与工作区现状，已经成功的命令不要重复。"
            }
        }
    }
}

/// Runtime state for one workspace. Example: closing a drawer keeps its process alive.
#[derive(Default)]
pub struct WorkspaceNodes {
    /// The NMK engine's stage and the callers waiting for its git check (runtime-owned; views
    /// only read it). A closed workspace discards a pending result.
    entry: crate::workspace::nmk_entry::NmkEntry,
    /// Latest pending directory edit for each node and menu field.
    pub(super) directory_requests: BTreeMap<String, u64>,
    /// Geometry shared by paint passes until graph data changes.
    pub canvas: nmk_canvas::CanvasCache,
    /// Latest workflow projection prepared outside the render loop.
    pub requirements: Vec<NmkRequirement>,
    /// Repositories, reference graph and `origin/HEAD`s of the latest workflow load,
    /// installed with `requirements`.
    pub facts: super::SpecFacts,
    /// Expanded workflow nodes, keyed independently of labels.
    pub expanded: BTreeSet<String>,
    /// The one node whose conversation is currently visible.
    pub selected: Option<String>,
    /// Step displayed in the work pane, independent of its running process.
    pub preview_step: Option<String>,
    /// Last workflow row visited, e.g. preserve its Task column while talking to K1.
    pub workflow_node: Option<String>,
    /// Manager whose workers are shown. An unopened view uses M1.
    pub active_manager: Option<String>,
    /// At most one running provider per business node.
    pub(super) live: BTreeMap<String, LiveNode>,
    /// Spawn failures and exit statuses remain visible until the next launch.
    pub statuses: BTreeMap<String, String>,
    /// Held events per agent, delivered as one digest when the agent is idle.
    pub(super) mailboxes: BTreeMap<String, crate::nmk_mailbox::Mailbox>,
    /// Agents with a coalescing flush already scheduled.
    pub(super) flush_scheduled: BTreeSet<String>,
    /// Change lines each manager saw in its last digest, for the ledger delta.
    pub(super) digest_lines: BTreeMap<String, BTreeMap<String, String>>,
    /// Managers whose next digest carries their recovery summary: that digest has no ledger
    /// delta (the summary lists the open changes), whatever moved since it was written.
    pub(super) summary_pending: BTreeSet<String>,
    /// When each running node last became idle (launch or turn end), for parking and for giving
    /// up worktrees; written only by the node lifecycle (launch, stop, turn edges).
    pub(super) idle_since: BTreeMap<String, Instant>,
    /// Workers whose worktree is being prepared; they start once it is ready.
    pub(super) worktree_pending: BTreeSet<String>,
    /// Workers waiting for a free worktree slot (`GSDV_NMK_MAX_WORKTREES`), oldest first.
    pub(super) worktree_queue: VecDeque<String>,
    /// The last look at which agents hold a project lease, for choosing a K to give its tree up
    /// (a K holding one keeps it); written only by the lease scan result.
    pub(super) lease_scan: Option<super::worktree_yield::LeaseScan>,
    /// A lease scan runs in the background; one at a time.
    pub(super) lease_scanning: bool,
    /// Lanes whose job (landing, check-off, trial rebuild) runs in the background (G8: one
    /// job per lane, lanes in parallel).
    pub(super) merging: BTreeSet<crate::nmk_model::LaneKey>,
    /// Lanes whose trial worktree was checked against the ledger and the branch since gsdv
    /// started; a lane missing here runs one rebuild check (no-op when nothing moved).
    pub(super) trials_checked: BTreeSet<crate::nmk_model::LaneKey>,
    /// Each lane's local target branch against its remote after the last fetch (O-64), e.g.
    /// (svc/a, main) -> 3 behind origin/main. A lane without a remote, or whose last fetch
    /// failed, has none. Written only by the fetch result (`nmk_remote_fetched`).
    pub(super) remotes: BTreeMap<crate::nmk_model::LaneKey, crate::nmk_remote::RemoteStatus>,
    /// Lanes whose fetch is running; one fetch per lane at a time.
    pub(super) fetching: BTreeSet<crate::nmk_model::LaneKey>,
    /// The last fetch per lane that compared nothing — a failure or a remote without the branch —
    /// journaled once per new outcome, e.g. Failed("could not resolve host"), NoBranch("origin/dev").
    pub(super) fetch_outcomes: BTreeMap<crate::nmk_model::LaneKey, crate::nmk_remote::Fetched>,
    /// The git check of this workspace is running; agents and the lane wait for it.
    pub(super) git_checking: bool,
    /// Local terminal input awaiting a provider user-message confirmation per N.
    pub(super) draft_input: BTreeMap<String, super::draft::Input>,
    /// The `done` each N is carrying out, one draft at a time; written only by `done`.
    pub(super) done_runs: BTreeMap<String, super::done::DoneRun>,
    /// The git check passed in this process: git is new enough and has an identity.
    pub(super) git_ready: bool,
    /// A look at lane heads and repositories' uncommitted paths is running; it runs on demand
    /// (start, an N turn, continue), never on a timer.
    pub(super) probing: bool,
    /// Changes whose gate or landing Suite runs in a background task of this process.
    pub(super) suites_live: BTreeSet<String>,
    /// Block items the user continued whose redo has not finished yet, e.g. {7313}.
    pub(super) continuing: BTreeSet<u64>,
    /// A deferred check-off of a landed step may be tried on the next lane pass; set by a
    /// landing, a continue, an N turn end and the start, cleared by the try.
    pub(super) tick_retry: bool,
    /// The last lane error toasted; the 30 s retries of the same error stay quiet.
    pub(super) lane_error: Option<String>,
    /// Latest scheduling of the workspace evidence sweep.
    pub(super) evidence_swept: Option<Instant>,
    /// Uncommitted paths per repository directory at the last probe, e.g. svc/a ->
    /// ["notes.md"]; Ks do not see them (E9).
    pub(super) repo_dirty: BTreeMap<PathBuf, Vec<String>>,
    /// Startup work agents wait for, shown in the status area, e.g. landing c70 (3/7).
    pub startup: Option<crate::nmk_startup::StartupTask>,
    /// After a failed lane job, that lane's next try waits until then.
    pub(super) lane_retry_at: BTreeMap<crate::nmk_model::LaneKey, Instant>,
    /// Workers with open work were resumed since the workspace last stopped every agent
    /// (gsdv start, workspace pause, settings change); reset by each of those.
    pub(super) resumed: bool,
    /// The agent that paused the workspace with `halt`, kept until its turn ends or the
    /// deadline passes so its command result is recorded, e.g. ("m1", now + 60 s).
    pub(super) halting: Option<(String, Instant)>,
    /// Development submits whose K portrait is being built, as (manager, change); the
    /// manager's digest waits for it, e.g. ("m1", "c84").
    pub(super) profiling: BTreeSet<(String, String)>,
    /// Replies of creating spec edits held until a workflow load shows the new node (O-56),
    /// so the caller's next command (add-step into a new task, handoff) finds it.
    pub(super) spec_replies: Vec<super::spec::SpecReplyWait>,
    /// Ns whose last start failed before a process ran (the launch was refused, or its PTY did
    /// not open). Like an N that exited by itself, gsdv does not start them to prepare again
    /// until the user opens one; written only by `prepare` (`nmk_start_failed`, `nmk_open`),
    /// e.g. {"n-…-cd34"}.
    pub(super) start_failed: BTreeSet<String>,
}

/// A process and the capability bound to its lifetime.
pub struct LiveNode {
    /// Interactive terminal attached to this generation once the background launch finishes.
    host: Option<WorkspaceTerminalHost>,
    /// User input the node does not take yet, in arrival order: the PTY is still opening, the
    /// CLI has not left canonical mode, or a submit waits for Codex's startup turn to end.
    /// Written by `nmk_input`, emptied by `LiveNode::release_input`.
    input: Vec<input::HeldInput>,
    /// Independent peer queue addressed to the same running provider session.
    pub(super) delivery: NativeDelivery,
    /// Capability supplied to this process's CLI calls.
    token: String,
    /// Discards delayed events from previous instances.
    pub(super) generation: u128,
    /// Provider for this instance's transcript.
    pub(super) kind: AgentKind,
    /// Model and effort passed to this generation, e.g. an active M keeps its launch settings.
    model: String,
    /// Reasoning level passed to this generation.
    effort: Effort,
    /// Model provider this generation was launched on ("" = the CLI default), recorded with
    /// the session it registers, e.g. "example-provider".
    pub(super) provider: String,
    /// Whether the native provider is processing a turn.
    pub(super) busy: bool,
    /// Codex runs begun (the host's `run_starts`) that `busy` already went through, so a
    /// turn that began and ended between two title reads still makes both edges.
    pub(super) runs_seen: u64,
    /// The provider published its session, so digests can be handed over.
    pub(super) registered: bool,
    /// `show` calls in the current turn, capped to stop in-turn polling.
    pub(super) show_calls: u32,
    /// Turns started since the last digest or human input; replays trip the breaker.
    pub(super) turns_without_input: u32,
    /// When the last digest was handed over.
    pub(super) delivered_at: Option<Instant>,
    /// Latest Enter considered user input for submit authorization.
    pub(super) user_enter_at: Option<Instant>,
    /// Enter pressed while a turn ran (e.g. gsdv's `nmk connect`): the provider queues that
    /// message and runs it as the next turn, which is then a user turn.
    pub(super) queued_enter_at: Option<Instant>,
    /// Wall-clock time of that Enter, to find the message in the provider's record when Codex
    /// steers it into the running turn instead of starting a new one (O-24).
    pub(super) queued_enter_wall: Option<chrono::DateTime<chrono::Utc>>,
    /// Where the rollout records of turns not judged yet begin, to read how a turn ended
    /// (O-21): this process's launch, then just after the end record of the last judged turn.
    /// It comes from the provider's record, not from when gsdv saw a title, so a turn seen
    /// late is still found. Example: launch 10:00:00 -> a 429 ends at 10:03:12.5 ->
    /// 10:03:12.500001.
    pub(super) rollout_from: chrono::DateTime<chrono::Utc>,
    /// The one-shot connect check found no registered session: the provider is likely held by
    /// an interactive dialog; cleared when the session registers.
    pub(super) stalled: bool,
    /// A protocol command (a `gsdv nmk` write over the socket, not `show`) arrived during the
    /// current turn, e.g. k2 ran `result c7`; reset when a turn starts (O-29).
    pub(super) protocol_called: bool,
    /// The current turn started after the session connected; the startup turn that runs
    /// `nmk connect` is not a work turn (O-29).
    pub(super) turn_connected: bool,
    /// The startup turn that ran `nmk connect` is over: a turn ended after the session
    /// registered. Until then a Codex node holds the user's submit. Written only at the turn edge
    /// in `nmk_set_busy`, e.g. false while Codex still runs `nmk connect`.
    pub(super) startup_turn_ended: bool,
    /// The user typed into this terminal since its last turn ended: a turn about that is the
    /// user's conversation with the K, not a quiet work turn (O-29).
    pub(super) user_typed: bool,
    /// The assignment this K still holds after a turn that ended without any protocol command
    /// (O-29), e.g. Some("c7"): its card shows 「空闲 · 未交付」 until its next turn starts.
    pub(super) undelivered: Option<String>,
    /// Shared checkout snapshot for the current N turn.
    pub(super) audit: Option<super::audit::Turn>,
    /// The user opened this N process (clicked it, its `>_`, menu Start / Restart, a restart for
    /// its settings): scheduling only, it bypasses and leaves the prepare cap; it gives the N no
    /// authority (`attended`). Written only by `nmk_open`; ends with the process, e.g. false for
    /// an N gsdv started to prepare.
    pub(super) opened: bool,
    /// The user has typed into this N process (sent a line with Enter, a quick reply, `done`);
    /// until then nothing its turns do takes effect on the user's behalf, it drafts. Written
    /// only by `nmk_attend`; ends with the process, e.g. false for an N the user only opened.
    pub(super) attended: bool,
    /// A turn that began after a digest was handed over has ended (its first digest turn is
    /// over, also when the provider failed it); written only at the turn edge in `nmk_set_busy`.
    pub(super) digest_turn_ended: bool,
    /// Cancel asynchronous queue cleanup when this node is stopped.
    launch: tokio::task::JoinHandle<()>,
}

impl Drop for LiveNode {
    /// Stop the pending launch, e.g. a restart during manager queue cleanup.
    fn drop(&mut self) {
        self.launch.abort();
    }
}

/// Head of the note a resumed session gets when the role rules changed since it started (O-31).
const RULES_UPDATED: &str = "[NMK 规则已更新]";

/// A skill file without its YAML front matter, e.g. "---\nname: x\n---\n\nBody" -> "Body".
fn skill_body(text: &str) -> &str {
    text.strip_prefix("---\n")
        .and_then(|rest| rest.split_once("\n---\n"))
        .map_or(text, |(_, body)| body.trim_start())
}

/// Toast for a session resumed on the provider it was created on rather than the configured
/// one, e.g. ("k3", "example-provider", "") -> "k3: resuming its session on example-provider … (configured: the CLI default)".
fn session_provider_notice(id: &str, recorded: &str, configured: &str) -> String {
    let shown = |name: &str| {
        if name.is_empty() {
            "the CLI default".to_owned()
        } else {
            name.to_owned()
        }
    };
    format!(
        "{id}: resuming its session on {}, the provider it was created on (configured: {})",
        shown(recorded),
        shown(configured)
    )
}
impl WorkspaceNodes {
    /// The NMK engine's stage, e.g. `Ready` once git passed; views read it, the runtime owns it.
    pub fn engine(&self) -> EngineStage {
        self.entry.stage()
    }

    /// Whether the latest load projects a node with this graph ID, as spec commands resolve
    /// it (O-56), e.g. "orbit-api#cmyr/bftc" after its add-task -> true; a new repository's
    /// prefix after `spec init` counts too.
    pub(super) fn shows_spec(&self, spec_id: &str) -> bool {
        self.requirements.iter().any(|node| node.spec_id == spec_id)
    }

    /// Collect animated titles for both frontends, e.g. a busy Step N lights its Task and Project.
    pub fn active_workflow_titles<'a>(
        &'a self,
        state: &'a crate::nmk_model::NmkState,
    ) -> BTreeSet<&'a str> {
        use crate::data::WorkflowAgentTargetKind::{Step, Task};
        let mut titles: BTreeSet<_> = crate::nmk_canvas::rechecking_steps(state);
        for (id, node) in &self.live {
            if !node.busy {
                continue;
            }
            match NmkRole::of(id) {
                Some(NmkRole::N) => {
                    titles.insert(id.as_str());
                }
                Some(NmkRole::K) => {
                    let Some(worker) = state.workers.get(id).filter(|w| !w.parked) else {
                        continue;
                    };
                    let change = worker
                        .active
                        .as_ref()
                        .map(|a| a.change.as_str())
                        .or_else(|| state.active_assignment(id))
                        .and_then(|key| state.changes.get(key));
                    if let Some(change) = change.filter(|c| c.worker_has_open_assignment(id)) {
                        titles.insert(change.target());
                    }
                }
                _ => {}
            }
        }
        if !titles.is_empty() {
            // The full tree includes folded children. Visit each child before its parent.
            for node in self.requirements.iter().rev() {
                if matches!(node.kind, Step | Task)
                    && titles.contains(node.id.as_str())
                    && let Some(parent) = node.parent.as_deref()
                {
                    titles.insert(parent);
                }
            }
        }
        titles
    }

    /// Read the latest workflow projection, e.g. a file refresh updates the open Step body.
    pub fn previewed_step(&self) -> Option<&NmkRequirement> {
        let id = self.preview_step.as_deref()?;
        self.requirements.iter().find(|step| step.id == id)
    }

    /// Whether a K must not run yet because its tree is preparing or queued, e.g. k4 queued -> true.
    pub(super) fn awaiting_tree(&self, id: &str) -> bool {
        self.worktree_pending.contains(id) || self.worktree_queue.iter().any(|queued| queued == id)
    }

    /// Whether an M's digest waits for a K portrait, e.g. m1 while c84's portrait builds -> true.
    pub(super) fn awaiting_profile(&self, id: &str) -> bool {
        self.profiling.iter().any(|(manager, _)| manager == id)
    }
}
impl WorkspaceRuntime {
    /// Pick up the runtime of an engaged workspace whatever its view: managers with work and
    /// workers with open assignments start; idempotent. Example: a ledger with no open change
    /// -> no M is started.
    pub fn resume_nmk_workspace(&mut self, index: usize) {
        let Some(slot) = self.slots.get(index) else {
            return;
        };
        // Ns with unread items awaiting the user are started to prepare (the pump checks the
        // pause, the engine and the first load itself).
        self.nmk_prepare_soon(index);
        if slot.nmk.as_ref().map(WorkspaceNodes::engine) != Some(EngineStage::Ready)
            || !self.nmk_socket_ready
            || *self.workspace_store_paused.borrow()
            || slot.data.nmk.environment_pause.is_some()
        {
            return;
        }
        // NMK runs on git only: the check comes before any M or K and re-enters here when it
        // is done.
        if !self.nmk_git_ready(index) {
            return;
        }
        let slot = &self.slots[index];
        let state = &slot.data.nmk;
        // M's recovery summary lists every open change with its lane, which the first spec
        // load settles: M resumes once that load is in (the load calls back here).
        let loaded = slot.nmk.as_ref().is_some_and(|view| view.facts.loaded);
        // M starts on demand: only with work in the ledger or mail waiting (an event that
        // arrived during the git check). Without work no idle M is kept.
        let managers: Vec<_> = state
            .managers
            .keys()
            .filter(|_| loaded)
            .filter(|id| !state.agent_config(id).stopped)
            .filter(|id| {
                crate::nmk_scheduler::manager_has_open_work(state, id)
                    || slot
                        .nmk
                        .as_ref()
                        .and_then(|view| view.mailboxes.get(*id))
                        .is_some_and(|mailbox| mailbox.has_pending())
            })
            .cloned()
            .collect();
        for manager in managers {
            if let Err(error) = self.start_nmk_node(index, &manager) {
                self.push_toast(format!("{manager}: {error}"), ToastLevel::Error);
            }
        }
        // Resume Ks with open, unblocked work after every full stop (gsdv start, workspace
        // pause, settings change), not on every visit; each gets one recovery summary
        // (queued by start_nmk_node) instead of a replay of its old messages. M's summary
        // lists the same verdicts.
        let view = self.slots[index].nmk.get_or_insert_default();
        if !std::mem::replace(&mut view.resumed, true) {
            self.nmk_resume_workers(index);
        }
    }

    /// Ask for the workspace's NMK engine (git check on first need); a Ready engine answers
    /// the waiter at once. Example: first plain-agent submit -> check, then the submit runs.
    pub(super) fn nmk_engage(&mut self, index: usize, waiter: EngineWaiter) {
        let tx = self.app_event_tx.clone();
        let path = self.slots[index].data.path.clone();
        let handle = self.background_runtime.handle().clone();
        let ready = self.slots[index].nmk.get_or_insert_default().entry.request(
            waiter,
            &handle,
            move |generation, result| {
                (tx)(RuntimeEvent::ModeChecked(path, generation, result));
            },
        );
        if let Some(waiter) = ready {
            self.nmk_answer_waiter(index, waiter, &Ok(()));
        }
    }

    /// Apply the engine's git check: Ready loads the workflow from the spec checkouts and
    /// picks up the runtime; then each waiter gets its answer. Example: old git -> the submit
    /// is refused with the reason, the view stays on Agents and a notice shows.
    pub(super) fn finish_nmk_entry(
        &mut self,
        path: &Path,
        generation: u128,
        result: Result<(), crate::nmk_git::GitProblem>,
    ) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_mut() else {
            return;
        };
        let Some((result, waiters)) = view.entry.finish(generation, result) else {
            return;
        };
        match &result {
            Ok(()) => {
                // The runtime reads specs from its checkouts from now on (G1).
                (self.present)(Presentation::Refresh(path.to_owned()));
                self.nmk_publish_tick_watch();
                self.resume_nmk_workspace(index);
            }
            Err(problem) => {
                log::warn!("NMK git check failed for {}: {problem:?}", path.display());
            }
        }
        // One notice per kind of caller: the view's modal, or a toast for background needs.
        if let Err(problem) = &result {
            let view = waiters
                .iter()
                .any(|waiter| matches!(waiter, EngineWaiter::OpenView));
            let background = waiters
                .iter()
                .any(|waiter| !matches!(waiter, EngineWaiter::OpenView));
            if view {
                (self.present)(Presentation::EntryError(path.to_owned(), problem.clone()));
            }
            if background {
                (self.present)(Presentation::EngineUnavailable(
                    path.to_owned(),
                    problem.clone(),
                ));
            }
        }
        for waiter in waiters {
            self.nmk_answer_waiter(index, waiter, &result);
        }
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Answer one engine waiter. Example: OpenView + Ok -> the N:M:K view shows.
    fn nmk_answer_waiter(
        &mut self,
        index: usize,
        waiter: EngineWaiter,
        result: &Result<(), crate::nmk_git::GitProblem>,
    ) {
        match (waiter, result) {
            (EngineWaiter::OpenView, Ok(())) => {
                self.slots[index].data.nmk.mode = WorkspaceMode::Nmk;
                self.refresh_nmk_mode(index);
            }
            (EngineWaiter::Request(request, reply, progress), Ok(())) => {
                self.reply_to_nmk_request(*request, reply, progress);
            }
            (EngineWaiter::Request(_, reply, _), Err(problem)) => {
                let _ = reply.send(Err(format!(
                    "{}: {}",
                    super::spec_agent::NMK_UNAVAILABLE,
                    problem.message(crate::data::AppLanguage::English)
                )));
            }
            (EngineWaiter::Restore, _) | (EngineWaiter::OpenView, Err(_)) => {}
        }
    }

    /// Save defaults used by future launches, e.g. an active K finishes on its original model.
    pub fn apply_nmk_defaults(&mut self, defaults: NmkDefaults) {
        let defaults = defaults.normalized();
        if self.nmk_defaults.suite_concurrency != defaults.suite_concurrency {
            crate::nmk_run_slots::set_limit(defaults.suite_concurrency);
        }
        if self.nmk_defaults != defaults {
            self.nmk_defaults = defaults;
            self.nmk_defaults_dirty = true;
            self.mark_workspace_store_dirty();
            self.mark_render_dirty();
        }
    }

    /// Apply workspace defaults and restore live work. Every running agent is stopped (journal
    /// `stop` with reason `settings`, O-63); one stopped mid-turn gets the batch of that turn
    /// back with a note, so nothing is lost when it runs again.
    /// Example: a model edit restarts M with its saved session; n-ws stopped mid-turn reads
    /// 「上一轮因 NMK 设置变更被结束…」 when the user opens it again.
    pub fn apply_nmk_workspace_models(&mut self, path: &Path, models: NmkWorkspaceModels) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|ws| ws.path == path)
        else {
            return;
        };
        let models = models.normalized();
        if self.slots[index].data.nmk.models == models {
            return;
        }
        let inherited = self.nmk_inherited_provider(&self.slots[index].data, AgentKind::Codex);
        self.slots[index]
            .data
            .nmk
            .set_workspace_models(models, inherited.as_deref());
        self.mark_workspace_store_dirty();
        let view = self.slots[index].nmk.get_or_insert_default();
        let selected_n = view.selected.take().filter(|id| {
            NmkRole::of(id) == Some(NmkRole::N)
                && view
                    .live
                    .get(id)
                    .is_some_and(|node| node.host.as_ref().is_none_or(|host| !host.has_exited()))
        });
        // Stopping for the new settings is a stop like any other (O-63): journaled with its
        // reason, and a turn it cuts off is handled like an interrupted one (batch re-sent).
        let live: Vec<String> = view.live.keys().cloned().collect();
        for id in live {
            if self.nmk_host_running(index, &id) {
                self.stop_nmk_node_for_settings(index, &id, SettingsChange::Workspace);
            }
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        // Invalidate old capabilities and pending launches before issuing any recovery turns.
        view.live.clear();
        view.statuses.clear();
        // Every agent stopped, so the Ks with open work are resumed again.
        view.resumed = false;
        self.resume_nmk_workspace(index);
        (self.present)(Presentation::Resume(path.to_owned(), selected_n));
        self.mark_render_dirty();
    }

    /// Start every K that holds open work gsdv may resume and is not running; idempotent.
    /// Runs after a full stop and whenever M restarts, so M's recovery summary ("gsdv
    /// resumes k3, k7") is what happens. Example: second resume in one process -> k3 starts.
    pub(super) fn nmk_resume_workers(&mut self, index: usize) {
        let state = &self.slots[index].data.nmk;
        if state.environment_pause.is_some() || *self.workspace_store_paused.borrow() {
            return;
        }
        let workers: Vec<String> = crate::nmk_scheduler::workers_with_open_work(state)
            .into_iter()
            .filter(|id| crate::nmk_scheduler::resume_blocker(state, id).is_none())
            .map(str::to_owned)
            .collect();
        for worker in workers {
            if self.nmk_host_running(index, &worker) {
                continue;
            }
            // Work in flight before the restart gets a private tree too (never the shared
            // checkout); the K starts once it is ready or a slot frees up.
            if self.nmk_prepare_worktree(index, &worker) {
                continue;
            }
            if let Err(error) = self.start_nmk_node(index, &worker) {
                self.push_toast(format!("{worker}: {error}"), ToastLevel::Error);
            }
        }
        self.nmk_publish_tick_watch();
    }

    /// Borrow a running node mutably, e.g. to count `show` calls of k2.
    pub(super) fn nmk_live_mut(&mut self, path: &Path, id: &str) -> Option<&mut LiveNode> {
        self.nmk_view_mut(path)?.live.get_mut(id)
    }

    /// Note a protocol command of a live node's current turn (O-29); a stale or foreign
    /// capability notes nothing. Example: k2 `result c7` -> k2's turn is not quiet.
    pub(super) fn nmk_note_protocol_call(&mut self, path: &Path, id: &str, token: &str) {
        if let Some(live) = self.nmk_live_mut(path, id)
            && live.token == token
        {
            live.protocol_called = true;
        }
    }

    /// Install an immutable workflow projection, e.g. after a file rename. The workspace node
    /// gets the directory name as its label, and coordination nodes their recursive completion
    /// (in-memory graph walk, no IO).
    pub fn install_nmk_requirements(
        &mut self,
        path: &Path,
        mut requirements: Vec<NmkRequirement>,
        facts: super::SpecFacts,
    ) {
        if let Some(node) = requirements
            .iter_mut()
            .find(|node| node.kind == crate::data::WorkflowAgentTargetKind::Workspace)
        {
            node.label = path
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| path.display().to_string());
        }
        if let Some(slot) = self.slots.iter().find(|slot| slot.data.path == path) {
            super::coord::apply_recursive_completion(
                &mut requirements,
                &slot.data.nmk,
                &facts.graph,
            );
        }
        let Some(view) = self.nmk_view_entry(path) else {
            return;
        };
        let ids: BTreeSet<&str> = requirements.iter().map(|n| n.id.as_str()).collect();
        view.expanded.retain(|id| ids.contains(id.as_str()));
        // The N of a removed node stops with it (journaled like any stop).
        let removed: Vec<String> = view
            .live
            .keys()
            .filter(|id| NmkRole::of(id) == Some(NmkRole::N) && !ids.contains(id.as_str()))
            .cloned()
            .collect();
        for id in removed {
            view.live.remove(&id);
            view.idle_since.remove(&id);
            crate::nmk_journal::record(
                path,
                NmkEvent::Stop,
                serde_json::json!({"agent": id, "reason": "node removed"}),
            );
        }
        if view
            .selected
            .as_ref()
            .is_some_and(|id| NmkRole::of(id) == Some(NmkRole::N) && !ids.contains(id.as_str()))
        {
            view.selected = None;
        }
        if view
            .preview_step
            .as_ref()
            .is_some_and(|id| !ids.contains(id.as_str()))
        {
            view.preview_step = None;
        }
        view.requirements = requirements;
        let first_load = !view.facts.loaded;
        let old_graph = std::mem::replace(&mut view.facts, facts).graph;
        let resume = first_load && view.git_ready && view.resumed;
        view.canvas.invalidate();
        if let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        {
            self.nmk_drop_stale_handoffs(index);
            self.nmk_drop_stale_grants(index);
            self.nmk_drop_stale_grant_results(index);
            // Spec commands that created a node answer once it is loaded (O-56).
            self.nmk_release_spec_replies(path);
            // Changes of older ledgers keep their M and seed their intent once readable.
            self.nmk_seed_intents(index);
            // A `done` waiting for its spec write to be loaded goes on (its amend's plan
            // snapshot reads the loaded spec).
            self.nmk_done_loaded(path);
            if self.slots[index].nmk.as_ref().map(WorkspaceNodes::engine)
                == Some(EngineStage::Ready)
            {
                // A new graph may have completed parts: redo landings held for them (G4=b),
                // and tell M which parts waiting for them it may dispatch now (O-11).
                if !first_load {
                    self.nmk_notify_released(index, &old_graph);
                }
                // Changes held for their intent go to its M once the spec gives them one.
                self.nmk_route_held(index);
                self.nmk_retry_prerequisites(index);
                // Lanes wait for the first load (targets and prerequisites come from the graph).
                self.nmk_run_merge(index);
                if first_load {
                    // An M with open work waited for the first load (its summary lists lanes).
                    self.resume_nmk_workspace(index);
                }
                if resume {
                    // Ks that waited for the first load to learn their repository start now.
                    self.nmk_resume_workers(index);
                    // So do recorded Suite runs (they read the step document and spec branch).
                    self.nmk_suite_resume(index);
                }
                // A removed node's N is gone (perhaps one preparing), a new one may await the
                // user: the prepare starts are recomputed.
                self.nmk_prepare_soon(index);
            }
        }
    }

    /// Drop handoffs to nodes that left a repository loaded from its spec branch (the document
    /// was removed): their N will never open. Other repositories keep their handoffs.
    /// Example: n-ws handed off task c3d4, the user deleted it -> the handoff goes.
    fn nmk_drop_stale_handoffs(&mut self, index: usize) {
        let stale = self.nmk_gone_nodes(index, self.slots[index].data.nmk.handoffs.keys());
        if stale.is_empty() {
            return;
        }
        for target in &stale {
            self.slots[index].data.nmk.handoffs.remove(target);
            crate::nmk_journal::record(
                &self.slots[index].data.path,
                NmkEvent::Handoff,
                serde_json::json!({"node": target, "dropped": "node removed"}),
            );
        }
        self.mark_workspace_store_dirty();
    }

    /// The N IDs among `ids` whose node left a repository loaded from its spec branch. Only
    /// such a repository can say a node is gone; one read from its directory (no spec branch
    /// yet) may simply sit on another branch (O-19).
    /// Example: n-api-…-k3f9aa after its step was deleted on the spec branch -> [it].
    pub(in crate::workspace::nmk) fn nmk_gone_nodes<'a>(
        &self,
        index: usize,
        ids: impl IntoIterator<Item = &'a String>,
    ) -> Vec<String> {
        let facts = self.nmk_facts(index);
        let requirements = self.nmk_requirements(index);
        let known: BTreeSet<&str> = requirements.iter().map(|node| node.id.as_str()).collect();
        let repos: Vec<String> = requirements
            .iter()
            .filter(|node| node.kind == crate::data::WorkflowAgentTargetKind::Repo)
            .filter(|node| facts.spec_branches.contains_key(&node.repo))
            .map(|node| format!("{}-", node.id))
            .collect();
        ids.into_iter()
            .filter(|id| {
                !known.contains(id.as_str())
                    && repos.iter().any(|repo| id.starts_with(repo.as_str()))
            })
            .cloned()
            .collect()
    }

    /// Revoke the submit permissions of steps that were ticked or removed (O-46), on the
    /// workflow projection that shows it. Example: n-…-3231bf ticked -> its grant goes.
    fn nmk_drop_stale_grants(&mut self, index: usize) {
        let granted: Vec<String> = self.slots[index]
            .data
            .nmk
            .granted_steps()
            .map(str::to_owned)
            .collect();
        if granted.is_empty() {
            return;
        }
        let completed: Vec<String> = granted
            .iter()
            .filter(|step| {
                self.nmk_requirements(index)
                    .iter()
                    .any(|row| &row.id == *step && row.completed)
            })
            .cloned()
            .collect();
        for step in completed {
            self.nmk_revoke_submit_grant(
                index,
                &step,
                crate::nmk_model::NmkGrantRevoke::StepCompleted,
            );
        }
        for step in self.nmk_gone_nodes(index, &granted) {
            self.nmk_revoke_submit_grant(
                index,
                &step,
                crate::nmk_model::NmkGrantRevoke::StepRemoved,
            );
        }
    }

    /// Tell M about parts whose prerequisites completed since `old`, with every open change
    /// below them (undispatched, in progress, waiting): prerequisites only hold landing (G3),
    /// so M decides whether a later part needs the earlier one's result now (a pinned version,
    /// a bump). Suite holds on those changes are continued once (O-16).
    /// Each M hears only the changes it owns.
    /// Example: common#7a95g2 ticked -> m1 gets "[前置完成] … - api#…/mbliyd：c7 未派工；c8 开发中（k3）";
    /// c9 of m2 on the same part reaches m2 in a note of its own.
    fn nmk_notify_released(&mut self, index: usize, old: &crate::spec_graph::Graph) {
        let facts = self.nmk_facts(index);
        let released = super::coord::Index::new(
            &self.slots[index].data.nmk,
            self.nmk_requirements(index),
            &facts.graph,
        )
        .released(old);
        if released.is_empty() {
            return;
        }
        let mut waited: Vec<&str> = released
            .iter()
            .flat_map(|part| part.waited.iter().map(String::as_str))
            .collect();
        waited.sort_unstable();
        waited.dedup();
        // Each M hears only its own changes (one M per intent line); a change still waiting for
        // its intent has no M to tell.
        let state = &self.slots[index].data.nmk;
        let mut by_manager: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for part in &released {
            let mut mine: BTreeMap<&str, super::coord::Released> = BTreeMap::new();
            for (id, why) in &part.changes {
                let Some(manager) = state
                    .changes
                    .get(id)
                    .map(|change| change.manager.as_str())
                    .filter(|manager| !manager.is_empty())
                else {
                    continue;
                };
                mine.entry(manager)
                    .or_insert_with(|| super::coord::Released {
                        changes: Vec::new(),
                        suite_holds: Vec::new(),
                        ..part.clone()
                    })
                    .changes
                    .push((id.clone(), why.clone()));
            }
            for (manager, part) in mine {
                by_manager
                    .entry(manager.to_owned())
                    .or_default()
                    .push(part.line());
            }
        }
        let suite_holds: Vec<(String, u64)> = released
            .iter()
            .flat_map(|part| part.suite_holds.iter().cloned())
            .collect();
        crate::nmk_journal::record(
            &self.slots[index].data.path,
            NmkEvent::Released,
            serde_json::json!({"waited": waited, "parts": released.iter().map(|part| &part.part).collect::<Vec<_>>()}),
        );
        for (manager, lines) in by_manager {
            let text = format!(
                "[前置完成] {} 已完成。因此解除前置的部分与其中每个未完成的变更（未派工 / 已派工 / 等待中）：\n{}\n前置只挡合入：需要前者的产物才能开工的（例如按版本固定依赖、需要 bump），未派工的现在可以派工，已派工的可 `tell` 对应 K 现在接入；被前置挡住的合入与门槛由 gsdv 各重做一次，`depend` 等这个变更的 K 由 gsdv 放行。",
                waited.join("，"),
                lines.join("\n")
            );
            self.nmk_notify(
                index,
                &manager,
                None,
                crate::nmk_mailbox::MailEntry::new(None, text),
            );
        }
        // A Suite gate held while the prerequisite was missing runs once more (O-16).
        self.nmk_auto_continue(
            index,
            suite_holds,
            &format!("prerequisites {} done", waited.join(",")),
        );
    }

    /// Return the topology used for dispatch, e.g. a collapsed branch still has children.
    pub fn nmk_requirements(&self, index: usize) -> &[NmkRequirement] {
        self.nmk_view(&self.slots[index].data.path)
            .map(|view| view.requirements.as_slice())
            .unwrap_or_default()
    }

    /// Refresh graph geometry on topology change, e.g. a worker was created.
    pub(super) fn mark_nmk_topology_dirty(&mut self, index: usize) {
        if let Some(view) = self.slots[index].nmk.as_mut() {
            view.canvas.invalidate();
        }
        self.mark_workspace_store_dirty();
    }

    /// Restore a workspace's NMK on open: a stored N:M:K view is revalidated (git check) before
    /// it shows; a ledger with work in flight engages the engine in either view; anything else
    /// starts nothing. Example: Agents view + an open change -> engine check, then K resumes.
    pub fn restore_nmk_mode(&mut self, index: usize) {
        let state = &mut self.slots[index].data.nmk;
        if std::mem::take(&mut state.mode) == WorkspaceMode::Nmk {
            self.nmk_engage(index, EngineWaiter::OpenView);
        } else if crate::nmk_scheduler::ledger_in_flight(state) {
            self.nmk_engage(index, EngineWaiter::Restore);
        }
    }

    /// Select the workspace's view. Opening N:M:K engages the engine first; leaving it only
    /// changes the view (the runtime keeps running). Example: N:M:K -> Agents keeps k2 working.
    pub(super) fn set_nmk_mode(&mut self, path: &Path, mode: WorkspaceMode) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        match mode {
            WorkspaceMode::Nmk => {
                if self.slots[index].data.nmk.mode != WorkspaceMode::Nmk {
                    self.nmk_engage(index, EngineWaiter::OpenView);
                }
            }
            WorkspaceMode::Agents => {
                let slot = &mut self.slots[index];
                slot.nmk.get_or_insert_default().entry.leave_view();
                slot.data.nmk.mode = WorkspaceMode::Agents;
                self.refresh_nmk_mode(index);
            }
        }
    }

    /// Refresh the current presentation, e.g. successful entry → show the workflow graph.
    fn refresh_nmk_mode(&mut self, index: usize) {
        if self.slots[index].data.nmk.mode == WorkspaceMode::Nmk {
            (self.present)(Presentation::Refresh(self.slots[index].data.path.clone()));
        }
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Resolve graph clicks in the drain, e.g. expanding a branch never creates a process.
    pub fn nmk_canvas_action(&mut self, path: &Path, action: NmkCanvasAction) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path && w.nmk.mode == WorkspaceMode::Nmk)
        else {
            return;
        };
        let result = match action {
            NmkCanvasAction::Models => {
                self.open_nmk_workspace_models(path);
                Ok(())
            }
            NmkCanvasAction::ActivateManager(id) => {
                if self.slots[index].data.nmk.managers.contains_key(&id) {
                    let view = self.slots[index].nmk.get_or_insert_default();
                    view.active_manager = Some(id);
                    view.preview_step = None;
                }
                Ok(())
            }
            NmkCanvasAction::ResumeEnvironment(id) => self.resume_nmk_environment(index, &id),
            NmkCanvasAction::PauseWorkspace => self.pause_nmk_by_user(index),
            NmkCanvasAction::Continue(change, id) => {
                self.nmk_continue_clicked(path, &change, id);
                Ok(())
            }
            NmkCanvasAction::PreviewStep(step) => {
                let view = self.slots[index].nmk.get_or_insert_default();
                if let Some(id) = step.as_ref() {
                    if !view.requirements.iter().any(|row| row.id == *id) {
                        return;
                    }
                    view.workflow_node = Some(id.clone());
                    if let Some(selected) = view.selected.take()
                        && let Some(host) =
                            view.live.get(&selected).and_then(|node| node.host.as_ref())
                    {
                        host.set_event_repaint_enabled(false);
                    }
                }
                view.preview_step = step;
                Ok(())
            }
            NmkCanvasAction::Select(id) => {
                let slot = &mut self.slots[index];
                let view = slot.nmk.get_or_insert_default();
                if slot.data.nmk.managers.contains_key(&id) {
                    view.active_manager = Some(id.clone());
                }
                view.preview_step = None;
                if NmkRole::of(&id) == Some(NmkRole::N) {
                    view.workflow_node = Some(id.clone());
                }
                view.selected = Some(id.clone());
                self.start_nmk_node(index, &id)
            }
            NmkCanvasAction::SubmitStep(id) => self
                .nmk_request_step(index, &id, false, crate::nmk_model::GRANT_BY_USER)
                .map(|queued| (self.present)(Presentation::Steps(StepsOutcome::Requested(queued)))),
            NmkCanvasAction::StartSteps(id) => self
                .nmk_start_task_steps(index, &id, crate::nmk_model::GRANT_BY_USER, false)
                .map(|result| (self.present)(Presentation::Steps(StepsOutcome::Started(result)))),
            NmkCanvasAction::StopDoneSteps(id) => self
                .nmk_stop_done_steps(index, &id)
                .map(|result| (self.present)(Presentation::Steps(StepsOutcome::Stopped(result)))),
            NmkCanvasAction::Toggle(id) => {
                let view = self.slots[index].nmk.get_or_insert_default();
                view.canvas.invalidate();
                if !view.expanded.remove(&id) {
                    view.expanded.insert(id);
                }
                Ok(())
            }
        };
        if let Err(error) = result {
            self.push_toast(error, ToastLevel::Error);
        }
        self.mark_render_dirty();
    }

    /// Open the shared settings, e.g. from an individual Codex node's provider menu.
    pub(super) fn open_nmk_workspace_models(&mut self, path: &Path) {
        (self.present)(Presentation::Models(path.to_owned()));
    }

    /// Authenticate a process against its owning workspace, e.g. an old capability fails after restart.
    pub(super) fn nmk_validate_caller(
        &self,
        path: &Path,
        agent: &str,
        token: &str,
    ) -> Result<usize, String> {
        let index = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
            .ok_or("Unknown workspace")?;
        let live = self
            .nmk_view(path)
            .and_then(|view| view.live.get(agent))
            .ok_or("Unknown live agent")?;
        if live.token != token || live.host.as_ref().is_some_and(|host| host.has_exited()) {
            return Err("Invalid agent capability".into());
        }
        Ok(index)
    }

    /// Start or reuse a real provider, e.g. a second click on N reuses its live session.
    /// A new M or K generation gets one recovery summary instead of its old backlog. Every
    /// start of an N through here is the user's (opening it, a settings restart), never capped:
    /// the N is opened, which is not consent (it drafts until the user types into it), e.g.
    /// n-e not running -> started and opened; n-a prepared by gsdv -> the same process, opened.
    pub fn start_nmk_node(&mut self, index: usize, id: &str) -> Result<(), String> {
        self.launch_nmk_node(index, id, true)?;
        self.nmk_open(index, id);
        Ok(())
    }

    /// Launch on the selected backend, e.g. a fresh restart clears that backend’s own session
    /// slot. Opening an N is one of the moments its lane's remote is fetched (O-64).
    pub(super) fn launch_nmk_node(
        &mut self,
        index: usize,
        id: &str,
        resume: bool,
    ) -> Result<(), String> {
        self.launch_nmk_process(index, id, resume)?;
        if NmkRole::of(id) == Some(NmkRole::N) {
            self.nmk_fetch_node(index, id);
        }
        Ok(())
    }

    /// The launch itself, e.g. k3 resumes its session in its worktree.
    fn launch_nmk_process(&mut self, index: usize, id: &str, resume: bool) -> Result<(), String> {
        // M and K work on branches, which need the git check to pass first; they start
        // afterwards.
        if matches!(NmkRole::of(id), Some(NmkRole::M | NmkRole::K)) && !self.nmk_git_ready(index) {
            return Err("Waiting for the NMK git check".into());
        }
        let ws = &self.slots[index].data;
        // A K works only in its own tree on its change's branch, never in the shared checkout.
        if NmkRole::of(id) == Some(NmkRole::K) && !ws.nmk.worktrees.contains_key(id) {
            return Err("This worker gets its worktree with its next assignment".into());
        }
        let is_manager = ws.nmk.managers.contains_key(id);
        // N is the user's conversation and runs during a pause (it is told about it).
        if ws.nmk.environment_pause.is_some() && !is_manager && NmkRole::of(id) != Some(NmkRole::N)
        {
            return Err(environment::PAUSED.into());
        }
        if ws.nmk.workers.get(id).is_some_and(|worker| worker.parked) {
            return Err("Dispatch a new assignment to start this worker".into());
        }
        if let Some(reason) = ws.nmk.unhealthy.get(id) {
            return Err(format!(
                "Stopped by the repeat breaker: {reason}. Use Restart to clear it."
            ));
        }
        let path = ws.path.clone();
        let kind = ws
            .nmk
            .provider(id, self.nmk_defaults.agent.unwrap_or(ws.agent_kind));
        let workspace_provider = self.nmk_workspace_provider(ws, kind);
        let inherited = self
            .nmk_defaults
            .inherited_provider(kind, workspace_provider.as_deref());
        let slot = &mut self.slots[index];
        let (ws, view) = (&slot.data, slot.nmk.get_or_insert_default());
        if ws.nmk.agent_config(id).stopped {
            return Err("Agent is stopped".into());
        }
        if view.awaiting_tree(id) {
            // Starting now would run the K in the shared checkout.
            return Err("Waiting for its private worktree".into());
        }
        if view
            .live
            .get(id)
            .is_some_and(|live| live.host.as_ref().is_none_or(|host| !host.has_exited()))
        {
            return Ok(());
        }
        view.live.remove(id);
        // The repository directory of a document N, e.g. /w/svc/a for a step of svc/a.
        let n_repo = view.requirements.iter().find(|n| n.id == id).map(|n| {
            if n.repo.as_os_str().is_empty() {
                ws.path.clone()
            } else {
                ws.path.join(&n.repo)
            }
        });
        let (role, scope) = if let Some(n) = view.requirements.iter().find(|n| n.id == id) {
            (NmkRole::N, n.path.as_str())
        } else if let Some(label) = ws.nmk.managers.get(id) {
            (NmkRole::M, label.as_str())
        } else if let Some(worker) = ws.nmk.workers.get(id) {
            (NmkRole::K, worker.label.as_str())
        } else {
            return Err("Unknown NMK node".into());
        };
        let scope = scope.to_owned();
        let ctx = self
            .terminal_wake
            .clone()
            .ok_or("Terminal context is not attached")?;
        let global_provider_changed = kind == AgentKind::Codex
            && self.slots[index].data.nmk.prepare_global_codex_provider(
                id,
                &self.nmk_defaults.provider,
                workspace_provider.as_deref().unwrap_or_default(),
            );
        let state = &mut self.slots[index].data.nmk;
        let pinned = state
            .agent_config(id)
            .model_provider
            .clone()
            .filter(|_| kind == AgentKind::Codex);
        // Older stores may need a rollout lookup before we can file the existing thread.
        let unknown_owner =
            state.session(id, kind).is_some() && state.session_provider(id, kind).is_none();
        let session_switched = pinned
            .as_deref()
            .is_some_and(|target| !unknown_owner && state.select_codex_session(id, target));
        if !resume {
            state.clear_session(id, kind);
        }
        let ws = &self.slots[index].data;
        let generation = rand::random::<u128>();
        let token = format!("{:032x}", rand::random::<u128>());
        let mut env: std::collections::HashMap<_, _> =
            self.network_settings.env_vars().into_iter().collect();
        env.insert("GSDV_NMK_ROLE".into(), role.as_str().into());
        env.insert("GSDV_NMK_TOKEN".into(), token.clone());
        // Inherited by every descendant, even detached ones, so stop/pause can find them.
        env.insert(
            crate::nmk_procs::MARKER_ENV.into(),
            crate::nmk_procs::marker(&path, id, generation),
        );
        let nmk_dir = crate::nmk_worktree::workspace_dir(&path);
        // Each K gets its own TMPDIR inside the NMK folder: counted by the disk guard and
        // deleted with the K's worktree, instead of piling up in the shared /tmp.
        let tmp_dir = nmk_dir
            .as_deref()
            .filter(|_| role == NmkRole::K)
            .map(|dir| crate::nmk_worktree::tmp_dir(dir, id));
        if let Some(tmp) = &tmp_dir {
            env.insert("TMPDIR".into(), tmp.display().to_string());
        }
        // Progressive disclosure: the shared protocol plus only this role's rules. The
        // workspace N gets its own section of n.md and the repository list instead.
        let (role_rules, context) = if id == crate::nmk_model::WORKSPACE_N {
            let view = self.nmk_view(&path);
            (
                workspace_n::rules(),
                workspace_n::context(
                    view.map(|view| view.requirements.as_slice())
                        .unwrap_or_default(),
                    view.map(|view| view.facts.repos.as_ref()),
                    view.map(|view| view.facts.spec_branches.as_ref())
                        .unwrap_or(&BTreeMap::new()),
                ),
            )
        } else {
            (role.rules(), String::new())
        };
        // An N writes documents: it gets the running gsdv's gsdv-wf too, so an older copy
        // installed in the provider's global skills (or none, with an isolated store) does
        // not decide the document format. M and K follow the documents N wrote.
        let document_rules = if role == NmkRole::N {
            format!(
                "\n\nThe running gsdv also supplied the current gsdv-wf skill (how project, task and step documents are written) below. It supersedes any installed gsdv-wf copy.\n{}",
                skill_body(include_str!(
                    "../../../../../assets/skills/gsdv-wf/SKILL.md"
                ))
            )
        } else {
            String::new()
        };
        let shared_rules = include_str!("../../../../../assets/skills/gsdv-wf-view/SKILL.md");
        let role_prompt = format!(
            "Your gsdv NMK role is {}. Node ID: {id}. Scope: {scope}.\nThe running gsdv supplied the current gsdv-wf-view instructions below. Follow them directly. Run gsdv commands through \"${{GSDV_BIN:-gsdv}}\" nmk ... so they address this workspace.\n{shared_rules}\n\n{context}{role_rules}{document_rules}",
            role.as_str(),
        );
        // The rules part only (not the node's ID, scope or repository list): a change of it
        // means the gsdv release changed how this role works (O-31).
        let rules_hash = xxhash_rust::xxh3::xxh3_64(
            format!("{shared_rules}\n{role_rules}\n{document_rules}").as_bytes(),
        );
        // An N opened by the user gets what it missed while offline (reviews, questions) as
        // the same events it would have received online, so each arrives once: entries
        // already delivered or still queued are left out. They form its first digest.
        let mut backlog: Vec<crate::nmk_mailbox::MailEntry> = if role == NmkRole::N {
            crate::nmk_digest::requirement_backlog(&ws.nmk, id)
                .into_iter()
                .filter(|entry| !ws.nmk.was_delivered(id, entry.hash))
                .collect()
        } else {
            Vec::new()
        };
        // An N opened during a pause hears about it first, once per pause.
        let pause_note = ws
            .nmk
            .environment_pause
            .as_ref()
            .filter(|pause| role == NmkRole::N && !pause.informed.iter().any(|known| known == id))
            .map(|pause| crate::nmk_mailbox::MailEntry {
                dedupe: false,
                ..crate::nmk_mailbox::MailEntry::new(None, pause.requirement_text())
            });
        let informed = pause_note.is_some();
        backlog.splice(0..0, pause_note);
        let mut metadata = TerminalWorkspaceMetadata::from_workspace(ws);
        let config = ws.nmk.agent_config(id);
        metadata.name = scope;
        metadata.agent_id = id.to_owned();
        metadata.agent_kind = kind;
        metadata.session_id = ws.nmk.session(id, kind).map(str::to_owned);
        let model = ws.nmk.agent_model(id, kind, &self.nmk_defaults).to_owned();
        metadata.agent_model = Some(model.clone());
        // Codex: node > role > shared NMK > workspace/launch provider. Claude has no NMK
        // override; it uses the workspace's Claude provider profile like the main Agent.
        let configured = match kind {
            AgentKind::Codex => ws.nmk.agent_codex_model_provider(id, inherited),
            AgentKind::Claude => config
                .claude_provider
                .as_deref()
                .or(inherited)
                .map(str::to_owned),
        }
        .unwrap_or_default();
        // A saved session continues on the provider it was created on; a new one follows the
        // inheritance chain. "" stands for the CLI's default provider.
        let recorded = metadata
            .session_id
            .as_ref()
            .filter(|_| kind == AgentKind::Codex)
            .and_then(|_| ws.nmk.session_provider(id, kind))
            .map(str::to_owned);
        let provider = recorded.clone().unwrap_or_else(|| configured.clone());
        let provider_warning =
            recorded
                .filter(|recorded| *recorded != configured)
                .map(|recorded| {
                    crate::nmk_journal::record(
                        &path,
                        NmkEvent::SessionProvider,
                        serde_json::json!({"agent": id, "session": metadata.session_id,
                        "session_provider": recorded, "configured": configured}),
                    );
                    session_provider_notice(id, &recorded, &configured)
                });
        // A session saved before providers were recorded: the launch reads it from the
        // Codex rollout and reports it back (NmkSessionProvider) before the PTY opens.
        let probe_provider = kind == AgentKind::Codex
            && metadata.session_id.is_some()
            && ws.nmk.session_provider(id, kind).is_none();
        metadata.agent_model_provider = (!provider.is_empty()).then(|| provider.clone());
        // A Codex node continuing its work (not a user-chosen fresh session) without a thread
        // on this provider is told where its threads on other providers are (O-40).
        if kind == AgentKind::Codex && resume && metadata.session_id.is_none() {
            // A K only continues an old record of its current assignment (O-49); without one
            // its recovery summary is all it needs.
            let change = (role == NmkRole::K).then(|| ws.nmk.active_assignment(id));
            if change != Some(None) {
                metadata.continue_sessions = ws.nmk.other_provider_threads(id, &provider);
                metadata.continue_change = change.flatten().map(str::to_owned);
            }
        }
        let effort = ws.nmk.models.effort(id, kind, &self.nmk_defaults);
        metadata.agent_effort = Some(effort.as_str().to_owned());
        metadata.agent_fast_mode = (kind == AgentKind::Codex).then_some(true);
        metadata.agent_work_dir = None;
        metadata.helix_work_dir = config.helix_work_dir.clone();
        if let Some(tree) = ws.nmk.worktrees.get(id) {
            metadata.agent_work_dir = Some(tree.cwd.clone());
        } else if role == NmkRole::N
            && id != crate::nmk_model::WORKSPACE_N
            && let Some(repo) = n_repo.as_ref()
        {
            // A repository / project / task / step N works in its own repository, so its git
            // commands never reach an enclosing repository; the workspace N keeps the root.
            metadata.agent_work_dir = Some(repo.clone());
        }
        let resumed = metadata.session_id.is_some();
        let recovery = match role {
            NmkRole::M => Some(crate::nmk_digest::manager_recovery(&ws.nmk, id)),
            // The active plan's spec snapshot comes with it (O-54).
            NmkRole::K => crate::nmk_digest::worker_recovery(&ws.nmk, id).map(|text| {
                let spec = ws
                    .nmk
                    .active_assignment(id)
                    .map_or_else(String::new, |change| {
                        let plan = ws.nmk.changes[change].plan_round();
                        self.nmk_plan_spec_line(index, change, plan)
                    });
                format!("{text}{}", spec.trim_start())
            }),
            NmkRole::N => None,
        };
        let role_rules_now = role_prompt.clone();
        let tx = self.app_event_tx.clone();
        let error_path = path.clone();
        let node = id.to_owned();
        let cwd = metadata
            .agent_work_dir
            .clone()
            .unwrap_or_else(|| path.clone());
        let cwd_shown = cwd.display().to_string();
        let delivery = NativeDelivery::spawn(
            self.background_runtime.handle(),
            cwd.clone(),
            env.clone(),
            self.workspace_store_paused.subscribe(),
            move |error| {
                (tx)(RuntimeEvent::TerminalError(
                    error_path.clone(),
                    node.clone(),
                    generation,
                    error,
                ));
            },
        );
        let slot = &mut self.slots[index];
        let (ws, view) = (&slot.data, slot.nmk.get_or_insert_default());
        view.statuses.insert(id.to_owned(), "Starting…".into());
        let id = id.to_owned();
        let sink_tx = self.app_event_tx.clone();
        let sink_path = path.clone();
        let sink_node = id.clone();
        let sink: TerminalRuntimeEventSink = Arc::new(move |event| {
            (sink_tx)(RuntimeEvent::TerminalEvent(
                sink_path.clone(),
                sink_node.clone(),
                generation,
                event,
            ));
        });
        let tx = self.app_event_tx.clone();
        let handle = self.background_runtime.handle().clone();

        let mode = self.theme_mode;
        let mut config = self.agent_launch.clone();
        // The two CLIs use the same flags for different actions, e.g. Codex
        // "-c key=value" would ask Claude to continue an unrelated session.
        if config.kind != kind {
            config.coder_args.clear();
        }
        let network = self.network_settings.clone();
        let launch_id = id.clone();
        let launch_path = path.clone();
        let probe_tx = self.app_event_tx.clone();
        let probe_configured = configured.clone();
        // Before the launch task runs, so no record this process writes is older.
        let launched = chrono::Utc::now();
        let launch = crate::task::spawn_on(&self.background_runtime, async move {
            if let Some(tmp) = &tmp_dir
                && let Err(error) = tokio::fs::create_dir_all(tmp).await
            {
                log::warn!(
                    "Could not create TMPDIR {} for {launch_id}: {error}",
                    tmp.display()
                );
            }
            if probe_provider && let Some(session) = metadata.session_id.as_deref() {
                let found = crate::session_stream::codex_session_provider(session).await;
                let (reply, selected) = tokio::sync::oneshot::channel();
                (probe_tx)(RuntimeEvent::SessionProvider(
                    launch_path.clone(),
                    launch_id.clone(),
                    generation,
                    found,
                    probe_configured,
                    reply,
                ));
                // A superseded generation drops the response and never opens a PTY.
                let Ok((provider, session)) = selected.await else {
                    return;
                };
                metadata.agent_model_provider = (!provider.is_empty()).then_some(provider);
                metadata.session_id = session;
            }
            // Journaled here, after the rollout probe, so a resumed session's first start
            // records the provider it really runs on ("" = the CLI default).
            crate::nmk_journal::record(
                &launch_path,
                NmkEvent::Start,
                serde_json::json!({"agent": launch_id, "provider": kind.to_string(),
                    "model_provider": metadata.agent_model_provider.clone().unwrap_or_default(),
                    "cwd": cwd_shown}),
            );
            if kind == AgentKind::Codex
                && let Some(session) = metadata.session_id.as_deref()
            {
                // A saved Codex thread can hold gsdv messages from before a restart. Drop them
                // (user input stays); the recovery summary from the ledger replaces them.
                let cleanup = tokio::time::timeout(
                    std::time::Duration::from_secs(10),
                    clear_codex_queue(&cwd, &env, session),
                )
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Codex queue cleanup timed out")));
                if let Err(error) = cleanup {
                    log::warn!("Could not clear the NMK backlog of {launch_id}: {error:#}");
                }
            }
            // Detached on purpose: the launch reports back through NmkTerminalSpawned.
            drop(crate::task::spawn_blocking_on(&handle.clone(), move || {
                let result = WorkspaceTerminalHost::spawn_with_agent_session(
                    ctx,
                    &metadata,
                    TerminalSurfaceKind::Agent,
                    &config,
                    &network,
                    mode,
                    handle,
                    sink,
                    metadata.session_id.as_deref(),
                    Some((&role_prompt, env)),
                )
                .map_err(|err| err.to_string());
                (tx)(RuntimeEvent::TerminalSpawned(
                    launch_path,
                    launch_id,
                    generation,
                    result,
                ));
            }));
        });
        view.live.insert(
            id.clone(),
            LiveNode {
                host: None,
                input: Vec::new(),
                delivery,
                token,
                generation,
                kind,
                model,
                effort,
                provider,
                busy: false,
                runs_seen: 0,
                registered: false,
                show_calls: 0,
                turns_without_input: 0,
                delivered_at: None,
                user_enter_at: None,
                queued_enter_at: None,
                queued_enter_wall: None,
                rollout_from: launched,
                stalled: false,
                protocol_called: false,
                turn_connected: false,
                startup_turn_ended: false,
                user_typed: false,
                undelivered: None,
                audit: None,
                opened: false,
                attended: false,
                digest_turn_ended: false,
                launch,
            },
        );
        // A new process counts as idle until its first turn (some providers never report one);
        // only the node lifecycle writes this clock: launch, stop and turn edges (G5=a).
        view.idle_since.insert(id.clone(), Instant::now());
        let mailbox = view.mailboxes.entry(id.clone()).or_default();
        // A fresh process never saw the in-flight batch of the previous one, and the turn-end
        // verdict and provider backoff of the old process no longer apply (its recovery
        // summary or backlog replaces the unconfirmed batch).
        mailbox.in_flight = false;
        mailbox.checking = false;
        mailbox.unconfirmed.clear();
        mailbox.provider_failures = 0;
        mailbox.retry_at = None;
        let mut told_resume = false;
        let mut handed = false;
        if let Some(summary) = recovery
            && (role == NmkRole::M || !mailbox.has_pending())
        {
            told_resume = summary.contains(crate::nmk_model::RESUME_MARK);
            // A K's summary hands over its active assignment; the queue starts from there.
            handed = role == NmkRole::K;
            mailbox.requeue(vec![crate::nmk_mailbox::MailEntry::recovery(summary)]);
            if role == NmkRole::M {
                // The summary already lists every open change; the digest carrying it has no
                // ledger delta and the next delta starts from that digest (lanes a resumed K
                // settles in between are not repeated as the whole ledger).
                view.summary_pending.insert(id.clone());
            }
        } else if let Some(note) = ws
            .nmk
            .resume_note
            .as_ref()
            .filter(|note| note.pending.contains(&id))
        {
            // No summary this time (no open work, mail already waiting, or an N that was told
            // about the pause): the explanation still goes out once, ahead of that mail.
            told_resume = true;
            let text = if role == NmkRole::N {
                note.requirement_text()
            } else {
                note.text()
            };
            mailbox.requeue(vec![crate::nmk_mailbox::MailEntry::recovery(format!(
                "[NMK workspace resumed]\n{text}"
            ))]);
        }
        for entry in backlog {
            if !mailbox.contains(entry.hash) {
                let _ = mailbox.push(entry, false);
            }
        }
        // A resumed session that was started under other rules hears the current ones first
        // (O-31): its own context still holds the old instructions.
        let rules_changed = self.slots[index]
            .data
            .nmk
            .note_rules(&id, rules_hash, resumed);
        if rules_changed {
            let view = self.slots[index].nmk.get_or_insert_default();
            view.mailboxes
                .entry(id.clone())
                .or_default()
                .requeue(vec![crate::nmk_mailbox::MailEntry::recovery(format!(
                    "{RULES_UPDATED}\n这个会话是在更早的 gsdv 规则下开始的，之后 gsdv 的角色规则改过。下面是现在的规则；和你在对话里记得的做法冲突时，以这里为准：\n\n{role_rules_now}"
                ))]);
            crate::nmk_journal::record(
                &path,
                NmkEvent::RulesUpdated,
                serde_json::json!({"agent": id, "hash": format!("{rules_hash:016x}")}),
            );
        }
        self.mark_workspace_store_dirty();
        if told_resume {
            self.slots[index].data.nmk.forget_resume_note(&id);
            self.mark_workspace_store_dirty();
        }
        if informed && let Some(pause) = self.slots[index].data.nmk.environment_pause.as_mut() {
            pause.informed.push(id.clone());
            self.mark_workspace_store_dirty();
        }
        if handed {
            let state = &mut self.slots[index].data.nmk;
            let active = state.active_marker(&id);
            if let Some(k) = state.workers.get_mut(&id) {
                k.active = active;
            }
            self.mark_workspace_store_dirty();
        }
        if global_provider_changed || session_switched {
            self.mark_workspace_store_dirty();
        }
        if let Some(notice) = provider_warning {
            self.push_toast(notice, ToastLevel::Warning);
        }
        if role == NmkRole::M {
            // M's summary just named the workers gsdv resumes; make it so.
            self.nmk_resume_workers(index);
        }
        self.nmk_publish_tick_watch();
        Ok(())
    }

    /// Keep displays and input attached to the launched generation, e.g. a live Claude N after a default change.
    fn nmk_live_node(&self, ws: &WorkspaceViewData, id: &str) -> Option<&LiveNode> {
        self.nmk_view(&ws.path)?
            .live
            .get(id)
            .filter(|node| node.host.as_ref().is_none_or(|host| !host.has_exited()))
    }

    /// CLI for the current generation or its next launch, e.g. an offline K inherits the global agent.
    pub fn nmk_agent_kind(&self, ws: &WorkspaceViewData, id: &str) -> AgentKind {
        self.nmk_live_node(ws, id)
            .map(|node| node.kind)
            .unwrap_or_else(|| {
                ws.nmk
                    .provider(id, self.nmk_defaults.agent.unwrap_or(ws.agent_kind))
            })
    }

    /// Report the running generation’s model and effort, e.g. an idle K shows its next launch values.
    pub fn nmk_model_effort<'a>(
        &'a self,
        ws: &'a WorkspaceViewData,
        id: &str,
        kind: AgentKind,
    ) -> (&'a str, Effort) {
        if let Some(live) = self.nmk_live_node(ws, id) {
            (&live.model, live.effort)
        } else {
            (
                ws.nmk.agent_model(id, kind, &self.nmk_defaults),
                ws.nmk.models.effort(id, kind, &self.nmk_defaults),
            )
        }
    }

    /// Display the running Codex backend, e.g. an active thread stays on A after a global switch to B.
    pub fn nmk_node_codex_provider(&self, ws: &WorkspaceViewData, id: &str) -> Option<String> {
        if let Some(node) = self.nmk_live_node(ws, id) {
            return (node.kind == AgentKind::Codex && !node.provider.is_empty())
                .then(|| node.provider.clone());
        }
        ws.nmk.agent_codex_model_provider(
            id,
            self.nmk_inherited_provider(ws, AgentKind::Codex).as_deref(),
        )
    }

    /// Include the global Codex provider in the launch fallback, e.g. global A overrides workspace B.
    pub fn nmk_inherited_provider(
        &self,
        ws: &WorkspaceViewData,
        kind: AgentKind,
    ) -> Option<String> {
        self.nmk_defaults
            .inherited_provider(kind, self.nmk_workspace_provider(ws, kind).as_deref())
            .map(str::to_owned)
    }

    /// Provider a node inherits without its own override: the workspace's saved Agent
    /// provider when it belongs to the same CLI, else (Codex) the gsdv launch flag.
    /// Example: workspace Codex Agent on example-provider -> Some("example-provider") for every Codex N/M/K.
    pub fn nmk_workspace_provider(
        &self,
        workspace: &WorkspaceViewData,
        kind: AgentKind,
    ) -> Option<String> {
        let saved = (workspace.agent_kind == kind)
            .then(|| workspace.agent_model_provider.clone())
            .flatten()
            .filter(|provider| !provider.trim().is_empty());
        match kind {
            AgentKind::Codex => {
                saved.or_else(|| self.agent_launch.codex_launch_value("model_provider"))
            }
            AgentKind::Claude => saved,
        }
    }

    /// Close only the view that emitted the event, e.g. closing K1 cannot hide K2 after switching.
    pub fn nmk_close(&mut self, path: &Path, id: &str, kind: AgentKind) {
        if let Some(workspace) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .find(|w| w.path == path)
            && self.nmk_agent_kind(workspace, id) == kind
            && let Some(view) = self.nmk_view_mut(path)
            && view.selected.as_deref() == Some(id)
        {
            view.selected = None;
            if let Some(host) = view.live.get(id).and_then(|node| node.host.as_ref()) {
                host.set_event_repaint_enabled(false);
            }
        }
    }

    /// A key of what the NMK canvas of a workspace shows: the open node, the previewed step,
    /// the workflow node, the manager tab and the expanded branches; 0 without a canvas. A
    /// different key is a view switch, a moment for the file check (O-71).
    /// Example: opening n-…-e4f699 and closing it again (F7) give two different keys.
    pub fn nmk_view_key(&self, path: &Path) -> u64 {
        use std::hash::{Hash, Hasher};
        let Some(view) = self.nmk_view(path) else {
            return 0;
        };
        let mut hasher = std::hash::DefaultHasher::new();
        (
            &view.selected,
            &view.preview_step,
            &view.workflow_node,
            &view.active_manager,
            &view.expanded,
        )
            .hash(&mut hasher);
        hasher.finish()
    }
}
