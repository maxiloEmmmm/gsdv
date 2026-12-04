//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
use crate::gui::{
    nmk_canvas::{self, NmkCanvasAction},
    nmk_model::{NmkRequirement, NmkRole, NmkWorkspaceModels},
    nmk_native_delivery::{NativeAddress, NativeDelivery, clear_codex_queue},
};

#[path = "app_nmk_environment.rs"]
mod environment;
#[path = "app_nmk_step_sources.rs"]
mod step_sources;
#[path = "app_nmk_terminal.rs"]
mod terminal;
use crate::gui::nmk_journal::NmkEvent;
use terminal::NodeInput;

/// Shortest time between two probes of a shared checkout's branch and uncommitted paths.
pub(super) const TRUNK_PROBE_EVERY: Duration = Duration::from_secs(2);

/// Runtime state for one workspace. Example: closing a drawer keeps its process alive.
#[derive(Default)]
pub(super) struct WorkspaceNodes {
    /// Latest pending directory edit for each node and menu field.
    pub(super) directory_requests: BTreeMap<(String, bool), u64>,
    /// Geometry shared by paint passes until graph data changes.
    pub(super) canvas: nmk_canvas::CanvasCache,
    /// Latest workflow projection prepared outside the render loop.
    requirements: Vec<NmkRequirement>,
    /// Expanded workflow nodes, keyed independently of labels.
    pub(super) expanded: BTreeSet<String>,
    /// The one node whose conversation is currently visible.
    pub(super) selected: Option<String>,
    /// Manager whose workers are shown. An unopened view uses M1.
    pub(super) active_manager: Option<String>,
    /// At most one running provider per business node.
    pub(super) live: BTreeMap<String, LiveNode>,
    /// Spawn failures and exit statuses remain visible until the next launch.
    pub(super) statuses: BTreeMap<String, String>,
    /// Held events per agent, delivered as one digest when the agent is idle.
    pub(super) mailboxes: BTreeMap<String, crate::gui::nmk_mailbox::Mailbox>,
    /// Agents with a coalescing flush already scheduled.
    pub(super) flush_scheduled: BTreeSet<String>,
    /// Change lines each manager saw in its last digest, for the ledger delta.
    pub(super) digest_lines: BTreeMap<String, BTreeMap<String, String>>,
    /// When each running K became idle without work, for automatic parking.
    pub(super) idle_since: BTreeMap<String, Instant>,
    /// Workers whose worktree is being prepared; they start once it is ready.
    pub(super) worktree_pending: BTreeSet<String>,
    /// Workers waiting for a free worktree slot (`GSDV_NMK_MAX_WORKTREES`), oldest first.
    pub(super) worktree_queue: VecDeque<String>,
    /// A lane job (landing, trial rebuild) is running in the background.
    pub(super) merging: bool,
    /// The trial worktree was checked against the ledger and the trunk since gsdv started;
    /// false makes the lane run one rebuild check (no-op when nothing moved).
    pub(super) integration_checked: bool,
    /// The git check (and the one-time migration) of this workspace is running; agents and
    /// the lane wait for it.
    pub(super) git_checking: bool,
    /// Local terminal input awaiting a provider user-message confirmation per N.
    pub(super) draft_input: BTreeMap<String, super::app_nmk_draft::Input>,
    /// Migration data is in memory and must be saved before the v1 refs are removed.
    pub(super) migration_cleanup: bool,
    /// The git check passed in this process: a repository on its trunk, migrated.
    pub(super) git_ready: bool,
    /// A probe of the shared checkout's branch and uncommitted paths is running.
    pub(super) probing: bool,
    /// When the last probe started; probes run at most every [`TRUNK_PROBE_EVERY`].
    pub(super) probed_at: Option<Instant>,
    /// Latest scheduling of the workspace evidence sweep.
    pub(super) evidence_swept: Option<Instant>,
    /// Uncommitted paths of the shared checkout at the last probe, e.g. ["notes.md"]; Ks do
    /// not see them (E9).
    pub(super) shared_dirty: Vec<String>,
    /// Startup work agents wait for, shown in the status area, e.g. migrating c70/k8 (3/7).
    pub(super) startup: Option<crate::gui::nmk_startup::StartupTask>,
    /// After a failed lane job, the next try waits until then.
    pub(super) lane_retry_at: Option<Instant>,
    /// Workers with open work were resumed since the workspace last stopped every agent
    /// (gsdv start, workspace pause, settings change); reset by each of those.
    pub(super) resumed: bool,
    /// The agent that paused the workspace with `halt`, kept until its turn ends or the
    /// deadline passes so its command result is recorded, e.g. ("m1", now + 60 s).
    pub(super) halting: Option<(String, Instant)>,
    /// Development submits whose K portrait is being built, as (manager, change); the
    /// manager's digest waits for it, e.g. ("m1", "c84").
    pub(super) profiling: BTreeSet<(String, String)>,
}

