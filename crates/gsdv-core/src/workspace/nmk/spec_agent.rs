//! A plain Agent terminal's way into the specs (design 2.11, G11=a): `gsdv spec add-step` and
//! `gsdv spec submit`, allowed only in a turn the user opened by replying `ok` in that
//! agent's conversation. The check copies `done`'s two conditions: the Enter the user typed
//! while the agent was idle (with the line the input route saw), and the provider's record of
//! the first user message after it (Claude's `UserPromptSubmit` hook, Codex's rollout). The
//! permission ends with the turn.
use super::*;
use crate::nmk_keys::Key;
use serde_json::json;
use std::sync::OnceLock;

/// The word that authorizes one turn, e.g. " OK " counts.
pub const OK_WORD: &str = "ok";

/// Environment variable carrying a plain agent's spec capability.
pub const TOKEN_ENV: &str = "GSDV_SPEC_TOKEN";

/// Rejection when the user has not replied `ok` in the agent's current turn.
pub const NEEDS_OK: &str = "先请用户在本对话里回复 ok（只对用户开启的这一轮有效），再执行 spec 写命令；规则见 `\"${GSDV_BIN:-gsdv}\" spec --help`";

/// Retryable refusal of a plain agent's spec write before the workspace's specs were loaded
/// once (a workspace that never showed its workflow); the load starts with the refusal.
pub const SPECS_LOADING: &str = "规格树还在加载（not in the workflow yet），稍后重试";

/// Prefix of a plain agent's submit refused because the NMK engine cannot run (git missing,
/// too old or not answering); the git problem follows. The view plays no part.
pub const NMK_UNAVAILABLE: &str = "NMK 无法启动";

/// Whether a prompt is the ok word, e.g. "Ok\n" -> true.
fn is_ok(text: &str) -> bool {
    text.trim().eq_ignore_ascii_case(OK_WORD)
}

/// Secret of this gsdv process; capabilities derived from it die with the process.
fn secret() -> u128 {
    static SECRET: OnceLock<u128> = OnceLock::new();
    *SECRET.get_or_init(rand::random)
}

/// The spec capability of one plain agent of one workspace, injected as [`TOKEN_ENV`] at
/// launch and recomputed to check a call; it cannot be derived without the process secret.
/// Example: (/w, "a2") -> "9f…" (32 hex digits), the same for every launch in this process.
pub fn spec_token(workspace: &Path, agent: &str) -> String {
    let mut bytes = secret().to_le_bytes().to_vec();
    bytes.extend_from_slice(workspace.as_os_str().as_encoded_bytes());
    bytes.push(0);
    bytes.extend_from_slice(agent.as_bytes());
    format!("{:032x}", xxhash_rust::xxh3::xxh3_128(&bytes))
}

/// What the user's Enter looked like, waiting for the provider's record of the message.
#[derive(Debug, Clone)]
struct Candidate {
    /// When Enter was pressed; the provider message must come after it.
    at: chrono::DateTime<chrono::Utc>,
    /// The line the input route saw was `ok`.
    typed_ok: bool,
    /// The input route saw every edit of the line (no arrows, no non-ASCII erase).
    reliable: bool,
    /// The provider recorded `ok` as the user message of this turn.
    confirmed: bool,
}

/// Input and turn state of one plain agent.
#[derive(Debug, Default)]
pub struct SpecAgent {
    /// Bytes typed since the previous Enter or Ctrl-U.
    line: Vec<u8>,
    /// The terminal may have edited the line outside this buffer.
    uncertain: bool,
    /// The agent is in a turn (from its status hook).
    busy: bool,
    /// The user's last Enter while idle, and whether it was confirmed as `ok`.
    candidate: Option<Candidate>,
    /// The user's Enter while the agent was busy: the provider queues that message for the
    /// next turn or steers it into the running one (O-22).
    queued: Option<Candidate>,
    /// Provider of the agent's terminal, from its last input.
    kind: Option<AgentKind>,
    /// Its provider session (the Codex thread), from its last input.
    session: Option<String>,
}

/// Plain agents of every open workspace, keyed by (workspace, agent ID); single owner of the
/// ok check.
pub type SpecAgents = BTreeMap<(PathBuf, String), SpecAgent>;

