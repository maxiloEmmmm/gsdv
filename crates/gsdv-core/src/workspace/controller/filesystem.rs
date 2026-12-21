//! On-demand file checks: stat what is visible at explicit moments, reload only what changed.
//!
//! Nothing runs while idle. Focus returning, switching views (the route, or the NMK view: a
//! node opened or closed, F7, another repository tree), opening a file, an agent's file write
//! or turn end, and the refresh icon queue [`AppEvent::CheckFiles`]; the stat pass runs in the
//! background and its stamps come back as [`AppEvent::FilesChecked`]. The stamps include each
//! spec branch's ref files, so the same moments notice a target branch the user moved (O-71).
use super::*;
use termchart::source::{Stamp, stamp_of};

/// Version stamp of one path: (mtime, length); `None` when the path is missing.
pub type FsStamp = Option<Stamp>;

/// How a check decides what to reload.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FileCheckMode {
    /// Stat the visible paths and reload only what changed since the last check.
    Stat,
    /// Refresh icon: reload every visible object without comparing.
    Force,
}

/// Paths one check stats, captured from UI state in the drain.
///
/// Example: root `/repo` with `docs` expanded and `docs/a.md` open ->
/// outline `{/repo, /repo/docs}`, document `(docs/a.md, /repo/docs/a.md)`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileCheckScope {
    /// Directories whose entries the outline shows (stat non-recursively).
    pub outline_dirs: BTreeSet<PathBuf>,
    /// Workflow spec directories (walked recursively); `None` when no workflow is shown.
    pub workflow_dirs: Option<BTreeSet<PathBuf>>,
    /// Open document as (workspace-relative path, absolute path).
    pub document: Option<(PathBuf, PathBuf)>,
}

/// Stamps observed by one check.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FileStamps {
    /// Outline directory -> stamp; a new entry changes the directory mtime.
    pub outline: BTreeMap<PathBuf, FsStamp>,
    /// Every file and directory under the workflow spec dirs; `None` out of scope.
    pub workflow: Option<BTreeMap<PathBuf, FsStamp>>,
    /// Open document (workspace-relative path) and its stamp.
    pub document: Option<(PathBuf, FsStamp)>,
}

/// Objects whose files changed between two checks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FileChanges {
    /// Rebuild the outline tree.
    pub outline: bool,
    /// Reload the workflow tree.
    pub workflow: bool,
    /// Reload the open document when it has no local edits.
    pub document: bool,
}

impl FileCheckScope {
    /// Stat every path of the scope; blocking IO, background only.
    ///
    /// Example: `docs/a.md` rewritten -> its document stamp carries the new mtime and length.
    pub fn stamp(&self) -> FileStamps {
        note_file_check("fs.check");
        FileStamps {
            outline: self
                .outline_dirs
                .iter()
                .map(|dir| (dir.clone(), stamp_of(dir)))
                .collect(),
            workflow: self.workflow_dirs.as_ref().map(|dirs| {
                let mut stamps = BTreeMap::new();
                for dir in dirs {
                    stamp_tree(dir, &mut stamps);
                }
                stamps
            }),
            document: self
                .document
                .as_ref()
                .map(|(relative, absolute)| (relative.clone(), stamp_of(absolute))),
        }
    }
}

/// Log one stat pass with a timestamp when `GSDV_PERF_LOG=1`; E2E uses it to prove idle silence.
///
/// Example: `note_file_check("fs.check")` -> repaint-causes log line `<ms> fs.check pid=42`.
pub fn note_file_check(label: &'static str) {
    if crate::perf_log::enabled() {
        let message = format!("pid={}", std::process::id());
        crate::perf_log::note_throttled(label, Duration::ZERO, &message);
    }
}

/// Record the stamp of `path` and, for a directory, of everything below it.
///
/// Example: `gsdv-spec/ps/a/task.md` -> stamps for `gsdv-spec`, `ps`, `a` and `task.md`.
fn stamp_tree(path: &Path, stamps: &mut BTreeMap<PathBuf, FsStamp>) {
    stamps.insert(path.to_path_buf(), stamp_of(path));
    let Ok(entries) = fs::read_dir(path) else {
        return;
    };
    for entry in entries.flatten() {
        let child = entry.path();
        // 不跟随目录符号链接：规范目录里的环形链接不能让检查无限递归。
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            stamp_tree(&child, stamps);
        } else {
            stamps.insert(child.clone(), stamp_of(&child));
        }
    }
}

