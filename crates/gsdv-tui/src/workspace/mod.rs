pub(crate) mod app;
pub(crate) use gsdv_core::chart_block;

mod i18n;

mod local_image;

use gsdv_core::nmk_canvas;
pub(crate) use gsdv_core::panel;
pub(crate) use gsdv_core::perf_log;
pub(crate) use gsdv_core::{agent, data, file_sink, nmk_model, workflow};
mod terminal_host;
use gsdv_core::workspace::palette as theme;

mod diagram;
mod markdown_diagram;