impl WorkspaceRuntime {
    /// Feed what the user typed into an Agent terminal slot (main or subagent) to that plain
    /// agent's `ok` check; both the byte route and the TUI's Enter key come through here.
    /// Example: (0, Main, b"\r") -> Enter of workspace 0's main agent.
    pub fn spec_agent_slot_input(
        &mut self,
        index: usize,
        slot: &crate::workspace::agent_slots::AgentSlotId,
        bytes: &[u8],
    ) {
        use crate::workspace::agent_slots::AgentSlotId;
        let Some(data) = self.slots.get(index).map(|slot| &slot.data) else {
            return;
        };
        let found = match slot {
            AgentSlotId::Main => Some((
                data.agent_id.clone(),
                data.agent_kind,
                data.session_id.clone(),
            )),
            AgentSlotId::Subagent(id) => {
                data.subagents
                    .iter()
                    .find(|agent| &agent.id == id)
                    .map(|agent| {
                        (
                            agent.agent_id.clone(),
                            agent.agent_kind,
                            agent.session_id.clone(),
                        )
                    })
            }
        };
        if let Some((agent, kind, session)) = found {
            let path = data.path.clone();
            self.spec_agent_input(&path, &agent, kind, session, bytes);
        }
    }

    /// Track a plain agent's prompt line from the input route: Enter while idle opens a
    /// candidate; for Codex the rollout's next user message is read in the background.
    /// Example: "ok" + Enter on idle a2 -> candidate (typed ok, reliable).
    pub fn spec_agent_input(
        &mut self,
        workspace: &Path,
        agent: &str,
        kind: AgentKind,
        session: Option<String>,
        bytes: &[u8],
    ) {
        let keys = crate::nmk_keys::keys(bytes);
        let entry = self
            .spec_agents
            .entry((workspace.to_owned(), agent.to_owned()))
            .or_default();
        entry.kind = Some(kind);
        entry.session.clone_from(&session);
        for key in keys {
            match key {
                Key::Enter => {
                    let typed = String::from_utf8_lossy(&entry.line).into_owned();
                    let reliable = !entry.uncertain;
                    entry.line.clear();
                    entry.uncertain = false;
                    if entry.busy {
                        // Enter during a turn: the message is queued for the next turn or
                        // steered into this one; it counts once the provider consumed it.
                        entry.queued = Some(Candidate {
                            at: chrono::Utc::now(),
                            typed_ok: is_ok(&typed),
                            reliable,
                            confirmed: false,
                        });
                        continue;
                    }
                    let at = chrono::Utc::now();
                    entry.candidate = Some(Candidate {
                        at,
                        typed_ok: is_ok(&typed),
                        reliable,
                        confirmed: false,
                    });
                    if kind == AgentKind::Codex
                        && let Some(session) = session.clone()
                    {
                        let tx = self.app_event_tx.clone();
                        let path = workspace.to_owned();
                        let agent = agent.to_owned();
                        crate::task::spawn_on(&self.background_runtime, async move {
                            if let Some(prompt) =
                                crate::session_stream::next_codex_user_input(&session, at).await
                            {
                                (tx)(RuntimeEvent::SpecPrompt(path, agent, Some(at), prompt));
                            }
                        });
                    }
                }
                Key::Erase => {
                    if entry.line.pop().is_some_and(|byte| !byte.is_ascii()) {
                        entry.uncertain = true;
                    }
                }
                Key::Clear => {
                    entry.line.clear();
                    entry.uncertain = false;
                }
                Key::Byte(byte) if entry.line.len() < 4096 => entry.line.push(byte),
                Key::Byte(_) | Key::Other => entry.uncertain = true,
            }
        }
    }

    /// The provider recorded the user message after the candidate Enter (Claude hook: no time;
    /// Codex rollout: the candidate's time). `ok` confirms the turn when the input route saw
    /// `ok` too or could not see the line reliably. Example: Claude prompt "ok" -> confirmed.
    pub fn spec_agent_prompt(
        &mut self,
        workspace: &Path,
        agent: &str,
        at: Option<chrono::DateTime<chrono::Utc>>,
        prompt: &str,
    ) {
        let Some(entry) = self
            .spec_agents
            .get_mut(&(workspace.to_owned(), agent.to_owned()))
        else {
            return;
        };
        // A hook prompt with no candidate is the queued message starting its own turn.
        if at.is_none() && entry.candidate.is_none() {
            entry.candidate = entry.queued.take();
        }
        let Some(candidate) = entry.candidate.as_mut() else {
            return;
        };
        if at.is_some_and(|at| at != candidate.at) {
            return;
        }
        candidate.confirmed = is_ok(prompt) && (!candidate.reliable || candidate.typed_ok);
        crate::nmk_journal::record(
            workspace,
            crate::nmk_journal::NmkEvent::SpecOk,
            json!({"agent": agent, "confirmed": candidate.confirmed,
                "typed_ok": candidate.typed_ok, "reliable": candidate.reliable}),
        );
    }

