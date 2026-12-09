//! 过渡：旧几何 → 新几何的插值（按元素 id 配对，新出现的 enter、消失的 exit），三个画家（eguidiagram GPU /
//! CPU、termdiagram）共用。
//!
//! 核心约定——**结构相同的一对几何**：[`tween`] 把 `from` / `to` 规范化成 [`Tween::from`] / [`Tween::to`]，两者
//! `prims` 一一对应：同一下标的两个图元变体相同、角色相同、折线 / 多边形点数相同、文字内容 / 字体 / 对齐 / 背景相同、
//! 形状种类相同、标记相同、虚线与否相同、曲线相同（`edge_curves` 两边一致）。于是：
//! - CPU 画家与终端每帧 [`Tween::frame_into`] 出一份插值几何照常画；
//! - GPU 画家把两份几何用同一个编译函数编成实例，实例按下标配对，交给 vizgpu `anim_mix` 在 GPU 上插值
//!   （UI 线程每帧只写时间）。
//!
//! 配对：有 [`crate::geom::Keys`] 时按元素 id，否则按 Role 下标；同一元素内按"同变体的第几个图元"配对。
//! 结构对不上的元素（形状种类变了、文字变了、点数之外的差异）改成交叉淡化：旧图元淡出、新图元淡入，两份都在。
//! 退场的元素（只在 `from` 里）放在 `to` 里同一层（同 Role 种类）的末尾，Role 下标重新编号到目标几何的
//! 元素之后，不与留下的元素撞号。
//!
//! 阶段：两边都有的元素按原因取 update（`Data`）/ translate（`Layout`）/ collapse / expand；新元素按 enter
//! （`Expand` 时按 expand，从目标位置出来）；退场元素按 exit（`Collapse` 时按 collapse，收进目标位置）。
//! 一个图元取它所属类别（节点 / 边 / combo）在该阶段、作用部分对得上的全部动效（[`crate::motion::Part::Label`]
//! = 文字与边标签，`Key` = 其余图元；标签部分的 `fill` 是文字色），属性取并集，时序取最早开始到最晚结束、
//! 缓动取第一条。属性的含义：`POSITION` 插值外框中心、`SIZE` 插值宽高、`PATH` 两者都插（边、combo），
//! 三者之一插值折线 / 多边形的点；`OPACITY` 只决定 enter / exit 的透明度。阶段关闭时：新元素直接出现、
//! 退场元素直接移除、留下的元素直接跳到终点。
//!
//! 示例：节点 `a` 从 (0,0) 移到 (100,0)、节点 `b` 新出现 -> `from` / `to` 各 2 个节点形状，
//! `frame_into(total / 2)` 里 `a` 在 (50,0) 附近、`b` 的透明度在 0 与 1 之间。

use crate::geom::{Geometry, Role};
use crate::motion::{Ease, Fields};

/// 这次几何变化的原因，决定用哪个阶段的动效。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// 首次显示（`from` 为空几何）：全部元素按 enter；[`crate::motion::Motion::initial_enter`] 为假时不动画。
    Initial,
    /// 数据变化（同一块重写、增删元素）：两边都有的按 update，新的 enter，没了的 exit。
    Data,
    /// 重新布局（拖动松开后的重排、drag-element-force）：两边都有的按 translate。
    Layout,
    /// 折叠：`from` 里 `target` 的后代按 collapse 收进 `to` 里 `target` 的位置（边按 path-out）。
    Collapse {
        /// 被折叠的节点 / combo（`to` 里的 Role）。
        target: Role,
    },
    /// 展开：`to` 里 `target` 的后代按 expand 从 `from` 里 `target` 的位置出来（边按 path-in）。
    Expand {
        /// 被展开的节点 / combo（`from` 里的 Role）。
        target: Role,
    },
}

/// 规范化选项。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TweenOpts {
    /// 把边的曲线（[`crate::geom::Curve`]）先展平成折线再对齐点数（矢量后端：GPU 编译要求两边结构一致，
    /// 自适应采样会让点数随长度变）。字符格后端不展平（它总是画正交折线）。展平后两边的曲线都是 `Linear`。
    pub flatten_curves: bool,
    /// 展平 `Rounded` 曲线时的拐角半径（内容单位；默认 [`crate::curve::ROUNDED_RADIUS`]，与 eguidiagram 一致）。
    pub corner_radius: f64,
}

impl Default for TweenOpts {
    /// 不展平、圆角半径取矢量后端的默认值。
    ///
    /// 示例：`TweenOpts::default()` -> `{ flatten_curves: false, corner_radius: 6.0 }`。
    fn default() -> TweenOpts {
        TweenOpts {
            flatten_curves: false,
            corner_radius: crate::curve::ROUNDED_RADIUS,
        }
    }
}

/// 尺寸"近 0"的比例：enter / exit 带 `SIZE`（`zoom-in` / `zoom-out`）、折叠收进 / 展开出自目标的图元从 / 到这个
/// 比例的尺寸，不缩成 0（退化图形会让 GPU 细分的顶点数变化，破坏结构一致）。
pub const MIN_SCALE: f64 = 0.05;

