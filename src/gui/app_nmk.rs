//! Workspace ownership of the N:M:K canvas and the selected structured conversation.
use super::*;
use crate::gui::{
    nmk_canvas::{self, NmkCanvasAction},
    nmk_model::{NmkRequirement, NmkWorkspaceModels},
    nmk_native_delivery::{NativeAddress, NativeDelivery, QueueCleanup, clear_codex_queue},
};

#[path = "app_nmk_environment.rs"]
mod environment;
#[path = "app_nmk_terminal.rs"]
mod terminal;
use terminal::NodeInput;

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
    live: BTreeMap<String, LiveNode>,
    /// Spawn failures and exit statuses remain visible until the next launch.
    statuses: BTreeMap<String, String>,
}

/// A process and the capability bound to its lifetime.
struct LiveNode {
    /// Interactive terminal attached to this generation once the background launch finishes.
    host: Option<GuiTerminalHost>,
    /// Keyboard and paste events received while the asynchronous PTY is opening.
    input: Vec<NodeInput>,
    /// Independent peer queue addressed to the same running provider session.
    delivery: NativeDelivery,
    /// Capability supplied to this process's CLI calls.
    token: String,
    /// Discards delayed events from previous instances.
    generation: u128,
    /// Change and plan round delivered to this K during its current process lifetime.
    active_assignments: BTreeMap<String, (u64, crate::gui::nmk_native_delivery::DeliveryReceipt)>,
    /// Provider for this instance's transcript.
    kind: AgentKind,
    /// Whether the native provider is processing a turn.
    busy: bool,
    /// A recovery turn was queued for this manager generation.
    recovery_queued: bool,
    /// Cancel asynchronous queue cleanup when this node is stopped.
    launch: tokio::task::JoinHandle<()>,
}

impl Drop for LiveNode {
    /// Stop the pending launch, e.g. a restart during manager queue cleanup.
    fn drop(&mut self) {
        self.launch.abort();
    }
}

