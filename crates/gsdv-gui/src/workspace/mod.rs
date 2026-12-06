mod app;
pub(crate) use gsdv_core::chart_block;
pub(crate) use gsdv_core::chart_check;
mod chart_image;
mod diagram;
mod diagram_view;
mod frame_stats;
mod gpu;
mod gravity_lens;
mod i18n;
mod live_panel;
mod local_image;
mod markdown_chart;
mod markdown_diagram;
mod markdown_preview;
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
mod repaint_gate;
mod terminal_host;
mod theme;

pub use agent::{AgentKind, AgentLaunchConfig};
pub use app::run;
