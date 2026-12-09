use super::*;
/// Adds the parent directory for a workspace-relative or absolute file path.
///
/// Example: `src/lib.rs` -> inserts `<workspace>/src`.
pub fn add_relative_file_parent(dirs: &mut BTreeSet<PathBuf>, workspace_root: &Path, path: &Path) {
    let absolute = resolve_workspace_path(workspace_root, path);
    if let Some(parent) = absolute.parent() {
        dirs.insert(parent.to_path_buf());
    }
}

/// Adds watch dirs for the currently opened workflow target.
///
/// Example: selected task `gsdv-spec/ps/a/task-x.md` -> watch that task dir.
pub fn add_workflow_watch_dirs(
    dirs: &mut BTreeSet<PathBuf>,
    workspace_root: &Path,
    state: &WorkflowUiState,
) {
    if let Some(tree) = state.tree.as_ref() {
        dirs.extend(
            workflow_trees(tree)
                .map(|tree| resolve_workspace_path(workspace_root, &tree.spec_path)),
        );
    }
    if let Some(target) = state.selected.as_ref() {
        add_relative_file_parent(dirs, workspace_root, workflow_target_path(target));
    }
    if let Some(target) = state.last_task_surface_target.as_ref() {
        add_relative_file_parent(dirs, workspace_root, workflow_target_path(target));
    }
    if let Some(editor) = state.task_editor.as_ref() {
        add_relative_file_parent(dirs, workspace_root, &editor.task_path);
    }
    if let Some(editor) = state.editor.as_ref() {
        add_relative_file_parent(dirs, workspace_root, &editor.task_path);
    }
}

/// Returns the Markdown file path represented by a workflow selection target.
///
/// Example: `Step { task_path }` -> returns that task file.
pub fn workflow_target_path(target: &WorkflowSelectionTarget) -> &Path {
    match target {
        WorkflowSelectionTarget::WorkspaceRoot { root_path }
        | WorkflowSelectionTarget::Project { root_path } => root_path.as_path(),
        WorkflowSelectionTarget::Task { task_path }
        | WorkflowSelectionTarget::Step { task_path, .. } => task_path.as_path(),
    }
}

/// Collects expanded outline directories as opened watch dirs.
///
/// Example: expanded workspace `src` -> inserts `<workspace>/src`.
pub fn collect_open_outline_watch_dirs(
    workspace_root: &Path,
    nodes: &[OutlineNode],
    dirs: &mut BTreeSet<PathBuf>,
) {
    for node in nodes {
        match node {
            OutlineNode::Root {
                root_kind,
                key,
                expanded,
                children,
                ..
            } => {
                if !*expanded {
                    continue;
                }
                if let Some(dir) = outline_key_watch_dir(workspace_root, root_kind, key) {
                    dirs.insert(dir);
                }
                collect_open_outline_child_dirs(workspace_root, root_kind, children, dirs);
            }
            OutlineNode::Dir { .. } | OutlineNode::File { .. } => {}
        }
    }
}

/// Collects expanded child outline directories under a known root kind.
///
/// Example: expanded home `~/.codex` -> inserts `<home>/.codex`.
pub fn collect_open_outline_child_dirs(
    workspace_root: &Path,
    root_kind: &data::OutlineRootKind,
    nodes: &[OutlineNode],
    dirs: &mut BTreeSet<PathBuf>,
) {
    for node in nodes {
        match node {
            OutlineNode::Dir {
                key,
                expanded,
                children,
                ..
            } => {
                if !*expanded {
                    continue;
                }
                if let Some(dir) = outline_key_watch_dir(workspace_root, root_kind, key) {
                    dirs.insert(dir);
                }
                collect_open_outline_child_dirs(workspace_root, root_kind, children, dirs);
            }
            OutlineNode::Root { .. } | OutlineNode::File { .. } => {}
        }
    }
}

/// Resolves an outline node key into an absolute directory path.
///
/// Example: workspace key `docs` -> `<workspace>/docs`.
pub fn outline_key_watch_dir(
    workspace_root: &Path,
    root_kind: &data::OutlineRootKind,
    key: &Path,
) -> Option<PathBuf> {
    match root_kind {
        data::OutlineRootKind::Workspace => Some(resolve_workspace_path(workspace_root, key)),
        data::OutlineRootKind::Home => home_outline_key_watch_dir(key),
        data::OutlineRootKind::Attached => Some(key.to_path_buf()),
    }
}

/// Resolves a `~` outline key into an absolute home path.
///
/// Example: `~/.codex` -> `<home>/.codex`.
pub fn home_outline_key_watch_dir(key: &Path) -> Option<PathBuf> {
    let home = crate::home::home_dir()?;
    if key == Path::new("~") {
        return Some(home);
    }
    key.strip_prefix("~").ok().map(|suffix| home.join(suffix))
}

