//! Desktop workspace, egui views and input handling.
#![recursion_limit = "256"]
#![allow(clippy::too_many_arguments)]
pub mod nmk_canvas;
#[allow(dead_code, unused_variables, unused_imports)]
mod workspace;
use gsdv_core::home;
pub use workspace::{new_app, run};

/// 行内公式占位字符（strut）的字形机制：`examples/egui_strut_probe.rs` 与
/// `tests/e2e/third_party/egui_strut_fallback.sh` 用它验证 egui 的行为。
pub mod math_strut {
    pub use crate::workspace::math_inline::{
        STRUT_CHAR, STRUT_FAMILY, strut_family, strut_rasterizer, strut_width,
    };
}