/// Compare two checks of one workspace.
///
/// - outline: the first check counts as changed; afterwards only directories seen by both
///   checks compare, so a newly expanded directory (already loaded) does not reload again;
/// - workflow: compared whole, since its paths come from disk; the first stamps reload a
///   tree that is already loaded;
/// - document: compared only for the same file; a newly opened file was just loaded.
///
/// Example: `docs` mtime moved after `docs/new.md` was created -> `outline = true`.
pub fn file_changes(
    prev: Option<&FileStamps>,
    next: &FileStamps,
    workflow_loaded: bool,
) -> FileChanges {
    let Some(prev) = prev else {
        return FileChanges {
            outline: true,
            workflow: next.workflow.is_some() && workflow_loaded,
            document: false,
        };
    };
    FileChanges {
        outline: next
            .outline
            .iter()
            .any(|(dir, stamp)| prev.outline.get(dir).is_some_and(|old| old != stamp)),
        workflow: match (&prev.workflow, &next.workflow) {
            (_, None) => false,
            (None, Some(_)) => workflow_loaded,
            (Some(old), Some(new)) => old != new,
        },
        document: match (&prev.document, &next.document) {
            (Some((old_path, old)), Some((new_path, new))) => old_path == new_path && old != new,
            _ => false,
        },
    }
}

/// Add the parent directory for a workspace-relative or absolute file path.
///
/// Example: `src/lib.rs` -> inserts `<workspace>/src`.
pub fn add_relative_file_parent(dirs: &mut BTreeSet<PathBuf>, workspace_root: &Path, path: &Path) {
    let absolute = resolve_workspace_path(workspace_root, path);
    if let Some(parent) = absolute.parent() {
        dirs.insert(parent.to_path_buf());
    }
}

/// Return the Markdown file path represented by a workflow selection target.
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

/// Collect expanded outline directories.
///
/// Example: expanded workspace `src` -> inserts `<workspace>/src`.
pub fn collect_open_outline_dirs(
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
                // 附加根目录即使折叠也要 stat：删除后根节点要消失。
                if let Some(dir) = outline_key_dir(workspace_root, root_kind, key)
                    && (*expanded || *root_kind == data::OutlineRootKind::Attached)
                {
                    dirs.insert(dir);
                }
                if *expanded {
                    collect_open_outline_child_dirs(workspace_root, root_kind, children, dirs);
                }
            }
            OutlineNode::Dir { .. } | OutlineNode::File { .. } => {}
        }
    }
}

/// Collect expanded child outline directories under a known root kind.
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
                if let Some(dir) = outline_key_dir(workspace_root, root_kind, key) {
                    dirs.insert(dir);
                }
                collect_open_outline_child_dirs(workspace_root, root_kind, children, dirs);
            }
            OutlineNode::Root { .. } | OutlineNode::File { .. } => {}
        }
    }
}

/// Resolve an outline node key into an absolute directory path.
///
/// Example: workspace key `docs` -> `<workspace>/docs`.
pub fn outline_key_dir(
    workspace_root: &Path,
    root_kind: &data::OutlineRootKind,
    key: &Path,
) -> Option<PathBuf> {
    match root_kind {
        data::OutlineRootKind::Workspace => Some(resolve_workspace_path(workspace_root, key)),
        data::OutlineRootKind::Home => home_outline_key_dir(key),
        data::OutlineRootKind::Attached => Some(key.to_path_buf()),
    }
}

/// Resolve a `~` outline key into an absolute home path.
///
/// Example: `~/.codex` -> `<home>/.codex`.
pub fn home_outline_key_dir(key: &Path) -> Option<PathBuf> {
    let home = crate::home::home_dir()?;
    if key == Path::new("~") {
        return Some(home);
    }
    key.strip_prefix("~").ok().map(|suffix| home.join(suffix))
}

/// Whether a workspace shows its workflow tree anywhere.
///
/// Example: TUI Workflow view loaded the tree while the GUI tab stayed on Outline -> `true`.
pub fn workflow_shown(slot: &WorkspaceSlot) -> bool {
    // TUI 的 Workflow 视图不复用 GUI 左栏 tab，但会持有同一棵 tree。
    // 运行中的 NMK 引擎（不论视图）也依赖最新的规格树。
    slot.outline_tab == OutlinePanelTab::Workflow
        || slot.workflow.tree.is_some()
        || slot.data.nmk_settings.mode == crate::nmk_model::WorkspaceMode::Nmk
        || slot
            .nmk
            .as_ref()
            .map(crate::workspace::nmk::WorkspaceNodes::engine)
            == Some(crate::workspace::nmk_entry::EngineStage::Ready)
}

