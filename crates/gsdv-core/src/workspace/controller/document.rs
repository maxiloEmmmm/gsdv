use super::*;
/// Shared document operations for a workspace event loop.
pub trait DocumentActions: WorkspaceHost {
    fn active_document(&self) -> Option<&DocumentState> {
        self.workspace
            .slots
            .get(self.active_workspace())
            .map(|slot| &slot.document)
    }
    fn active_document_mut(&mut self) -> Option<&mut DocumentState> {
        let active_index = self.active_workspace();
        self.workspace
            .slots
            .get_mut(active_index)
            .map(|slot| &mut slot.document)
    }
    fn request_open_file(&mut self, path: PathBuf) {
        let dirty = self
            .active_document()
            .is_some_and(|document| document.is_dirty() && document.path.as_ref() != Some(&path));
        if dirty {
            self.set_active_app_dialog(Some(AppDialog::UnsavedSwitch { target: path }));
        } else {
            self.open_file_now(path);
        }
    }
    fn open_file_now(&mut self, path: PathBuf) {
        let index = self.active_workspace();
        if let Some(workspace) = self.current_workspace_mut() {
            workspace.selected_file = Some(path.clone());
            let mode = document_open_mode(workspace.center_mode);
            self.set_workspace_mode(index, mode);
        }
        self.record_recent_markdown_access(index, path.clone());
        self.workspace.mark_workspace_store_dirty();
        // 打开或重新打开文件是检查时机：外部改过的同一文件也会重读。
        self.queue_active_file_check();
        if self.active_document().is_some_and(|document| {
            document.path.as_ref() == Some(&path)
                && document.loading_path.is_none()
                && document.load_error.is_none()
        }) {
            return;
        }
        self.load_document(path);
    }
    /// Drop the open document of a workspace whose file is gone; the frontend drops its view.
    ///
    /// Example: `docs/a.md` deleted in workspace 1 -> empty document, `DocumentReset(ws1)`.
    fn reset_document(&mut self, index: usize) {
        let Some(slot) = self.workspace.slots.get_mut(index) else {
            return;
        };
        slot.document = DocumentState::default();
        let ws = slot.id;
        self.push_effect(Effect::DocumentReset(ws));
    }
    fn load_document(&mut self, path: PathBuf) {
        let Some(workspace_root) = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())
        else {
            return;
        };
        let absolute = resolve_workspace_path(&workspace_root, &path);
        let markdown_outline_collapsed = self
            .current_workspace()
            .is_some_and(|workspace| workspace.markdown_outline_collapsed);
        let ws = self.active_workspace_id();
        if let Some(document) = self.active_document_mut() {
            if document.loading_path.as_ref() == Some(&path) {
                return;
            }
            document.save_error = None;
            document.markdown_outline_collapsed = markdown_outline_collapsed;
            document.load_error = None;
            document.loading_path = Some(path.clone());
        }
        self.push_effect(Effect::LoadDocument {
            ws,
            path,
            absolute,
            collapsed: markdown_outline_collapsed,
        });
    }
    fn save_active_document(&mut self) {
        let Some(workspace_root) = self
            .current_workspace()
            .map(|workspace| workspace.path.clone())
        else {
            return;
        };
        let Some(document) = self.active_document_mut() else {
            return;
        };
        let Some(path) = document.path.clone() else {
            return;
        };
        let text = document.text.clone();
        let previous_text = document.saved_text.clone();
        let index = self.active_workspace();
        let absolute = resolve_workspace_path(&workspace_root, &path);
        self.spawn_document_save_task(index, workspace_root, path, absolute, previous_text, text);
    }
    /// 记录当前 workspace 内一次 Markdown 查看或编辑。
    fn record_recent_markdown_access(&mut self, index: usize, path: PathBuf) {
        let edited_at_ms = current_unix_millis();
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let Some(position) = workspace
            .recent_markdowns
            .iter()
            .position(|entry| entry.path == path)
        else {
            workspace
                .recent_markdowns
                .insert(0, data::RecentMarkdownEntry { path, edited_at_ms });
            workspace.recent_markdowns.truncate(RECENT_MARKDOWN_LIMIT);
            self.workspace.mark_workspace_store_dirty();
            return;
        };
        let mut entry = workspace.recent_markdowns.remove(position);
        entry.edited_at_ms = edited_at_ms;
        workspace.recent_markdowns.insert(0, entry);
        workspace.recent_markdowns.truncate(RECENT_MARKDOWN_LIMIT);
        self.workspace.mark_workspace_store_dirty();
    }
    /// 重命名后同步最近访问 Markdown 记录。
    fn rename_recent_markdown_path(&mut self, index: usize, old_path: &Path, new_path: &Path) {
        let Some(workspace) = self
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.data)
        else {
            return;
        };
        let mut changed = false;
        for entry in &mut workspace.recent_markdowns {
            if entry.path == old_path {
                entry.path = new_path.to_path_buf();
                changed = true;
            }
        }
        if changed {
            self.workspace.mark_workspace_store_dirty();
        }
    }
    fn workspace_relative_or_absolute(&self, absolute: &Path) -> PathBuf {
        self.current_workspace()
            .and_then(|workspace| absolute.strip_prefix(&workspace.path).ok())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| absolute.to_path_buf())
    }
}
impl<H: WorkspaceHost> DocumentActions for H {}
