//! GPU 画家（feature `gpu`，`docs/g6-design.md` §9）：把几何 IR 编译成 vizgpu 实例（后台），上传一次，每帧只写
//! 视图统一变量与变了的交互状态。CPU 的 egui 形状路径（[`crate::paint`]）是降级路径与对照基准。
//!
//! | 模块 | 内容 |
//! |---|---|
//! | [`compile`] | 几何 → 实例数组（纯 CPU，可后台）：形状分类、层与绘制顺序、元素表 |
//! | [`anim`] | 过渡（两份编译按实例配对、每帧 `anim_mix`）与循环动效（环的循环插值） |
//! | [`scene`] | 上传、状态写入、画进 render pass |
//! | [`state`] | 元素状态（选中 / 激活 / 隐藏 / 拖动）与 G6 主题的状态样式 |
//! | [`callback`] | egui-wgpu paint 回调 |
//! | [`offscreen`] | headless 渲染读回（对照、截图、关卡） |
//! | [`host`] | 宿主缓存：后台编译、档位重编译、最新者胜 |
//! | [`content`] | 浏览控件的 GPU 内容（[`show_response`]：mermaid 等只浏览的图） |

pub mod anim;
pub mod callback;
pub mod compile;
pub mod content;
pub mod host;
pub mod offscreen;
pub mod scene;
pub mod state;

pub use callback::DiagramPaint;
pub use compile::{Elements, SceneData, compile};
pub use content::{ShowResponse, show_response};
pub use host::{AnimStats, Drawn, GpuDiagram};
pub use scene::{Clock, GpuScene};
pub use state::{ElemState, slot_styles};
pub use vizgpu::VizGpu;