impl WorkspaceNodes {
    /// Whether a K must not run yet because its tree is preparing or queued, e.g. k4 queued -> true.
    pub(super) fn awaiting_tree(&self, id: &str) -> bool {
        self.worktree_pending.contains(id) || self.worktree_queue.iter().any(|queued| queued == id)
    }

    /// Whether an M's digest waits for a K portrait, e.g. m1 while c84's portrait builds -> true.
    pub(super) fn awaiting_profile(&self, id: &str) -> bool {
        self.profiling.iter().any(|(manager, _)| manager == id)
    }
}

/// A process and the capability bound to its lifetime.
pub(super) struct LiveNode {
    /// Interactive terminal attached to this generation once the background launch finishes.
    host: Option<GuiTerminalHost>,
    /// Keyboard and paste events received while the asynchronous PTY is opening.
    input: Vec<NodeInput>,
    /// Independent peer queue addressed to the same running provider session.
    pub(super) delivery: NativeDelivery,
    /// Capability supplied to this process's CLI calls.
    token: String,
    /// Discards delayed events from previous instances.
    pub(super) generation: u128,
    /// Provider for this instance's transcript.
    kind: AgentKind,
    /// Model provider this generation was launched on ("" = the CLI default), recorded with
    /// the session it registers, e.g. "example-provider".
    pub(super) provider: String,
    /// Whether the native provider is processing a turn.
    pub(super) busy: bool,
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
    /// Shared checkout snapshot for the current N turn.
    pub(super) audit: Option<super::app_nmk_audit::Turn>,
    /// Cancel asynchronous queue cleanup when this node is stopped.
    launch: tokio::task::JoinHandle<()>,
}

impl Drop for LiveNode {
    /// Stop the pending launch, e.g. a restart during manager queue cleanup.
    fn drop(&mut self) {
        self.launch.abort();
    }
}

impl GsdvGuiApp {
    /// Apply workspace defaults and restore live work. Example: a model edit restarts M with its saved session.
    pub(super) fn apply_nmk_workspace_models(&mut self, path: &Path, models: NmkWorkspaceModels) {
        let Some(index) = self.workspaces.iter().position(|ws| ws.path == path) else {
            return;
        };
        let models = models.normalized();
        if self.workspaces[index].nmk.models == models {
            return;
        }
        let inherited = self.nmk_inherited_provider(&self.workspaces[index], AgentKind::Codex);
        self.workspaces[index]
            .nmk
            .set_workspace_models(models, inherited.as_deref());
        self.mark_workspace_store_dirty();
        let view = self.nmk_views.entry(path.to_owned()).or_default();
        let selected_n = view.selected.take().filter(|id| {
            NmkRole::of(id) == Some(NmkRole::N)
                && view
                    .live
                    .get(id)
                    .is_some_and(|node| node.host.as_ref().is_none_or(|host| !host.has_exited()))
        });
        // Invalidate old capabilities and pending launches before issuing any recovery turns.
        view.live.clear();
        view.statuses.clear();
        // Every agent stopped, so the Ks with open work are resumed again.
        view.resumed = false;
        if index == self.active_workspace() {
            self.enter_nmk_workspace();
            if let Some(id) = selected_n {
                match self.start_nmk_node(index, &id) {
                    Ok(()) => self.nmk_views.get_mut(path).unwrap().selected = Some(id),
                    Err(error) => self.push_toast(error, theme::danger()),
                }
            }
        }
        self.mark_render_dirty();
    }

