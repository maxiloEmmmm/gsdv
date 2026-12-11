//! Desktop workspace, egui views and input handling.
#![recursion_limit = "256"]
#![allow(clippy::too_many_arguments)]
pub mod nmk_canvas;
#[allow(dead_code, unused_variables, unused_imports)]
mod workspace;
use gsdv_core::home;
pub use workspace::{new_app, run};
