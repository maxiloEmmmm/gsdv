//! Drain side of the NMK Web page: answers from memory (the shared view model, live nodes,
//! panels) or hands work to the NMK runtime: the view's clicks through
//! `WorkspaceRuntime::nmk_web_action` (answered with the runtime's result), an agent's input
//! through `RuntimeEvent::Input`.
use super::*;
use crate::nmk_cli::Command;
use crate::nmk_view::NmkAction;
use crate::workspace::nmk::{Look, NmkInput, What};
use crate::workspace::remote_nmk::{
    NMK_AGENT_NOT_RUNNING, NmkAgentInput, NmkAgentTarget, NmkApiPayload, NmkApiRequest,
    NmkSnapshot, NmkWebAction, PanelState, nmk_panel_shows, nmk_panels, remote_nmk_not_found,
};

/// Where a request's result goes.
type Reply = tokio::sync::oneshot::Sender<RemoteApiResult>;

/// Send a request's result; a client that left takes none. Example: Err(409) -> the page shows
/// its message.
fn answer(reply: Reply, result: Result<RemoteApiPayload, RemoteApiError>) {
    let _ = reply.send(match result {
        Ok(payload) => RemoteApiResult::Ok(payload),
        Err(error) => RemoteApiResult::Err(error),
    });
}

/// The runtime's refusal of an action. Example: "d9: d9 is no longer pending" -> 409
/// `nmk_action_refused` with it.
fn refused(message: String) -> RemoteApiError {
    RemoteApiError {
        status: axum::http::StatusCode::CONFLICT,
        code: "nmk_action_refused",
        message,
    }
}

/// The reason in a command's refusal in JSON. Example: "{\"error\":\"no change c99\"}" -> "no change
/// c99".
fn reason(text: &str) -> String {
    let value: Option<serde_json::Value> = serde_json::from_str(text).ok();
    let error = value.as_ref().and_then(|value| value["error"].as_str());
    error.unwrap_or(text).to_owned()
}

impl WorkspaceController {
    /// Answer one NMK page request in the drain; a click that waits for a check is answered when
    /// that is back.
    ///
    /// Example: Snapshot("abc") -> the view model of workspace abc.
    pub fn handle_remote_nmk_request(&mut self, request: NmkApiRequest, reply: Reply) {
        let result = match request {
            NmkApiRequest::Snapshot(workspace_id) => self.remote_nmk_snapshot(&workspace_id),
            NmkApiRequest::Overview(workspace_id) => self.remote_nmk_overview(&workspace_id),
            NmkApiRequest::Machines(workspace_id) => self.remote_nmk_machines(&workspace_id),
            NmkApiRequest::Action(action) => return self.remote_nmk_action(action, reply),
            NmkApiRequest::Input(input) => self.remote_nmk_input(input),
            NmkApiRequest::Key(target, key) => self.remote_nmk_key(&target, key),
            NmkApiRequest::Image(target, stage) => self.remote_nmk_image(&target, stage),
            NmkApiRequest::SessionSubscribe(target) => self.remote_nmk_session(&target),
            NmkApiRequest::Panels(target, since) => self.remote_nmk_panels(&target, since),
            NmkApiRequest::PanelImage(target, path) => self.remote_nmk_panel_image(&target, path),
            NmkApiRequest::Look(workspace, look) => {
                return self.remote_nmk_look(workspace.as_deref(), look, reply);
            }
        };
        answer(reply, result);
    }

    /// The slot of the workspace with this id where NMK was started, whichever view the desktop
    /// shows. Example: id of `/w` with a ledger -> Some(0); a workspace without NMK -> None.
    fn remote_nmk_workspace(&self, workspace_id: &str) -> Option<usize> {
        self.workspace.slots.iter().position(|slot| {
            slot.data.nmk_ledger.started()
                && data::workspace_store_key(&slot.data.path) == workspace_id
        })
    }

