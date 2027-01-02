//! The agent processes of a workspace's NMK: each NS's main dialogue, N and M from the ledger,
//! started when the user opens one, resumed from their saved session; and the NMK engine's
//! entry (git check, view mode, workflow projection).
use super::identity::IdentityGate;
use super::*;
use crate::data::WorkspaceActivity;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::{AgentRole, main_agent_id};
use crate::nmk_model::{NmkRequirement, WorkspaceMode};
use crate::workspace::nmk_entry::{EngineStage, EngineWaiter};
use crate::workspace_env::Gate;
mod caller;
mod center;
mod choice;
mod connect;
mod dialogue;
mod input;
mod lifecycle;
mod nudge;
mod role_file;
mod role_prompt;
mod spin;
mod terminal;
pub(super) use caller::Waiting;
pub(super) use choice::Outdated;
pub use choice::RoleChoice;
pub use input::NmkInput;
pub use lifecycle::StopM;
use nudge::Nudges;

/// Runtime NMK state of one workspace. Example: closing a terminal keeps its process alive.
#[derive(Default)]
pub struct WorkspaceNodes {
    /// The NMK engine's stage and the callers waiting for its git check (runtime-owned; views
    /// only read it).
    entry: crate::workspace::nmk_entry::NmkEntry,
    /// Latest workflow projection prepared outside the render loop.
    pub requirements: Vec<NmkRequirement>,
    /// Repositories, reference graph and branches of the latest workflow load,
    /// installed with `requirements`.
    pub facts: SpecFacts,
    /// What the center shows: an agent's terminal, a spec node's document or the revision of a
    /// document change, e.g. Agent("c-main"). Written only by `center.rs`.
    pub center: crate::nmk_view::Center,
    /// The agent a document, revision or the overview took the center from: closing it leads back
    /// there, e.g. Some("n1"). Written only by `center.rs`.
    behind: Option<String>,
    /// The N whose process gsdv ended last because the user had left it, e.g. {"n1"}: coming back
    /// to one resumes it. Written only by `lifecycle::nmk_stop_process`.
    parked: std::collections::BTreeSet<String>,
    /// The document change opened last with its revision; it shows only while `center` is its
    /// `Revision`, e.g. row 17 still being read. Written only by `revision.rs`.
    pub(super) revision: Option<std::sync::Arc<crate::nmk_doc_diff::Revision>>,
    /// The document save that ended last, until the front end's editor takes it. Written only by
    /// `doc_save.rs`.
    pub(super) doc_saved: Option<super::doc_save::DocSaved>,
    /// The last view model built and the inputs it came from (`view.rs`), so frames that
    /// change nothing reuse it.
    pub(super) view_cache: Option<(u64, std::sync::Arc<crate::nmk_view::NmkView>)>,
    /// When each change was in which phase, for the overview. Written only by `phase.rs`.
    pub(super) phases: super::phase::Phases,
    /// The overview last built and the inputs it came from (`overview.rs`).
    pub(super) overview_cache: Option<(u64, std::sync::Arc<crate::nmk_overview::Overview>)>,
    /// At most one running process per agent, by agent ID.
    pub(super) live: BTreeMap<String, LiveNode>,
    /// The end of each agent's stopped process and its descendants, by agent ID, until its next
    /// launch waits for it, e.g. m1 in its 3 s grace. Written by `lifecycle::nmk_stop_process`.
    ending: BTreeMap<String, tokio::task::JoinHandle<()>>,
    /// Launch failures and exit statuses, shown until the next launch, e.g. n1 -> "exit 1".
    pub statuses: BTreeMap<String, String>,
    /// Jobs of the test-machine lease gate on the workspace root's files.
    pub(super) env: super::workspace_env::EnvState,
    /// Whether the workspace's test-machine lease choice is made: until it passes only NS
    /// Main's main dialogue runs. Written only by the lease gate jobs (`workspace_env`).
    pub(super) lease_gate: Gate,
    /// Replies of spec writes waiting for the load that has their commit (`spec_reply`).
    pub(super) spec_replies: Vec<super::spec_reply::SpecReplyWait>,
    /// Runtime state of the verification and landing line (runs and lane jobs in flight).
    pub(super) line: super::line::LineState,
    /// The ledger revision the M processes were last brought in line with (start, stop),
    /// e.g. Some(12); None until the workspace is ready to run them. Written only by
    /// `lifecycle::nmk_reconcile`.
    pub(super) reconciled: Option<u64>,
    /// The ledger revision whose changes have their state times, e.g. Some(12). Written only by
    /// `stamp.rs`.
    pub(super) stamped: Option<u64>,
    /// The ledger revision last brought in line with the loaded documents, e.g. Some(12); None
    /// after a load. Written only by `doc_route.rs` (`nmk_follow_docs`) and the load.
    pub(super) followed: Option<u64>,
    /// Git identity of the repositories the M commit in; written only by `identity.rs`.
    pub(super) identity: super::identity::IdentityState,
    /// Starts waiting for the lease or identity check, e.g. the click on NS shop; written only by
    /// `start_wait.rs`.
    pub(super) held: super::start_wait::HeldStarts,
    /// gsdv's own clicks on 待确认 items left lying; written only by `click_due.rs`.
    pub(super) clicks: super::click_due::AutoClicks,
    /// The target branches of open changes against their remotes; written only by `remote.rs`.
    pub(super) remotes: super::remote::RemoteWatch,
    /// The looks at the spec branches' local heads; written only by `probe.rs`.
    pub(super) specs: super::probe::SpecWatch,
    /// Documents loads installed so far: what is made from the documents is made again after one.
    /// Written only by `install_nmk_requirements`.
    pub(super) loads: u64,
    /// The load and ledger revision the role files were compared with last. Written only by
    /// `nodes/role_file.rs`.
    pub(super) roles_at: Option<(u64, u64)>,
    /// The looks at the test machines while the tab 「机器」 shows. Written only by `machines.rs`.
    pub(super) machines: super::machines::MachineWatch,
    /// The looks at the `docs/` folders. Written only by `probe.rs`.
    pub(super) docs: super::probe::DocsWatch,
    /// When expired evidence was last swept, e.g. Some(20 min ago); written only by
    /// `evidence.rs`.
    pub(super) evidence_swept: Option<std::time::Instant>,
    /// Recent read commands per caller and K name, for the per-minute read limit.
    pub(super) reads: super::read_limit::ReadLimit,
    /// What the user typed to each N and main dialogue since its last spec commit (the
    /// feed's 原话), by agent ID; written only by `said` (`nmk_note_said`, `nmk_take_said`),
    /// e.g. "n1" -> 38 characters and the line being typed.
    pub(super) said: BTreeMap<String, super::said::Said>,
}

