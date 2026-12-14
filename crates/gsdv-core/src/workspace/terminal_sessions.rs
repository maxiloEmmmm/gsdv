//! Shell, editor, and agent sessions owned by one workspace.
use super::agent_slots::AgentSlotId;
use super::terminal_host::WorkspaceTerminalHost;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
/// Terminal hosts owned by one workspace.
#[derive(Default)]
pub struct WorkspaceTerminalHosts {
    /// Main agent and subagent terminal hosts keyed by slot.
    pub agents: BTreeMap<AgentSlotId, AgentHostSlot>,
    /// Workspace shell drawer host.
    pub workspace: Option<WorkspaceTerminalHost>,
    /// Workspace Helix drawer host.
    pub helix: Option<WorkspaceTerminalHost>,
    /// Last workspace shell spawn error.
    pub workspace_error: Option<String>,
    /// Last Workspace Helix spawn error.
    pub helix_error: Option<String>,
}
/// Terminal host/error pair for one agent slot.
#[derive(Default)]
pub struct AgentHostSlot {
    /// Live embedded terminal process.
    pub host: Option<WorkspaceTerminalHost>,
    /// Last spawn error for this slot.
    pub error: Option<String>,
    /// Whether the user stopped this Agent for the current app run.
    pub manually_stopped: bool,
    /// Codex thread the next spawn's new session continues after the user changed this
    /// Agent's provider (O-38); taken by that spawn, e.g. the old frank thread.
    pub continue_session: Option<String>,
    /// Id of the latest process launched for this slot, exported as `GSDV_AGENT_LAUNCH`; hook
    /// reports from any other process are dropped, e.g. "4242-7". None until the first launch.
    launch: Option<String>,
}

/// Launch ids handed out by this gsdv process. The pid prefix keeps them apart from the ids of
/// an earlier gsdv run whose agents may still be alive.
static NEXT_LAUNCH: AtomicU64 = AtomicU64::new(1);

impl AgentHostSlot {
    /// Record a new process launch for this slot and return its id. Example: pid 4242 -> "4242-7".
    pub fn begin_launch(&mut self) -> String {
        let launch = format!(
            "{}-{}",
            std::process::id(),
            NEXT_LAUNCH.fetch_add(1, Ordering::Relaxed)
        );
        self.launch = Some(launch.clone());
        launch
    }

    /// Whether a hook report comes from this slot's current process. A report without a launch
    /// (a process this gsdv did not start, or one started by an older gsdv) counts only while
    /// this run has not launched the slot. Example: current "4242-7": "4242-7" -> true,
    /// "4242-6" -> false, "" -> false; never launched: "" -> true, "4242-6" -> false.
    pub fn accepts_launch(&self, launch: &str) -> bool {
        self.launch.as_deref().unwrap_or("") == launch
    }

    /// Whether a hook report is this slot's own: its current launch, and, when a Claude names
    /// its pid, the process running in the slot (or that process's wrapper). A `claude -p` the
    /// Agent ran in its shell has the same launch but a pid of its own.
    /// Example: launch current, pids [4242, 4100], host pid 4242 -> true; pids [5000, 4990] ->
    /// false; pids [] (Codex, older hooks) or no live host -> the launch decides.
    pub fn accepts_report(&self, launch: &str, agent_pids: &[u32]) -> bool {
        let own_process = agent_pids.is_empty()
            || self
                .host
                .as_ref()
                .and_then(WorkspaceTerminalHost::child_pid)
                .is_none_or(|pid| agent_pids.contains(&pid));
        self.accepts_launch(launch) && own_process
    }
}
