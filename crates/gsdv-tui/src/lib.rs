//! Terminal workspace and its event loop.
#![recursion_limit = "256"]

mod workspace;

pub mod nmk_graph;
pub mod render;
pub use workspace::app::run_tui;
