//! Services shared by the desktop and terminal workspaces.
pub mod agent;
pub mod agent_status_hook;
pub mod claude_provider;
pub mod data;
pub mod file_log;
pub mod file_sink;
pub mod home;
pub mod hook;
pub mod nmk_audit;
pub mod nmk_block;
pub mod nmk_branch;
pub mod nmk_canvas;
pub mod nmk_contract;
pub mod nmk_digest;
pub mod nmk_draft;
pub mod nmk_git;
pub mod nmk_guard;
pub mod nmk_integration;
pub mod nmk_journal;
pub mod nmk_keys;
pub mod nmk_mailbox;
pub mod nmk_model;
pub mod nmk_native_delivery;
pub mod nmk_procs;
pub mod nmk_profile;
pub mod nmk_profile_facts;
pub mod nmk_replies;
pub mod nmk_run_slots;
pub mod nmk_runs;
pub mod nmk_scheduler;
pub mod nmk_socket;
pub mod nmk_spec;
pub mod nmk_startup;
pub mod nmk_step_sources;
pub mod nmk_suite_run;
pub mod nmk_trunk;
pub mod nmk_usage;
pub mod nmk_worktree;
pub mod session_stream;
pub mod workflow;

#[cfg(test)]
mod workflow_test;

pub mod chart_block;
pub mod chart_check;
pub mod cli;
pub mod install;
pub mod panel;
pub mod perf_log;
pub mod pty_events;
pub mod terminal_launch;

pub mod diagram_block;
pub mod i18n;
pub mod web_assets;
pub mod workspace;