/// A running agent process, e.g. m1's current Codex generation.
pub struct LiveNode {
    /// Interactive terminal attached once the background launch finishes.
    host: Option<WorkspaceTerminalHost>,
    /// What is typed into it and where that stands, e.g. a quick reply held while it resumes.
    dialogue: dialogue::Dialogue,
    /// Discards delayed events from previous processes of the same agent.
    pub(super) generation: u128,
    /// CLI of this process.
    pub(super) kind: AgentKind,
    /// Model provider this process was launched on ("" = the CLI default), recorded with the
    /// session it registers, e.g. "acme".
    pub(super) provider: String,
    /// Model it was launched with, e.g. "gpt-6.2-astra".
    model: String,
    /// Reasoning effort it was launched with, e.g. XHigh.
    effort: crate::nmk_model::Effort,
    /// The CLI session of this process, from its SessionStart hook or (Codex) the first
    /// command's `CODEX_THREAD_ID`, e.g. Some("0199…"); None until either arrives.
    pub(super) session: Option<String>,
    /// What it does, by its own reports (`TerminalRuntimeEventKind::Activity`), e.g. Busy.
    pub(super) activity: WorkspaceActivity,
    /// Its role, e.g. M (only an M gets nudges and the spin check).
    pub(super) role: AgentRole,
    /// The environment it was launched with, which `codex queue` runs in too, e.g.
    /// {GSDV_NMK_PROC: "…", TMPDIR: "…"}.
    env: std::collections::HashMap<String, String>,
    /// Claude's inbox socket from its SessionStart hook, e.g. Some(/tmp/claude-…/inbox.sock);
    /// None for Codex or before the hook.
    pub(in crate::workspace::nmk) inbox: Option<PathBuf>,
    /// Where gsdv's nudges to this process stand (M only).
    nudges: Nudges,
    /// Turn bookkeeping of the spin breaker (M only).
    turns: crate::nmk_turn_loop::TurnLoop,
    /// The spin breaker marked it 疑似空转: turns in a row without new input or a new command.
    /// The process keeps running; a turn with progress clears it.
    pub(super) spinning: bool,
    /// When it was launched, e.g. 40 s ago.
    launched: std::time::Instant,
    /// 没连上: its session did not register in time (`connect.rs`); cleared by the registration.
    pub(super) unconnected: bool,
    /// The 待确认 items on their way into its dialogue or in the prompt it was launched with, e.g.
    /// ["d1"]; once there they are the agent's `told`. Written at launch, then only by `pending.rs`.
    pub(super) telling: std::collections::BTreeSet<String>,
    /// What its role file says ([`role_prompt::text`]). Written at launch, then only by
    /// `role_file.rs`.
    pub(super) role_text: String,
    /// Its last turn edge or user input (or its launch), e.g. 3 min ago: an unshown N or main
    /// dialogue idle this long is stopped.
    active_at: std::time::Instant,
    /// The background launch; dropped (aborted) with the process.
    launch: tokio::task::JoinHandle<()>,
}

