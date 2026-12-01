//! Apply node menu actions to the selected logical agent and its native terminal.
use super::*;
use crate::gui::nmk_model::NmkAgentAction;

/// Normalize an optional text override. Example: a whitespace-only model restores the provider default.
fn setting_text(text: Option<String>) -> Option<String> {
    text.and_then(|s| {
        let trimmed = s.trim();
        (!trimmed.is_empty()).then(|| trimmed.to_owned())
    })
}

impl GsdvGuiApp {
    /// Apply an action to its originating workspace. Example: a delayed M1 menu event cannot mutate the newly active workspace.
    pub(in crate::gui::app) fn apply_nmk_agent_action(
        &mut self,
        path: &Path,
        id: &str,
        action: NmkAgentAction,
    ) {
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        if let Err(error) = self.nmk_agent_action(index, id, action) {
            self.push_toast(error, theme::danger());
        }
    }

    /// Update persistent settings or control this node's PTY. Example: change the model of live K1 -> restart K1 only.
    pub(in crate::gui::app) fn nmk_agent_action(
        &mut self,
        index: usize,
        id: &str,
        action: NmkAgentAction,
    ) -> Result<(), String> {
        use NmkAgentAction::*;
        let workspace = self.workspaces.get(index).ok_or("Unknown workspace")?;
        if !self.nmk_node_exists(index, id) {
            return Err("Unknown NMK node".into());
        }
        let kind = workspace.nmk.provider(id, workspace.agent_kind);
        let mut config = workspace.nmk.agent_config(id).clone();
        match action {
            Start | Restart { .. } => {
                config.stopped = false;
                let state = &mut self.workspaces[index].nmk;
                state.set_agent_config(id, config);
                // An explicit user start is the only way to clear a tripped repeat breaker.
                state.unhealthy.remove(id);
                if matches!(action, Restart { resume: false }) {
                    state.clear_session(id, kind);
                }
                self.mark_workspace_store_dirty();
                if matches!(action, Restart { .. }) {
                    self.stop_nmk_node(index, id);
                }
                return self.start_nmk_node(index, id);
            }
            Stop => {
                config.stopped = true;
                self.workspaces[index].nmk.set_agent_config(id, config);
                self.mark_workspace_store_dirty();
                self.stop_nmk_node(index, id);
                return Ok(());
            }
            Switch(next) => {
                if next == kind {
                    return Ok(());
                }
                let state = &mut self.workspaces[index].nmk;
                state.set_provider(id, next);
                // A node's model override belongs to the CLI that was selected when it was set.
                config.model = None;
                state.set_agent_config(id, config);
                self.mark_nmk_topology_dirty(index);
                // Provider-specific sessions survive switching back and forth. Opening a fresh session is an explicit command.
                if self.nmk_host_running(index, id) {
                    self.stop_nmk_node(index, id);
                    self.start_nmk_node(index, id)?;
                }
                return Ok(());
            }
            Rename(name) => {
                let label = setting_text(Some(name)).ok_or("Name must contain text")?;
                let state = &mut self.workspaces[index].nmk;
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
            Model(value) => config.model = setting_text(value),
            ModelProvider(value) => {
                if kind != AgentKind::Codex {
                    return Err("This Agent does not use a Codex provider".into());
                }
                let provider = setting_text(value);
                let running = self.nmk_host_running(index, id);
                let inherited =
                    self.nmk_inherited_provider(&self.workspaces[index], AgentKind::Codex);
                let inherited = inherited.as_deref();
                let state = &mut self.workspaces[index].nmk;
                let previous = state.agent_codex_model_provider(id, inherited);
                if state.set_agent_model_provider(id, provider, inherited) {
                    let changed = previous != state.agent_codex_model_provider(id, inherited);
                    self.mark_nmk_topology_dirty(index);
                    if running && changed {
                        self.stop_nmk_node(index, id);
                        self.start_nmk_node(index, id)?;
                    }
                }
                return Ok(());
            }
            WorkDir(value) => return self.request_nmk_directory(index, id, false, value),
            HelixWorkDir(value) => return self.request_nmk_directory(index, id, true, value),
        }
        if workspace.nmk.agent_config(id) != &config {
            self.workspaces[index].nmk.set_agent_config(id, config);
            self.mark_workspace_store_dirty();
            if self.nmk_host_running(index, id) {
                self.stop_nmk_node(index, id);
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
        helix: bool,
        value: Option<PathBuf>,
    ) -> Result<(), String> {
        let workspace = self.workspaces[index].path.clone();
        let requests = &mut self
            .nmk_views
            .entry(workspace.clone())
            .or_default()
            .directory_requests;
        let key = (id.to_owned(), helix);
        let Some(path) = value.filter(|path| !path.as_os_str().is_empty()) else {
            requests.remove(&key);
            return self.set_nmk_directory(index, id, helix, None);
        };
        let path = workspace.join(path);
        let generation = rand::random::<u64>();
        requests.insert(key, generation);
        let node = id.to_owned();
        let tx = self.app_event_tx.clone();
        self.background_runtime.spawn(async move {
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
            let _ = tx.send(AppEvent::NmkAgentDirectoryValidated(
                workspace, node, helix, generation, result,
            ));
        });
        Ok(())
    }

    /// Consume only the most recent lookup result. Example: a delayed invalid path cannot replace a valid choice.
    pub(in crate::gui::app) fn nmk_directory_validated(
        &mut self,
        path: &Path,
        id: &str,
        helix: bool,
        generation: u64,
        result: Result<PathBuf, String>,
    ) {
        let Some(view) = self.nmk_views.get_mut(path) else {
            return;
        };
        let key = (id.to_owned(), helix);
        if view.directory_requests.get(&key) != Some(&generation) {
            return;
        }
        view.directory_requests.remove(&key);
        let Some(index) = self.workspaces.iter().position(|w| w.path == path) else {
            return;
        };
        if !self.nmk_node_exists(index, id) {
            return;
        }
        if let Err(err) =
            result.and_then(|value| self.set_nmk_directory(index, id, helix, Some(value)))
        {
            self.push_toast(err, theme::danger());
        }
    }

    /// Save a verified directory. Example: changing the Helix path leaves the live agent session intact.
    fn set_nmk_directory(
        &mut self,
        index: usize,
        id: &str,
        helix: bool,
        value: Option<PathBuf>,
    ) -> Result<(), String> {
        let state = &mut self.workspaces[index].nmk;
        let mut config = state.agent_config(id).clone();
        let field = if helix {
            &mut config.helix_work_dir
        } else {
            &mut config.work_dir
        };
        if *field == value {
            return Ok(());
        }
        *field = value;
        state.set_agent_config(id, config);
        self.mark_workspace_store_dirty();
        if !helix && self.nmk_host_running(index, id) {
            self.stop_nmk_node(index, id);
            self.start_nmk_node(index, id)?;
        }
        Ok(())
    }
}
