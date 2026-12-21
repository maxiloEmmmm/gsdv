//! The agent processes of a workspace's NMK: each NS's main dialogue, N and M from the ledger,
//! started when the user opens one, resumed from their saved session; and the NMK engine's
//! entry (git check, view mode, workflow projection).
use super::*;
use crate::nmk_journal::NmkEvent;
use crate::nmk_ledger::AgentRole;
use crate::nmk_model::{NmkRequirement, WorkspaceMode};
use crate::workspace::nmk_entry::{EngineStage, EngineWaiter};
mod input;
mod lifecycle;
mod nudge;
mod role_prompt;
mod spin;
mod terminal;
pub use input::NmkInput;
pub use lifecycle::StopM;
use nudge::Nudge;

/// Runtime NMK state of one workspace. Example: closing a terminal keeps its process alive.
#[derive(Default)]
pub struct WorkspaceNodes {
    /// The NMK engine's stage and the callers waiting for its git check (runtime-owned; views
    /// only read it).
    entry: crate::workspace::nmk_entry::NmkEntry,
    /// Latest workflow projection prepared outside the render loop.
    pub requirements: Vec<NmkRequirement>,
    /// Repositories, reference graph and `origin/HEAD`s of the latest workflow load,
    /// installed with `requirements`.
    pub facts: SpecFacts,
    /// The agent whose conversation is visible, e.g. Some("c-main").
    pub selected: Option<String>,
    /// At most one running process per agent, by agent ID.
    pub(super) live: BTreeMap<String, LiveNode>,
    /// Launch failures and exit statuses, shown until the next launch, e.g. n1 -> "exit 1".
    pub statuses: BTreeMap<String, String>,
    /// Jobs of the test-machine lease gate on the workspace root's files.
    pub(super) env: super::workspace_env::EnvState,
    /// Whether the workspace's test-machine lease choice is made: until it passes only the
    /// main dialogues run. Written only by the lease gate jobs (`workspace_env`).
    pub(super) lease_gate: crate::workspace_env::Gate,
    /// Replies of spec writes waiting for the load that has their commit (`spec_reply`).
    pub(super) spec_replies: Vec<super::spec_reply::SpecReplyWait>,
    /// Runtime state of the verification and landing line (runs and lane jobs in flight).
    pub(super) line: super::line::LineState,
    /// The ledger revision the M processes were last brought in line with (start, stop,
    /// nudge), e.g. Some(12); None until the workspace is ready to run them. Written only by
    /// `lifecycle::nmk_reconcile`.
    reconciled: Option<u64>,
    /// Recent read commands per caller and K name, for the per-minute read limit.
    pub(super) reads: super::read_limit::ReadLimit,
}

/// A process and the capability bound to its lifetime, e.g. m1's current Codex generation.
pub struct LiveNode {
    /// Interactive terminal attached once the background launch finishes.
    host: Option<WorkspaceTerminalHost>,
    /// User input the process does not take yet (PTY still opening, CLI still canonical).
    input: Vec<NmkInput>,
    /// Capability supplied to this process's CLI calls.
    pub(super) token: String,
    /// Discards delayed events from previous processes of the same agent.
    pub(super) generation: u128,
    /// CLI of this process.
    pub(super) kind: AgentKind,
    /// Model provider this process was launched on ("" = the CLI default), recorded with the
    /// session it registers, e.g. "frank".
    pub(super) provider: String,
    /// The CLI session of this process, from its SessionStart hook or (Codex) the first
    /// command's `CODEX_THREAD_ID`, e.g. Some("0199…"); None until either arrives.
    pub(super) session: Option<String>,
    /// Whether the process is in a turn.
    pub(super) busy: bool,
    /// Codex runs begun (the host's `run_starts`) that `busy` already went through, so a turn
    /// that began and ended between two title reads still makes both edges.
    runs_seen: u64,
    /// Its role, e.g. M (only an M gets nudges and the spin check).
    pub(super) role: AgentRole,
    /// The environment it was launched with, which `codex queue` runs in too, e.g.
    /// {GSDV_NMK_TOKEN: "…", TMPDIR: "…"}.
    env: std::collections::HashMap<String, String>,
    /// Claude's inbox socket from its SessionStart hook, e.g. Some(/tmp/claude-…/inbox.sock);
    /// None for Codex or before the hook.
    pub(in crate::workspace::nmk) inbox: Option<PathBuf>,
    /// Where gsdv's "看看 inbox" nudge to this process stands (M only).
    nudge: Nudge,
    /// Nudges handed to the transport so far; a transport result applies only to the latest.
    nudges_sent: u64,
    /// Turn bookkeeping of the spin breaker (M only).
    turns: crate::nmk_turn_loop::TurnLoop,
    /// The spin breaker marked it 疑似空转: turns in a row without new input or a new command.
    /// The process keeps running; a turn with progress clears it.
    pub(super) spinning: bool,
    /// Its last turn edge or user input (or its launch), e.g. 3 min ago: an unshown N or main
    /// dialogue idle this long is stopped.
    active_at: std::time::Instant,
    /// The background launch; dropped (aborted) with the process.
    launch: tokio::task::JoinHandle<()>,
}

