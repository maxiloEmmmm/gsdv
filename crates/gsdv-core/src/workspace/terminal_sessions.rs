//! Shell, editor, and agent sessions owned by one workspace.
use super::agent_slots::AgentSlotId;
use super::terminal_host::WorkspaceTerminalHost;
use std::collections::BTreeMap;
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
}
