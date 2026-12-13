//! vizshape：与后端无关的可视化图元层，只依赖 std。
//!
//! - [`geom`]：几何 IR（[`geom::Geometry`]：形状框、折线、文字块、箭头、角色），布局的输出、
//!   后端（终端字符格、egui 矢量）的输入。
//! - [`metrics::Metrics`]：后端实现的文字度量（字宽、行高、是否取整到格子）。
//! - [`style`]：颜色（CSS 颜色解析）、线型与样式属性；[`text`]：带样式的多行文字。
//! - [`curve`]：边曲线（basis / step / Catmull-Rom / 圆角 / 贝塞尔）展平成折线（矢量后端画边与过渡共用）。
//! - [`outline`]：节点形状的多边形轮廓与装饰线、射线求交（矢量后端画节点、G6 端点裁剪共用）。
//! - [`motion`]：示意图动画的配置 IR（缓动、阶段动效、G6 / mermaid 默认表、边流动、节点循环动效）。
//! - [`tween`]：过渡——旧几何 → 新几何按元素 id 配对、规范化成结构相同的一对几何 + 每图元轨道，逐帧插值、
//!   中断快照；GPU / CPU / 终端画家共用。
//!
//! 图布局（`diagram`）、以后的图表组件与 G2 图表都经这一层输出与测量。
//!
//! 示例：布局产出 `Geometry { prims: [Shape, Path, Text], .. }` -> 终端后端画成字符格，egui 后端画成矢量。

pub mod curve;
pub mod geom;
pub mod metrics;
pub mod motion;
mod motion_ease;
mod motion_table;
pub mod outline;
pub mod style;
pub mod text;
pub mod tween;
mod tween_dense;
mod tween_elem;
mod tween_frame;
mod tween_morph;
mod tween_pair;