    /// Expose the workspace mode in the terminal Agents page, e.g. auxiliary Terminal remains independent.
    pub(super) fn tui_nmk_active(&self) -> bool {
        self.router.current().tui_page == Some(tui_runtime::TuiMainView::Agents)
            && !self.router.current().spotlight
            && self.current_workspace().is_some_and(|ws| ws.nmk.enabled)
    }

    /// Resume each manager when its NMK workspace is first visited, e.g. A -> B -> A audits A once.
    pub(super) fn enter_nmk_workspace(&mut self) {
        let index = self.active_workspace();
        let Some(workspace) = self.workspaces.get(index) else {
            return;
        };
        if !workspace.nmk.enabled
            || !self.nmk_socket_ready
            || *self.workspace_store_paused.borrow()
            || workspace.nmk.environment_pause.is_some()
            || (self.router.current().tui_page.is_some() && !self.tui_nmk_active())
        {
            return;
        }
        // NMK runs on git only: the check (and the one-time migration) comes before any M or
        // K and re-enters here when it is done.
        if !self.nmk_git_ready(index) {
            return;
        }
        let workspace = &self.workspaces[index];
        let managers: Vec<_> = workspace
            .nmk
            .managers
            .keys()
            .filter(|id| !workspace.nmk.agent_config(id).stopped)
            .cloned()
            .collect();
        for manager in managers {
            if let Err(error) = self.start_nmk_node(index, &manager) {
                self.push_toast(format!("{manager}: {error}"), Color32::RED);
            }
        }
        // Resume Ks with open, unblocked work after every full stop (gsdv start, workspace
        // pause, settings change), not on every visit; each gets one recovery summary
        // (queued by start_nmk_node) instead of a replay of its old messages. M's summary
        // lists the same verdicts.
        let path = self.workspaces[index].path.clone();
        let view = self.nmk_views.entry(path).or_default();
        if !std::mem::replace(&mut view.resumed, true) {
            self.nmk_resume_workers(index);
        }
    }

