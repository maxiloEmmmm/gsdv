//! vizcomp：图表 / 图示的共享组件层（对应 AntV `@antv/component`），只依赖 std 与 vizshape。
//!
//! - [`text`]：组件量文字的入口（经 vizshape `Metrics`，结果换回后端数值类型）。
//! - [`title`]：标题对齐、行起点、副标题位置。
//! - [`tooltip`]：tooltip 内容结构（标题 + 行）、取最近点、盒子尺寸、避开边界的放置（终端 `Side`、
//!   G2 DOM `Corner`）、行位置。
//! - [`axis`]：坐标轴标签布局（抽稀、隐藏重叠、旋转、放不下的判定、首尾伸出、标签框）。
//! - [`legend`]：分类图例的流式 / 分列布局（分页）、行内对齐、图例项命中。
//! - [`interact`]：抽象输入 `Input` / `Key` 与集合状态的开关（图例过滤、选中）。
//! - [`place`]：组件在绘图区四周的排布（G2 groupComponents / placeComponents：成组、长度分配、
//!   由内向外叠放、组内排开与对齐）与厚度公式。
//! - [`select`]：图元高亮 / 选中的分组（自身、ByColor、ByX）与键盘焦点顺序。
//! - [`brush`]：框选拖动的状态迁移与松开后的过滤窗口。
//! - [`track`]：slider / scrollbar 轨道上窗口的区间与按下 / 拖动 / 滚轮的状态迁移。
//! - [`crosshair`]：tooltip 十字线的线段（像素）与列 / 行（字符格）。
//! - [`pan_zoom`]：图示浏览的视图状态（缩放、平移、适应宽度 / 原尺寸）与状态迁移、冻结表头的偏移。
//! - [`graph`]：图交互（G6 behaviors：拖动画布 / 元素、单击选中、悬停激活、折叠展开、聚焦、框选 / 套索）的状态机。
//! - [`keys_badge`]：可交互图右上角键盘模式徽标的文字（进入 / 退出键盘模式的唯一入口；位置与绘制归各后端）。
//! - [`minimap`]：图比视口大时角上的缩略图与可见区域框（vizshape 图形）、点小地图跳转。
//! - [`minimap_plugin`]：G6 `minimap` 插件（常显的固定尺寸缩略图、遮罩、拖遮罩平移主视图）的布局与迁移。
//! - [`anim_clock`]：示意图动画的时钟（过渡起止、循环相位、下一帧唤醒）。
//! - [`viewport`]：x / y 视口窗口的状态迁移（滚轮 / 键盘缩放、slider / scrollbar 拖动、框选组合、初始窗口）。
//!
//! 组件只算位置、尺寸和状态迁移，不绘制：终端后端（termchart，格）与 eguichart（像素）各自量文字、
//! 各自绘制。几何按后端的原生数值类型计算（[`Scalar`]：终端 `i32`、egui `f32`、矢量 `f64`），
//! 所以从各后端手写代码迁过来后输出逐字节一致；结果用 [`Scalar::to_f64`] 无损转成 vizshape 几何。
//! 设计见仓库 `docs/vizcomp-design.md`。
//!
//! 示例：`tooltip::layout(Some(5), &[8, 6], (50, 10), 100×30 格, …) -> TooltipLayout { x: 52, y: 8, w: 12, h: 5, .. }`
//! -> `layout.rect() == vizshape::geom::Rect { x: 52.0, y: 8.0, w: 12.0, h: 5.0 }`。

pub mod anim_clock;
pub mod axis;
pub mod brush;
pub mod crosshair;
pub mod graph;
pub mod graph_index;
pub mod interact;
pub mod keys_badge;
pub mod legend;
pub mod minimap;
pub mod minimap_plugin;
pub mod pan_zoom;
pub mod place;
pub mod scalar;
pub mod select;
pub mod text;
pub mod title;
pub mod tooltip;
pub mod track;
pub mod viewport;

pub use scalar::Scalar;