/// Capture what one workspace currently shows: outline dirs, workflow spec dirs, open file.
///
/// Example: Workflow tab with a sub-repo tree -> `workflow_dirs` holds both spec dirs.
pub fn visible_file_scope(slot: &WorkspaceSlot) -> FileCheckScope {
    let workspace = &slot.data;
    let mut outline_dirs = BTreeSet::from([workspace.path.clone()]);
    collect_open_outline_dirs(&workspace.path, &workspace.outline, &mut outline_dirs);
    let workflow = &slot.workflow;
    let workflow_dirs = workflow_shown(slot).then(|| {
        let mut dirs = BTreeSet::from([workspace.path.join(crate::workflow::GSDV_SPEC_DIR)]);
        if let Some(tree) = workflow.tree.as_ref() {
            dirs.extend(
                workflow_trees(tree)
                    .map(|tree| resolve_workspace_path(&workspace.path, &tree.spec_path)),
            );
        }
        // A tree read from a gsdv spec checkout follows its spec branch: the branch ref and
        // the repository's own `gsdv-spec` (where an older root.md may still name its branch) say when
        // the checkout should be synced again (multi-repo G1).
        for (rel, source) in workflow.sources.iter() {
            if let crate::workflow_load::SpecSource::Checkout { branch, .. } = source {
                let repo = resolve_workspace_path(&workspace.path, rel);
                dirs.insert(repo.join(crate::workflow::GSDV_SPEC_DIR));
                dirs.extend(crate::spec_source::branch_ref_files(&repo, branch));
            }
        }
        dirs
    });
    // 正在打开的文件优先：打开时的检查要给新文件建立基线，而不是给即将被替换的旧文件。
    let document = slot
        .document
        .loading_path
        .as_ref()
        .or(slot.document.path.as_ref())
        .or(workspace.selected_file.as_ref())
        .map(|path| (path.clone(), resolve_workspace_path(&workspace.path, path)));
    FileCheckScope {
        outline_dirs,
        workflow_dirs,
        document,
    }
}

