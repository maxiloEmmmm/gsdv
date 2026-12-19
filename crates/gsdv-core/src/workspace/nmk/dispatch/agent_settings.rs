//! Apply node menu actions to the selected logical agent and its native terminal.
use super::*;
use crate::nmk_model::NmkAgentAction;
use crate::workspace::nmk::nodes::SettingsChange;

/// Normalize an optional text override. Example: a whitespace-only model restores the provider default.
fn setting_text(text: Option<String>) -> Option<String> {
    text.and_then(|s| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}
impl WorkspaceRuntime {
    /// Apply an action to its originating workspace. Example: a delayed M1 menu event cannot mutate the newly active workspace.
    pub fn apply_nmk_agent_action(&mut self, path: &Path, id: &str, action: NmkAgentAction) {
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        // A document row's menu acts on the N that owns it; its Start / Restart is an opening
        // of that N from the row, one of the moments the row's lane remote is fetched (O-64).
        let owner = self.nmk_owner_of(index, id).filter(|owner| owner != id);
        if owner.is_some()
            && matches!(
                action,
                NmkAgentAction::Start | NmkAgentAction::Restart { .. }
            )
        {
            self.nmk_fetch_node(index, id);
        }
        let id = owner.as_deref().unwrap_or(id);
        if let Err(error) = self.nmk_agent_action(index, id, action) {
            self.push_toast(error, ToastLevel::Error);
        }
        // A Start / Restart / Stop changes what is stuck; the stall lines follow at once.
        self.nmk_check_stalls(index);
    }

    /// Update persistent settings or control this node's PTY. Example: change the model of live K1 -> restart K1 only.
    pub(in crate::workspace::nmk) fn nmk_agent_action(
        &mut self,
        index: usize,
        id: &str,
        action: NmkAgentAction,
    ) -> Result<(), String> {
        use NmkAgentAction::*;
        let workspace = self
            .slots
            .get(index)
            .map(|slot| &slot.data)
            .ok_or("Unknown workspace")?;
        if !self.nmk_node_exists(index, id) {
            return Err("Unknown NMK node".into());
        }
        let kind = self.nmk_agent_kind(workspace, id);
        let mut config = workspace.nmk.agent_config(id).clone();
        match action {
            Start | Restart { .. } => {
                config.stopped = false;
                let state = &mut self.slots[index].data.nmk;
                state.set_agent_config(id, config);
                // An explicit user start is the only way to clear a tripped repeat breaker; it
                // also gives back the one automatic restart after a trip.
                state.unhealthy.remove(id);
                state.breaker_restarted.remove(id);
                self.mark_workspace_store_dirty();
                if matches!(action, Restart { .. }) {
                    self.stop_nmk_node(index, id);
                }
                // A K that gave its tree up gets back in line for one; it starts once the tree
                // is rebuilt (O-47). The stall line's [重启] is such a start too.
                if matches!(action, Start | Restart { resume: true })
                    && self.nmk_reclaim_worktree(index, id)
                {
                    return Ok(());
                }
                self.launch_nmk_node(index, id, !matches!(action, Restart { resume: false }))?;
                // The user started it: an N is opened (never capped).
                self.nmk_open(index, id);
                return Ok(());
            }
            Stop => {
                config.stopped = true;
                self.slots[index].data.nmk.set_agent_config(id, config);
                self.mark_workspace_store_dirty();
                self.stop_nmk_node(index, id);
                return Ok(());
            }
            Switch(next) => {
                if next == kind {
                    return Ok(());
                }
                let state = &mut self.slots[index].data.nmk;
                state.set_provider(id, next);
                // A node's model override belongs to the CLI that was selected when it was set.
                config.bind_model(kind);
                state.set_agent_config(id, config);
                self.mark_nmk_topology_dirty(index);
                // Provider-specific sessions survive switching back and forth. Opening a fresh session is an explicit command.
                if self.nmk_host_running(index, id) {
                    self.stop_nmk_node_for_settings(index, id, SettingsChange::Node);
                    self.start_nmk_node(index, id)?;
                }
                return Ok(());
            }
            Rename(name) => {
                let label = setting_text(Some(name)).ok_or("Name must contain text")?;
                let state = &mut self.slots[index].data.nmk;
                if let Some(current) = state.managers.get_mut(id) {
                    *current = label;
                } else if let Some(worker) = state.workers.get_mut(id) {
                    worker.label = label;
                } else {
                    return Err("A requirement uses the workflow node name".into());
                }
                self.mark_nmk_topology_dirty(index);
                return Ok(());
            }
            Model(value) => {
                config.bind_model(kind);
                if let Some(model) = setting_text(value) {
                    config.models.insert(kind, model);
                } else {
                    config.models.remove(&kind);
                }
            }
            ModelProvider(value) if kind == AgentKind::Claude => {
                config.claude_provider = setting_text(value);
            }
            ModelProvider(value) => {
                let provider = setting_text(value);
                let live = self.nmk_node_codex_provider(workspace, id);
                let running = self.nmk_host_running(index, id);
                let inherited = self.nmk_inherited_provider(workspace, AgentKind::Codex);
                let state = &mut self.slots[index].data.nmk;
                let pinned = provider.is_some();
                let saved = state.set_agent_model_provider(id, provider, inherited.as_deref());
                let desired = state.agent_codex_model_provider(id, inherited.as_deref());
                if saved {
                    self.mark_nmk_topology_dirty(index);
                }
                if running && (saved || pinned) && live != desired {
                    self.stop_nmk_node_for_settings(index, id, SettingsChange::Node);
                    self.start_nmk_node(index, id)?;
                }
                return Ok(());
            }
            HelixWorkDir(value) => return self.request_nmk_directory(index, id, value),
        }
        if workspace.nmk.agent_config(id) != &config {
            self.slots[index].data.nmk.set_agent_config(id, config);
            self.mark_workspace_store_dirty();
            if self.nmk_host_running(index, id) {
                // A settings restart, like saving the NMK settings (O-70): a cut-off turn is re-sent.
                self.stop_nmk_node_for_settings(index, id, SettingsChange::Node);
                self.start_nmk_node(index, id)?;
            }
        }
        Ok(())
    }

    /// Resolve cwd asynchronously. Example: two quick edits to the same node keep only the newer directory.
    fn request_nmk_directory(
        &mut self,
        index: usize,
        id: &str,
        value: Option<PathBuf>,
    ) -> Result<(), String> {
        let workspace = self.slots[index].data.path.clone();
        let requests = &mut self.slots[index]
            .nmk
            .get_or_insert_default()
            .directory_requests;
        let key = id.to_owned();
        let Some(path) = value.filter(|path| !path.as_os_str().is_empty()) else {
            requests.remove(&key);
            return self.set_nmk_directory(index, id, None);
        };
        let path = workspace.join(path);
        let generation = rand::random::<u64>();
        requests.insert(key, generation);
        let node = id.to_owned();
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let result = async {
                let resolved = tokio::fs::canonicalize(&path).await?;
                if !tokio::fs::metadata(&resolved).await?.is_dir() {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::NotADirectory,
                        "Directory not found",
                    ));
                }
                Ok(resolved)
            }
            .await
            .map_err(|e| format!("{}: {e}", path.display()));
            (tx)(RuntimeEvent::AgentDirectoryValidated(
                workspace, node, generation, result,
            ));
        });
        Ok(())
    }

    /// Consume only the most recent lookup result. Example: a delayed invalid path cannot replace a valid choice.
    pub(in crate::workspace::nmk) fn nmk_directory_validated(
        &mut self,
        path: &Path,
        id: &str,
        generation: u64,
        result: Result<PathBuf, String>,
    ) {
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let key = id.to_owned();
        if view.directory_requests.get(&key) != Some(&generation) {
            return;
        }
        view.directory_requests.remove(&key);
        let Some(index) = self
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|w| w.path == path)
        else {
            return;
        };
        if !self.nmk_node_exists(index, id) {
            return;
        }
        if let Err(err) = result.and_then(|value| self.set_nmk_directory(index, id, Some(value))) {
            self.push_toast(err, ToastLevel::Error);
        }
    }

    /// Save a verified directory. Example: changing the Helix path leaves the live agent session intact.
    fn set_nmk_directory(
        &mut self,
        index: usize,
        id: &str,
        value: Option<PathBuf>,
    ) -> Result<(), String> {
        let state = &mut self.slots[index].data.nmk;
        let mut config = state.agent_config(id).clone();
        if config.helix_work_dir != value {
            config.helix_work_dir = value;
            state.set_agent_config(id, config);
            self.mark_workspace_store_dirty();
        }
        Ok(())
    }
}
