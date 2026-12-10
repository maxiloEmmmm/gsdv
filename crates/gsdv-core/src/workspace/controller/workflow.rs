use super::*;
/// 新 Workflow Agent 首次启动后自动发送的固定提示词模板；`$path` 会替换为逻辑路径。
pub const WORKFLOW_AGENT_BOOTSTRAP_PROMPT_TEMPLATE: &str =
    "当前gsdv-wf 关注的路径是$path,请你对它进行综合的评估, 简短的回答概况";

/// Shared workflow operations for a workspace event loop.
pub trait WorkflowActions: WorkspaceHost {
    /// 判断目标自身或任一后代是否存在 Busy Workflow Agent。
    ///
    /// 适用场景：Outline/Quick Modal 状态标签；上级自身没有 Agent 也会冒泡。例：Step Busy -> Repo Busy。
    fn workflow_selection_is_busy(
        &self,
        tree: &WorkflowTree,
        selection: &WorkflowSelectionTarget,
    ) -> bool {
        let Some(binding) = crate::workflow::workflow_agent_binding(tree, selection) else {
            return false;
        };
        self.workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.data)
            .into_iter()
            .flat_map(|workspace| workspace.subagents.iter())
            .filter(|agent| agent.activity == WorkspaceActivity::Busy)
            .filter_map(|agent| agent.workflow_target.as_ref())
            .any(|busy| {
                if busy.repo_path != binding.target.repo_path
                    || busy.repo_id != binding.target.repo_id
                {
                    return false;
                }
                match binding.target.kind {
                    data::WorkflowAgentTargetKind::Repo => true,
                    data::WorkflowAgentTargetKind::Project => {
                        busy.project_id == binding.target.project_id
                    }
                    data::WorkflowAgentTargetKind::Task => {
                        busy.project_id == binding.target.project_id
                            && busy.task_id == binding.target.task_id
                    }
                    data::WorkflowAgentTargetKind::Step => busy == &binding.target,
                    // NMK-only kind; never bound to a Workflow Agent.
                    data::WorkflowAgentTargetKind::Workspace => false,
                }
            })
    }
    /// 在 Workflow Agent 首次 host 创建成功后发送且只发送一次固定提示词。
    ///
    /// 适用场景：新建且未 resume 的 Agent；已有 session 不发送。例：pending + task path -> paste + submit。
    fn submit_workflow_agent_bootstrap(&mut self, key: &TerminalSpawnKey) {
        if key.kind != TerminalSurfaceKind::Agent {
            return;
        }
        let AgentSlotId::Subagent(id) = &key.agent_slot else {
            return;
        };
        let Some(index) = self.workspace.slot_index(key.ws) else {
            return;
        };
        let pending = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|workspace| {
                workspace
                    .subagents
                    .iter()
                    .find(|agent| agent.id == *id && agent.workflow_target.is_some())
                    .filter(|agent| agent.bootstrap_pending && agent.session_id.is_none())
                    .and_then(|agent| {
                        Some((
                            agent.workflow_sidecar_path.clone()?,
                            agent.workflow_target.clone()?,
                        ))
                    })
            });
        let Some((sidecar_path, target)) = pending else {
            return;
        };
        let path = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .and_then(|state| state.tree.as_ref())
            .and_then(|tree| workflow_agent_logical_path(tree, &target));
        let Some(path) = path else {
            return;
        };
        let prompt = WORKFLOW_AGENT_BOOTSTRAP_PROMPT_TEMPLATE.replace("$path", &path);
        let Some(host) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.terminals)
            .and_then(|hosts| hosts.agents.get_mut(&key.agent_slot))
            .and_then(|slot| slot.host.as_mut())
        else {
            return;
        };
        if !host.ready_for_remote_input() || host.submit_remote_text(&prompt).is_err() {
            return;
        }
        if let Some(agent) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            .and_then(|workspace| workspace.subagents.iter_mut().find(|agent| agent.id == *id))
        {
            agent.bootstrap_pending = false;
        }
        self.request_workflow_agent_sidecar_save(index, sidecar_path);
    }
    /// 在 terminal runtime 更新后重试尚未发送的 Workflow Agent 首次提示词。
    ///
    /// 适用场景：Codex 冷启动时 composer 晚于 PTY 建立。例：首个可输入帧 -> 原子发送提示词与 Enter。
    fn submit_workflow_agent_bootstrap_for_terminal(&mut self, terminal_id: u64) {
        let Some((index, agent_slot)) = self.agent_terminal_slot_by_id(terminal_id) else {
            return;
        };
        let Some(workspace_path) = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .map(|workspace| workspace.path.clone())
        else {
            return;
        };
        self.submit_workflow_agent_bootstrap(&TerminalSpawnKey {
            ws: self.workspace.slots[index].id,
            workspace_path,
            kind: TerminalSurfaceKind::Agent,
            agent_slot,
        });
    }
    /// 打开目标已有 Workflow Agent，或复用 AddSubagent 面板创建它。
    ///
    /// 适用场景：Repo/Project/Task/Step 右键 Agent。例：已有记录 -> 右侧直接显示。
    fn request_workflow_agent(&mut self, ctx: &Self::Context, target: WorkflowSelectionTarget) {
        let index = self.active_workspace();
        let binding = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .and_then(|state| state.tree.as_ref())
            .and_then(|tree| crate::workflow::workflow_agent_binding(tree, &target));
        let Some(binding) = binding else {
            return;
        };
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            state.selected = Some(target.clone());
        }
        let existing = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .and_then(|workspace| {
                workspace
                    .subagents
                    .iter()
                    .find(|agent| agent.workflow_target.as_ref() == Some(&binding.target))
                    .map(|agent| agent.id.clone())
            });
        if let Some(id) = existing {
            if let Some(state) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.workflow)
            {
                state.active_agent_target = Some(binding.target);
            }
            if let Some(tab) = self
                .workspace
                .slots
                .get_mut(index)
                .map(|slot| &mut slot.outline_tab)
            {
                *tab = OutlinePanelTab::Workflow;
            }
            self.set_workspace_mode(index, CenterMode::Editor);
            self.ensure_agent_terminal_host(ctx, index, &AgentSlotId::Subagent(id));
            self.request_app_repaint();
            return;
        }
        let agent_kind = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .map(|workspace| workspace.agent_kind)
            .unwrap_or(self.default_agent_kind);
        self.pending_workflow_agent_binding =
            Some((self.workspace.slots[index].id, binding.clone()));
        self.set_active_app_dialog(Some(AppDialog::AddSubagent {
            index,
            column_id: "main".to_string(),
            name: binding.label,
            agent_kind,
            agent_model: String::new(),
            agent_model_provider: String::new(),
            model_providers: data::load_codex_model_provider_names(),
            agent_effort: String::new(),
            agent_fast_mode: None,
            agent_work_dir: String::new(),
            helix_work_dir: String::new(),
            session_id: String::new(),
        }));
    }
    /// 创建不进入普通 Agent 网格的 Workflow Agent 并启动现有 terminal host。
    ///
    /// 适用场景：AddSubagent 面板带 pending Workflow binding 提交。例：Task -> task sidecar + host。
    #[allow(clippy::too_many_arguments)]
    fn add_workflow_agent(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        binding: WorkflowAgentBinding,
        name: String,
        agent_kind: AgentKind,
        agent_model: Option<String>,
        agent_model_provider: Option<String>,
        agent_effort: Option<String>,
        agent_fast_mode: Option<bool>,
        agent_work_dir: Option<PathBuf>,
        helix_work_dir: Option<PathBuf>,
        session_id: Option<String>,
    ) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        if workspace
            .subagents
            .iter()
            .any(|agent| agent.workflow_target.as_ref() == Some(&binding.target))
        {
            return;
        }
        let mut agent = data::new_subagent(
            &workspace.path,
            name,
            agent_kind,
            agent_model,
            agent_model_provider,
            agent_effort,
            agent_fast_mode,
            agent_work_dir,
            helix_work_dir,
            session_id.clone(),
        );
        let agent_scope = crate::workflow::workflow_agent_workspace_scope(&workspace.path);
        let id = crate::workflow::workflow_agent_runtime_id(&agent_scope, &binding.target);
        agent.id = id.clone();
        agent.agent_id = id.clone();
        agent.workflow_target = Some(binding.target.clone());
        agent.workflow_sidecar_path = Some(binding.sidecar_path.clone());
        agent.bootstrap_pending = session_id.is_none();
        workspace.subagents.push(agent);
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            state.selected = Some(binding.selection.clone());
            state.active_agent_target = Some(binding.target);
        }
        if let Some(tab) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.outline_tab)
        {
            *tab = OutlinePanelTab::Workflow;
        }
        self.set_workspace_mode(index, CenterMode::Editor);
        if let Some(states) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.busy_watchdogs)
        {
            states.entry(AgentSlotId::Subagent(id.clone())).or_default();
        }
        self.request_workflow_agent_sidecar_save(index, binding.sidecar_path);
        self.ensure_agent_terminal_host(ctx, index, &AgentSlotId::Subagent(id));
        self.request_app_repaint();
    }
    /// 把指定 Workflow sidecar 的当前内存快照交给后台 writer。
    ///
    /// 适用场景：创建、session 更新、配置变更与销毁；AppEvent drain 不做 IO。
    /// 例：内存快照 -> atomic file。
    fn request_workflow_agent_sidecar_save(&mut self, index: usize, sidecar_path: PathBuf) {
        let Some(workspace) = self.workspace.slots.get(index).map(|slot| &slot.data) else {
            return;
        };
        let workspace_path = workspace.path.clone();
        let key = (workspace_path.clone(), sidecar_path);
        let agents = workspace.subagents.clone();
        let should_start = match self.workflow_agent_sidecar_saves.get_mut(&key) {
            Some(state) => {
                state.workspace_path = workspace_path;
                state.agents = agents;
                state.revision = state.revision.saturating_add(1);
                !state.in_flight
            }
            None => {
                self.workflow_agent_sidecar_saves.insert(
                    key.clone(),
                    WorkflowAgentSidecarSaveState {
                        workspace_path,
                        agents,
                        revision: 1,
                        in_flight: false,
                    },
                );
                true
            }
        };
        if should_start {
            self.start_workflow_agent_sidecar_save(key);
        }
    }
    /// 启动一个 sidecar 当前最新快照的后台写入。
    ///
    /// 适用场景：首次 dirty 或上一代写完后仍有更新。例：revision 2 等 revision 1 完成后启动。
    fn start_workflow_agent_sidecar_save(&mut self, key: (PathBuf, PathBuf)) {
        let Some(state) = self.workflow_agent_sidecar_saves.get_mut(&key) else {
            return;
        };
        if state.in_flight {
            return;
        }
        state.in_flight = true;
        let (workspace_path, sidecar_path) = key;
        let agents = state.agents.clone();
        let revision = state.revision;
        let tx = self.events.clone();

        let repaint_ctx = self.app_repaint_ctx.as_ref().map(|ctx| self.wake(ctx));
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let task_workspace = workspace_path.clone();
            let task_sidecar = sidecar_path.clone();
            let result = crate::task::spawn_blocking(move || {
                crate::workflow::save_local_workflow_agent_sidecar(
                    &task_workspace,
                    &task_sidecar,
                    &agents,
                )
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            let _ = tx.send(AppEvent::WorkflowAgentSidecarSaved {
                workspace_path,
                sidecar_path,
                revision,
                result,
            });
            if let Some(ctx) = repaint_ctx.as_ref() {
                ctx.request_repaint();
            }
        });
    }
    /// 消费一次 sidecar 写入结果，并在期间又变脏时启动下一代。
    ///
    /// 适用场景：后台 writer AppEvent。例：revision 1 完成但 latest=3 -> 直接写 revision 3。
    fn finish_workflow_agent_sidecar_save(
        &mut self,
        workspace_path: PathBuf,
        sidecar_path: PathBuf,
        revision: u64,
    ) -> bool {
        let key = (workspace_path, sidecar_path);
        let Some(state) = self.workflow_agent_sidecar_saves.get_mut(&key) else {
            return false;
        };
        state.in_flight = false;
        let restart = state.revision > revision;
        if restart {
            // 快照自带 workspace 路径：即使 workspace 已关闭也写完最新一代。
            self.start_workflow_agent_sidecar_save(key);
        } else {
            self.workflow_agent_sidecar_saves.remove(&key);
        }
        !restart
    }
    /// 返回一个运行时 Agent 槽位对应的 Workflow sidecar。
    ///
    /// 适用场景：复用普通 Agent 设置菜单后选择正确 persistence writer。例：普通 subagent -> None。
    fn workflow_agent_sidecar_for_slot(&self, index: usize, slot: &AgentSlotId) -> Option<PathBuf> {
        let AgentSlotId::Subagent(id) = slot else {
            return None;
        };
        self.workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)?
            .subagents
            .iter()
            .find(|agent| agent.id == *id && agent.workflow_target.is_some())?
            .workflow_sidecar_path
            .clone()
    }
    /// 按 Agent 类型把配置变化写入普通 store 或 Workflow sidecar。
    ///
    /// 适用场景：Switch/Model/Effort/Workdir 等复用菜单。例：WF slot -> 只写分层 JSON。
    fn persist_agent_slot_change(&mut self, index: usize, slot: &AgentSlotId) {
        if let Some(sidecar_path) = self.workflow_agent_sidecar_for_slot(index, slot) {
            self.request_workflow_agent_sidecar_save(index, sidecar_path);
        } else {
            self.persist_workspaces();
        }
    }
    /// 销毁一个 Workflow Agent：先断开 host，再删除关联记录并写回 sidecar。
    ///
    /// 适用场景：右键 Destroy Agent 与 Workflow 级联删除。例：Step Agent -> host exit + JSON record removed。
    fn destroy_workflow_agent(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        target: &data::WorkflowAgentTarget,
    ) {
        self.destroy_workflow_agent_targets(ctx, index, &BTreeSet::from([target.clone()]));
    }
    /// 批量销毁目标集合，确保同一 sidecar 只写一次最终快照。
    ///
    /// 适用场景：删除 Project/Task 与 Merge Steps。例：三个 Step Agent -> 一次 task sidecar 写回。
    fn destroy_workflow_agent_targets(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        targets: &BTreeSet<data::WorkflowAgentTarget>,
    ) {
        if targets.is_empty() {
            return;
        }
        let removed = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .map(|workspace| {
                workspace
                    .subagents
                    .iter()
                    .filter(|agent| {
                        agent
                            .workflow_target
                            .as_ref()
                            .is_some_and(|target| targets.contains(target))
                    })
                    .map(|agent| {
                        (
                            agent.id.clone(),
                            agent.workflow_sidecar_path.clone(),
                            agent.workflow_target.clone(),
                        )
                    })
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let sidecars = removed
            .iter()
            .filter_map(|(_, path, _)| path.clone())
            .collect::<BTreeSet<_>>();
        for (id, _, _) in &removed {
            self.remove_subagent(ctx, index, id);
        }
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
            && state
                .active_agent_target
                .as_ref()
                .is_some_and(|target| targets.contains(target))
        {
            state.active_agent_target = None;
        }
        for sidecar_path in sidecars {
            self.request_workflow_agent_sidecar_save(index, sidecar_path);
        }
    }
    /// 返回一次 Workflow mutation 成功后必须销毁的稳定 Agent 目标。
    ///
    /// 适用场景：文件修改成功后再清理关联，失败不误杀 Agent。例：Merge -> 所有参与 Step target。
    fn workflow_agent_targets_removed_by_mutation(
        &self,
        index: usize,
        request: &WorkflowMutationRequest,
    ) -> BTreeSet<data::WorkflowAgentTarget> {
        let Some(tree) = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .and_then(|state| state.tree.as_ref())
        else {
            return BTreeSet::new();
        };
        let mut removed = BTreeSet::new();
        match request {
            WorkflowMutationRequest::DeleteProject { project_path } => {
                if let Some((owner, project)) = workflow_trees(tree).find_map(|owner| {
                    owner.projects.iter().find_map(|project| {
                        (project.root_path.parent() == Some(project_path.as_path()))
                            .then_some((owner, project))
                    })
                }) {
                    for agent in self
                        .workspace
                        .slots
                        .get(index)
                        .map(|slot| &slot.data)
                        .into_iter()
                        .flat_map(|workspace| workspace.subagents.iter())
                    {
                        if let Some(target) = agent.workflow_target.as_ref()
                            && target.repo_path == owner.repo_path
                            && target.repo_id == owner.id
                            && target.project_id.as_deref() == Some(project.id.as_str())
                        {
                            removed.insert(target.clone());
                        }
                    }
                }
            }
            WorkflowMutationRequest::DeleteTask { task_path } => {
                if let Some((owner, project, task)) = workflow_trees(tree).find_map(|owner| {
                    owner.projects.iter().find_map(|project| {
                        project
                            .tasks
                            .iter()
                            .find(|task| task.path == *task_path)
                            .map(|task| (owner, project, task))
                    })
                }) {
                    for agent in self
                        .workspace
                        .slots
                        .get(index)
                        .map(|slot| &slot.data)
                        .into_iter()
                        .flat_map(|workspace| workspace.subagents.iter())
                    {
                        if let Some(target) = agent.workflow_target.as_ref()
                            && target.repo_path == owner.repo_path
                            && target.repo_id == owner.id
                            && target.project_id.as_deref() == Some(project.id.as_str())
                            && target.task_id.as_deref() == Some(task.id.as_str())
                        {
                            removed.insert(target.clone());
                        }
                    }
                }
            }
            WorkflowMutationRequest::DeleteStep {
                task_path,
                step_path,
            } => {
                let selection = WorkflowSelectionTarget::Step {
                    task_path: task_path.clone(),
                    step_path: step_path.clone(),
                };
                if let Some(binding) = crate::workflow::workflow_agent_binding(tree, &selection) {
                    removed.insert(binding.target);
                }
            }
            WorkflowMutationRequest::MergeSteps {
                task_path,
                step_paths,
                ..
            } => {
                for step_path in step_paths {
                    let selection = WorkflowSelectionTarget::Step {
                        task_path: task_path.clone(),
                        step_path: step_path.clone(),
                    };
                    if let Some(binding) = crate::workflow::workflow_agent_binding(tree, &selection)
                    {
                        removed.insert(binding.target);
                    }
                }
            }
            _ => {}
        }
        removed
    }
    /// 判断 workflow 后台结果是否仍属于当前 workspace。
    ///
    /// 适用场景：切换 workspace 目录后丢弃旧结果。例：`same path -> true`。
    fn workflow_request_identity_matches(&self, index: usize, workspace_path: &Path) -> bool {
        self.workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .is_some_and(|workspace| workspace.path == workspace_path)
    }
    /// 返回指定 workspace 切回 workflow 时要恢复的 task 工作台目标。
    fn workflow_task_surface_target_to_restore_for(
        &self,
        index: usize,
    ) -> Option<WorkflowSelectionTarget> {
        let state = self.workspace.slots.get(index).map(|slot| &slot.workflow)?;
        state
            .last_task_surface_target
            .clone()
            .or_else(|| first_workflow_task_target(state.tree.as_ref()?))
    }
    /// 请求刷新指定 workspace 的 workflow tree；还没有仓库清单时先扫描。
    fn request_workflow_tree_refresh(&mut self, ctx: &Self::Context, index: usize) {
        let scan = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.workflow)
            .is_some_and(|state| state.repos.is_none());
        self.request_workflow_tree_refresh_with_scan(ctx, index, scan);
    }
    /// 按指定扫描策略请求 workflow tree 刷新。
    ///
    /// 适用场景：首次 / 手动扫描发现仓库，其余刷新复用缓存的仓库清单。加载中再来的请求不丢：记下，
    /// 加载完再来一次（spec 提交后的刷新因此不会丢）。
    /// 例：`scan=false + 缓存 [core/a, svc/b] -> 只读这两个仓库的规格`。
    fn request_workflow_tree_refresh_with_scan(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        scan_sub_workflows: bool,
    ) {
        let Some(slot) = self.workspace.slots.get_mut(index) else {
            return;
        };
        let state = &mut slot.workflow;
        if state.loading {
            let again = state.reload_after_load.unwrap_or(false) || scan_sub_workflows;
            state.reload_after_load = Some(again);
            return;
        }
        state.loading = true;
        state.load_error = None;
        let repos = state.repos.clone().filter(|_| !scan_sub_workflows);
        // 不论视图、不论引擎，需求树都从规格检出加载（O-19）：仓库目录切分支不影响树与交接。
        let engaged = slot
            .nmk
            .as_ref()
            .map(crate::workspace::nmk::WorkspaceNodes::engine)
            == Some(crate::workspace::nmk_entry::EngineStage::Ready);
        let nmk = Some(crate::workflow_load::NmkLoad {
            engaged,
            dir: crate::nmk_worktree::workspace_dir(&slot.data.path),
            legacy: slot.data.nmk.legacy_defaults(),
        });
        let request = crate::workflow_load::LoadRequest {
            workspace: slot.data.path.clone(),
            repos,
            nmk,
        };
        self.spawn_workflow_tree_load_task(ctx, index, request);
    }
    /// 后台加载 workflow tree：git 同步规格检出在 async 里，读文件在 spawn_blocking 里，结果回投
    /// `AppEvent::WorkflowTreeLoaded`。
    fn spawn_workflow_tree_load_task(
        &self,
        ctx: &Self::Context,
        index: usize,
        request: crate::workflow_load::LoadRequest,
    ) {
        let ws = self.workspace.slots[index].id;
        let tx = self.events.clone();
        let repaint_ctx = self.wake(ctx);

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let workspace_path = request.workspace.clone();
            let loaded = crate::workflow_load::load(request).await;
            let (requirements, graph) = match &loaded.tree {
                Ok(tree) => {
                    // 不属于任何仓库的顶层规格不参与 NMK（投影与图都只看仓库里的树）。
                    let nmk_tree = crate::workflow_load::nmk_tree(tree, &loaded.repos);
                    (
                        crate::nmk_model::nmk_requirements(&nmk_tree, &loaded.repos),
                        crate::spec_graph::Graph::build(
                            crate::workflow::workflow_trees(&nmk_tree),
                            &loaded.repos,
                        ),
                    )
                }
                Err(_) => (Vec::new(), Default::default()),
            };
            let _ = tx.send(AppEvent::WorkflowTreeLoaded {
                requirements,
                repos: loaded.repos,
                graph: std::sync::Arc::new(graph),
                origin_heads: std::sync::Arc::new(loaded.origin_heads),
                spec_branches: std::sync::Arc::new(loaded.spec_branches),
                sources: std::sync::Arc::new(loaded.sources),
                notices: loaded.notices,
                ws,
                workspace_path,
                scanned_sub_workflows: loaded.scanned,
                result: loaded.tree,
            });
            repaint_ctx.request_repaint();
        });
    }
    /// 应用 workflow tree 加载结果；加载期间又有刷新请求时再来一次。
    fn apply_workflow_tree_loaded(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        outcome: WorkflowLoadOutcome,
        result: Result<WorkflowTree, String>,
    ) {
        if !self.workflow_request_identity_matches(index, &workspace_path) {
            return;
        }
        let result = result.inspect(|tree| {
            self.merge_loaded_workflow_agents(index, tree);
        });
        let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        else {
            return;
        };
        state.loading = false;
        // 仓库清单只由加载结果写入（单一所有者）；扫描过或之前没有时更新缓存。
        if outcome.scanned || state.repos.is_none() {
            state.repos = Some(outcome.repos);
        }
        state.sources = outcome.sources;
        // The UI shows every notice; the log gets each once while it lasts, not per load
        // (a workspace reloads several times in a few seconds on start).
        for notice in outcome
            .notices
            .iter()
            .filter(|notice| !state.notices.contains(notice))
        {
            log::warn!("workflow load {}: {notice}", workspace_path.display());
        }
        state.notices = outcome.notices;
        let reload = state.reload_after_load.take();
        let mut pending_target = None;
        let mut pending_target_mode = WorkflowTargetOpenMode::Workspace;
        match result {
            Ok(tree) => {
                let project_keys: BTreeSet<String> = workflow_trees(&tree)
                    .flat_map(|tree| {
                        tree.projects
                            .iter()
                            .map(|project| workflow_project_state_key(tree, &project.key))
                    })
                    .collect();
                let pending_task_restore = state.pending_task_restore_after_load.take();
                state
                    .collapsed_project_keys
                    .retain(|key| project_keys.contains(key));
                state.tree = Some(tree);
                state.load_error = None;
                pending_target = state.pending_target_after_save.take();
                if pending_target.is_some() {
                    pending_target_mode = state
                        .pending_target_after_save_mode
                        .take()
                        .unwrap_or(WorkflowTargetOpenMode::Workspace);
                }
                if pending_target.is_none()
                    && let Some(open_mode) = pending_task_restore
                {
                    pending_target = self.workflow_task_surface_target_to_restore_for(index);
                    pending_target_mode = open_mode;
                }
            }
            Err(error) => {
                state.tree = None;
                state.load_error = Some(error);
            }
        }
        if let Some(target) = pending_target {
            self.open_workflow_target_now_with_mode(ctx, target, pending_target_mode);
        }
        if let Some(scan) = reload {
            self.request_workflow_tree_refresh_with_scan(ctx, index, scan);
        }
    }
    /// 规格检出里装着 `path` 的那个仓库：(仓库绝对路径, 检出, 规格分支)；不在任何检出里时 None。
    ///
    /// 适用场景：编辑器保存 / 增删改之后决定要不要提交到规格分支。
    /// 例：`<store>/nmk/<ws>/spec/a-1a2b3c4d/gsdv-spec/ps/x/root.md` -> `(/w/svc/a, 检出, "main")`。
    fn spec_checkout_for_path(
        &self,
        index: usize,
        path: &Path,
    ) -> Option<(PathBuf, crate::spec_source::Checkout, String)> {
        let slot = self.workspace.slots.get(index)?;
        let absolute = slot.data.path.join(path);
        slot.workflow
            .sources
            .iter()
            .find_map(|(rel, source)| match source {
                crate::workflow_load::SpecSource::Checkout { checkout, branch }
                    if checkout.contains(&absolute) =>
                {
                    let repo = if rel.as_os_str().is_empty() {
                        slot.data.path.clone()
                    } else {
                        slot.data.path.join(rel)
                    };
                    Some((repo, checkout.clone(), branch.clone()))
                }
                _ => None,
            })
    }
    /// 普通 Markdown 编辑器保存的文件在规格检出里时，以用户身份提交到规格分支（结果经事件回投）。
    ///
    /// 适用场景：NMK 工作区里打开 root.md / project root.md 保存之后。例：保存检出里的 root.md -> 一次提交。
    fn commit_spec_checkout_after_save(&mut self, index: usize, path: &Path) {
        let Some((repo, checkout, branch)) = self.spec_checkout_for_path(index, path) else {
            return;
        };
        let ws = self.workspace.slots[index].id;
        let workspace_path = self.workspace.slots[index].data.path.clone();
        let tx = self.events.clone();
        let repaint = self.app_repaint_ctx.as_ref().map(|ctx| self.wake(ctx));
        let message = spec_checkout_message(&checkout, path);
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::spec_source::commit_checkout(&repo, &checkout, &branch, &message)
                .await
                .map_err(|error| format!("{error:#}"));
            let _ = tx.send(AppEvent::SpecCheckoutCommitted {
                ws,
                workspace_path,
                result,
            });
            if let Some(ctx) = repaint {
                ctx.request_repaint();
            }
        });
    }
    /// 应用编辑器提交规格检出的结果：失败要可见，成功则重载树。
    fn apply_spec_checkout_committed(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        result: Result<Option<String>, String>,
    ) {
        if !self.workflow_request_identity_matches(index, &workspace_path) {
            return;
        }
        match result {
            Ok(Some(_)) => self.request_workflow_tree_refresh(ctx, index),
            Ok(None) => {}
            Err(error) => self.push_toast(
                format!("已写入规格检出，提交到规格分支失败：{error}"),
                ToastLevel::Error,
            ),
        }
    }
    /// 用 sidecar 快照替换当前 workspace 的 Workflow Agent，同时保留运行态 activity。
    ///
    /// 适用场景：Workflow 刷新或 Remote 重载。例：普通 subagent + 2 个 WF Agent -> 后两者按 target 更新。
    fn merge_loaded_workflow_agents(&mut self, index: usize, tree: &WorkflowTree) {
        let loaded = workflow_trees(tree)
            .flat_map(|tree| tree.agents.iter().cloned())
            .collect::<Vec<_>>();
        let Some(slot) = self.workspace.slots.get_mut(index) else {
            return;
        };
        let (workspace, busy_watchdogs) = (&mut slot.data, &mut slot.busy_watchdogs);
        let existing = workspace
            .subagents
            .iter()
            .filter_map(|agent| Some((agent.workflow_target.clone()?, agent.clone())))
            .collect::<BTreeMap<_, _>>();
        workspace
            .subagents
            .retain(|agent| agent.workflow_target.is_none());
        for mut agent in loaded {
            if let Some(existing) = agent
                .workflow_target
                .as_ref()
                .and_then(|target| existing.get(target))
            {
                let sidecar_path = agent.workflow_sidecar_path.clone();
                agent = existing.clone();
                agent.workflow_sidecar_path = sidecar_path;
            }
            busy_watchdogs
                .entry(AgentSlotId::Subagent(agent.id.clone()))
                .or_default();
            workspace.subagents.push(agent);
        }
    }
    /// 不再询问未保存状态，直接打开 workflow 目标。
    fn open_workflow_target_now(&mut self, ctx: &Self::Context, target: WorkflowSelectionTarget) {
        self.open_workflow_target_now_with_mode(ctx, target, WorkflowTargetOpenMode::Workspace);
    }
    /// 按指定 UI 影响范围直接打开 workflow 目标。
    fn open_workflow_target_now_with_mode(
        &mut self,
        _ctx: &Self::Context,
        target: WorkflowSelectionTarget,
        open_mode: WorkflowTargetOpenMode,
    ) {
        let active_index = self.active_workspace();
        if open_mode == WorkflowTargetOpenMode::QuickModal {
            self.set_active_app_dialog(Some(AppDialog::WorkflowQuickModal));
        }
        if open_mode == WorkflowTargetOpenMode::NmkStep {
            let workspace = self.workspace.slots[active_index].data.path.clone();
            let Some(id) = self
                .workspace
                .nmk_view(&workspace)
                .and_then(|view| {
                    view.requirements
                        .iter()
                        .find(|row| row.markdown_target().as_ref() == Some(&target))
                })
                .map(|row| row.id.clone())
            else {
                return;
            };
            self.workspace.nmk_canvas_action(
                &workspace,
                crate::nmk_canvas::NmkCanvasAction::PreviewStep(Some(id)),
            );
        }
        match target.clone() {
            WorkflowSelectionTarget::WorkspaceRoot { root_path } => {
                if let Some(state) = self
                    .workspace
                    .slots
                    .get_mut(active_index)
                    .map(|slot| &mut slot.workflow)
                {
                    state.selected = Some(target);
                    state.task_editor = None;
                    state.editor = None;
                    clear_workflow_step_selection(state);
                }
                if open_mode == WorkflowTargetOpenMode::Workspace {
                    self.request_open_file(root_path);
                    self.set_workspace_mode(self.active_workspace(), CenterMode::Editor);
                    self.persist_workspaces();
                } else {
                    self.request_app_repaint();
                }
            }
            WorkflowSelectionTarget::Project { root_path } => {
                if let Some(state) = self
                    .workspace
                    .slots
                    .get_mut(active_index)
                    .map(|slot| &mut slot.workflow)
                {
                    state.selected = Some(target);
                    state.task_editor = None;
                    state.editor = None;
                    clear_workflow_step_selection(state);
                }
                if open_mode == WorkflowTargetOpenMode::Workspace {
                    self.request_open_file(root_path);
                    self.set_workspace_mode(self.active_workspace(), CenterMode::Editor);
                    self.persist_workspaces();
                } else {
                    self.request_app_repaint();
                }
            }
            WorkflowSelectionTarget::Task { task_path } => {
                let task_editor = self.reusable_or_fresh_workflow_task_editor(&task_path);
                if let Some(state) = self
                    .workspace
                    .slots
                    .get_mut(active_index)
                    .map(|slot| &mut slot.workflow)
                {
                    state.selected = Some(target);
                    state.last_task_surface_target = Some(WorkflowSelectionTarget::Task {
                        task_path: task_path.clone(),
                    });
                    state.task_editor = task_editor;
                    state.editor = None;
                    clear_workflow_step_selection(state);
                }
                if open_mode == WorkflowTargetOpenMode::Workspace {
                    self.set_workspace_mode(self.active_workspace(), CenterMode::Editor);
                }
                self.request_app_repaint();
            }
            WorkflowSelectionTarget::Step {
                task_path,
                step_path,
            } => {
                if open_mode == WorkflowTargetOpenMode::NmkStep {
                    // Reopening the same fragment keeps any edits still in progress.
                    if self
                        .workspace
                        .slots
                        .get(active_index)
                        .map(|slot| &slot.workflow)
                        .and_then(|state| state.editor.as_ref())
                        .is_some_and(|editor| editor.target == target)
                    {
                        return;
                    }
                }
                let task_editor = self.reusable_or_fresh_workflow_task_editor(&task_path);
                let Some(editor) = self.workflow_editor_for_step(&task_path, &step_path) else {
                    self.push_toast(
                        i18n::text(self.app_language, "Workflow step not found"),
                        ToastLevel::Warning,
                    );
                    return;
                };
                if let Some(state) = self
                    .workspace
                    .slots
                    .get_mut(active_index)
                    .map(|slot| &mut slot.workflow)
                {
                    state.selected = Some(target);
                    state.last_task_surface_target = Some(WorkflowSelectionTarget::Step {
                        task_path: task_path.clone(),
                        step_path: step_path.clone(),
                    });
                    state.task_editor = task_editor;
                    state.editor = Some(editor);
                    set_single_workflow_step_selection(state, &task_path, &step_path);
                }
                if open_mode == WorkflowTargetOpenMode::Workspace {
                    self.set_workspace_mode(self.active_workspace(), CenterMode::Editor);
                }
                self.request_app_repaint();
            }
        }
    }
    /// 优先复用同 task 的未保存编辑器，否则从当前 tree 重建。
    fn reusable_or_fresh_workflow_task_editor(
        &self,
        task_path: &Path,
    ) -> Option<WorkflowTaskEditor> {
        self.workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)
            .and_then(|state| state.task_editor.as_ref())
            .filter(|editor| editor.task_path == task_path)
            .cloned()
            .or_else(|| self.workflow_editor_for_task(task_path))
    }
    /// 从已加载 tree 中查找 task 并构建说明编辑器。
    fn workflow_editor_for_task(&self, task_path: &Path) -> Option<WorkflowTaskEditor> {
        let state = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?;
        let tree = state.tree.as_ref()?;
        workflow_tasks(tree)
            .find(|task| task.path == task_path)
            .map(workflow_task_editor_from_node)
    }
    /// 从已加载 tree 中查找 step 并构建编辑器。
    fn workflow_editor_for_step(
        &self,
        task_path: &Path,
        step_path: &[usize],
    ) -> Option<WorkflowStepEditor> {
        let state = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?;
        let tree = state.tree.as_ref()?;
        for task in workflow_tasks(tree) {
            if task.path == task_path
                && let Some(node) = workflow_step_node_at_path(&task.steps, step_path)
            {
                return Some(workflow_step_editor_from_node(task_path, node));
            }
        }
        None
    }
    /// 保存当前 workflow step 片段。
    fn save_active_workflow_step(
        &mut self,
        ctx: &Self::Context,
        pending_target: Option<WorkflowSelectionTarget>,
    ) {
        self.save_active_workflow_step_with_mode(
            ctx,
            pending_target,
            WorkflowTargetOpenMode::Workspace,
        );
    }
    /// 保存当前 workflow step，并按指定 UI 范围打开后续目标。
    fn save_active_workflow_step_with_mode(
        &mut self,
        ctx: &Self::Context,
        pending_target: Option<WorkflowSelectionTarget>,
        pending_target_mode: WorkflowTargetOpenMode,
    ) {
        let active_workspace = self.active_workspace();
        let Some(slot) = self.workspace.slots.get_mut(active_workspace) else {
            return;
        };
        let (workspace, state) = (&slot.data, &mut slot.workflow);
        let selected = state.selected.clone();
        let Some(task_editor) = state.task_editor.as_mut() else {
            return;
        };
        task_editor.save_error = None;
        if let Some(editor) = state.editor.as_mut() {
            editor.save_error = None;
        }
        state.pending_target_after_save = pending_target;
        state.pending_target_after_save_mode = state
            .pending_target_after_save
            .as_ref()
            .map(|_| pending_target_mode);
        let step_path = state.editor.as_ref().map(|editor| editor.step_path.clone());
        let step_text = state.editor.as_ref().map(|editor| editor.step_text.clone());
        let request = WorkflowSaveRequest {
            task_path: task_editor.task_path.clone(),
            task_text: task_editor.task_text.clone(),
            step_path,
            step_text,
        };
        let path = workspace.path.clone();
        let commit = self.spec_checkout_for_path(active_workspace, &request.task_path);
        self.spawn_workflow_step_save_task(ctx, active_workspace, path, selected, request, commit);
    }
    /// 后台保存 workflow step 片段；文档在规格检出里时随后提交到规格分支（`commit`）。
    fn spawn_workflow_step_save_task(
        &self,
        ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        selected: Option<WorkflowSelectionTarget>,
        request: WorkflowSaveRequest,
        commit: Option<SpecCommitTarget>,
    ) {
        let ws = self.workspace.slots[index].id;
        let tx = self.events.clone();
        let repaint_ctx = self.wake(ctx);

        let target = selected.unwrap_or_else(|| WorkflowSelectionTarget::Task {
            task_path: request.task_path.clone(),
        });
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let task_workspace_path = workspace_path.clone();
            let task_path = task_workspace_path.join(&request.task_path);
            let mut result = crate::task::spawn_blocking(move || {
                crate::workflow::save_workflow_step_editor(&task_workspace_path, request)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            if result.is_ok()
                && let Err(error) = commit_spec_target(commit, &task_path).await
            {
                result = Err(error);
            }
            let _ = tx.send(AppEvent::WorkflowStepSaved {
                ws,
                workspace_path,
                target,
                result,
            });
            repaint_ctx.request_repaint();
        });
    }
    /// 应用 workflow 片段保存结果。
    fn apply_workflow_step_saved(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        target: WorkflowSelectionTarget,
        result: Result<WorkflowSaveSuccess, String>,
    ) {
        if !self.workflow_request_identity_matches(index, &workspace_path) {
            return;
        }
        if result.is_ok() {
            // gsdv 自己写了 spec 文件：立即重载 tree，选中项已切走也一样。
            self.apply_file_changes(
                ctx,
                index,
                FileChanges {
                    workflow: true,
                    ..FileChanges::default()
                },
            );
        }
        let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        else {
            return;
        };
        if state.selected.as_ref() != Some(&target) {
            return;
        }
        let Some(task_editor) = state.task_editor.as_mut() else {
            return;
        };
        match result {
            Ok(saved) => {
                task_editor.saved_task_text = saved.task_text;
                task_editor.save_error = None;
                if let Some(editor) = state.editor.as_mut()
                    && let Some(step_text) = saved.step_text
                {
                    editor.saved_step_text = step_text;
                    editor.save_error = None;
                }
                self.push_toast(
                    i18n::text(self.app_language, "Workflow saved"),
                    ToastLevel::Success,
                );
            }
            Err(error) => {
                task_editor.save_error = Some(error.clone());
                if let Some(editor) = state.editor.as_mut() {
                    editor.save_error = Some(error);
                }
                self.push_toast(
                    i18n::text(self.app_language, "Workflow save failed"),
                    ToastLevel::Error,
                );
            }
        }
    }
    /// 派发 workflow tree 右键菜单文件修改任务。
    fn request_workflow_mutation(&mut self, ctx: &Self::Context, request: WorkflowMutationRequest) {
        let index = self.active_workspace();
        let Some(workspace) = self.workspace.slots.get(index).map(|slot| &slot.data) else {
            return;
        };
        let workspace_path = workspace.path.clone();
        let commit = request
            .path()
            .and_then(|path| self.spec_checkout_for_path(index, path));
        self.spawn_workflow_mutation_task(ctx, index, workspace_path, request, commit);
    }
    /// 后台执行 workflow tree 文件修改；目标在规格检出里时在检出上改，再提交到规格分支（`commit`）。
    fn spawn_workflow_mutation_task(
        &self,
        ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        request: WorkflowMutationRequest,
        commit: Option<SpecCommitTarget>,
    ) {
        let ws = self.workspace.slots[index].id;
        let tx = self.events.clone();
        let repaint_ctx = self.wake(ctx);

        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            // 检出里的路径是绝对路径：改成相对 `<dir>/spec` 再交给只认相对路径的 mutation。
            let (root, request_for_task) = match commit.as_ref().and_then(|(_, checkout, _)| {
                let base = checkout.root.parent()?;
                Some((base.to_path_buf(), request.rebased(base)))
            }) {
                Some(rebased) => rebased,
                None => (workspace_path.clone(), request.clone()),
            };
            let changed = request
                .path()
                .map(|path| workspace_path.join(path))
                .unwrap_or_default();
            let mut result = crate::task::spawn_blocking(move || {
                crate::workflow::apply_workflow_mutation(&root, request_for_task)
            })
            .await
            .unwrap_or_else(|error| Err(error.to_string()));
            if result.is_ok()
                && let Err(error) = commit_spec_target(commit, &changed).await
            {
                result = Err(error);
            }
            let _ = tx.send(AppEvent::WorkflowMutationFinished {
                ws,
                workspace_path,
                request,
                result,
            });
            repaint_ctx.request_repaint();
        });
    }
    /// 应用 workflow tree 文件修改完成后的 UI 状态变化。
    fn apply_workflow_mutation_finished(
        &mut self,
        ctx: &Self::Context,
        index: usize,
        workspace_path: PathBuf,
        request: WorkflowMutationRequest,
        result: Result<(), String>,
    ) {
        if !self.workflow_request_identity_matches(index, &workspace_path) {
            return;
        }
        match result {
            Ok(()) => {
                let removed_targets =
                    self.workflow_agent_targets_removed_by_mutation(index, &request);
                self.destroy_workflow_agent_targets(ctx, index, &removed_targets);
                self.cleanup_after_workflow_mutation(index, &request);
                self.apply_file_changes(
                    ctx,
                    index,
                    FileChanges {
                        outline: true,
                        workflow: true,
                        document: false,
                    },
                );
                self.push_toast(
                    i18n::text(self.app_language, "Workflow updated"),
                    ToastLevel::Success,
                );
            }
            Err(error) => {
                // 写入成功但提交失败时文件已经变了：照样重载，让树与磁盘一致。
                self.request_workflow_tree_refresh(ctx, index);
                self.set_active_app_dialog(Some(AppDialog::Message {
                    title: i18n::text(self.app_language, "Workflow Update Failed").to_string(),
                    message: error,
                }));
            }
        }
    }
    /// 清理 workflow 修改后已经失效的当前选择和文档状态。
    fn cleanup_after_workflow_mutation(&mut self, index: usize, request: &WorkflowMutationRequest) {
        match request {
            WorkflowMutationRequest::RenameProject {
                project_path,
                new_key,
            } => {
                let old_prefix = project_path.clone();
                let project_id = project_path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .and_then(|name| {
                        crate::workflow::split_stable_name(name, crate::workflow::NODE_ID_LEN)
                            .map(|(id, _)| id.to_string())
                    })
                    .unwrap_or_else(|| "project".to_string());
                let new_prefix = project_path
                    .parent()
                    .map(|parent| parent.join(format!("{project_id}.{new_key}")))
                    .unwrap_or_else(|| PathBuf::from(format!("{project_id}.{new_key}")));
                self.rename_workflow_document_prefix(index, &old_prefix, &new_prefix);
                self.rename_workflow_agent_sidecars(index, &old_prefix, &new_prefix);
                if let Some(state) = self
                    .workspace
                    .slots
                    .get_mut(index)
                    .map(|slot| &mut slot.workflow)
                {
                    let old_state_key = workflow_project_state_key_from_path(project_path);
                    let new_state_key = workflow_project_state_key_from_path(&new_prefix);
                    if let (Some(old_state_key), Some(new_state_key)) =
                        (old_state_key, new_state_key)
                        && state.collapsed_project_keys.remove(&old_state_key)
                    {
                        state.collapsed_project_keys.insert(new_state_key);
                    }
                }
            }
            WorkflowMutationRequest::RenameTask { task_path, new_key } => {
                let next_path = workflow_task_path_after_rename(task_path, new_key);
                self.rename_workflow_document_path(index, task_path, &next_path);
            }
            WorkflowMutationRequest::RenameStep {
                task_path,
                step_path,
                ..
            } => {
                self.clear_workflow_editor_for_step_subtree(index, task_path, step_path);
            }
            WorkflowMutationRequest::DeleteProject { project_path } => {
                self.clear_workflow_document_under_prefix(index, project_path);
            }
            WorkflowMutationRequest::DeleteTask { task_path } => {
                self.clear_workflow_document_path(index, task_path);
            }
            WorkflowMutationRequest::DeleteStep {
                task_path,
                step_path,
            } => {
                self.clear_workflow_editor_for_step_subtree(index, task_path, step_path);
            }
            WorkflowMutationRequest::MergeSteps {
                task_path,
                step_paths,
                ..
            } => {
                self.clear_after_workflow_step_merge(index, task_path, step_paths);
            }
            WorkflowMutationRequest::AddStep { task_path, .. } => {
                self.select_newly_added_workflow_step_after_reload(index, task_path);
            }
            WorkflowMutationRequest::InitRoot
            | WorkflowMutationRequest::AddProject { .. }
            | WorkflowMutationRequest::AddTask { .. } => {}
        }
    }
    /// 在 AddStep 刷新 tree 后自动打开新追加的 step。
    fn select_newly_added_workflow_step_after_reload(&mut self, index: usize, task_path: &Path) {
        let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        else {
            return;
        };
        let Some(tree) = state.tree.as_ref() else {
            return;
        };
        let Some(task) = workflow_tasks(tree).find(|task| task.path == task_path) else {
            return;
        };
        state.pending_target_after_save = Some(WorkflowSelectionTarget::Step {
            task_path: task_path.to_path_buf(),
            step_path: vec![task.steps.len()],
        });
        state.pending_target_after_save_mode = Some(WorkflowTargetOpenMode::Workspace);
    }
    /// 重写指向已重命名目录前缀的文档和 workflow 状态路径。
    fn rename_workflow_document_prefix(
        &mut self,
        index: usize,
        old_prefix: &Path,
        new_prefix: &Path,
    ) {
        if let Some(document) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
        {
            rewrite_optional_path_prefix(&mut document.path, old_prefix, new_prefix);
            rewrite_optional_path_prefix(&mut document.loading_path, old_prefix, new_prefix);
        }
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        {
            rewrite_optional_path_prefix(&mut workspace.selected_file, old_prefix, new_prefix);
        }
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            rewrite_workflow_selection_prefix(&mut state.selected, old_prefix, new_prefix);
            if let Some(editor) = state.task_editor.as_mut()
                && let Some(next_task_path) =
                    rewritten_path_prefix(&editor.task_path, old_prefix, new_prefix)
            {
                editor.task_path = next_task_path;
            }
            if let Some(editor) = state.editor.as_mut()
                && let Some(next_task_path) =
                    rewritten_path_prefix(&editor.task_path, old_prefix, new_prefix)
            {
                editor.task_path = next_task_path.clone();
                editor.target = WorkflowSelectionTarget::Step {
                    task_path: next_task_path,
                    step_path: editor.step_path.clone(),
                };
            }
        }
    }
    /// 重写 Project 重命名后 Workflow Agent 的 sidecar 路径并写回最新快照。
    ///
    /// 适用场景：目录已在后台完成 rename；旧 writer 不得重建旧目录。例：`a.old -> a.new`。
    fn rename_workflow_agent_sidecars(
        &mut self,
        index: usize,
        old_prefix: &Path,
        new_prefix: &Path,
    ) {
        let mut sidecars = BTreeSet::new();
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        {
            for agent in workspace
                .subagents
                .iter_mut()
                .filter(|agent| agent.workflow_target.is_some())
            {
                let Some(path) = agent.workflow_sidecar_path.as_ref() else {
                    continue;
                };
                let Some(next) = rewritten_path_prefix(path, old_prefix, new_prefix) else {
                    continue;
                };
                agent.workflow_sidecar_path = Some(next.clone());
                sidecars.insert(next);
            }
        }
        let workspace_path = self
            .workspace
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .map(|workspace| workspace.path.clone());
        self.workflow_agent_sidecar_saves
            .retain(|(workspace, path), _| {
                Some(workspace) != workspace_path.as_ref() || !path.starts_with(old_prefix)
            });
        for sidecar in sidecars {
            self.request_workflow_agent_sidecar_save(index, sidecar);
        }
    }
    /// 重写指向已重命名 task 文件的文档和 workflow 状态路径。
    fn rename_workflow_document_path(&mut self, index: usize, old_path: &Path, new_path: &Path) {
        if let Some(document) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
        {
            rewrite_optional_exact_path(&mut document.path, old_path, new_path);
            rewrite_optional_exact_path(&mut document.loading_path, old_path, new_path);
        }
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        {
            rewrite_optional_exact_path(&mut workspace.selected_file, old_path, new_path);
        }
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            rewrite_workflow_selection_path(&mut state.selected, old_path, new_path);
            if let Some(editor) = state.task_editor.as_mut()
                && editor.task_path == old_path
            {
                editor.task_path = new_path.to_path_buf();
            }
            if let Some(editor) = state.editor.as_mut()
                && editor.task_path == old_path
            {
                editor.task_path = new_path.to_path_buf();
                editor.target = WorkflowSelectionTarget::Step {
                    task_path: new_path.to_path_buf(),
                    step_path: editor.step_path.clone(),
                };
            }
        }
    }
    /// 清理指向某个 step 子树的 workflow 片段编辑器。
    fn clear_workflow_editor_for_step_subtree(
        &mut self,
        index: usize,
        task_path: &Path,
        step_path: &[usize],
    ) {
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            let selected_deleted = state.selected.as_ref().is_some_and(|selected| {
                matches!(
                    selected,
                    WorkflowSelectionTarget::Step {
                        task_path: selected_task_path,
                        step_path: selected_step_path,
                    } if selected_task_path == task_path && selected_step_path.starts_with(step_path)
                )
            });
            let editor_deleted = state.editor.as_ref().is_some_and(|editor| {
                editor.task_path == task_path && editor.step_path.starts_with(step_path)
            });
            if editor_deleted {
                state.editor = None;
            }
            if selected_deleted {
                // 触发条件：删除当前选中的 step 或其父 step。
                // 不能清空 selection：center mode 仍是 Editor，普通 Markdown
                // surface 会接管并打开上一个 selected_file。
                // 保持 task 选中，防止删除 step 后跳到 AGENTS.md 等旧文档。
                state.selected = Some(WorkflowSelectionTarget::Task {
                    task_path: task_path.to_path_buf(),
                });
            }
        }
    }
    /// 清理指向已删除路径前缀的文档和 workflow 状态。
    fn clear_workflow_document_under_prefix(&mut self, index: usize, prefix: &Path) {
        if let Some(document) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
            && document
                .path
                .as_ref()
                .is_some_and(|path| path.starts_with(prefix))
        {
            *document = DocumentState::default();
        }
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            && workspace
                .selected_file
                .as_ref()
                .is_some_and(|path| path.starts_with(prefix))
        {
            workspace.selected_file = None;
        }
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            state.task_editor = None;
            state.editor = None;
            state.selected = None;
        }
    }
    /// 清理指向已删除单文件的文档和 workflow 状态。
    fn clear_workflow_document_path(&mut self, index: usize, path: &Path) {
        if let Some(document) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
            && document.path.as_deref() == Some(path)
        {
            *document = DocumentState::default();
        }
        if let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
            && workspace.selected_file.as_deref() == Some(path)
        {
            workspace.selected_file = None;
        }
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            let selected_deleted = match state.selected.as_ref() {
                Some(WorkflowSelectionTarget::Task { task_path }) => task_path == path,
                Some(WorkflowSelectionTarget::Step { task_path, .. }) => task_path == path,
                Some(WorkflowSelectionTarget::WorkspaceRoot { .. })
                | Some(WorkflowSelectionTarget::Project { .. })
                | None => false,
            };
            if selected_deleted {
                state.task_editor = None;
                state.editor = None;
                state.selected = None;
            }
        }
    }
    /// 返回 workflow 修改 key 在当前 tree 中的校验错误。
    fn workflow_mutation_key_error(&self, request: &WorkflowMutationRequest) -> Option<String> {
        match request {
            WorkflowMutationRequest::InitRoot => None,
            WorkflowMutationRequest::AddProject {
                spec_path,
                project_key,
            } => {
                if let Err(error) = crate::workflow::validate_workflow_key(project_key) {
                    return Some(error);
                }
                self.workflow_project_duplicate_error(spec_path, "", project_key)
            }
            WorkflowMutationRequest::AddTask {
                spec_path,
                project_key,
                task_key,
            } => {
                if let Err(error) = crate::workflow::validate_workflow_key(task_key) {
                    return Some(error);
                }
                let project_path = spec_path.join("ps").join(project_key);
                self.workflow_task_duplicate_error(&project_path, task_key, None)
            }
            WorkflowMutationRequest::AddStep { task_path, key, .. } => {
                let key = match crate::workflow::validate_workflow_step_title(key) {
                    Ok(key) => key,
                    Err(error) => return Some(error),
                };
                self.workflow_step_duplicate_error(task_path, key, None)
            }
            WorkflowMutationRequest::RenameProject {
                project_path,
                new_key,
            } => {
                if let Err(error) = crate::workflow::validate_workflow_key(new_key) {
                    return Some(error);
                }
                let project_key = project_path.file_name()?.to_string_lossy();
                let current_label =
                    crate::workflow::split_stable_name(&project_key, crate::workflow::NODE_ID_LEN)
                        .map(|(_, label)| label)
                        .unwrap_or(&project_key);
                if current_label == new_key.as_str() {
                    return None;
                }
                let spec_path = project_path.parent()?.parent()?;
                self.workflow_project_duplicate_error(spec_path, &project_key, new_key)
            }
            WorkflowMutationRequest::RenameTask { task_path, new_key } => {
                if let Err(error) = crate::workflow::validate_workflow_key(new_key) {
                    return Some(error);
                }
                let current_key = self.workflow_task_key_for_path(task_path)?;
                if current_key == *new_key {
                    return None;
                }
                let project_path = task_path.parent()?;
                self.workflow_task_duplicate_error(project_path, new_key, Some(task_path))
            }
            WorkflowMutationRequest::RenameStep {
                task_path,
                step_path,
                new_key,
            } => {
                let new_key = match crate::workflow::validate_workflow_step_title(new_key) {
                    Ok(new_key) => new_key,
                    Err(error) => return Some(error),
                };
                let current = self.workflow_step_title(task_path, step_path)?;
                if current == new_key {
                    return None;
                }
                self.workflow_step_duplicate_error(task_path, new_key, Some(step_path))
            }
            WorkflowMutationRequest::MergeSteps {
                task_path,
                step_paths,
                title,
            } => {
                let title = match crate::workflow::validate_workflow_step_title(title) {
                    Ok(title) => title,
                    Err(error) => return Some(error),
                };
                if step_paths.len() < 2 {
                    return Some("Select at least two steps to merge".to_string());
                }
                self.workflow_step_duplicate_error_for_merge(task_path, title, step_paths)
            }
            _ => None,
        }
    }
    /// 检查 project key 是否和现有 project 重复。
    fn workflow_project_duplicate_error(
        &self,
        spec_path: &Path,
        current_key: &str,
        key: &str,
    ) -> Option<String> {
        let tree = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?
            .tree
            .as_ref()?;
        workflow_trees(tree)
            .find(|tree| tree.spec_path == spec_path)?
            .projects
            .iter()
            .any(|project| project.key != current_key && project.label == key)
            .then(|| format!("project already exists: {key}"))
    }
    /// 检查 task 是否和同 project 现有 task key 重复。
    fn workflow_task_duplicate_error(
        &self,
        project_path: &Path,
        key: &str,
        exclude_task_path: Option<&Path>,
    ) -> Option<String> {
        let tree = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?
            .tree
            .as_ref()?;
        let project = workflow_projects(tree)
            .find(|project| project.root_path.parent() == Some(project_path))?;
        project
            .tasks
            .iter()
            .any(|task| {
                Some(task.path.as_path()) != exclude_task_path && workflow_task_key(task) == key
            })
            .then(|| format!("task already exists at this level: {key}"))
    }
    /// 检查 step 是否和同级 step key 重复。
    fn workflow_step_duplicate_error(
        &self,
        task_path: &Path,
        key: &str,
        exclude_step_path: Option<&[usize]>,
    ) -> Option<String> {
        let tree = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?
            .tree
            .as_ref()?;
        let task = workflow_tasks(tree).find(|task| task.path == task_path)?;
        task.steps
            .iter()
            .any(|step| exclude_step_path != Some(step.path.as_slice()) && step.title == key)
            .then(|| format!("step already exists at this level: {key}"))
    }
    /// 合并 step 时只检查未参与合并的同名 step。
    fn workflow_step_duplicate_error_for_merge(
        &self,
        task_path: &Path,
        key: &str,
        merged_step_paths: &[Vec<usize>],
    ) -> Option<String> {
        let tree = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?
            .tree
            .as_ref()?;
        let task = workflow_tasks(tree).find(|task| task.path == task_path)?;
        task.steps
            .iter()
            .any(|step| !merged_step_paths.contains(&step.path) && step.title == key)
            .then(|| format!("step already exists at this level: {key}"))
    }
    /// 返回指定 task path 当前对应的 task key。
    fn workflow_task_key_for_path(&self, task_path: &Path) -> Option<String> {
        let tree = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?
            .tree
            .as_ref()?;
        workflow_tasks(tree)
            .find(|task| task.path == task_path)
            .map(workflow_task_key)
    }
    /// 返回指定 step path 当前对应的 step title。
    fn workflow_step_title(&self, task_path: &Path, step_path: &[usize]) -> Option<String> {
        let tree = self
            .workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.workflow)?
            .tree
            .as_ref()?;
        let task = workflow_tasks(tree).find(|task| task.path == task_path)?;
        workflow_step_node_at_path(&task.steps, step_path).map(|step| step.title.clone())
    }
    /// 清理合并 step 后失效的编辑器和多选状态。
    fn clear_after_workflow_step_merge(
        &mut self,
        index: usize,
        task_path: &Path,
        step_paths: &[Vec<usize>],
    ) {
        if let Some(state) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.workflow)
        {
            let selected_merged = state.selected.as_ref().is_some_and(|selected| {
                matches!(
                    selected,
                    WorkflowSelectionTarget::Step {
                        task_path: selected_task_path,
                        step_path,
                    } if selected_task_path == task_path && step_paths.contains(step_path)
                )
            });
            let editor_merged = state.editor.as_ref().is_some_and(|editor| {
                editor.task_path == task_path && step_paths.contains(&editor.step_path)
            });
            if selected_merged {
                state.selected = Some(WorkflowSelectionTarget::Task {
                    task_path: task_path.to_path_buf(),
                });
            }
            if editor_merged {
                state.editor = None;
            }
            clear_workflow_step_selection(state);
        }
    }
}
impl<H: WorkspaceHost> WorkflowActions for H {}