    /// A read-only command over HTTP, answered as soon as what it reads is there; a refusal is 404 for
    /// one that names a change, a question or a document, else 400, with the command's own JSON.
    /// Example: (None, `changes`) -> the open changes of the shown workspace.
    fn remote_nmk_look(&mut self, workspace: Option<&str>, look: Look, reply: Reply) {
        let named = |at: usize, name: &str| {
            let path = &self.workspace.slots[at].data.path;
            path.file_name().is_some_and(|folder| folder == name)
                || path.as_os_str() == name
                || data::workspace_store_key(path) == name
        };
        let mut started = (0..self.workspace.slots.len())
            .filter(|at| self.workspace.slots[*at].data.nmk_ledger.started());
        let index = match workspace {
            Some(name) => started.find(|at| named(*at, name)),
            None => {
                let shown = self.active_workspace();
                started.clone().find(|at| *at == shown).or(started.next())
            }
        };
        let Some(index) = index else {
            return answer(reply, Err(remote_nmk_not_found()));
        };
        let one = match &look.what {
            What::Command(command) => {
                matches!(command, Command::Change { .. } | Command::Question { .. })
            }
            What::Texts(ask) => ask.node.is_some(),
        };
        let (tx, rx) = tokio::sync::oneshot::channel();
        self.workspace.nmk_look(index, look, tx);
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = match rx.await {
                Ok(Ok(value)) => Ok(RemoteApiPayload::Nmk(NmkApiPayload::Look(value))),
                Ok(Err(text)) => {
                    let error = remote_bad_request("nmk_read_refused", reason(&text));
                    Err(match one {
                        true => RemoteApiError {
                            status: axum::http::StatusCode::NOT_FOUND,
                            ..error
                        },
                        false => error,
                    })
                }
                Err(_) => Err(remote_nmk_not_found()),
            };
            answer(reply, result);
        });
    }

    /// The workspace slot and path of an NMK agent of its ledger (a main dialogue, N or M).
    /// Example: (abc, "m1") with m1 in the ledger -> Some((0, "/w")); "m99" -> None.
    fn remote_nmk_agent(&self, target: &NmkAgentTarget) -> Option<(usize, PathBuf)> {
        let index = self.remote_nmk_workspace(&target.workspace_id)?;
        let data = &self.workspace.slots[index].data;
        let known = data
            .nmk_ledger
            .get()
            .is_ok_and(|ledger| ledger.agents.contains_key(&target.agent));
        known.then(|| (index, data.path.clone()))
    }

    /// The page snapshot: the workspace's NMK view model, reused from the frontends' cache.
    /// Example: "abc" of /w -> {workspace_id: abc, name: "w", view: Some(Main, …)}; the NMK view
    /// not set up yet -> view None (the page shows it loading).
    fn remote_nmk_snapshot(
        &mut self,
        workspace_id: &str,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let index = self
            .remote_nmk_workspace(workspace_id)
            .ok_or_else(remote_nmk_not_found)?;
        self.workspace.nmk_serve_page(index);
        let data = &self.workspace.slots[index].data;
        let (name, path) = (data.name.clone(), data.path.clone());
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::Snapshot(
            NmkSnapshot {
                workspace_id: workspace_id.to_owned(),
                name,
                language: self.app_language,
                view: self.workspace.nmk_view_model(&path),
            },
        )))
    }

    /// The overview page of a workspace: the model the desktop shows, its past read from the
    /// journal at the first request.
    /// Example: "abc" of /w -> [Main {rows: […]}].
    fn remote_nmk_overview(
        &mut self,
        workspace_id: &str,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let index = self
            .remote_nmk_workspace(workspace_id)
            .ok_or_else(remote_nmk_not_found)?;
        self.workspace.nmk_want_history(index);
        let path = self.workspace.slots[index].data.path.clone();
        let overview = self.workspace.nmk_overview_model(&path, self.app_language);
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::Overview(overview)))
    }

    /// The test machines of a workspace as last read; asking again within a second keeps them fresh.
    /// Example: "abc" the first time -> Waiting, soon after lab1 and lab2.
    fn remote_nmk_machines(
        &mut self,
        workspace_id: &str,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let index = self
            .remote_nmk_workspace(workspace_id)
            .ok_or_else(remote_nmk_not_found)?;
        let path = self.workspace.slots[index].data.path.clone();
        let machines = self.workspace.nmk_look_at_machines(&path);
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::Machines(machines)))
    }

    /// A click of the page, applied by the NMK runtime right here in the drain (the shared
    /// steps of the desktop's action without its center); a refusal comes back as 409 with the
    /// runtime's reason, and the next snapshot shows the effect.
    /// Example: {abc, Pending("d1")} -> the agent that answers d1 runs and has it, {agent: "n3"};
    /// {abc, Pending("d9")} answered already -> 409 `nmk_action_refused` "d9: d9 is no longer pending".
    fn remote_nmk_action(&mut self, request: NmkWebAction, reply: Reply) {
        let Some(index) = self.remote_nmk_workspace(&request.workspace_id) else {
            return answer(reply, Err(remote_nmk_not_found()));
        };
        let action = match request.action.into_action() {
            Ok(action) => action,
            Err(message) => {
                let error = remote_bad_request("invalid_request", message);
                return answer(reply, Err(error));
            }
        };
        let path = self.workspace.slots[index].data.path.clone();
        // The page opens the agent its click led to, so it is named right away.
        let (action, agent) = match self.workspace.nmk_named_agent(index, &action) {
            None => (action, None),
            Some(Ok(id)) => (NmkAction::OpenAgent(id.clone()), Some(id)),
            Some(Err(message)) => return answer(reply, Err(refused(message))),
        };
        let done = move |result: Result<(), String>| {
            let done = |()| RemoteApiPayload::Nmk(NmkApiPayload::Done(agent));
            answer(reply, result.map(done).map_err(refused));
        };
        self.workspace.nmk_web_action(&path, action, Box::new(done));
    }

    /// The agent, started first when it has no process through the runtime's launch path (its
    /// recorded session resumed); the desktop's center stays as it is.
    /// Example: n1 stopped -> launched, then (0, "/w"); a refused start -> 409; a check has to
    /// answer first -> `agent_starting`, which the request's handler sends again.
    fn remote_nmk_started(
        &mut self,
        target: &NmkAgentTarget,
    ) -> Result<(usize, PathBuf), RemoteApiError> {
        let (index, path) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        if !self.workspace.nmk_agent_running(index, &target.agent) {
            if self.workspace.nmk_start_waits(index, &target.agent) {
                self.workspace.nmk_start_when_checked(index, &target.agent);
                return Err(remote_agent_starting());
            }
            self.workspace
                .nmk_ensure_running(index, &target.agent)
                .map_err(|message| RemoteApiError {
                    status: axum::http::StatusCode::CONFLICT,
                    code: "agent_start_failed",
                    message,
                })?;
        }
        Ok((index, path))
    }

    /// Queue input for the agent through the NMK input entry both frontends use; the node holds
    /// it until its terminal takes it. Example: Reply("继续") to n1 -> pasted, then submitted.
    fn queue_remote_nmk_input(&self, index: usize, path: PathBuf, agent: &str, input: NmkInput) {
        let kind = self
            .workspace
            .nmk_agent_kind(&self.workspace.slots[index].data, agent);
        self.queue_app_event(AppEvent::Nmk(RuntimeEvent::Input(
            path,
            agent.to_owned(),
            kind,
            input,
        )));
    }

    /// Text from the page, submitted as one line; a stopped agent is started first.
    /// Example: "继续" to stopped n1 -> n1 starts and gets "继续" + Enter once it reads keys.
    fn remote_nmk_input(
        &mut self,
        input: NmkAgentInput,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        if input.text.trim().is_empty() {
            return Err(remote_bad_request(
                "invalid_request",
                "text must not be empty",
            ));
        }
        let target = NmkAgentTarget {
            workspace_id: input.workspace_id,
            agent: input.agent,
        };
        let (index, path) = self.remote_nmk_started(&target)?;
        self.queue_remote_nmk_input(index, path, &target.agent, NmkInput::Reply(input.text));
        Ok(RemoteApiPayload::AgentOk)
    }

    /// A key from the agent's session socket; ignored while the agent has no process.
    /// Example: Up -> ESC [ A; Enter -> the terminal's submit key.
    fn remote_nmk_key(
        &mut self,
        target: &NmkAgentTarget,
        key: TerminalRemoteKey,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let (index, path) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        if !self.workspace.nmk_agent_running(index, &target.agent) {
            return Err(remote_nmk_not_found());
        }
        let input = match key {
            TerminalRemoteKey::Up => NmkInput::Keys(b"\x1b[A".to_vec()),
            TerminalRemoteKey::Down => NmkInput::Keys(b"\x1b[B".to_vec()),
            TerminalRemoteKey::Left => NmkInput::Keys(b"\x1b[D".to_vec()),
            TerminalRemoteKey::Right => NmkInput::Keys(b"\x1b[C".to_vec()),
            TerminalRemoteKey::Escape => NmkInput::Keys(b"\x1b".to_vec()),
            // An empty reply is just the submit key, encoded for the terminal's keyboard mode.
            TerminalRemoteKey::Enter => NmkInput::Reply(String::new()),
        };
        self.queue_remote_nmk_input(index, path, &target.agent, input);
        Ok(RemoteApiPayload::AgentOk)
    }

    /// An image for the agent, like the Agent page's: clipboard first, then the paste key and
    /// submit, both through the NMK input entry. A stopped agent is started first.
    /// Example: desktop, Decoded(800x600) -> clipboard image, Ctrl+V, Enter.
    fn remote_nmk_image(
        &mut self,
        target: &NmkAgentTarget,
        stage: RemoteImageStage,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let copy_image = self.port.copy_image.clone();
        let paste = match (stage, copy_image) {
            (RemoteImageStage::Decoded(image), Some(copy_image)) => {
                let started = self.remote_nmk_started(target)?;
                copy_image(&image);
                Some(started)
            }
            (RemoteImageStage::Paste(false), None) => {
                self.remote_nmk_started(target)?;
                None
            }
            (RemoteImageStage::Paste(true), None) => Some(self.remote_nmk_started(target)?),
            (RemoteImageStage::Decoded(_), None) => {
                return Err(remote_bad_request("image", "expected terminal clipboard"));
            }
            (RemoteImageStage::Paste(_), Some(_)) => {
                return Err(remote_bad_request("image", "expected desktop image"));
            }
        };
        if let Some((index, path)) = paste {
            let agent = target.agent.as_str();
            let bytes = REMOTE_AGENT_IMAGE_PASTE_BYTES.to_vec();
            self.queue_remote_nmk_input(index, path.clone(), agent, NmkInput::Keys(bytes));
            self.queue_remote_nmk_input(index, path, agent, NmkInput::Reply(String::new()));
        }
        Ok(RemoteApiPayload::AgentOk)
    }

    /// The session-file stream of the agent's live process, keyed by its generation so a
    /// restarted process gets a stream of its own.
    /// Example: n1 running -> descriptor "nmk:abc:n1:7"; never started -> `agent_not_running`.
    fn remote_nmk_session(
        &mut self,
        target: &NmkAgentTarget,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let (_, path) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        let Some(generation) = self.workspace.nmk_generation(&path, &target.agent) else {
            return Err(RemoteApiError {
                status: axum::http::StatusCode::CONFLICT,
                code: NMK_AGENT_NOT_RUNNING,
                message: "the agent is not running; input starts it".to_owned(),
            });
        };
        let Some(host) = self.workspace.nmk_host(&path, &target.agent) else {
            return Err(remote_agent_starting());
        };
        Ok(RemoteApiPayload::AgentSessionSubscription(
            SessionStreamDescriptor {
                stream_key: format!("nmk:{}:{}:{generation}", target.workspace_id, target.agent),
                source: host.session_source(),
            },
        ))
    }

    /// The agent's activity and open panels, or None when neither changed since `since`.
    /// Example: (n1, Some((rev, Idle))) with the same rev and n1 idle -> Panels(None).
    fn remote_nmk_panels(
        &self,
        target: &NmkAgentTarget,
        since: Option<PanelState>,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let (_, path) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        let activity = self.workspace.nmk_activity(&path, &target.agent);
        let state = (self.panels.rev(), activity);
        if since == Some(state) {
            return Ok(RemoteApiPayload::Nmk(NmkApiPayload::Panels(None)));
        }
        let panels = nmk_panels(self.panels.workspace(&path), &target.agent, activity);
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::Panels(Some((
            state, path, panels,
        )))))
    }

    /// Whether the page may have the image file at `path`: an open panel of the agent shows it.
    /// Example: (n1, /w/shot.png) in n1's panel -> PanelImage; a path no panel shows -> 404.
    fn remote_nmk_panel_image(
        &self,
        target: &NmkAgentTarget,
        path: PathBuf,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let (_, workspace) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        if !nmk_panel_shows(self.panels.workspace(&workspace), &target.agent, &path) {
            return Err(remote_nmk_not_found());
        }
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::PanelImage(path)))
    }
}