    /// A plain agent's turn started or ended (status hook: UserPromptSubmit / Stop, not a
    /// failed model request the provider retries); the end of a turn ends its ok. A message the
    /// user queued during the previous turn opens this one.
    /// Example: Stop after the authorized turn -> the next write command is refused.
    pub fn spec_agent_activity(&mut self, workspace: &Path, agent: &str, busy: bool) {
        let entry = self
            .spec_agents
            .entry((workspace.to_owned(), agent.to_owned()))
            .or_default();
        if entry.busy && !busy {
            entry.candidate = None;
        }
        let started = !entry.busy && busy;
        entry.busy = busy;
        if !started || entry.candidate.is_some() {
            return;
        }
        let Some(queued) = entry.queued.take() else {
            return;
        };
        let at = queued.at;
        entry.candidate = Some(queued);
        if entry.kind == Some(AgentKind::Codex)
            && let Some(session) = entry.session.clone()
        {
            let tx = self.app_event_tx.clone();
            let path = workspace.to_owned();
            let agent = agent.to_owned();
            crate::task::spawn_on(&self.background_runtime, async move {
                if let Some(prompt) =
                    crate::session_stream::next_codex_user_input(&session, at).await
                {
                    (tx)(RuntimeEvent::SpecPrompt(path, agent, Some(at), prompt));
                }
            });
        }
    }

    /// The Codex session and Enter time to look up for a plain agent's write command without a
    /// confirmed `ok`, when the user typed while the agent was busy (O-22).
    /// Example: "ok" steered into the running turn -> Some((thread, Enter time)).
    pub(super) fn spec_agent_queued_probe(
        &self,
        workspace: &Path,
        agent: &str,
    ) -> Option<(String, chrono::DateTime<chrono::Utc>)> {
        let entry = self
            .spec_agents
            .get(&(workspace.to_owned(), agent.to_owned()))?;
        if entry
            .candidate
            .as_ref()
            .is_some_and(|candidate| candidate.confirmed)
            || entry.kind != Some(AgentKind::Codex)
        {
            return None;
        }
        Some((entry.session.clone()?, entry.queued.as_ref()?.at))
    }

    /// The provider's first prompt after the busy-time Enter: `ok` makes it the confirmed
    /// candidate of this turn; the queued Enter is used up either way.
    /// Example: Some("ok") with "ok" typed -> confirmed.
    pub(super) fn spec_agent_queued_checked(
        &mut self,
        workspace: &Path,
        agent: &str,
        prompt: Option<&str>,
    ) {
        let Some(entry) = self
            .spec_agents
            .get_mut(&(workspace.to_owned(), agent.to_owned()))
        else {
            return;
        };
        let Some(mut queued) = entry.queued.take() else {
            return;
        };
        let Some(prompt) = prompt else {
            return;
        };
        queued.confirmed = is_ok(prompt) && (!queued.reliable || queued.typed_ok);
        crate::nmk_journal::record(
            workspace,
            crate::nmk_journal::NmkEvent::SpecOk,
            json!({"agent": agent, "confirmed": queued.confirmed, "queued": true,
                "typed_ok": queued.typed_ok, "reliable": queued.reliable}),
        );
        entry.candidate = Some(queued);
    }

    /// Check a plain agent's call: its capability, then the user's `ok` in the current turn.
    /// Example: right token, no ok -> Err(NEEDS_OK).
    pub(super) fn spec_agent_authorize(
        &self,
        workspace: &Path,
        agent: &str,
        token: &str,
    ) -> Result<usize, String> {
        if token != spec_token(workspace, agent) {
            return Err("unknown agent".into());
        }
        let index = self
            .slots
            .iter()
            .position(|slot| slot.data.path == workspace)
            .ok_or("unknown workspace")?;
        let confirmed = self
            .spec_agents
            .get(&(workspace.to_owned(), agent.to_owned()))
            .and_then(|entry| entry.candidate.as_ref())
            .is_some_and(|candidate| candidate.confirmed);
        if !confirmed {
            return Err(NEEDS_OK.into());
        }
        Ok(index)
    }

    /// The projected node a reference names, e.g. "api#k3f9aa" -> its step requirement.
    /// Example: an unknown repository -> Err("工作区里没有仓库 x").
    fn spec_agent_node(
        &self,
        index: usize,
        text: &str,
    ) -> Result<crate::nmk_model::NmkRequirement, String> {
        let facts = self.nmk_facts(index);
        let at = facts
            .graph
            .resolve(&facts.repos, text)
            .map_err(|error| error.to_string())?;
        let id = &facts.graph.nodes[at].id;
        self.nmk_requirements(index)
            .iter()
            .find(|node| &node.spec_id == id)
            .cloned()
            .ok_or_else(|| format!("{text} is not in the workflow"))
    }