/// Shared file check operations for a workspace event loop.
impl WorkspaceController {
    /// Check one workspace now: charts and panel files everywhere, then its own files.
    ///
    /// Example: window regains focus -> `check_files(active, Stat)` stats the open file.
    pub fn check_files(&mut self, ws: WorkspaceId, mode: FileCheckMode) {
        self.push_effect(Effect::CheckChartFiles(mode));
        self.check_panel_files(mode);
        let Some(index) = self.workspace.slot_index(ws) else {
            return;
        };
        let check = &mut self.workspace.slots[index].file_check;
        if check.running {
            // 合并成一次后续检查：强制刷新优先。
            check.pending = check.pending.max(Some(mode));
            return;
        }
        check.running = true;
        self.spawn_file_check(index, mode);
    }
    /// Stat one workspace's visible paths off the UI thread.
    ///
    /// Example: Outline tab, `README.md` open -> stats the root dir and `README.md`.
    pub fn spawn_file_check(&self, index: usize, mode: FileCheckMode) {
        let slot = &self.workspace.slots[index];
        let ws = slot.id;
        let workspace_path = slot.data.path.clone();
        let scope = visible_file_scope(slot);
        let tx = self.events.clone();
        let wake = self.port.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let Ok(stamps) = crate::task::spawn_blocking(move || scope.stamp()).await else {
                return;
            };
            let _ = tx.send(AppEvent::FilesChecked {
                ws,
                workspace_path,
                mode,
                stamps,
            });
            wake.request_repaint();
        });
    }
    /// Merge a finished check: keep its stamps, reload what changed, run a pending check.
    ///
    /// Example: `docs` gained `new.md` -> outline refresh; a focus during the check runs next.
    pub fn apply_files_checked(
        &mut self,
        ws: WorkspaceId,
        workspace_path: PathBuf,
        mode: FileCheckMode,
        stamps: FileStamps,
    ) {
        let Some(index) = self.workspace.slot_index(ws) else {
            return;
        };
        let slot = &mut self.workspace.slots[index];
        if slot.data.path != workspace_path {
            // 切换目录已重置检查状态，旧 root 的结果作废。
            return;
        }
        let workflow_loaded = slot.workflow.tree.is_some();
        slot.file_check.running = false;
        let changes = match mode {
            FileCheckMode::Stat => {
                file_changes(slot.file_check.stamps.as_ref(), &stamps, workflow_loaded)
            }
            FileCheckMode::Force => {
                // The refresh icon is also the user's "rescan": repositories cloned or removed
                // since the last scan join the tree (multi-repo 2.1).
                slot.workflow.repos = None;
                if slot.workflow.loading {
                    // The running load would put its (unscanned) repositories back: rescan
                    // right after it instead.
                    slot.workflow.reload_after_load = Some(true);
                }
                FileChanges {
                    outline: true,
                    workflow: stamps.workflow.is_some(),
                    document: true,
                }
            }
        };
        let check = &mut slot.file_check;
        check.stamps = Some(stamps);
        let pending = check.pending.take();
        self.apply_file_changes(index, changes);
        if let Some(mode) = pending {
            self.check_files(ws, mode);
        }
    }
    /// Reload the objects a check found changed.
    ///
    /// Example: workflow changed while its scan runs -> reload once that scan lands.
    pub fn apply_file_changes(&mut self, index: usize, changes: FileChanges) {
        if changes.outline {
            self.spawn_outline_refresh_tasks(BTreeSet::from([index]));
        }
        if changes.document {
            self.reload_clean_selected_documents(&BTreeSet::from([index]));
        }
        if changes.workflow {
            let slot = &mut self.workspace.slots[index];
            if slot.workflow.loading {
                // 正在跑的扫描可能已经读过旧文件：等它落地再扫一次。
                slot.file_check.workflow_reload = true;
            } else {
                self.request_workflow_tree_refresh(index);
            }
        }
    }
    /// Run the workflow reload deferred by [`WorkspaceController::apply_file_changes`].
    ///
    /// Example: step file edited during a scan -> a second scan after `WorkflowTreeLoaded`.
    pub fn finish_deferred_workflow_reload(&mut self, index: usize) {
        let Some(slot) = self.workspace.slots.get_mut(index) else {
            return;
        };
        if std::mem::take(&mut slot.file_check.workflow_reload) {
            self.request_workflow_tree_refresh(index);
        }
    }
    /// Refresh what a gsdv-written file feeds, without waiting for a check.
    ///
    /// Example: editor saved `gsdv-spec/ps/a/task.md` -> workflow tree reloads; charts and
    /// panels reading that file rebuild.
    pub fn refresh_after_own_write(&mut self, ws: WorkspaceId, path: &Path) {
        self.push_effect(Effect::CheckChartFiles(FileCheckMode::Stat));
        self.check_panel_files(FileCheckMode::Stat);
        let Some(index) = self.workspace.slot_index(ws) else {
            return;
        };
        let slot = &self.workspace.slots[index];
        let root = &slot.data.path;
        if workflow_shown(slot)
            && path_is_workflow_spec_path(root, &resolve_workspace_path(root, path))
        {
            self.apply_file_changes(
                index,
                FileChanges {
                    workflow: true,
                    ..FileChanges::default()
                },
            );
        }
    }
    /// Queue a check of the active workspace, e.g. after opening a file.
    pub fn queue_active_file_check(&self) {
        self.queue_app_event(AppEvent::CheckFiles {
            ws: self.active_workspace_id(),
            mode: FileCheckMode::Stat,
        });
    }
    /// Queue a check when the visible view changed since the last batch: the route, the NMK
    /// selection of its workspace (opening or closing a node, a step preview, a manager tab, a
    /// tree branch), or `frontend_view`, a key of the frontend's own view state (the TUI's
    /// repository column, reply pane and F7; 0 when it has none). Each view switch is also when
    /// a target branch moved outside gsdv (`git pull --rebase`) is noticed (O-71): the check
    /// stats the spec branch refs and a moved one reloads the tree, which compares the heads.
    ///
    /// Example: Agent -> Preview of workspace 2 -> one `CheckFiles { ws2, Stat }`; F7 closing
    /// an N terminal on the NMK canvas -> one `CheckFiles` as well.
    pub fn queue_route_file_check(&mut self, frontend_view: u64) {
        use std::hash::{Hash, Hasher};
        let route = *self.router.current();
        let mut hasher = std::hash::DefaultHasher::new();
        frontend_view.hash(&mut hasher);
        if let Some(index) = self.workspace.slot_index(route.workspace) {
            let path = &self.workspace.slots[index].data.path;
            self.workspace.nmk_view_key(path).hash(&mut hasher);
        }
        let view = (route, hasher.finish());
        if self.file_check_route == Some(view) {
            return;
        }
        self.file_check_route = Some(view);
        if route.workspace != NO_WORKSPACE {
            self.queue_app_event(AppEvent::CheckFiles {
                ws: route.workspace,
                mode: FileCheckMode::Stat,
            });
        }
    }
    /// Route an agent's file signal to the workspaces that own it.
    ///
    /// Example: Claude wrote `/repo/docs/a.md` -> check the `/repo` workspace.
    pub fn queue_agent_file_check(&self, workspace: &Path, paths: &[PathBuf]) {
        for slot in &self.workspace.slots {
            let root = &slot.data.path;
            if root == workspace || paths.iter().any(|path| path.starts_with(root)) {
                self.queue_app_event(AppEvent::CheckFiles {
                    ws: slot.id,
                    mode: FileCheckMode::Stat,
                });
            }
        }
    }
}
