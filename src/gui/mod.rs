pub(crate) mod agent;
pub(crate) mod agent_status_hook;
mod app;
mod chart_block;
pub(crate) mod chart_check;
mod chart_image;
mod claude_provider;
mod data;
mod diagram;
mod diff_viewer;
mod frame_stats;
mod gpu;
mod gravity_lens;
pub(crate) mod hook;
mod i18n;
mod live_panel;
mod local_image;
mod markdown_chart;
mod markdown_diagram;
mod markdown_preview;
mod nmk_canvas;
mod nmk_model;
mod nmk_native_delivery;
pub(crate) mod nmk_socket;
mod outline;
pub(crate) mod panel;
mod perf_log;
mod repaint_gate;
mod reviewer_adapter;
mod session_stream;
mod terminal_host;
mod theme;
mod workflow;

#[cfg(test)]
mod workflow_test;

pub use agent::{AgentKind, AgentLaunchConfig};
pub use app::{run, run_tui};