impl LiveNode {
    /// How long ago a turn of it began or ended, the user typed into it or it was launched, e.g. 3 min.
    pub(super) fn unused_for(&self) -> std::time::Duration {
        self.active_at.elapsed()
    }
}

impl Drop for LiveNode {
    /// Stop the pending launch, e.g. a workspace closed while the PTY opens.
    fn drop(&mut self) {
        self.launch.abort();
    }
}

/// The first user turn of a launch: one line naming the files of `parts` (name, text), which are
/// written first; a part that cannot be written stands there itself: unreadable beats not said.
/// Example: (dir, ("n3-start", "用户刚点开…"), ("n3-d1", "待确认里有 1 项…")) -> "Read this first:
/// /…/say/n3-start.md and then /…/say/n3-d1.md"; no part -> None.
async fn first_prompt_of(
    dir: Option<&Path>,
    start: Option<(String, String)>,
    items: Option<(String, String)>,
) -> Option<String> {
    let (mut files, mut whole) = (Vec::new(), Vec::new());
    for (name, text) in start.into_iter().chain(items) {
        let written = match dir {
            Some(dir) => crate::nmk_say::write(dir, &name, &text).await,
            None => Err(std::io::Error::other("no NMK folder")),
        };
        match written {
            Ok(file) => files.push(file),
            Err(error) => {
                log::warn!("Could not write the first prompt {name}: {error}");
                whole.push(text);
            }
        }
    }
    if !files.is_empty() {
        whole.push(crate::nmk_say::line(&files));
    }
    (!whole.is_empty()).then(|| whole.join("\n\n"))
}

impl WorkspaceNodes {
    /// The NMK engine's stage, e.g. `Ready` once git passed; views read it.
    pub fn engine(&self) -> EngineStage {
        self.entry.stage()
    }

    /// Whether any agent of the workspace is at work, e.g. m1 working -> true; m1 waiting for
    /// the user -> false.
    pub fn any_busy(&self) -> bool {
        self.live
            .values()
            .any(|live| live.activity == WorkspaceActivity::Busy)
    }