/// [`Tween::snapshot`] 保留图元的最低透明度：低于它的（刚开始淡入的）当作还没出现，下一次过渡重新淡入；
/// 取 0.5 让中断前后的透明度跳变不超过一半。
pub const SNAPSHOT_MIN_ALPHA: f32 = 0.5;

/// 一个图元的轨道：时序、透明度起止、哪些属性插值。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Track {
    /// 延迟（毫秒）。
    pub delay: f32,
    /// 时长（毫秒）；0 表示到点就跳到终点。
    pub duration: f32,
    /// 缓动。
    pub ease: Ease,
    /// 透明度起止（1 = 不透明；enter 从 0、exit 到 0、交叉淡化两边各一个方向）。
    pub alpha: [f32; 2],
    /// 插值的属性（只为调试与测试；规范化时没列的属性已经在 `from` 里改成终点值）。
    pub fields: Fields,
    /// 只在旧几何里的图元（退场元素、交叉淡化 / 消失的旧图元）：[`Tween::snapshot`] 丢掉它。
    pub leaving: bool,
}

impl Track {
    /// 时刻 `t`（毫秒）的缓动进度 ∈ 缓动值域（延迟前 0，结束后 1）。
    ///
    /// 示例：`delay 100, duration 200, Linear`：`progress(50) -> 0`、`progress(200) -> 0.5`、`progress(400) -> 1`。
    pub fn progress(&self, t: f32) -> f32 {
        if self.duration <= 0.0 {
            return if t >= self.delay { 1.0 } else { 0.0 };
        }
        self.ease
            .at(((t - self.delay) / self.duration).clamp(0.0, 1.0))
    }
}

/// 两份几何是否"结构相同"（[`Tween::from`] / [`Tween::to`] 的约定）：图元数相同，同一下标的变体、Role、点数、
/// 文字 / 字体 / 对齐 / 背景、形状种类、标记、线型 / 虚线、颜色与线宽的有无（线宽是否为正）相同，`curve` 与
/// `edge_curves` 相同。GPU 画家可在编译前用它检查配对前提。
///
/// 示例：`same_structure(&tw.from, &tw.to) -> true`；节点 `Rect` 对 `Circle` -> `false`；只差位置 / 颜色值 -> `true`。
pub fn same_structure(a: &Geometry, b: &Geometry) -> bool {
    crate::tween_frame::same_structure(a, b)
}

/// 一次过渡：结构相同的两份几何 + 每个图元的轨道。
#[derive(Debug, Clone, PartialEq)]
pub struct Tween {
    /// 规范化后的起点几何。
    pub from: Geometry,
    /// 规范化后的终点几何（= 目标几何 + 退场图元 + 交叉淡化的旧图元，按绘制顺序）。
    pub to: Geometry,
    /// 每个图元一条，与 `from.prims` / `to.prims` 下标对应。
    pub tracks: Vec<Track>,
    /// 总时长（毫秒）：所有轨道 `delay + duration` 的最大值。
    pub total: f32,
}

/// 建一次过渡；动效来自 `to.motion`（没有或这次原因对应的阶段全关、或两边没有差异时返回 `None`，画家直接换成 `to`）。
/// 可在后台线程调用（5000 节点 / 10000 边规模应在几十毫秒内）。
///
/// 示例：`tween(&old, &new, Cause::Data, TweenOpts { flatten_curves: true, ..TweenOpts::default() })`
/// -> `Some(Tween { total: 1000.0, .. })`。
pub fn tween(from: &Geometry, to: &Geometry, cause: Cause, opts: TweenOpts) -> Option<Tween> {
    crate::tween_pair::build(from, to, cause, opts)
}

impl Tween {
    /// 时刻 `t`（毫秒，从过渡开始算）的插值几何写进 `out`（复用分配），每个图元的透明度写进 `alpha`
    /// （与 `out.prims` 下标对应）。`t <= 0` 等于 `from`，`t >= total` 等于 `to`。
    ///
    /// 示例：`frame_into(0.0, ..)` -> `out.prims == from.prims`、`alpha[i] == tracks[i].alpha[0]`。
    pub fn frame_into(&self, t: f32, out: &mut Geometry, alpha: &mut Vec<f32>) {
        crate::tween_frame::frame_into(self, t, out, alpha)
    }

    /// 时刻 `t` 的当前帧几何，用作打断后下一次过渡的 `from`：去掉退场 / 淡出中的旧图元与透明度低于
    /// [`SNAPSHOT_MIN_ALPHA`] 的图元，Role 与 keys 是目标几何的（退场元素已丢掉）。
    ///
    /// 示例：节点 `a` 从 x=0 移到 x=100、`b` 正在退场，`snapshot(total / 2)` -> 只有 `a`，x 在 0 与 100 之间。
    pub fn snapshot(&self, t: f32) -> Geometry {
        crate::tween_frame::snapshot(self, t)
    }

    /// 时刻 `t` 是否已结束。示例：`total 1000`：`done(999.0) -> false`、`done(1000.0) -> true`。
    pub fn done(&self, t: f32) -> bool {
        t >= self.total
    }
}