impl Drop for LiveNode {
    /// Stop the pending launch, e.g. a workspace closed while the PTY opens.
    fn drop(&mut self) {
        self.launch.abort();
    }
}

/// One agent as the NMK view lists it, e.g. {m1, M, "billing", NS Main, running}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentRow {
    /// Agent ID, e.g. "m1".
    pub id: String,
    /// Its role.
    pub role: AgentRole,
    /// Its name, e.g. "billing".
    pub label: String,
    /// Its NS's name, e.g. "Main".
    pub ns: String,
    /// A process runs for it.
    pub running: bool,
    /// That process is in a turn.
    pub busy: bool,
    /// An M marked 疑似空转 by the spin breaker (its process still runs), e.g. true after
    /// three empty turns in a row.
    pub spinning: bool,
    /// An M its main dialogue stopped (`m stop`); gsdv does not start it by itself.
    pub stopped_by_main: bool,
    /// Launch failure or exit status, e.g. Some("exit 1").
    pub status: Option<String>,
}

impl WorkspaceNodes {
    /// The NMK engine's stage, e.g. `Ready` once git passed; views read it.
    pub fn engine(&self) -> EngineStage {
        self.entry.stage()
    }

    /// Whether any agent of the workspace is in a turn, e.g. m1 working -> true.
    pub fn any_busy(&self) -> bool {
        self.live.values().any(|live| live.busy)
    }

    /// Whether the process of `id` runs (or its PTY is opening), e.g. after Open -> true.
    pub fn running(&self, id: &str) -> bool {
        self.live
            .get(id)
            .is_some_and(|node| node.host.as_ref().is_none_or(|host| !host.has_exited()))
    }
}

impl WorkspaceRuntime {
    /// The agents of a workspace's ledger in NS order (main dialogue, N, M), with their
    /// processes. Example: a fresh ledger -> [c-main (Main, NS Main)].
    pub fn nmk_agent_rows(&self, path: &Path) -> Vec<AgentRow> {
        let Some(slot) = self.slots.iter().find(|slot| slot.data.path == path) else {
            return Vec::new();
        };
        let Ok(ledger) = slot.data.nmk_ledger.get() else {
            return Vec::new();
        };
        let view = slot.nmk.as_ref();
        let mut rows: Vec<AgentRow> = ledger
            .agents
            .iter()
            .map(|(id, agent)| AgentRow {
                id: id.clone(),
                role: agent.role,
                label: agent.label.clone(),
                ns: ledger
                    .ns
                    .get(&agent.ns)
                    .map_or_else(|| agent.ns.clone(), |ns| ns.label.clone()),
                running: view.is_some_and(|view| view.running(id)),
                busy: view
                    .and_then(|view| view.live.get(id))
                    .is_some_and(|live| live.busy),
                spinning: view
                    .and_then(|view| view.live.get(id))
                    .is_some_and(|live| live.spinning),
                stopped_by_main: agent.stopped_by_main,
                status: view.and_then(|view| view.statuses.get(id).cloned()),
            })
            .collect();
        rows.sort_by(|a, b| (&a.ns, a.role, &a.id).cmp(&(&b.ns, b.role, &b.id)));
        rows
    }

    /// Restore a workspace's NMK on open: a stored N:M:K view is revalidated (git check)
    /// before it shows. Example: settings {mode: Nmk} -> engine check, then the view.
    pub fn restore_nmk_mode(&mut self, index: usize) {
        let settings = &mut self.slots[index].data.nmk_settings;
        if std::mem::take(&mut settings.mode) == WorkspaceMode::Nmk {
            self.nmk_engage(index, EngineWaiter::OpenView);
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
                // The runtime reads specs from its checkouts from now on.
                (self.present)(Presentation::Refresh(path.to_owned()));
                // NMK runs on this workspace: its ledger (NS Main) is on disk from now on.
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
            }
            (EngineWaiter::OpenView, Err(_)) => {}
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
        view.facts = facts;
        self.workspace_env_sync(path);
        // Changed documents go to their M first, so a held reply carries where they went.
        self.nmk_route_docs(path);
        self.nmk_release_spec_replies(path);
        if let Some(index) = self.slot_index_by_path(path) {
            self.nmk_line_loaded(index);
        }
        self.mark_render_dirty();
    }

