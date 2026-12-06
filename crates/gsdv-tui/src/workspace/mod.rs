pub(crate) mod app;
pub(crate) use gsdv_core::chart_block;
pub(crate) use gsdv_core::chart_check;

mod i18n;

mod local_image;

use gsdv_core::nmk_canvas;
pub(crate) use gsdv_core::{
    agent, agent_status_hook, claude_provider, data, file_log, file_sink, hook, nmk_audit,
    nmk_branch, nmk_digest, nmk_git, nmk_guard, nmk_integration, nmk_journal, nmk_mailbox,
    nmk_model, nmk_native_delivery, nmk_procs, nmk_profile, nmk_profile_facts, nmk_qa,
    nmk_run_slots, nmk_runs, nmk_scheduler, nmk_socket, nmk_spec, nmk_startup, nmk_step_sources,
    nmk_trunk, nmk_usage, nmk_worktree, session_stream, workflow,
};
mod outline;
pub(crate) use gsdv_core::panel;
pub(crate) use gsdv_core::perf_log;
mod terminal_host;
mod theme;

pub use agent::{AgentKind, AgentLaunchConfig};
mod frontend;

mod diagram;
mod markdown_diagram;
mod repaint_gate;