    /// Start every K that holds open work gsdv may resume and is not running; idempotent.
    /// Runs after a full stop and whenever M restarts, so M's recovery summary ("gsdv
    /// resumes k3, k7") is what happens. Example: second resume in one process -> k3 starts.
    fn nmk_resume_workers(&mut self, index: usize) {
        let state = &self.workspaces[index].nmk;
        if state.environment_pause.is_some() || *self.workspace_store_paused.borrow() {
            return;
        }
        let workers: Vec<String> = crate::gui::nmk_scheduler::workers_with_open_work(state)
            .into_iter()
            .filter(|id| crate::gui::nmk_scheduler::resume_blocker(state, id).is_none())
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
                self.push_toast(format!("{worker}: {error}"), Color32::RED);
            }
        }
        self.nmk_publish_tick_watch();
    }

    /// Borrow a running node mutably, e.g. to count `show` calls of k2.
    pub(super) fn nmk_live_mut(&mut self, path: &Path, id: &str) -> Option<&mut LiveNode> {
        self.nmk_views.get_mut(path)?.live.get_mut(id)
    }

    /// Install an immutable workflow projection, e.g. after a file rename.
    pub(super) fn install_nmk_requirements(
        &mut self,
        path: &Path,
        requirements: Vec<NmkRequirement>,
    ) {
        let view = self.nmk_views.entry(path.to_owned()).or_default();
        let ids: BTreeSet<&str> = requirements.iter().map(|n| n.id.as_str()).collect();
        view.expanded.retain(|id| ids.contains(id.as_str()));
        view.live
            .retain(|id, _| NmkRole::of(id) != Some(NmkRole::N) || ids.contains(id.as_str()));
        if view
            .selected
            .as_ref()
            .is_some_and(|id| NmkRole::of(id) == Some(NmkRole::N) && !ids.contains(id.as_str()))
        {
            view.selected = None;
        }
        view.requirements = requirements;
        view.canvas.invalidate();
        if let Some(index) = self.workspaces.iter().position(|w| w.path == path) {
            self.nmk_move_changes_to_steps(index);
        }
    }

    /// Return the topology used for dispatch, e.g. a collapsed branch still has children.
    pub(super) fn nmk_requirements(&self, index: usize) -> &[NmkRequirement] {
        self.nmk_views
            .get(&self.workspaces[index].path)
            .map(|view| view.requirements.as_slice())
            .unwrap_or_default()
    }

    /// Refresh graph geometry on topology change, e.g. a worker was created.
    pub(super) fn mark_nmk_topology_dirty(&mut self, index: usize) {
        if let Some(view) = self.nmk_views.get_mut(&self.workspaces[index].path) {
            view.canvas.invalidate();
        }
        self.mark_workspace_store_dirty();
    }

    /// Select the workspace's view, e.g. Agents -> N:M:K starts only the workflow scan.
    pub(super) fn set_nmk_mode(&mut self, ctx: &egui::Context, path: &Path, enabled: bool) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        self.workspaces[index].nmk.enabled = enabled;
        if enabled {
            self.nmk_views.entry(path.to_owned()).or_default();
            self.request_workflow_tree_refresh(ctx, index);
            self.enter_nmk_workspace();
        }
        self.mark_workspace_store_dirty();
        self.mark_render_dirty();
    }

    /// Present one conversation beside the graph, e.g. a selected M leaves the other agents unrendered.
    pub(super) fn nmk_surface(&mut self, ui: &mut Ui) {
        let index = self.active_workspace();
        let path = self.workspaces[index].path.clone();
        let selected = self
            .nmk_views
            .get(&path)
            .and_then(|view| view.selected.clone());
        if let Some(id) = selected.as_deref() {
            let side = (ui.available_width() * 0.38)
                .clamp(270.0, 460.0)
                .min(ui.available_width());
            Panel::right(("nmk-sidebar", &path))
                .exact_size(side)
                .show(ui, |ui| {
                    self.nmk_terminal_surface(ui, &path, id);
                });
        }
        let empty = WorkspaceNodes::default();
        let view = self.nmk_views.get(&path).unwrap_or(&empty);
        let workspace = &self.workspaces[index];
        if let Some(error) = self
            .workflow_states
            .get(index)
            .and_then(|s| s.load_error.as_ref())
        {
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, error);
        }
        let mut node_action = None;
        let mut pause_action = None;
        if let Some(action) = nmk_canvas::show(
            ui,
            nmk_canvas::DesktopView {
                cache: &view.canvas,
                state: &workspace.nmk,
                startup: view.startup.as_ref(),
                requirements: &view.requirements,
                expanded: &view.expanded,
                selected: selected.as_deref(),
                active_manager: view
                    .active_manager
                    .as_deref()
                    .unwrap_or(crate::gui::nmk_model::FIRST_MANAGER),
                language: self.app_language,
            },
            |id| self.nmk_node_busy(&path, id),
            |ui, id| {
                if let Some(action) = self.nmk_node_agent_menu(ui, id) {
                    node_action = Some((id.to_owned(), action));
                }
                if let Some(action) = self.nmk_pause_menu(ui) {
                    pause_action = Some(action);
                }
            },
        ) {
            self.queue_app_event(AppEvent::NmkCanvas(path.clone(), action));
        }
        if let Some(action) = pause_action {
            self.queue_app_event(AppEvent::NmkCanvas(path.clone(), action));
        }
        if let Some((id, action)) = node_action {
            self.nmk_terminal_action(ui.ctx(), &path, &id, action);
        }
    }

    /// Resolve graph clicks in the drain, e.g. expanding a branch never creates a process.
    pub(super) fn nmk_canvas_action(&mut self, path: &Path, action: NmkCanvasAction) {
        let Some(index) = self
            .workspaces
            .iter()
            .position(|w| w.path == path && w.nmk.enabled)
        else {
            return;
        };
        let result = match action {
            NmkCanvasAction::Models => {
                self.open_nmk_workspace_models(path);
                Ok(())
            }
            NmkCanvasAction::ActivateManager(id) => {
                if self.workspaces[index].nmk.managers.contains_key(&id) {
                    self.nmk_views
                        .entry(path.to_owned())
                        .or_default()
                        .active_manager = Some(id);
                }
                Ok(())
            }
            NmkCanvasAction::ResumeEnvironment(id) => self.resume_nmk_environment(index, &id),
            NmkCanvasAction::PauseWorkspace => self.pause_nmk_by_user(index),
            NmkCanvasAction::Select(id) => {
                let view = self.nmk_views.entry(path.to_owned()).or_default();
                if self.workspaces[index].nmk.managers.contains_key(&id) {
                    view.active_manager = Some(id.clone());
                }
                view.selected = Some(id.clone());
                self.start_nmk_node(index, &id)
            }
            NmkCanvasAction::Toggle(id) => {
                let view = self.nmk_views.entry(path.to_owned()).or_default();
                view.canvas.invalidate();
                if !view.expanded.remove(&id) {
                    view.expanded.insert(id);
                }
                Ok(())
            }
            NmkCanvasAction::CreateManager => self.workspaces[index]
                .nmk
                .create_manager("")
                .map(|_| self.mark_nmk_topology_dirty(index)),
            NmkCanvasAction::DeleteManager(id) => self.delete_nmk_manager(index, &id),
            NmkCanvasAction::AssignManager {
                requirement,
                manager,
            } => {
                if !self
                    .nmk_requirements(index)
                    .iter()
                    .any(|n| n.id == requirement)
                {
                    return;
                }
                self.workspaces[index]
                    .nmk
                    .assign_manager(&requirement, &manager)
                    .map(|_| self.mark_nmk_topology_dirty(index))
            }
        };
        if let Err(error) = result {
            self.push_toast(error, Color32::RED);
        }
        self.mark_render_dirty();
    }

    /// Remove an unused scheduler and its process, e.g. an M2 created by a stray click.
    fn delete_nmk_manager(&mut self, index: usize, id: &str) -> Result<(), String> {
        if let Some(reason) = self.workspaces[index].nmk.manager_undeletable(id) {
            return Err(reason.into());
        }
        self.stop_nmk_node(index, id);
        self.nmk_reap(index, Some(id));
        self.workspaces[index].nmk.delete_manager(id)?;
        let path = self.workspaces[index].path.clone();
        if let Some(view) = self.nmk_views.get_mut(&path) {
            view.statuses.remove(id);
            view.mailboxes.remove(id);
            view.digest_lines.remove(id);
            if view.active_manager.as_deref() == Some(id) {
                view.active_manager = None;
            }
            if view.selected.as_deref() == Some(id) {
                view.selected = None;
            }
        }
        crate::gui::nmk_journal::record(
            &path,
            NmkEvent::ManagerDeleted,
            serde_json::json!({"agent": id}),
        );
        self.mark_nmk_topology_dirty(index);
        Ok(())
    }

    /// Open the shared settings, e.g. from an individual Codex node's provider menu.
    pub(super) fn open_nmk_workspace_models(&mut self, path: &Path) {
        let Some(workspace) = self.current_workspace().filter(|ws| ws.path == path) else {
            return;
        };
        self.set_active_app_dialog(Some(AppDialog::NmkWorkspaceModels {
            path: path.to_owned(),
            models: workspace.nmk.models.clone(),
        }));
    }

    /// Authenticate a process against its owning workspace, e.g. an old capability fails after restart.
    pub(super) fn nmk_validate_caller(
        &self,
        path: &Path,
        agent: &str,
        token: &str,
    ) -> Result<usize, String> {
        let index = self
            .workspaces
            .iter()
            .position(|w| w.path == path)
            .ok_or("Unknown workspace")?;
        let live = self
            .nmk_views
            .get(path)
            .and_then(|view| view.live.get(agent))
            .ok_or("Unknown live agent")?;
        if live.token != token || live.host.as_ref().is_some_and(|host| host.has_exited()) {
            return Err("Invalid agent capability".into());
        }
        Ok(index)
    }

    /// Start or reuse a real provider, e.g. a second click on N reuses its live session.
    /// A new M or K generation gets one recovery summary instead of its old backlog.
    pub(super) fn start_nmk_node(&mut self, index: usize, id: &str) -> Result<(), String> {
        // M and K work on branches the git check (and migration) may still rebuild; they
        // start afterwards.
        if matches!(NmkRole::of(id), Some(NmkRole::M | NmkRole::K)) && !self.nmk_git_ready(index)
        {
            return Err("Waiting for the NMK git check".into());
        }
        let ws = &self.workspaces[index];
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
        let kind = ws.nmk.provider(id, ws.agent_kind);
        let inherited = self.nmk_inherited_provider(ws, kind);
        let view = self.nmk_views.entry(path.clone()).or_default();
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
        let (role, scope) = if let Some(n) = view.requirements.iter().find(|n| n.id == id) {
            (NmkRole::N, n.path.as_str())
        } else if let Some(label) = ws.nmk.managers.get(id) {
            (NmkRole::M, label.as_str())
        } else if let Some(worker) = ws.nmk.workers.get(id) {
            (NmkRole::K, worker.label.as_str())
        } else {
            return Err("Unknown NMK node".into());
        };
        let generation = rand::random::<u128>();
        let token = format!("{:032x}", rand::random::<u128>());
        let mut env: std::collections::HashMap<_, _> =
            self.network_settings.env_vars().into_iter().collect();
        env.insert("GSDV_NMK_ROLE".into(), role.as_str().into());
        env.insert("GSDV_NMK_TOKEN".into(), token.clone());
        // Inherited by every descendant, even detached ones, so stop/pause can find them.
        env.insert(
            crate::gui::nmk_procs::MARKER_ENV.into(),
            crate::gui::nmk_procs::marker(&path, id, generation),
        );
        let nmk_dir = crate::gui::nmk_worktree::workspace_dir(&path);
        // Each K gets its own TMPDIR inside the NMK folder: counted by the disk guard and
        // deleted with the K's worktree, instead of piling up in the shared /tmp.
        let tmp_dir = nmk_dir
            .as_deref()
            .filter(|_| role == NmkRole::K)
            .map(|dir| crate::gui::nmk_worktree::tmp_dir(dir, id));
        if let Some(tmp) = &tmp_dir {
            env.insert("TMPDIR".into(), tmp.display().to_string());
        }
        // Progressive disclosure: the shared protocol plus only this role's rules.
        let role_rules = role.rules();
        let role_prompt = format!(
            "Your gsdv NMK role is {}. Node ID: {id}. Scope: {scope}.\nThe running gsdv supplied the current gsdv-wf-view instructions below. Follow them directly. Run gsdv commands through \"$GSDV_BIN\" nmk ... so they address this workspace.\n{}\n\n{role_rules}",
            role.as_str(),
            include_str!("../../assets/skills/gsdv-wf-view/SKILL.md")
        );
        // An N opened by the user gets what it missed while offline (reviews, questions) as
        // the same events it would have received online, so each arrives once: entries
        // already delivered or still queued are left out. They form its first digest.
        let mut backlog: Vec<crate::gui::nmk_mailbox::MailEntry> = if role == NmkRole::N {
            crate::gui::nmk_digest::requirement_backlog(&ws.nmk, id)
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
            .map(|pause| crate::gui::nmk_mailbox::MailEntry {
                dedupe: false,
                ..crate::gui::nmk_mailbox::MailEntry::new(None, pause.requirement_text())
            });
        let informed = pause_note.is_some();
        backlog.splice(0..0, pause_note);
        let mut metadata = TerminalWorkspaceMetadata::from_workspace(ws);
        let config = ws.nmk.agent_config(id);
        metadata.name = scope.to_owned();
        metadata.agent_id = id.to_owned();
        metadata.agent_kind = kind;
        metadata.session_id = ws.nmk.session(id, kind).map(str::to_owned);
        metadata.agent_model = Some(ws.nmk.agent_model(id, kind).to_owned());
        // Codex: node override > NMK setting > workspace/launch provider. Claude has no NMK
        // override; it uses the workspace's Claude provider profile like the main Agent.
        let configured = match kind {
            AgentKind::Codex => ws.nmk.agent_codex_model_provider(id, inherited.as_deref()),
            AgentKind::Claude => inherited,
        }
        .unwrap_or_default();
        // A saved session continues on the provider it was created on; a new one follows the
        // inheritance chain. "" stands for the CLI's default provider.
        let recorded = metadata
            .session_id
            .as_ref()
            .and_then(|_| ws.nmk.session_provider(id, kind))
            .map(str::to_owned);
        let provider = recorded.clone().unwrap_or_else(|| configured.clone());
        let provider_warning =
            recorded
                .filter(|recorded| *recorded != configured)
                .map(|recorded| {
                    crate::gui::nmk_journal::record(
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
        metadata.agent_effort = Some(ws.nmk.models.effort(id, kind).to_owned());
        metadata.agent_fast_mode = (kind == AgentKind::Codex).then_some(true);
        metadata.agent_work_dir = config.work_dir.clone();
        metadata.helix_work_dir = config.helix_work_dir.clone();
        if let Some(tree) = ws.nmk.worktrees.get(id) {
            // A K runs in its own tree (a node work directory does not apply to it) and
            // builds into its own cache directory.
            metadata.agent_work_dir = Some(tree.cwd.clone());
            if let Some(dir) = &nmk_dir {
                let build = crate::gui::nmk_worktree::build_dir(dir, id);
                env.insert("CARGO_TARGET_DIR".into(), build.display().to_string());
            }
        }
        let recovery = match role {
            NmkRole::M => Some(crate::gui::nmk_digest::manager_recovery(&ws.nmk, id)),
            NmkRole::K => crate::gui::nmk_digest::worker_recovery(&ws.nmk, id),
            NmkRole::N => None,
        };
        let ctx = self
            .app_repaint_ctx
            .clone()
            .ok_or("Terminal context is not attached")?;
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
                let _ = tx.send(AppEvent::NmkTerminalError(
                    error_path.clone(),
                    node.clone(),
                    generation,
                    error,
                ));
            },
        );
        view.statuses.insert(id.to_owned(), "Starting…".into());
        let id = id.to_owned();
        let sink_tx = self.app_event_tx.clone();
        let sink_path = path.clone();
        let sink_node = id.clone();
        let sink: TerminalRuntimeEventSink = Arc::new(move |event| {
            let _ = sink_tx.send(AppEvent::NmkTerminalEvent(
                sink_path.clone(),
                sink_node.clone(),
                generation,
                event,
            ));
        });
        let tx = self.app_event_tx.clone();
        let handle = self.background_runtime.handle().clone();
        let repaint = self.repaint_controller.clone();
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
        let launch = self.background_runtime.spawn(async move {
            if let Some(tmp) = &tmp_dir
                && let Err(error) = tokio::fs::create_dir_all(tmp).await
            {
                log::warn!(
                    "Could not create TMPDIR {} for {launch_id}: {error}",
                    tmp.display()
                );
            }
            if probe_provider
                && let Some(session) = metadata.session_id.clone()
                && let Some(found) =
                    crate::gui::session_stream::codex_session_provider(&session).await
            {
                // Resume on the provider the thread was created on, named explicitly.
                metadata.agent_model_provider = (!found.is_empty()).then(|| found.clone());
                let _ = probe_tx.send(AppEvent::NmkSessionProvider(
                    launch_path.clone(),
                    launch_id.clone(),
                    generation,
                    found,
                    probe_configured,
                ));
            }
            // Journaled here, after the rollout probe, so a resumed session's first start
            // records the provider it really runs on ("" = the CLI default).
            crate::gui::nmk_journal::record(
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
            drop(handle.clone().spawn_blocking(move || {
                let result = GuiTerminalHost::spawn_with_agent_session(
                    &ctx,
                    &metadata,
                    TerminalSurfaceKind::Agent,
                    &config,
                    &network,
                    repaint,
                    mode,
                    handle,
                    sink,
                    metadata.session_id.as_deref(),
                    Some((&role_prompt, env)),
                )
                .map_err(|err| err.to_string());
                let _ = tx.send(AppEvent::NmkTerminalSpawned(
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
                provider,
                busy: false,
                registered: false,
                show_calls: 0,
                turns_without_input: 0,
                delivered_at: None,
                user_enter_at: None,
                audit: None,
                launch,
            },
        );
        let mailbox = view.mailboxes.entry(id.clone()).or_default();
        // A fresh process never saw the in-flight batch of the previous one.
        mailbox.in_flight = false;
        let mut told_resume = false;
        let mut handed = false;
        if let Some(summary) = recovery
            && (role == NmkRole::M || !mailbox.has_pending())
        {
            told_resume = summary.contains(crate::gui::nmk_model::RESUME_MARK);
            // A K's summary hands over its active assignment; the queue starts from there.
            handed = role == NmkRole::K;
            mailbox.requeue(vec![crate::gui::nmk_mailbox::MailEntry::recovery(summary)]);
            if role == NmkRole::M {
                // The summary already lists every open change; the next ledger delta starts
                // from it instead of repeating the whole ledger (accepted changes included).
                view.digest_lines.insert(
                    id.clone(),
                    crate::gui::nmk_digest::manager_lines(&ws.nmk, &id),
                );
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
            mailbox.requeue(vec![crate::gui::nmk_mailbox::MailEntry::recovery(format!(
                "[NMK workspace resumed]\n{text}"
            ))]);
        }
        for entry in backlog {
            if !mailbox.contains(entry.hash) {
                let _ = mailbox.push(entry, false);
            }
        }
        if told_resume {
            self.workspaces[index].nmk.forget_resume_note(&id);
            self.mark_workspace_store_dirty();
        }
        if informed && let Some(pause) = self.workspaces[index].nmk.environment_pause.as_mut() {
            pause.informed.push(id.clone());
            self.mark_workspace_store_dirty();
        }
        if handed {
            let state = &mut self.workspaces[index].nmk;
            let active = state.active_marker(&id);
            if let Some(k) = state.workers.get_mut(&id) {
                k.active = active;
            }
            self.mark_workspace_store_dirty();
        }
        if let Some(notice) = provider_warning {
            self.push_toast(notice, theme::warning());
        }
        if role == NmkRole::M {
            // M's summary just named the workers gsdv resumes; make it so.
            self.nmk_resume_workers(index);
        }
        self.nmk_publish_tick_watch();
        Ok(())
    }

    /// Provider a node inherits without its own override: the workspace's saved Agent
    /// provider when it belongs to the same CLI, else (Codex) the gsdv launch flag.
    /// Example: workspace Codex Agent on example-provider -> Some("example-provider") for every Codex N/M/K.
    pub(super) fn nmk_inherited_provider(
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
    pub(super) fn nmk_close(&mut self, path: &Path, id: &str, kind: AgentKind) {
        if let Some(workspace) = self.workspaces.iter().find(|w| w.path == path)
            && workspace.nmk.provider(id, workspace.agent_kind) == kind
            && let Some(view) = self.nmk_views.get_mut(path)
            && view.selected.as_deref() == Some(id)
        {
            view.selected = None;
            if let Some(host) = view.live.get(id).and_then(|node| node.host.as_ref()) {
                host.set_event_repaint_enabled(false);
            }
        }
    }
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