    /// The user opens an agent: its process starts (resuming its saved session) or keeps
    /// running, and its terminal becomes the visible one. Example: (/w, "n1") not running ->
    /// launched and selected; a refusal (lease gate, engine off) -> a toast.
    pub(super) fn nmk_open(&mut self, path: &Path, id: &str) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        if let Err(error) = self.nmk_start(index, id) {
            self.push_toast(format!("{id}: {error}"), ToastLevel::Error);
        }
        self.mark_render_dirty();
    }

    /// Start agent `id` of the workspace at `index` (or keep its running process) and make its
    /// terminal the visible one. Example: (0, "c-main") -> launched and selected; before the
    /// lease gate passed, (0, "n1") -> Err with the reason.
    pub fn nmk_start(&mut self, index: usize, id: &str) -> Result<(), String> {
        self.launch_nmk_agent(index, id)?;
        let view = self.slots[index].nmk.get_or_insert_default();
        if let Some(previous) = view.selected.replace(id.to_owned())
            && previous != id
            && let Some(host) = view.live.get(&previous).and_then(|node| node.host.as_ref())
        {
            host.set_event_repaint_enabled(false);
        }
        if let Some(host) = view.live.get(id).and_then(|node| node.host.as_ref()) {
            host.set_event_repaint_enabled(true);
        }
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

    /// Start agent `id` unless its process runs: its CLI, model and provider from the ledger
    /// and the NMK settings, its saved session resumed, its role prompt inline.
    /// Example: m1 with a saved Codex thread -> `codex resume <thread>` in the workspace root.
    fn launch_nmk_agent(&mut self, index: usize, id: &str) -> Result<(), String> {
        let slot = &self.slots[index];
        if slot.nmk.as_ref().map(WorkspaceNodes::engine) != Some(EngineStage::Ready) {
            return Err("NMK is not running on this workspace (open the N:M:K view)".into());
        }
        if slot.nmk.as_ref().is_some_and(|view| view.running(id)) {
            return Ok(());
        }
        let ledger = self.nmk_ledger(index)?;
        let agent = ledger
            .agents
            .get(id)
            .ok_or_else(|| format!("no agent {id} in this workspace's ledger"))?;
        let role = agent.role;
        // Until the workspace's test-machine choice is made only the main dialogues run.
        if role != AgentRole::Main
            && !slot
                .nmk
                .as_ref()
                .is_some_and(|view| view.lease_gate.passed())
        {
            return Err(
                "the workspace's test-machine lease is not settled yet: settle it in Main's main dialogue first"
                    .into(),
            );
        }
        if self.terminal_wake.is_none() {
            return Err("Terminal context is not attached".into());
        }
        // An M comes back to its inbox first: a Resume mail names its K with work, and the
        // nudge is its first prompt (scenario 18).
        let first_prompt = (role == AgentRole::M).then_some(crate::nmk_nudge::TEXT);
        if role == AgentRole::M {
            self.nmk_m_comes_back(index, id)?;
        }
        let slot = &self.slots[index];
        let ledger = self.nmk_ledger(index)?;
        let agent = ledger
            .agents
            .get(id)
            .ok_or_else(|| format!("no agent {id} in this workspace's ledger"))?;
        let ws = &slot.data;
        let ns_label = ledger
            .ns
            .get(&agent.ns)
            .map_or_else(|| agent.ns.clone(), |ns| ns.label.clone());
        let models = &ws.nmk_settings.models;
        let kind = agent
            .provider
            .or(models.agent(role))
            .or(self.nmk_defaults.agent)
            .unwrap_or(ws.agent_kind);
        let model = agent
            .config
            .model_override(kind)
            .map(str::to_owned)
            .unwrap_or_else(|| models.model(role, kind, &self.nmk_defaults).to_owned());
        let effort = models.effort(role, kind, &self.nmk_defaults);
        let session = agent.sessions.get(&kind).cloned();
        // A saved session continues on the provider it was created on; a new one follows
        // agent > role > shared NMK > workspace / launch provider ("" = the CLI default).
        let inherited = self.nmk_inherited_provider(ws, kind);
        let configured = agent
            .config
            .provider_override(kind)
            .map(str::to_owned)
            .or_else(|| match kind {
                AgentKind::Codex => models
                    .codex_provider(role, inherited.as_deref())
                    .map(str::to_owned),
                AgentKind::Claude => inherited.clone(),
            })
            .unwrap_or_default();
        let provider = session
            .as_ref()
            .and_then(|_| agent.session_providers.get(&kind).cloned())
            .unwrap_or(configured);
        let prompt = role_prompt::role_prompt(id, role, &agent.label, &ns_label);
        let path = ws.path.clone();
        let mut metadata = TerminalWorkspaceMetadata::from_workspace(ws);
        metadata.name = format!("{} · {}", ns_label, agent.label);
        metadata.agent_id = id.to_owned();
        metadata.agent_kind = kind;
        metadata.session_id = session.clone();
        metadata.agent_model = Some(model);
        metadata.agent_model_provider = (!provider.is_empty()).then(|| provider.clone());
        metadata.agent_effort = Some(effort.as_str().to_owned());
        metadata.agent_fast_mode = (kind == AgentKind::Codex).then_some(true);
        metadata.agent_work_dir = None;
        metadata.helix_work_dir = agent.config.helix_work_dir.clone();
        let generation = rand::random::<u128>();
        let token = format!("{:032x}", rand::random::<u128>());
        let mut env: std::collections::HashMap<_, _> =
            self.network_settings.env_vars().into_iter().collect();
        env.insert("GSDV_NMK_ROLE".into(), role.as_str().into());
        env.insert(crate::nmk_socket::TOKEN_ENV.into(), token.clone());
        // Inherited by every descendant (an M's K too), even detached ones.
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
            "model_provider": provider, "session": session});
        let launch_env = env.clone();
        let launch = crate::task::spawn_on(&self.background_runtime, async move {
            if let Some(tmp) = &tmp_dir
                && let Err(error) = tokio::fs::create_dir_all(tmp).await
            {
                log::warn!(
                    "Could not create TMPDIR {} for {launch_id}: {error}",
                    tmp.display()
                );
            }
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
                        first_prompt,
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
        // The first prompt is the M's nudge: in flight until it runs `inbox`, and input that
        // feeds its first turn.
        let nudge = if first_prompt.is_some() {
            turns.input();
            Nudge::InFlight
        } else {
            Nudge::None
        };
        let view = self.slots[index].nmk.get_or_insert_default();
        view.statuses.insert(id.to_owned(), "Starting…".into());
        view.live.insert(
            id.to_owned(),
            LiveNode {
                host: None,
                input: Vec::new(),
                token,
                generation,
                kind,
                provider,
                session: None,
                busy: false,
                runs_seen: 0,
                role,
                env,
                inbox: None,
                nudge,
                nudges_sent: 0,
                turns,
                spinning: false,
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
        agent
            .and_then(|agent| agent.provider.or(ws.nmk_settings.models.agent(agent.role)))
            .or(self.nmk_defaults.agent)
            .unwrap_or(ws.agent_kind)
    }

    /// The provider a launch inherits: the global Codex provider, else the workspace's saved
    /// Agent provider of the same CLI, else (Codex) the gsdv launch flag. Example: global A,
    /// workspace B -> Some("A").
    fn nmk_inherited_provider(&self, ws: &WorkspaceViewData, kind: AgentKind) -> Option<String> {
        let saved = (ws.agent_kind == kind)
            .then(|| ws.agent_model_provider.clone())
            .flatten()
            .filter(|provider| !provider.trim().is_empty());
        let workspace = match kind {
            AgentKind::Codex => {
                saved.or_else(|| self.agent_launch.codex_launch_value("model_provider"))
            }
            AgentKind::Claude => saved,
        };
        self.nmk_defaults
            .inherited_provider(kind, workspace.as_deref())
            .map(str::to_owned)
    }

    /// Hide the terminal that emitted the event without stopping its process, e.g. F7 on n1
    /// cannot hide m1 after a switch.
    pub(super) fn nmk_close(&mut self, path: &Path, id: &str, kind: AgentKind) {
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let same = view.live.get(id).is_none_or(|live| live.kind == kind);
        if same && view.selected.as_deref() == Some(id) {
            view.selected = None;
            if let Some(host) = view.live.get(id).and_then(|node| node.host.as_ref()) {
                host.set_event_repaint_enabled(false);
            }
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
        view.selected.hash(&mut hasher);
        hasher.finish()
    }
}