/// 一次 workflow 加载里除树以外、由 workflow 状态保管的结果。
#[derive(Debug, Clone)]
pub struct WorkflowLoadOutcome {
    /// 本次是否扫描了仓库。
    pub scanned: bool,
    /// 本次用到的仓库清单。
    pub repos: std::sync::Arc<crate::workspace_repos::Repos>,
    /// 每个仓库的规格来源。
    pub sources:
        std::sync::Arc<std::collections::BTreeMap<PathBuf, crate::workflow_load::SpecSource>>,
    /// 不致命的加载提示。
    pub notices: Vec<String>,
}

/// 规格检出里的改动要提交到哪里：(仓库绝对路径, 检出, 规格分支)。
pub type SpecCommitTarget = (PathBuf, crate::spec_source::Checkout, String);

/// 编辑器提交检出时的提交说明。例：`<检出>/gsdv-spec/ps/x/root.md` -> `spec(user): edit ps/x/root.md`。
fn spec_checkout_message(checkout: &crate::spec_source::Checkout, path: &Path) -> String {
    let shown = path.strip_prefix(&checkout.work).unwrap_or(path);
    format!("spec(user): edit {}", shown.display())
}

/// 把编辑器写进检出的改动提交到规格分支；失败的说明带上「已写入检出」。
///
/// 例：`Some((/w/a, 检出, "main"))` 且有改动 -> `Ok(())`，`main` 前进一格；`None` -> `Ok(())`。
async fn commit_spec_target(target: Option<SpecCommitTarget>, path: &Path) -> Result<(), String> {
    let Some((repo, checkout, branch)) = target else {
        return Ok(());
    };
    let message = spec_checkout_message(&checkout, path);
    crate::spec_source::commit_checkout(&repo, &checkout, &branch, &message)
        .await
        .map(|_| ())
        .map_err(|error| format!("已写入规格检出，提交到规格分支 {branch} 失败：{error:#}"))
}