    /// Whether the process of `id` runs (or its PTY is opening), e.g. after Open -> true.
    pub fn running(&self, id: &str) -> bool {
        self.live
            .get(id)
            .is_some_and(|node| node.host.as_ref().is_none_or(|host| !host.has_exited()))
    }
}

impl WorkspaceRuntime {
    /// Restore a workspace's NMK on open: a stored N:M:K view is revalidated (git check)
    /// before it shows; a ledger with open work starts the engine in either view, and the
    /// M come back once the lease gate passed; anything else starts nothing. Example: settings
    /// {mode: Nmk} -> engine check, then the view; Agents view and m1 {c34 open} -> engine check,
    /// then m1 resumes, the Agents view stays.
    pub fn restore_nmk_mode(&mut self, index: usize) {
        let settings = &mut self.slots[index].data.nmk_settings;
        if std::mem::take(&mut settings.mode) == WorkspaceMode::Nmk {
            self.nmk_engage(index, EngineWaiter::OpenView);
        } else if self.nmk_ledger(index).is_ok_and(|ledger| {
            // An open change of a stopped M needs the engine too: its verification and
            // landing are gsdv's work, not the M's.
            !ledger.ms_with_work().is_empty()
                || ledger.changes.values().any(|change| change.is_open())
                // A machine may have to go back.
                || !ledger.queue.is_empty()
        }) {
            self.nmk_engage(index, EngineWaiter::Resume);
        }
    }

