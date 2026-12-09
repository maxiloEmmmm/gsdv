pub(crate) mod app;
pub(crate) use gsdv_core::chart_block;

mod i18n;

mod local_image;

use gsdv_core::nmk_canvas;
pub(crate) use gsdv_core::{agent, data, file_sink, hook, nmk_model, session_stream, workflow};
mod outline;
pub(crate) use gsdv_core::panel;
pub(crate) use gsdv_core::perf_log;
mod terminal_host;
mod theme;

mod frontend;

mod diagram;
mod markdown_diagram;
mod repaint_gate;