    /// Hold an authorized plain-agent submit until the workspace's NMK engine is engaged (its
    /// git check runs on this first need, in either view); the request is replayed then.
    /// Returns the request when it can be handled now: any other command, a refusal (no
    /// capability, no ok) or a Ready engine. Example: first submit in the Agents view -> None.
    pub(super) fn spec_agent_engage(
        &mut self,
        request: crate::nmk_socket::Request,
        reply: tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
        progress: crate::nmk_socket::Progress,
    ) -> Option<(
        crate::nmk_socket::Request,
        tokio::sync::oneshot::Sender<crate::nmk_socket::Reply>,
        crate::nmk_socket::Progress,
    )> {
        use crate::workspace::nmk_entry::{EngineStage, EngineWaiter};
        if !matches!(
            request.command,
            crate::nmk_socket::Command::AgentSubmit { .. }
        ) {
            return Some((request, reply, progress));
        }
        let Ok(index) =
            self.spec_agent_authorize(&request.workspace, &request.agent_id, &request.token)
        else {
            return Some((request, reply, progress));
        };
        if self.slots[index].nmk.as_ref().map(WorkspaceNodes::engine) == Some(EngineStage::Ready) {
            return Some((request, reply, progress));
        }
        self.nmk_engage(
            index,
            EngineWaiter::Request(Box::new(request), reply, progress),
        );
        None
    }

    /// Run a plain agent's `gsdv spec add-step` / `submit` once its capability and the user's
    /// `ok` in this turn check out. add-step writes like the task's N would; submit reads the
    /// step's committed cases first, then opens the change with the step's N as its source.
    /// Example: AgentSubmit{api#k3f9aa} after ok -> Submit job for the step.
    pub(super) fn spec_agent_command(
        &mut self,
        req: crate::nmk_socket::Request,
    ) -> Result<super::result::Handled, String> {
        use crate::nmk_socket::Command;
        let index = self.spec_agent_authorize(&req.workspace, &req.agent_id, &req.token)?;
        if *self.workspace_store_paused.borrow() {
            return Err(crate::nmk_native_delivery::STORAGE_PAUSED.into());
        }
        // References resolve against the latest load; a workspace that never loaded its specs
        // (Agents view, Workflow never shown) loads them now and the caller retries.
        if !self
            .nmk_view(&req.workspace)
            .is_some_and(|view| view.facts.loaded)
        {
            (self.present)(Presentation::Refresh(req.workspace.clone()));
            return Err(SPECS_LOADING.into());
        }
        match req.command {
            Command::AgentAddStep { task, title, body } => self
                .nmk_spec_job(
                    index,
                    super::spec::SpecActor::Agent,
                    &task,
                    crate::nmk_spec::Edit::AddStep { title, body },
                    &[],
                )
                .map(super::result::Handled::Spec),
            Command::AgentSubmit { step, text } => {
                // Reached only with the engine Ready (spec_agent_engage), whatever the view.
                if self.slots[index].data.nmk.environment_pause.is_some() {
                    return Err("NMK is paused".into());
                }
                let node = self.spec_agent_node(index, &step)?;
                if node.kind != data::WorkflowAgentTargetKind::Step {
                    return Err(format!(
                        "{step} is not a step: {}",
                        crate::nmk_model::DEVELOPMENT_FROM_STEP
                    ));
                }
                let branch = self.nmk_spec_branch(index, &node.repo)?;
                let repo = self.nmk_repo_path(index, &node.repo);
                Ok(super::result::Handled::Submit(super::spec::SubmitJob {
                    workspace: req.workspace,
                    actor: node.id.clone(),
                    token: req.token,
                    text,
                    node,
                    repo,
                    branch,
                    agent: Some(req.agent_id),
                }))
            }
            _ => Err("not a plain agent command".into()),
        }
    }

    /// Open a development change for a step on a plain agent's behalf: the step's N is its
    /// source (it gets the delivery, online or on its next start), M gets the K portrait.
    /// Example: api#k3f9aa -> {"change_id": "c91", "source_n": "n-…-k3f9aa"}.
    pub(super) fn spec_agent_submit(
        &mut self,
        index: usize,
        step: &crate::nmk_model::NmkRequirement,
        text: &str,
    ) -> crate::nmk_socket::Reply {
        use crate::nmk_model::NmkTaskKind;
        let state = &mut self.slots[index].data.nmk;
        let change_id = state.submit_change(step, NmkTaskKind::Development, text)?;
        let manager = state.changes[&change_id].manager.clone();
        self.nmk_use_submit_grant(index, &step.id, &change_id);
        self.mark_nmk_topology_dirty(index);
        let submit = format!(
            "submit {change_id} development plan 0 from a plain agent for {} (its N is the source); node={}; document={}\n{text}\nDispatch it with `gsdv nmk dispatch {change_id} TEXT --plan 0 --to K` or `--new`.",
            step.id,
            step.path,
            step.document.display()
        );
        self.nmk_profile_request(
            index,
            &change_id,
            super::profile::ProfileFor::Submit {
                manager: manager.clone(),
                text: submit,
            },
        );
        Ok(json!({"change_id": change_id, "manager": manager, "source_n": step.id}))
    }
}