/// Queue an audit once per manager process. Example: reopen M1 without starting another audit.
fn queue_manager_recovery(
    delivery: &NativeDelivery,
    manager: &str,
    queued: &mut bool,
) -> Result<(), String> {
    if !*queued {
        delivery.send_recovery(format!(
            "[NMK workspace recovery for {manager}]\nRun \"$GSDV_BIN\" nmk list once. Resolve actionable questions, unassigned changes, and ready reviews first. Resume unfinished assignments with their existing IDs, except work waiting for a dependency or a resource. Replan amended or returned work. Reconcile resource holders with the state of their processes and files before handing off access. Reuse compatible workers and park workers with no pending work. End the turn after scheduling. New results, decisions, and changes arrive as messages."
        ))?;
        *queued = true;
    }
    Ok(())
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
        self.workspaces[index]
            .nmk
            .set_workspace_models(models, &self.agent_launch);
        self.mark_workspace_store_dirty();
        let view = self.nmk_views.entry(path.to_owned()).or_default();
        let selected_n = view.selected.take().filter(|id| {
            id.starts_with("n-")
                && view
                    .live
                    .get(id)
                    .is_some_and(|node| node.host.as_ref().is_none_or(|host| !host.has_exited()))
        });
        // Invalidate old capabilities and pending launches before issuing any recovery turns.
        view.live.clear();
        view.statuses.clear();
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
    }

    /// Track delivery to this K process. Example: c1/round 0 cannot be resumed while pending.
    pub(super) fn nmk_track_assignment(
        &mut self,
        index: usize,
        worker: &str,
        change: &str,
        round: u64,
        receipt: crate::gui::nmk_native_delivery::DeliveryReceipt,
    ) {
        if let Some(live) = self
            .nmk_views
            .get_mut(&self.workspaces[index].path)
            .and_then(|v| v.live.get_mut(worker))
        {
            live.active_assignments
                .insert(change.to_owned(), (round, receipt));
        }
    }

    /// Retire an initial wakeup after confirmed dispatch. Example: an already assigned c2 is skipped.
    pub(super) fn nmk_retire_dispatched_notice(
        &self,
        index: usize,
        manager: &str,
        change_id: &str,
        receipt: crate::gui::nmk_native_delivery::DeliveryReceipt,
    ) {
        let workspace = &self.workspaces[index];
        let state = &workspace.nmk;
        if state.provider(manager, workspace.agent_kind) != AgentKind::Codex {
            return;
        }
        let Some(thread) = state.session(manager, AgentKind::Codex).map(str::to_owned) else {
            return;
        };
        let change = &state.changes[change_id];
        let cleanup = QueueCleanup::DispatchedChange {
            change: change_id.to_owned(),
            source: change.source_n.clone(),
            text: change.text.clone(),
        };
        let cwd = state
            .agent_config(manager)
            .work_dir
            .clone()
            .unwrap_or_else(|| workspace.path.clone());
        let env = self.network_settings.env_vars().into_iter().collect();
        self.background_runtime.spawn(async move {
            if receipt.result().await.is_err() {
                return;
            }
            // The change remains in the ledger. If the provider consumed this input
            // already or cleanup times out, M can still skip it on the next snapshot.
            let _ = tokio::time::timeout(
                std::time::Duration::from_secs(3),
                clear_codex_queue(&cwd, &env, &thread, cleanup),
            )
            .await;
        });
    }

    /// Reattach unfinished work with the original instructions. Example: after restart K2 resumes c1 once.
    pub(super) fn nmk_resume_assignment(
        &mut self,
        index: usize,
        worker: &str,
        change: &str,
        round: u64,
        text: &str,
    ) -> Result<bool, String> {
        let live = self
            .nmk_views
            .get(&self.workspaces[index].path)
            .and_then(|v| v.live.get(worker));
        if live
            .and_then(|k| k.active_assignments.get(change))
            .is_some_and(|(tracked_round, receipt)| *tracked_round == round && !receipt.failed())
        {
            return Ok(false);
        }
        let receipt = self.nmk_deliver(index, worker, text)?;
        self.nmk_track_assignment(index, worker, change, round, receipt);
        Ok(true)
    }

    /// Allow a worker to receive fresh instructions after a recorded prerequisite completes.
    pub(super) fn nmk_forget_delivery(&mut self, index: usize, worker: &str, change: &str) {
        if let Some(live) = self
            .nmk_views
            .get_mut(&self.workspaces[index].path)
            .and_then(|view| view.live.get_mut(worker))
        {
            live.active_assignments.remove(change);
        }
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
            .retain(|id, _| !id.starts_with("n-") || ids.contains(id.as_str()));
        if view
            .selected
            .as_ref()
            .is_some_and(|id| id.starts_with("n-") && !ids.contains(id.as_str()))
        {
            view.selected = None;
        }
        view.requirements = requirements;
        view.canvas.invalidate();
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
        if let Some(action) = nmk_canvas::show(
            ui,
            nmk_canvas::DesktopView {
                cache: &view.canvas,
                state: &workspace.nmk,
                requirements: &view.requirements,
                expanded: &view.expanded,
                selected: selected.as_deref(),
                active_manager: view.active_manager.as_deref().unwrap_or("m1"),
                language: self.app_language,
            },
            |id| self.nmk_node_busy(&path, id),
            |ui, id| {
                if let Some(action) = self.nmk_node_agent_menu(ui, id) {
                    node_action = Some((id.to_owned(), action));
                }
            },
        ) {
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
    pub(super) fn start_nmk_node(&mut self, index: usize, id: &str) -> Result<(), String> {
        self.start_nmk_node_with_queue_reset(index, id, false)
    }

    /// Start a provider and optionally discard a parked K's old workflow queue.
    /// Example: a new dispatch for parked K2 starts from the new assignment.
    fn start_nmk_node_with_queue_reset(
        &mut self,
        index: usize,
        id: &str,
        discard_parked_worker_messages: bool,
    ) -> Result<(), String> {
        let ws = &self.workspaces[index];
        let is_manager = ws.nmk.managers.contains_key(id);
        let recover_manager = is_manager
            && ws.nmk.environment_pause.is_none()
            && !*self.workspace_store_paused.borrow();
        if ws.nmk.environment_pause.is_some() && !is_manager {
            return Err(environment::PAUSED.into());
        }
        if ws.nmk.workers.get(id).is_some_and(|worker| worker.parked) {
            return Err("Dispatch a new assignment to start this worker".into());
        }
        let path = ws.path.clone();
        let view = self.nmk_views.entry(path.clone()).or_default();
        if ws.nmk.agent_config(id).stopped {
            return Err("Agent is stopped".into());
        }
        if let Some(live) = view
            .live
            .get_mut(id)
            .filter(|live| live.host.as_ref().is_none_or(|host| !host.has_exited()))
        {
            if recover_manager {
                queue_manager_recovery(&live.delivery, id, &mut live.recovery_queued)?;
            }
            return Ok(());
        }
        view.live.remove(id);
        let (role, scope) = if let Some(n) = view.requirements.iter().find(|n| n.id == id) {
            ("n", n.path.as_str())
        } else if let Some(label) = ws.nmk.managers.get(id) {
            ("m", label.as_str())
        } else if let Some(worker) = ws.nmk.workers.get(id) {
            ("k", worker.label.as_str())
        } else {
            return Err("Unknown NMK node".into());
        };
        let kind = ws.nmk.provider(id, ws.agent_kind);
        let generation = rand::random::<u128>();
        let token = format!("{:032x}", rand::random::<u128>());
        let mut env: std::collections::HashMap<_, _> =
            self.network_settings.env_vars().into_iter().collect();
        env.insert("GSDV_NMK_ROLE".into(), role.into());
        env.insert("GSDV_NMK_TOKEN".into(), token.clone());
        let mut role_prompt = format!(
            "Your gsdv workflow role is {role}. Node ID: {id}. Scope: {scope}.\nThe running gsdv supplied the current gsdv-wf-view instructions below. Follow them directly. Use the executable in GSDV_BIN for the gsdv commands below so they address this workspace: \"$GSDV_BIN\" nmk list.\n{}",
            include_str!("../../assets/skills/gsdv-wf-view/SKILL.md")
        );
        // An offline N can already own unanswered questions. Supply context on startup without
        // synthesizing a user turn or waking an unopened requirement.
        if role == "n" {
            for (decision_id, decision) in &ws.nmk.decisions {
                if decision.source_n == id && ws.nmk.decision_pending(decision) {
                    role_prompt.push_str(&format!(
                        "\nPending user decision {decision_id} for {}: {}",
                        decision.change_id, decision.question
                    ));
                }
            }
            for (change_id, change) in &ws.nmk.changes {
                if change.source_n == id
                    && let Some(review) = change.pending_review()
                {
                    role_prompt.push_str(&format!(
                        "\nAwaiting human acceptance of {change_id}, round {}: {}",
                        review.round, review.summary
                    ));
                }
            }
        }
        let mut metadata = TerminalWorkspaceMetadata::from_workspace(ws);
        let config = ws.nmk.agent_config(id);
        metadata.name = scope.to_owned();
        metadata.agent_id = id.to_owned();
        metadata.agent_kind = kind;
        metadata.session_id = ws.nmk.session(id, kind).map(str::to_owned);
        metadata.agent_model = Some(ws.nmk.agent_model(id, kind).to_owned());
        metadata.agent_model_provider = (kind == AgentKind::Codex)
            .then(|| ws.nmk.agent_codex_model_provider(id, &self.agent_launch))
            .flatten();
        metadata.agent_effort = Some("high".into());
        metadata.agent_fast_mode = (kind == AgentKind::Codex).then_some(true);
        metadata.agent_work_dir = config.work_dir.clone();
        metadata.helix_work_dir = config.helix_work_dir.clone();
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
        let delivery = NativeDelivery::spawn(
            self.background_runtime.handle(),
            cwd.clone(),
            env.clone(),
            self.workspace_store_paused.subscribe(),
            role == "m",
            move |error| {
                let _ = tx.send(AppEvent::NmkTerminalError(
                    error_path.clone(),
                    node.clone(),
                    generation,
                    error,
                ));
            },
        );
        let mut recovery_queued = false;
        if recover_manager {
            // Reserve the first delivery before registration can release new peer messages.
            queue_manager_recovery(&delivery, id, &mut recovery_queued)?;
        }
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
        let launch = self.background_runtime.spawn(async move {
            if (is_manager || discard_parked_worker_messages)
                && kind == AgentKind::Codex
                && let Some(session) = metadata.session_id.as_deref()
            {
                // Codex can claim old turns as soon as its session opens. M recovers from
                // the ledger. A parked K had finished its assignments, so preserve only
                // its own pending input and deliver the new assignment after registration.
                let cleanup = tokio::time::timeout(
                    std::time::Duration::from_secs(10),
                    clear_codex_queue(
                        &cwd,
                        &env,
                        session,
                        if discard_parked_worker_messages {
                            QueueCleanup::ParkedWorker
                        } else {
                            QueueCleanup::ManagerRecovery
                        },
                    ),
                )
                .await
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Codex queue cleanup timed out")));
                if let Err(error) = cleanup {
                    if is_manager {
                        let _ = tx.send(AppEvent::NmkTerminalSpawned(
                            launch_path,
                            launch_id,
                            generation,
                            Err(format!("Could not clear the manager queue: {error:#}")),
                        ));
                        return;
                    }
                    // The assignment is already recorded. The K role checks it before working
                    // even if this Codex queue API is unavailable.
                    log::warn!(
                        "Could not clear the parked worker queue for {launch_id}: {error:#}"
                    );
                }
            }
            let _ = handle.clone().spawn_blocking(move || {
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
            });
        });
        view.live.insert(
            id,
            LiveNode {
                host: None,
                input: Vec::new(),
                delivery,
                active_assignments: BTreeMap::new(),
                token,
                generation,
                kind,
                busy: false,
                recovery_queued,
                launch,
            },
        );
        Ok(())
    }

    /// Inject submitted text independently of the composer, e.g. an M dispatch starts its K.
    pub(super) fn nmk_deliver(
        &mut self,
        index: usize,
        target: &str,
        text: &str,
    ) -> Result<crate::gui::nmk_native_delivery::DeliveryReceipt, String> {
        self.nmk_deliver_with_queue_reset(index, target, text, false)
    }

    /// Queue peer input, optionally removing stale workflow messages before a parked K resumes.
    /// Example: K2 receives its new assignment after its saved Codex session registers.
    pub(super) fn nmk_deliver_with_queue_reset(
        &mut self,
        index: usize,
        target: &str,
        text: &str,
        discard_parked_worker_messages: bool,
    ) -> Result<crate::gui::nmk_native_delivery::DeliveryReceipt, String> {
        if *self.workspace_store_paused.borrow() {
            return Err(crate::gui::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        if self.workspaces[index].nmk.environment_pause.is_some() {
            return Err(environment::PAUSED.into());
        }
        let path = self.workspaces[index].path.clone();
        if target.starts_with("n-")
            && !self
                .nmk_views
                .get(&path)
                .is_some_and(|v| v.live.contains_key(target))
        {
            return Err("Requirement agent has not been opened".into());
        }
        self.start_nmk_node_with_queue_reset(index, target, discard_parked_worker_messages)?;
        let receipt = self.nmk_views[&path].live[target]
            .delivery
            .send(text.to_owned())?;
        if let Some(receipts) = &mut self.nmk_delivery_receipts {
            receipts.push(receipt.clone());
        }
        Ok(receipt)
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
