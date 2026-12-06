//! Terminal workspace and its event loop.
#![recursion_limit = "256"]

#[allow(dead_code, unused_imports, unused_variables)]
mod workspace;

pub mod nmk_graph;
pub mod render;
pub use workspace::app::run_tui;
#[allow(dead_code)]
fn debug_log(_: std::fmt::Arguments<'_>) {}
