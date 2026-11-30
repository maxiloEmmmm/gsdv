//! 组件逻辑（与后端无关，只用 std）：标题、tooltip、视口（平移 / 缩放 / slider 窗口）。
//!
//! 这一层是 `crates/vizcomp` 的前身：只算位置、尺寸和状态迁移，不碰 [`crate::raster::Raster`]、
//! 主题或 egui。终端后端（格）和 eguichart（像素）各自量文字、各自绘制，共用这里的算法。
//! 几何按后端的原生数值类型计算（[`Scalar`]：终端 `i32`、egui `f32`），迁移前后逐字节一致。
//! 设计见仓库 `docs/vizcomp-design.md`。

pub mod scalar;
pub mod title;
pub mod tooltip;
pub mod viewport;

pub use scalar::Scalar;
