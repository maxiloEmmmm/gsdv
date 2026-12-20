//! Drain side of the NMK Web page: answers from memory (ledger, live nodes, panels) or hands
//! work to the NMK runtime through its one input entry (`RuntimeEvent::Input`).
use super::*;
use crate::nmk_model::{NmkRole, is_n_agent};
use crate::workspace::nmk::NmkInput;
use crate::workspace::remote_nmk::{
    NMK_AGENT_NOT_RUNNING, NmkAgentInput, NmkAgentTarget, NmkApiPayload, NmkApiRequest,
    NmkSnapshot, NmkTell, nmk_panels, nmk_questions, nmk_tree_rows, remote_nmk_not_found,
};

impl WorkspaceController {
    /// Answer one NMK page request in the drain.
    ///
    /// Example: Snapshot("abc") -> the questions and tree of workspace abc.
    pub fn handle_remote_nmk_request(&mut self, request: NmkApiRequest) -> RemoteApiResult {
        let result = match request {
            NmkApiRequest::Snapshot(workspace_id) => self.remote_nmk_snapshot(&workspace_id),
            NmkApiRequest::Input(input) => self.remote_nmk_input(input),
            NmkApiRequest::Key(target, key) => self.remote_nmk_key(&target, key),
            NmkApiRequest::Image(target, stage) => self.remote_nmk_image(&target, stage),
            NmkApiRequest::SessionSubscribe(target) => self.remote_nmk_session(&target),
            NmkApiRequest::Panels(target, since) => self.remote_nmk_panels(&target, since),
            NmkApiRequest::Tell(tell) => self.remote_nmk_tell(tell),
        };
        match result {
            Ok(payload) => RemoteApiResult::Ok(payload),
            Err(error) => RemoteApiResult::Err(error),
        }
    }

    /// The slot of the workspace with this id showing the NMK view.
    /// Example: id of `/w` in NMK view -> Some(0); in the Agent grid -> None.
    fn remote_nmk_workspace(&self, workspace_id: &str) -> Option<usize> {
        self.workspace.slots.iter().position(|slot| {
            slot.data.nmk.mode.is_nmk()
                && data::workspace_store_key(&slot.data.path) == workspace_id
        })
    }

    /// The workspace slot and path of an NMK agent: an N, or an M or K of its ledger.
    /// Example: (abc, "k1") with k1 in the ledger -> Some((0, "/w")); "k99" -> None.
    fn remote_nmk_agent(&self, target: &NmkAgentTarget) -> Option<(usize, PathBuf)> {
        let index = self.remote_nmk_workspace(&target.workspace_id)?;
        let data = &self.workspace.slots[index].data;
        let id = target.agent.as_str();
        let known = match NmkRole::of(id)? {
            NmkRole::N => is_n_agent(id),
            NmkRole::M => data.nmk.managers.contains_key(id),
            NmkRole::K => data.nmk.workers.contains_key(id),
        };
        known.then(|| (index, data.path.clone()))
    }

    /// The page snapshot: the user's questions and the document tree.
    /// Example: d7 pending from n-i-export -> questions [d7 "N · export"].
    fn remote_nmk_snapshot(&self, workspace_id: &str) -> Result<RemoteApiPayload, RemoteApiError> {
        let index = self
            .remote_nmk_workspace(workspace_id)
            .ok_or_else(remote_nmk_not_found)?;
        let data = &self.workspace.slots[index].data;
        let now = crate::file_sink::now_ms();
        let questions = nmk_questions(&data.nmk, now, |agent| {
            self.nmk_agent_label(&data.path, agent)
                .unwrap_or_else(|| agent.to_owned())
        });
        // The same rows the TUI tree draws, from the loaded projection; none before it loads.
        let tree = self
            .workspace
            .nmk_view(&data.path)
            .map(|view| {
                let graph = view
                    .canvas
                    .columns(&data.nmk, &view.requirements, &view.facts);
                let rows = crate::nmk_tree::rows(
                    graph,
                    &data.nmk,
                    &view.requirements,
                    &view.facts,
                    self.app_language,
                    now,
                );
                nmk_tree_rows(&rows, now)
            })
            .unwrap_or_default();
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::Snapshot(
            NmkSnapshot {
                workspace_id: workspace_id.to_owned(),
                name: data.name.clone(),
                questions,
                tree,
            },
        )))
    }

    /// The tree's 「改」: queue the user's words about a node for its owner N through the same
    /// canvas action the TUI tree uses. Example: ("n-…-t001", "先做后端") -> the owner N reads
    /// 「用户对 orbitws#p001/t001 fav 说：先做后端」; empty text -> 400.
    fn remote_nmk_tell(&mut self, tell: NmkTell) -> Result<RemoteApiPayload, RemoteApiError> {
        let text = tell.text.trim();
        if text.is_empty() || tell.node_id.trim().is_empty() {
            return Err(remote_bad_request(
                "invalid_request",
                "node_id and text must not be empty",
            ));
        }
        let index = self
            .remote_nmk_workspace(&tell.workspace_id)
            .ok_or_else(remote_nmk_not_found)?;
        let path = self.workspace.slots[index].data.path.clone();
        self.queue_app_event(AppEvent::Nmk(RuntimeEvent::Canvas(
            path,
            crate::nmk_canvas::NmkCanvasAction::Tell {
                node: tell.node_id,
                text: text.to_owned(),
            },
        )));
        Ok(RemoteApiPayload::AgentOk)
    }

    /// The agent, started first when it has no process: the user's start, as opening it on the
    /// desktop is. Example: k1 stopped -> launched, then (0, "/w"); a K without a worktree -> 409.
    fn remote_nmk_started(
        &mut self,
        target: &NmkAgentTarget,
    ) -> Result<(usize, PathBuf), RemoteApiError> {
        let (index, path) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        if !self.workspace.nmk_host_running(index, &target.agent) {
            self.workspace
                .start_nmk_node(index, &target.agent)
                .map_err(|message| RemoteApiError {
                    status: axum::http::StatusCode::CONFLICT,
                    code: "agent_start_failed",
                    message,
                })?;
        }
        Ok((index, path))
    }

    /// Queue input for the agent through the NMK input entry both frontends use; the node holds
    /// it until its terminal takes it. Example: Reply("继续") to k1 -> pasted, then submitted.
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
    /// Example: "继续" to stopped k1 -> k1 starts and gets "继续" + Enter once it reads keys.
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
        if !self.workspace.nmk_host_running(index, &target.agent) {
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
    /// Example: k1 running -> descriptor "nmk:abc:k1:7"; never started -> `agent_not_running`.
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

    /// The agent's open panels, or None when no panel changed since revision `since`.
    /// Example: (k1, Some(rev)) with the same rev -> Panels(None).
    fn remote_nmk_panels(
        &self,
        target: &NmkAgentTarget,
        since: Option<u64>,
    ) -> Result<RemoteApiPayload, RemoteApiError> {
        let (_, path) = self
            .remote_nmk_agent(target)
            .ok_or_else(remote_nmk_not_found)?;
        let rev = self.panels.rev();
        if since == Some(rev) {
            return Ok(RemoteApiPayload::Nmk(NmkApiPayload::Panels(None)));
        }
        let panels = nmk_panels(self.panels.workspace(&path), &target.agent);
        Ok(RemoteApiPayload::Nmk(NmkApiPayload::Panels(Some((
            rev, panels,
        )))))
    }
}
