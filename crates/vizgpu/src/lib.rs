//! vizgpu：egui 画家（eguichart 的 G2 图表、eguidiagram 的图）共用的 GPU 优先绘制原语，基于 wgpu，经
//! egui-wgpu 的 paint 回调画进 egui 的渲染 pass。设计见 `docs/vizgpu-design.md`。
//!
//! 规则：这里不认识图表、图或任何规格（G2 spec、mermaid、G6），只接受普通的实例 / 统一变量数据。
//!
//! | 模块 | 内容 |
//! |---|---|
//! | [`context`] | [`VizGpu`]：device / queue、选卡（[`adapter_rank`]）、能力检查、device 丢失、暂存带 |
//! | [`pipeline`] | [`PipelineKind`]：网格、点、线段、矩形、扇形、trail、字形、阴影、合成、模糊、贴图；绑定约定与缓存 |
//! | [`instance`] | 每种图元的实例格式（[`instance::PointInstance`] 等）与颜色打包 |
//! | [`view`] | 每帧的视图变换（[`ViewUniform`]） |
//! | [`paint`] | 颜料表：渐变 LUT、图案图形、图片 / 字形图集 |
//! | [`state`] | 交互状态的 buffer 格式（元素记录、状态字、槽样式、热集合） |
//! | [`anim`] | 动画插值与颜料重算的计算 pipeline |
//! | [`cache`] | 层缓存纹理与所有画家共用的显存预算（最近使用回收，[`cache::Evictable`]） |
//! | [`effects`] | 可分离模糊的目标纹理、离屏 pass、块装箱 |
//! | [`offscreen`] | 网格上传、离屏渲染与读回 |
//!
//! 一个画家画 N 个节点 / 边的最短路径：填 [`instance::RectInstance`] / [`instance::SegmentInstance`]，上传成
//! 顶点 buffer，`pipeline(PipelineKind::Rects)`，绑定 group 0（[`VizGpu::view_bind_group`]）、group 1
//! （[`VizGpu::empty_paint_bind_group`] 或颜料表）、group 2（[`state::null_bind_group`]），`draw(0..6, 0..n)`（每个实例一个 6 顶点的四边形）。
//! 完整的例子见 `examples/nodes.rs`。

pub mod anim;
pub mod cache;
pub mod context;
pub mod effects;
pub mod instance;
pub mod offscreen;
pub mod paint;
pub mod pipeline;
pub mod state;
pub mod view;

pub use context::{BELT_CHUNK, REQUIRED_STORAGE_BUFFERS, VizGpu, adapter_rank};
pub use egui_wgpu;
pub use offscreen::{GpuMesh, clear_pass};
pub use pipeline::{FX_ATTRS, PipelineKind, VIEW_WGSL, animatable};
pub use view::ViewUniform;
pub use wgpu;
