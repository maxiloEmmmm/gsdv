//! Markdown 文档、outline 操作和最近访问记录。
//!
//! 本模块负责文档打开/保存、outline 菜单动作、收藏和最近访问列表，
//! 慢 IO 只通过后台任务派发。

use super::*;

impl GsdvGuiApp {
    pub(super) fn ensure_active_document_loaded(&mut self) {
        let Some(path) = self
            .ctl
            .current_workspace()
            .and_then(|workspace| workspace.selected_file.clone())
        else {
            return;
        };
        let should_load = self.ctl.active_document().is_none_or(|document| {
            document.path.as_ref() != Some(&path)
                && document.loading_path.as_ref() != Some(&path)
                && !document.is_dirty()
        });
        if should_load {
            self.ctl.load_document(path);
        }
    }

    /// GUI render state of the active workspace's document, created on first use.
    ///
    /// Example: first preview frame of workspace 3 -> a fresh `DesktopDocument` in `docs`.
    pub(super) fn active_view_mut(&mut self) -> Option<&mut DesktopDocument> {
        let ws = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())?
            .id;
        Some(self.docs.entry(ws).or_default())
    }

    /// Read-only render state of the active document; `None` before its first use.
    ///
    /// Example: no frame drawn yet for workspace 3 -> `None` (callers fall back to defaults).
    pub(super) fn active_view(&self) -> Option<&DesktopDocument> {
        let ws = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())?
            .id;
        self.docs.get(&ws)
    }

    /// Core document and GUI render state of one workspace, borrowed together.
    ///
    /// Example: the editor writes `document.text` through `view.editor` -> both from index 0.
    pub(super) fn document_and_view_mut(
        &mut self,
        index: usize,
    ) -> Option<(&mut DocumentState, &mut DesktopDocument)> {
        let slot = self.ctl.workspace.slots.get_mut(index)?;
        Some((&mut slot.document, self.docs.entry(slot.id).or_default()))
    }

    pub(super) fn discard_and_open_file(&mut self, target: PathBuf) {
        let index = self.ctl.active_workspace();
        if let Some((document, view)) = self.document_and_view_mut(index) {
            view.editor
                .replace_document(&mut document.text, document.saved_text.clone());
            document.invalidate_dirty();
            view.markdown_preview_metrics = None;
            view.markdown_preview_metrics_width = 0.0;
            view.markdown_preview_heading_offsets.clear();
            view.markdown_preview_max_scroll_y = 0.0;
            view.markdown_editor_max_scroll_y = 0.0;
            document.loading_path = None;
            document.save_error = None;
        }
        self.ctl.open_file_now(target);
    }

    pub(super) fn handle_outline_action(&mut self, ctx: &egui::Context, action: OutlineAction) {
        match action {
            OutlineAction::OpenEditor(path) => {
                self.ctl.request_open_file(path);
                self.ctl
                    .set_workspace_mode(self.ctl.active_workspace(), CenterMode::Editor);
                self.ctl.persist_workspaces();
            }
            OutlineAction::OpenPreview(path) => {
                self.ctl.request_open_file(path);
                self.ctl
                    .set_workspace_mode(self.ctl.active_workspace(), CenterMode::Preview);
                self.ctl.persist_workspaces();
            }
            OutlineAction::CreateMarkdown(dir) => {
                self.ctl
                    .set_active_app_dialog(Some(AppDialog::CreateMarkdown {
                        dir,
                        name: String::new(),
                    }));
            }
            OutlineAction::CreateFolder(dir) => {
                self.ctl
                    .set_active_app_dialog(Some(AppDialog::CreateFolder {
                        dir,
                        name: String::new(),
                    }));
            }
            OutlineAction::AttachDirectory => {
                self.attach_outline_directory_from_dialog(ctx);
            }
            OutlineAction::RemoveAttachedDirectory(path) => {
                self.remove_attached_outline_directory(ctx, path);
            }
            OutlineAction::Rename(path) => {
                let name = path
                    .file_name()
                    .map(|value| value.to_string_lossy().to_string())
                    .unwrap_or_else(|| "untitled.md".to_string());
                self.ctl
                    .set_active_app_dialog(Some(AppDialog::RenamePath { path, name }));
            }
            OutlineAction::Delete { path, is_dir } => {
                self.ctl
                    .set_active_app_dialog(Some(AppDialog::DeletePath { path, is_dir }));
            }
            OutlineAction::CopyAbsolute(path) => {
                let absolute = self.resolve_outline_target(&path);
                ctx.copy_text(absolute.to_string_lossy().to_string());
                self.ctl.push_toast(
                    i18n::text(self.ctl.app_language, "Copied absolute path"),
                    ToastLevel::Success,
                );
            }
            OutlineAction::CopyRelative(path) => {
                ctx.copy_text(path.to_string_lossy().to_string());
                self.ctl.push_toast(
                    i18n::text(self.ctl.app_language, "Copied relative path"),
                    ToastLevel::Success,
                );
            }
            OutlineAction::Reveal(path) => {
                self.reveal_path(ctx, path);
            }
            OutlineAction::ToggleFavorite(path) => {
                self.toggle_outline_favorite(path);
            }
            OutlineAction::Refresh => self.queue_force_file_check(),
        }
    }

    /// 选择一个外部目录并挂到当前 workspace outline。
    pub(super) fn attach_outline_directory_from_dialog(&mut self, ctx: &egui::Context) {
        let start_dir = self
            .ctl
            .current_workspace()
            .map(|workspace| workspace.path.clone())
            .or_else(|| std::env::current_dir().ok());
        let mut dialog = rfd::FileDialog::new().set_title("Attach Directory");
        if let Some(start_dir) = start_dir {
            dialog = dialog.set_directory(start_dir);
        }
        let Some(path) = dialog.pick_folder() else {
            return;
        };
        let Some(path) = data::normalize_attached_outline_dir(path) else {
            self.ctl.push_toast(
                i18n::text(self.ctl.app_language, "Directory not found"),
                ToastLevel::Warning,
            );
            return;
        };
        let Some(workspace) = self.ctl.current_workspace_mut() else {
            return;
        };
        if workspace.attached_outline_dirs.contains(&path) {
            self.ctl.push_toast(
                i18n::text(self.ctl.app_language, "Directory already attached"),
                ToastLevel::Warning,
            );
            return;
        }
        workspace.attached_outline_dirs.push(path);
        self.ctl.workspace.mark_workspace_store_dirty();
        self.ctl.persist_workspaces();
        self.ctl
            .spawn_outline_refresh_tasks(BTreeSet::from([self.ctl.active_workspace()]));
    }

    /// 从当前 workspace outline 移除附加目录记录，不删除目录本身。
    pub(super) fn remove_attached_outline_directory(&mut self, ctx: &egui::Context, path: PathBuf) {
        let Some(workspace) = self.ctl.current_workspace_mut() else {
            return;
        };
        let Some(path) = data::normalize_attached_outline_dir(path) else {
            return;
        };
        let before = workspace.attached_outline_dirs.len();
        workspace
            .attached_outline_dirs
            .retain(|attached| attached != &path);
        if workspace.attached_outline_dirs.len() == before {
            return;
        }
        if workspace
            .selected_file
            .as_ref()
            .is_some_and(|selected| selected.starts_with(&path))
        {
            workspace.selected_file = None;
        }
        self.ctl.workspace.mark_workspace_store_dirty();
        self.ctl.persist_workspaces();
        self.ctl
            .spawn_outline_refresh_tasks(BTreeSet::from([self.ctl.active_workspace()]));
    }

    /// 刷新图标 / 右键刷新：不比较版本戳，强制重读当前 workspace 的大纲、workflow 与文档。
    ///
    /// 适用场景：用户怀疑显示过期。示例：点击大纲标题行的刷新图标 -> 大纲与预览重读。
    pub(super) fn queue_force_file_check(&self) {
        self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::CheckFiles {
            ws: self.ctl.active_workspace_id(),
            mode: FileCheckMode::Force,
        }));
    }

    /// 切换当前 workspace 的 outline 收藏过滤状态。
    pub(super) fn toggle_outline_favorites_only(&mut self) {
        let active_ws = self.ctl.active_workspace_id();
        let enabled = !self.outline_favorites_only.remove(&active_ws);
        if enabled {
            self.outline_favorites_only.insert(active_ws);
        }
        self.ctl.push_toast(
            if enabled {
                i18n::text(self.ctl.app_language, "Outline favorites only")
            } else {
                i18n::text(self.ctl.app_language, "Outline all files")
            },
            ToastLevel::Success,
        );
        self.ctl.request_app_repaint();
    }

    /// 切换一个 Markdown 文件的收藏状态，并按 Home/workspace 分区保存。
    pub(super) fn toggle_outline_favorite(&mut self, path: PathBuf) {
        let Some((scope, key)) = self.outline_favorite_key(&path) else {
            return;
        };
        match scope {
            OutlineFavoriteScope::Global => {
                let favorited = toggle_path_in_set(&mut self.global_outline_favorites, key);
                self.spawn_global_outline_favorites_save(self.global_outline_favorites.clone());
                self.ctl.push_toast(
                    if favorited {
                        i18n::text(self.ctl.app_language, "Favorite added")
                    } else {
                        i18n::text(self.ctl.app_language, "Favorite removed")
                    },
                    ToastLevel::Success,
                );
            }
            OutlineFavoriteScope::Workspace => {
                let Some(workspace) = self.ctl.current_workspace_mut() else {
                    return;
                };
                let favorited = toggle_path_in_set(&mut workspace.outline_favorites, key);
                let workspace_path = workspace.path.clone();
                let favorites = workspace.outline_favorites.clone();
                self.spawn_workspace_outline_favorites_save(workspace_path, favorites);
                self.ctl.push_toast(
                    if favorited {
                        i18n::text(self.ctl.app_language, "Favorite added")
                    } else {
                        i18n::text(self.ctl.app_language, "Favorite removed")
                    },
                    ToastLevel::Success,
                );
            }
        }
    }

    /// 切换最近访问 Markdown modal。
    pub(super) fn toggle_recent_markdown_outline_dialog(&mut self) {
        if matches!(
            self.active_app_dialog(),
            Some(AppDialog::RecentMarkdownOutline { .. })
        ) {
            self.ctl.set_active_app_dialog(None);
            return;
        }
        if self.active_app_dialog().is_some()
            || !should_show_outline_panel(self.ctl.current_workspace())
        {
            return;
        }
        let nodes = self.recent_markdown_outline_nodes();
        self.ctl
            .set_active_app_dialog(Some(AppDialog::RecentMarkdownOutline { nodes }));
    }

    /// 粘贴上次请求之后的 Markdown diff 上下文到当前 Agent 输入。
    pub(super) fn paste_recent_markdown_diffs_to_agent(&mut self, ctx: &egui::Context) {
        let Some(workspace) = self.ctl.current_workspace() else {
            return;
        };
        let recent_paths = workspace
            .recent_markdowns
            .iter()
            .map(|entry| entry.path.clone())
            .collect::<Vec<_>>();
        let workspace_root = workspace.path.clone();
        if recent_paths.is_empty() {
            self.ctl.push_toast(
                i18n::text(self.ctl.app_language, "No recent Markdown files"),
                ToastLevel::Warning,
            );
            return;
        }
        let since_ms = self.markdown_diff_paste_since_ms;
        self.markdown_diff_paste_since_ms = u128::from(gsdv_core::file_sink::now_ms());
        self.spawn_recent_markdown_diff_prompt_task(ctx, workspace_root, recent_paths, since_ms);
    }

    /// 生成最近访问 Markdown modal 使用的 outline tree。
    pub(super) fn recent_markdown_outline_nodes(&self) -> Vec<OutlineNode> {
        let Some(workspace) = self.ctl.current_workspace() else {
            return Vec::new();
        };
        recent_markdown_outline_nodes(&workspace.outline, &workspace.recent_markdowns)
    }

    /// 返回 outline 收藏分区和持久化 key。
    pub(super) fn outline_favorite_key(
        &self,
        path: &Path,
    ) -> Option<(OutlineFavoriteScope, PathBuf)> {
        let absolute = self.resolve_outline_target(path);
        if outline_path_is_global(path, &absolute) {
            return Some((OutlineFavoriteScope::Global, absolute));
        }
        let workspace = self.ctl.current_workspace()?;
        let key = absolute
            .strip_prefix(&workspace.path)
            .map(Path::to_path_buf)
            .unwrap_or_else(|_| path.to_path_buf());
        Some((OutlineFavoriteScope::Workspace, key))
    }

    pub(super) fn create_markdown_file(&mut self, dir: PathBuf, name: String) {
        let name = normalize_markdown_name(&name);
        let absolute_dir = self.resolve_outline_target(&dir);
        let absolute_file = absolute_dir.join(&name);
        let target = self.ctl.workspace_relative_or_absolute(&absolute_file);
        let content = format!("# {}\n", markdown_title(&name));
        self.spawn_file_mutation_task(FileMutationTask::CreateMarkdown {
            ws: self.ctl.active_workspace_id(),
            absolute_dir,
            absolute_file,
            target,
            content,
        });
    }

    pub(super) fn create_folder(&mut self, dir: PathBuf, name: String) {
        let name = normalize_folder_name(&name);
        let absolute_dir = self.resolve_outline_target(&dir).join(&name);
        self.spawn_file_mutation_task(FileMutationTask::CreateFolder {
            ws: self.ctl.active_workspace_id(),
            absolute_dir,
        });
    }

    pub(super) fn rename_path(&mut self, path: PathBuf, name: String) {
        let absolute = self.resolve_outline_target(&path);
        let Some(parent) = absolute.parent() else {
            self.ctl.set_active_app_dialog(Some(AppDialog::Message {
                title: i18n::text(self.ctl.app_language, "Rename Failed").to_string(),
                message: i18n::text(self.ctl.app_language, "Cannot resolve parent directory.")
                    .to_string(),
            }));
            return;
        };
        let target = parent.join(normalize_rename_name(&absolute, &name));
        if target == absolute {
            return;
        }
        let old_relative = self.ctl.workspace_relative_or_absolute(&absolute);
        let new_relative = self.ctl.workspace_relative_or_absolute(&target);
        self.spawn_file_mutation_task(FileMutationTask::Rename {
            ws: self.ctl.active_workspace_id(),
            absolute,
            target,
            old_relative,
            new_relative,
        });
    }

    /// Deletes a non-root outline file or directory after confirmation.
    ///
    /// Example: `src/old.md, false` -> asynchronous file deletion task.
    pub(super) fn delete_outline_path(&mut self, path: PathBuf, is_dir: bool) {
        let absolute = self.resolve_outline_target(&path);
        let is_outline_root = self.ctl.current_workspace().is_some_and(|workspace| {
            absolute == workspace.path
                || crate::home::home_dir().as_deref() == Some(absolute.as_path())
                || workspace
                    .attached_outline_dirs
                    .iter()
                    .any(|attached| attached == &absolute)
        });
        if is_outline_root {
            self.ctl.set_active_app_dialog(Some(AppDialog::Message {
                title: i18n::text(self.ctl.app_language, "Delete Failed").to_string(),
                message: i18n::text(self.ctl.app_language, "Cannot delete an outline root.")
                    .to_string(),
            }));
            return;
        }
        self.spawn_file_mutation_task(FileMutationTask::DeletePath {
            ws: self.ctl.active_workspace_id(),
            path,
            absolute,
            is_dir,
        });
    }

    pub(super) fn reveal_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        let absolute = self.resolve_outline_target(&path);
        self.ctl.spawn_reveal_path_task(absolute);
    }

    pub(super) fn resolve_outline_target(&self, path: &Path) -> PathBuf {
        if path.is_absolute() {
            return path.to_path_buf();
        }
        if let Ok(rest) = path.strip_prefix("~")
            && let Some(home) = crate::home::home_dir()
        {
            return home.join(rest);
        }
        self.ctl
            .current_workspace()
            .map(|workspace| workspace.path.join(path))
            .unwrap_or_else(|| path.to_path_buf())
    }
}

pub(super) use shared::document::*;