/// Returns directories that are currently opened in one workspace.
///
/// Example: selected `docs/a.md` -> watch the workspace `docs` dir.
pub fn opened_workspace_watch_dirs<D: Default>(slot: &WorkspaceSlot<D>) -> BTreeSet<PathBuf> {
    let workspace = &slot.data;
    let mut dirs = BTreeSet::new();
    dirs.insert(workspace.path.clone());
    if let Some(selected) = workspace.selected_file.as_deref() {
        add_relative_file_parent(&mut dirs, &workspace.path, selected);
    }
    if let Some(document_path) = slot.document.path.as_deref() {
        add_relative_file_parent(&mut dirs, &workspace.path, document_path);
    }
    add_workflow_watch_dirs(&mut dirs, &workspace.path, &slot.workflow);
    collect_open_outline_watch_dirs(&workspace.path, &workspace.outline, &mut dirs);
    dirs
}

/// Shared fs operations for a workspace event loop.
pub trait FsActions: WorkspaceHost {
    /// Connects filesystem watcher callbacks to egui repaint wakeups.
    fn set_fs_watch_repaint_context(&mut self, ctx: Self::Context) {
        if let Ok(mut watcher) = self.fs_watcher.lock() {
            watcher.set_repaint_context(self.wake(&ctx));
        }
    }
    /// 返回文件系统 dirty 防抖的最近截止时间。
    fn next_fs_watch_dirty_delay(&self) -> Option<Duration> {
        let mut next = None;
        if let Some(dirty_at) = self.fs_watch_dirty_at {
            next =
                min_optional_duration(next, Some(duration_until_due(dirty_at, FS_WATCH_DEBOUNCE)));
        }
        next
    }
    /// 同步全局文件系统 watcher 注册的所有路径。
    fn sync_fs_watches(&mut self) {
        let watcher = Arc::clone(&self.fs_watcher);
        let workspace_specs = self.workspace_watch_specs();
        self.workspace.background_runtime.spawn(async move {
            let _ = tokio::task::spawn_blocking(move || {
                if let Ok(mut watcher) = watcher.lock() {
                    watcher.sync_workspace_watches(&workspace_specs);
                }
            })
            .await;
        });
    }
    /// Flag one workspace's outline or workflow for the next debounced dispatch.
    ///
    /// Example: `README.md` saved in workspace 1 -> outline dirty, debounce restarts.
    fn mark_fs_dirty(&mut self, index: usize, outline: bool, workflow: bool) {
        let Some(slot) = self.workspace.slots.get_mut(index) else {
            return;
        };
        slot.fs_dirty.outline |= outline;
        slot.fs_dirty.workflow |= workflow;
        self.fs_watch_dirty_at = Some(Instant::now());
    }
    /// 派发文件系统 watcher 防抖后的后台工作。
    fn process_fs_watch_dirty(&mut self, ctx: &Self::Context) {
        let now = Instant::now();
        if self
            .fs_watch_dirty_at
            .is_some_and(|dirty_at| now.duration_since(dirty_at) >= FS_WATCH_DEBOUNCE)
        {
            self.fs_watch_dirty_at = None;
            let mut dirty_workspaces = BTreeSet::new();
            let mut workflow_dirty_workspaces = Vec::new();
            for (index, slot) in self.workspace.slots.iter_mut().enumerate() {
                let dirty = std::mem::take(&mut slot.fs_dirty);
                if dirty.outline {
                    dirty_workspaces.insert(index);
                }
                if dirty.workflow {
                    workflow_dirty_workspaces.push(index);
                }
            }
            self.reload_clean_selected_documents(ctx, &dirty_workspaces);
            self.spawn_outline_refresh_tasks(ctx, dirty_workspaces);
            for index in workflow_dirty_workspaces {
                let Some(slot) = self.workspace.slots.get(index) else {
                    continue;
                };
                let gui_workflow_visible = slot.outline_tab == OutlinePanelTab::Workflow;
                let workflow_tree_loaded = slot.workflow.tree.is_some();
                // TUI 的 Workflow 视图不复用 GUI 左栏 tab，但会持有同一棵 tree。
                // 已加载 tree 也必须响应文件变化，否则 Markdown 与 Step 列会展示不同快照。
                if gui_workflow_visible || workflow_tree_loaded || slot.data.nmk.enabled {
                    if slot.workflow.loading {
                        // A step can be saved after the running scan read its task.
                        // Preserve the event until that scan can be followed by another.
                        self.mark_fs_dirty(index, false, true);
                        continue;
                    }
                    self.request_workflow_tree_refresh(ctx, index);
                }
            }
        }
    }
    /// Builds the currently opened filesystem watch scope for all workspaces.
    ///
    /// Example: a collapsed outline dir is omitted until the user expands it.
    fn workspace_watch_specs(&self) -> Vec<WorkspaceWatchSpec> {
        self.workspace
            .slots
            .iter()
            .map(|slot| WorkspaceWatchSpec {
                ws: slot.id,
                root: slot.data.path.clone(),
                opened_dirs: opened_workspace_watch_dirs(slot),
            })
            .collect()
    }
}
impl<H: WorkspaceHost> FsActions for H {}