    /// Ask for the workspace's NMK engine (git check on first need); a Ready engine answers
    /// the waiter at once. Example: first F8 -> check, then the view switches.
    fn nmk_engage(&mut self, index: usize, waiter: EngineWaiter) {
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

    /// The Web page of the workspace is open: its engine starts when it is off, the desktop keeps its
    /// view. A failed git check is not repeated by the page. Example: gsdv restarted on the Agents
    /// view, no open work -> engine check, then the page has its documents and agents.
    pub(crate) fn nmk_serve_page(&mut self, index: usize) {
        let idle = self.slots[index]
            .nmk
            .as_ref()
            .is_none_or(|view| view.entry.idle());
        if idle {
            self.nmk_engage(index, EngineWaiter::Resume);
        }
    }

    /// Apply the engine's git check: Ready loads the workflow and owes a ledger that never
    /// reached the disk a first write; then each waiter gets its answer. Example: old git ->
    /// the view stays on Agents and a modal shows.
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
                crate::nmk_journal::record(path, NmkEvent::Open, serde_json::json!({}));
                // The runtime reads specs from its checkouts from now on.
                (self.present)(Presentation::Refresh(path.to_owned()));
                // NMK runs on this workspace: its ledger is on disk from now on.
                self.slots[index].data.nmk_ledger.ensure_on_disk();
                self.mark_workspace_store_dirty();
            }
            Err(problem) => {
                log::warn!("NMK git check failed for {}: {problem:?}", path.display());
                (self.present)(Presentation::EntryError(path.to_owned(), problem.clone()));
            }
        }
        for waiter in waiters {
            self.nmk_answer_waiter(index, waiter, &result);
        }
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
                self.slots[index].data.nmk_settings.mode = WorkspaceMode::Nmk;
                self.refresh_nmk_mode(index);
                self.nmk_restore_center(index);
            }
            // The M follow from the ledger once the workflow is loaded (`nmk_reconcile`).
            (EngineWaiter::Resume, Ok(())) => {}
            (EngineWaiter::OpenView | EngineWaiter::Resume, Err(_)) => {}
        }
    }

    /// Select the workspace's view. Opening N:M:K engages the engine first; leaving it only
    /// changes the view (agents keep running). Example: N:M:K -> Agents keeps m1 working.
    pub(super) fn set_nmk_mode(&mut self, path: &Path, mode: WorkspaceMode) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        match mode {
            WorkspaceMode::Nmk => {
                if self.slots[index].data.nmk_settings.mode != WorkspaceMode::Nmk {
                    self.nmk_engage(index, EngineWaiter::OpenView);
                }
            }
            WorkspaceMode::Agents => {
                let slot = &mut self.slots[index];
                slot.nmk.get_or_insert_default().entry.leave_view();
                slot.data.nmk_settings.mode = WorkspaceMode::Agents;
                self.refresh_nmk_mode(index);
            }
        }
    }

    /// Refresh the current presentation, e.g. successful entry -> show the NMK view.
    fn refresh_nmk_mode(&mut self, index: usize) {
        if self.slots[index].data.nmk_settings.mode == WorkspaceMode::Nmk {
            (self.present)(Presentation::Refresh(self.slots[index].data.path.clone()));
        }
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Install an immutable workflow projection, e.g. after a file rename; the workspace row
    /// gets the directory name as its label, and the lease gate is checked against the load.
    pub fn install_nmk_requirements(
        &mut self,
        path: &Path,
        mut requirements: Vec<NmkRequirement>,
        facts: SpecFacts,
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
        let Some(view) = self.nmk_view_entry(path) else {
            return;
        };
        view.requirements = requirements;
        view.loads += 1;
        view.facts = facts;
        view.followed = None;
        self.workspace_env_sync(path);
        // Changed documents go to their M first, so a held reply carries where they went.
        self.nmk_route_docs(path);
        self.nmk_release_spec_replies(path);
        if let Some(index) = self.slot_index_by_path(path) {
            self.nmk_follow_docs(index);
            self.nmk_follow_roles(index);
            self.nmk_line_loaded(index);
        }
        self.mark_render_dirty();
    }

    /// Start agent `id` of the workspace at `index` (or keep its running process) and make its
    /// terminal the visible one. Example: (0, "c-main") -> launched and selected; before the
    /// lease gate passed, (0, "n1") or (0, "c-shop") -> Err with the reason.
    pub fn nmk_start(&mut self, index: usize, id: &str) -> Result<(), String> {
        self.launch_nmk_agent(index, id, Some(super::action::Origin::Desktop))?;
        self.nmk_show(index, crate::nmk_view::Center::Agent(id.to_owned()));
        Ok(())
    }

    /// Whether agent `id` of the workspace at `index` has a process, e.g. after Open -> true.
    pub fn nmk_agent_running(&self, index: usize, id: &str) -> bool {
        self.slots
            .get(index)
            .and_then(|slot| slot.nmk.as_ref())
            .is_some_and(|view| view.running(id))
    }

    /// Whether `id` is an agent of the workspace's ledger, e.g. (0, "m1") -> true; a plain
    /// agent's ID -> false.
    pub fn nmk_node_exists(&self, index: usize, id: &str) -> bool {
        self.slots
            .get(index)
            .and_then(|slot| slot.data.nmk_ledger.get().ok())
            .is_some_and(|ledger| ledger.agents.contains_key(id))
    }

    /// Why agent `id` cannot start now, e.g. (0, "n1") before the lease gate passed, or (0, "m1")
    /// while the workspace is paused -> Err with the reason; Ok gives its role.
    pub(super) fn nmk_may_launch(&self, index: usize, id: &str) -> Result<AgentRole, String> {
        let slot = &self.slots[index];
        if slot.nmk.as_ref().map(WorkspaceNodes::engine) != Some(EngineStage::Ready) {
            return Err("NMK is not running on this workspace (open the N:M:K view)".into());
        }
        let role = self
            .nmk_ledger(index)?
            .agents
            .get(id)
            .ok_or_else(|| format!("no agent {id} in this workspace's ledger"))?
            .role;
        if self.nmk_start_waits(index, id) {
            return Err("gsdv is still checking the workspace's test-machine lease and git identity: try again in a moment".into());
        }
        // Until the workspace's test-machine choice is made only the oldest NS's main dialogue runs.
        let oldest = self.nmk_ledger(index)?.oldest_ns();
        let passed = slot
            .nmk
            .as_ref()
            .is_some_and(|view| view.lease_gate.passed());
        if !passed && id != main_agent_id(oldest) {
            let ns = self.nmk_ledger(index)?.ns_label(oldest);
            return Err(format!(
                "how this workspace runs its tests or its test-machine lease is not settled yet: click its item in NS {ns}'s pending list and settle it with {ns}'s main dialogue first"
            ));
        }
        if self.terminal_wake.is_none() {
            return Err("Terminal context is not attached".into());
        }
        if role == AgentRole::M
            && let Some(pause) = &self.nmk_ledger(index)?.environment_pause
        {
            return Err(format!(
                "NMK is paused ({}: {}), so no M runs: confirm the resume first",
                pause.reported_by, pause.reason
            ));
        }
        // An M that could not commit is not started; its row says why and how to fix it.
        if role == AgentRole::M
            && let IdentityGate::Missing(reason) = self.nmk_identity_gate(index, id)
        {
            return Err(reason);
        }
        Ok(role)
    }

    /// Start agent `id` unless its process runs: its CLI, model and provider from the NMK
    /// settings (`choice.rs`), its recorded session resumed or, where they cannot, handed over to
    /// a new one, one line of who it is and its role file (`role_file.rs`). Every process of an earlier generation goes first, one
    /// still ending (`ending`) as well as one a crash of the agent or of gsdv left behind, so two
    /// never share a session. While a check has to answer first it is refused (`start_wait.rs`
    /// keeps what asked for it).
    ///
    /// `opened` names the front end when the user opened it: the 待确认 items of its own go into its
    /// first prompt, which a CLI takes once it is ready, while text typed into one still loading
    /// its session is not submitted.
    /// Example: m1 with a saved Codex thread -> `codex resume <thread>` in the workspace root; n9
    /// opened with d63 -> `claude --resume <session> … "Read this first: /…/say/n9-d63.md"`.
    pub(super) fn launch_nmk_agent(
        &mut self,
        index: usize,
        id: &str,
        opened: Option<super::action::Origin>,
    ) -> Result<(), String> {
        if self.nmk_agent_running(index, id) {
            return Ok(());
        }
        let role = self.nmk_may_launch(index, id)?;
        let choice = self
            .nmk_launch_choice(index, id, &self.nmk_model_settings(index))
            .ok_or_else(|| format!("no agent {id} in this workspace's ledger"))?;
        if choice.session.is_none() {
            self.nmk_ledger_mut(index)?.forget_told(id);
        }
        let handover = choice.handover();
        // An M comes back to its inbox first: a Resume mail names its K with work, and the
        // nudge is its first prompt (scenario 18). The others wait for the user, but in a session
        // that replaces their conversation they first read where it was, and a document's N in its
        // first session reads the document the user clicked.
        let first_prompt = match role {
            AgentRole::M => {
                self.nmk_m_comes_back(index, id, handover.as_deref())?;
                Some(crate::nmk_nudge::FIRST_TEXT)
            }
            AgentRole::Main | AgentRole::N if handover.is_some() => {
                Some(crate::nmk_nudge::HANDOVER_TEXT)
            }
            AgentRole::N if choice.session.is_none() => self
                .nmk_ledger(index)?
                .agents
                .get(id)
                .and_then(|agent| agent.node.as_ref())
                .map(|_| crate::nmk_nudge::NODE_TEXT),
            AgentRole::Main | AgentRole::N => None,
        };
        let brought = opened.and_then(|origin| Some((self.nmk_items_to_bring(index, id)?, origin)));
        let slot = &self.slots[index];
        let ledger = self.nmk_ledger(index)?;
        let agent = ledger
            .agents
            .get(id)
            .ok_or_else(|| format!("no agent {id} in this workspace's ledger"))?;
        let ws = &slot.data;
        let (label, ns_label) = (ledger.label_of(id), ledger.ns_label(&agent.ns));
        let session = choice.session;
        let RoleChoice {
            kind,
            model,
            effort,
            provider,
        } = choice.role;
        let who = role_prompt::who(id, role, label, ns_label);
        let role_text = self.nmk_role_text(index, id).unwrap_or_default();
        let path = ws.path.clone();
        let mut metadata = TerminalWorkspaceMetadata::from_workspace(ws);
        metadata.name = format!("{ns_label} · {label}");
        metadata.agent_id = id.to_owned();
        metadata.agent_kind = kind;
        metadata.session_id = session.clone();
        metadata.agent_model = Some(model.clone());
        metadata.agent_model_provider = (!provider.is_empty()).then(|| provider.clone());
        metadata.agent_effort = Some(effort.as_str().to_owned());
        metadata.agent_fast_mode = (kind == AgentKind::Codex).then_some(true);
        metadata.agent_work_dir = None;
        metadata.helix_work_dir = None;
        let generation = rand::random::<u128>();
        let mut env: std::collections::HashMap<_, _> =
            self.network_settings.env_vars().into_iter().collect();
        // Inherited by every descendant (an M's K too), even detached ones: only for ending
        // them with the agent, never to tell who calls (`nodes/caller.rs`).
        env.insert(
            crate::nmk_procs::MARKER_ENV.into(),
            crate::nmk_procs::marker(&path, id, generation),
        );
        // Each agent's temporary files live in the NMK folder (an M's K share its TMPDIR).
        let tmp_dir = crate::nmk_worktree::workspace_dir(&path)
            .map(|dir| crate::nmk_worktree::tmp_dir(&dir, id));
        if let Some(tmp) = &tmp_dir {
            env.insert("TMPDIR".into(), tmp.display().to_string());
        }
        let ctx = self
            .terminal_wake
            .clone()
            .ok_or("Terminal context is not attached")?;
        let sink_tx = self.app_event_tx.clone();
        let (sink_path, sink_node) = (path.clone(), id.to_owned());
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
        // The two CLIs use the same flags for different actions, e.g. Codex "-c key=value"
        // would ask Claude to continue an unrelated session.
        if config.kind != kind {
            config.coder_args.clear();
        }
        let network = self.network_settings.clone();
        let (launch_id, launch_path) = (id.to_owned(), path.clone());
        let journal = serde_json::json!({"agent": id, "provider": kind.to_string(),
            "model_provider": provider, "session": session, "handover": handover});
        let launch_env = env.clone();
        let (items, telling) = match brought {
            Some((items, origin)) => {
                items.record(&path, id, origin);
                let ids = items.ids.clone();
                (Some(items), ids)
            }
            None => (None, Vec::new()),
        };
        let leftovers = crate::nmk_procs::agent_prefix(&path, id);
        let say_dir = crate::nmk_worktree::workspace_dir(&path);
        let role_file = say_dir
            .as_ref()
            .map(|dir| role_file::RoleFile::new(dir, id, role_text.clone()));
        // What it is told when the file cannot be: unreadable beats not started.
        let whole = format!("{who}\n{role_text}");
        let ending = self.slots[index]
            .nmk
            .as_mut()
            .and_then(|view| view.ending.remove(id));
        let launch = crate::task::spawn_on(&self.background_runtime, async move {
            // No process of this agent runs here and the new one is not there yet: whatever
            // carries its marker is left over from an earlier generation.
            match ending {
                Some(ending) => drop(ending.await),
                None => drop(crate::nmk_procs::stop_marked(vec![leftovers], Vec::new()).await),
            }
            if let Some(tmp) = &tmp_dir
                && let Err(error) = tokio::fs::create_dir_all(tmp).await
            {
                log::warn!(
                    "Could not create TMPDIR {} for {launch_id}: {error}",
                    tmp.display()
                );
            }
            let prompt = match &role_file {
                Some(file) => match file.write().await {
                    Ok(()) => role_prompt::line(&who, &file.path),
                    Err(error) => {
                        log::warn!("role file {}: {error}", file.path.display());
                        whole
                    }
                },
                None => whole,
            };
            let start = first_prompt.map(|text| (format!("{launch_id}-start"), text.to_owned()));
            let items = items.map(|items| (items.file_name(&launch_id), items.text));
            let first_prompt = first_prompt_of(say_dir.as_deref(), start, items).await;
            crate::nmk_journal::record(&launch_path, NmkEvent::Start, journal);
            // Detached on purpose: the launch reports back through TerminalSpawned.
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
                    Some(NmkLaunch {
                        role_prompt: &prompt,
                        role,
                        env: launch_env,
                        first_prompt: first_prompt.as_deref(),
                    }),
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
        let mut turns = crate::nmk_turn_loop::TurnLoop::default();
        // The first prompt (an M's nudge, the items) is input that feeds its first turn.
        if first_prompt.is_some() || !telling.is_empty() {
            turns.input();
        }
        let view = self.slots[index].nmk.get_or_insert_default();
        view.statuses.insert(id.to_owned(), "Starting…".into());
        view.live.insert(
            id.to_owned(),
            LiveNode {
                host: None,
                dialogue: dialogue::Dialogue::new(telling.clone()),
                generation,
                kind,
                provider,
                model,
                effort,
                session: None,
                activity: WorkspaceActivity::Running,
                role,
                env,
                inbox: None,
                nudges: Nudges::new(first_prompt.is_some()),
                turns,
                spinning: false,
                launched: std::time::Instant::now(),
                unconnected: false,
                telling: telling.into_iter().collect(),
                role_text,
                active_at: std::time::Instant::now(),
                launch,
            },
        );
        Ok(())
    }

    /// CLI of an agent's running process, or the one its next launch uses, e.g. an M whose
    /// role is set to Claude -> Claude.
    pub fn nmk_agent_kind(&self, ws: &WorkspaceViewData, id: &str) -> AgentKind {
        if let Some(live) = self.nmk_view(&ws.path).and_then(|view| view.live.get(id)) {
            return live.kind;
        }
        let agent = ws
            .nmk_ledger
            .get()
            .ok()
            .and_then(|ledger| ledger.agents.get(id));
        match agent {
            Some(agent) => self.nmk_role_choice(ws, &agent.ns, agent.role.into()).kind,
            None => ws.agent_kind,
        }
    }

    /// The provider a launch takes from the workspace when no NMK setting names one: the saved
    /// Agent provider of the same CLI, else (Codex) the gsdv launch flag. Example: workspace on
    /// Codex with provider B -> (ws, Codex) Some("B"); (ws, Claude) None.
    fn nmk_workspace_provider(&self, ws: &WorkspaceViewData, kind: AgentKind) -> Option<String> {
        let saved = (ws.agent_kind == kind)
            .then(|| ws.agent_model_provider.clone())
            .flatten()
            .filter(|provider| !provider.trim().is_empty());
        match kind {
            AgentKind::Codex => {
                saved.or_else(|| self.agent_launch.codex_launch_value("model_provider"))
            }
            AgentKind::Claude => saved,
        }
    }

    /// Hide the terminal that emitted the event without stopping its process, e.g. F7 on n1
    /// cannot hide m1 after a switch.
    pub(super) fn nmk_close(&mut self, path: &Path, id: &str, kind: AgentKind) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.slots[index].nmk.as_ref() else {
            return;
        };
        let same = view.live.get(id).is_none_or(|live| live.kind == kind);
        if same && view.center.agent() == Some(id) {
            self.nmk_show(index, crate::nmk_view::Center::Empty);
        }
        self.mark_render_dirty();
    }

    /// A key of what the NMK view of a workspace shows (the open agent); 0 without one. A
    /// different key is a view switch, a moment for the file check.
    /// Example: opening n1 and closing it again give two different keys.
    pub fn nmk_view_key(&self, path: &Path) -> u64 {
        use std::hash::{Hash, Hasher};
        let Some(view) = self.nmk_view(path) else {
            return 0;
        };
        let mut hasher = std::hash::DefaultHasher::new();
        view.center.hash(&mut hasher);
        hasher.finish()
    }
}
