//! 示意图动画的配置 IR（与后端无关，只依赖 std）：前端（g6、mermaid）把各自的写法翻译成这里的数据，
//! [`crate::tween`] 与画家（eguidiagram GPU / CPU、termdiagram）只读它。
//!
//! 三类动画：
//! - **过渡**（[`Motion`]）：元素在 enter / exit / update / show / hide / collapse / expand / translate 各阶段的
//!   动效（G6 v5 `AnimationStage` 与 `[{ fields, shape, duration, delay, easing, iterations, direction }]` 语义），
//!   由 [`crate::tween::tween`] 编成旧几何 → 新几何的插值。
//! - **边流动**（[`Flow`]）：沿边移动的虚线（G6 `ant-line` 示例、mermaid 11 `e1@{ animate: true }`）。
//! - **节点循环动效**（[`Pulse`]）：呼吸光晕、涟漪（G6 `breathing-circle` / `ripple-circle` 示例）。
//!
//! 时间单位统一是毫秒（`f32`），长度单位随几何（GUI 像素、终端格）。
//!
//! 示例：G6 `node.animation.update: [{ fields: ['x', 'y'], duration: 300 }]` ->
//! `Motion.node.update = Some(vec![Effect { fields: Fields::POSITION, part: Part::All, timing: Timing { duration: 300.0, .. } }])`。

use crate::style::Rgb;

/// 缓动（G / WAAPI 的缓动名：G2 `easing`、G6 `easing`；两者都原样交给 G 的 `animate`）。`Copy`：每条轨道带
/// 一份，GPU 端按它采样成 LUT 行。全仓唯一的缓动实现（termchart / eguichart / g6 / eguidiagram 都用它）。
///
/// 示例：`Ease::parse("linear") -> Some(Ease::Linear)`；`Ease::parse("cubic-bezier(0.25,0.46,0.45,0.94)")`
/// -> `Some(Ease::Bezier([0.25, 0.46, 0.45, 0.94]))`；`Ease::Linear.at(0.5) -> 0.5`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Ease {
    /// 线性。
    Linear,
    /// `cubic-bezier(x1, y1, x2, y2)`（G 的 `ease` 也是这里：`cubic-bezier(0.25, 0.1, 0.25, 1)`）。
    Bezier([f32; 4]),
    /// CSS `steps(count, jump)`（G 的 `step` 与 `Steps`）：`jump` 0 = end、0.5 = middle、1 = start。
    Steps {
        /// 台阶数。
        count: u32,
        /// 每级先跳的比例（end 0、middle 0.5、start 1）。
        jump: f32,
    },
    /// G 缓动表里的 `{in,out,in-out,out-in}-{族}`（`ease-in-sine`、`ease-out-cubic` ……），以及 `in` / `out` /
    /// `in-out` / `out-in`（族 [`Penner::Css`]，G 的 `ease-in` 等）、`spring-*`。
    Penner {
        /// 曲线族。
        family: Penner,
        /// 方向。
        mode: EaseMode,
    },
}

/// Penner 缓动的曲线族（G `ease-{in,out,in-out,out-in}-{family}`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Penner {
    /// G 的 `in`（`ease-in`）：`cubic-bezier(0.42, 0, 1, 1)`；`out` / `in-out` / `out-in` 由它按方向拼出
    /// （所以 G 的 `ease-in-out` 不是 CSS 的 `cubic-bezier(0.42, 0, 0.58, 1)`）。
    Css,
    /// sine。
    Sine,
    /// quad。
    Quad,
    /// cubic。
    Cubic,
    /// quart。
    Quart,
    /// quint。
    Quint,
    /// expo。
    Expo,
    /// circ。
    Circ,
    /// back（回弹，会越出 [0, 1]）。
    Back,
    /// elastic（会越出 [0, 1]）。
    Elastic,
    /// bounce。
    Bounce,
    /// spring（G 默认参数：质量 1、刚度 100、阻尼 10、初速 0.1）。
    Spring,
}

/// 缓动方向。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EaseMode {
    /// ease-in。
    In,
    /// ease-out。
    Out,
    /// ease-in-out。
    InOut,
    /// ease-out-in（前半段缓出、后半段缓入）。
    OutIn,
}

impl Ease {
    /// G6 元素动画的默认缓动（`DEFAULT_ELEMENTS_ANIMATION_OPTIONS.easing`）。
    pub const G6_DEFAULT: Ease = Ease::Bezier([0.25, 0.46, 0.45, 0.94]);

    /// 缓动名 → 缓动（G `parseEasingFunction` 的规则）；G 表里没有的名字 `None`。G 对不认识的名字用 `linear`：
    /// 照 G 渲染的调用方（termchart / eguichart）`unwrap_or(Ease::Linear)`，G6 前端先给警告。
    ///
    /// 示例：`"ease-in-sine"` -> `Penner { Sine, In }`；`"ease-in"` -> `Penner { Css, In }`；`"steps(4)"` ->
    /// `Steps { count: 4, jump: 0.0 }`；`"ease-cubic"`、`"cubicInOut"`（d3 名，G 表里没有）-> `None`。
    pub fn parse(name: &str) -> Option<Ease> {
        crate::motion_ease::parse(name)
    }

    /// 进度 `x ∈ [0, 1]` 的缓动值（越界先夹住；back / elastic 的结果可以越出 [0, 1]）。
    ///
    /// 示例：`Ease::Linear.at(0.25) -> 0.25`；任意缓动 `at(0.0) == 0.0`、`at(1.0) == 1.0`。
    pub fn at(self, x: f32) -> f32 {
        crate::motion_ease::at(self, x)
    }
}

/// 一段动画的时序（G6 `AnimationEffectTiming`，毫秒）。
///
/// 示例：G6 元素默认 `Timing { duration: 1000.0, delay: 0.0, ease: Ease::G6_DEFAULT, iterations: 1.0, alternate: false }`。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Timing {
    /// 时长（毫秒，≥ 0）。
    pub duration: f32,
    /// 延迟（毫秒，≥ 0）。
    pub delay: f32,
    /// 缓动。
    pub ease: Ease,
    /// 重复次数；`f32::INFINITY` 是无限循环（只对循环动效有意义，过渡里按 1 次）。
    pub iterations: f32,
    /// `direction: alternate`：奇数次反向播放。
    pub alternate: bool,
}

impl Timing {
    /// G6 元素动画的默认时序（`DEFAULT_ELEMENTS_ANIMATION_OPTIONS`：1000 ms、默认缓动、1 次）。
    pub const G6_DEFAULT: Timing = Timing {
        duration: 1000.0,
        delay: 0.0,
        ease: Ease::G6_DEFAULT,
        iterations: 1.0,
        alternate: false,
    };
}

/// 过渡里参与插值的属性集合（G6 `fields`）。没列的属性在第一帧就取终点值（G6 同样只插值列出的字段）。
///
/// 示例：`Fields::POSITION | Fields::FILL` 包含 `Fields::FILL`；`Fields::NONE.is_empty() -> true`。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Fields(pub u16);

impl Fields {
    /// 空集。
    pub const NONE: Fields = Fields(0);
    /// `opacity`：透明度（enter 从 0、exit 到 0）。
    pub const OPACITY: Fields = Fields(1);
    /// `x` / `y`：位置（节点、combo、标签随元素平移）。
    pub const POSITION: Fields = Fields(1 << 1);
    /// `size`：外接框尺寸（gsdv 的 `zoom-in` / `zoom-out` 从 / 到接近 0）。
    pub const SIZE: Fields = Fields(1 << 2);
    /// `fill`：填充色。
    pub const FILL: Fields = Fields(1 << 3);
    /// `stroke`：描边色。
    pub const STROKE: Fields = Fields(1 << 4);
    /// `lineWidth`：线宽。
    pub const LINE_WIDTH: Fields = Fields(1 << 5);
    /// 边的 `sourceNode` / `targetNode`（以及 combo 的 `childrenNode`）：路径形状从旧路径变到新路径。
    pub const PATH: Fields = Fields(1 << 6);
    /// 文字色（`labelFill`）。
    pub const TEXT: Fields = Fields(1 << 7);

    /// 是否包含 `other` 的全部位。示例：`(POSITION | FILL).contains(FILL) -> true`。
    pub fn contains(self, other: Fields) -> bool {
        self.0 & other.0 == other.0
    }

    /// 是否为空。示例：`Fields::NONE.is_empty() -> true`。
    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// 是否与 `other` 有共同的位。示例：`(POSITION | FILL).intersects(FILL | SIZE) -> true`。
    pub fn intersects(self, other: Fields) -> bool {
        self.0 & other.0 != 0
    }

    /// G6 动效 `fields` 里的一个样式名 → 属性（`opacity`、`x` / `y`、`size`、`fill`、`stroke`、`lineWidth`、
    /// `sourceNode` / `targetNode` / `childrenNode`、`labelFill`……）；不参与过渡的名字返回 `None`。
    ///
    /// 示例：`Fields::from_g6("y") -> Some(POSITION)`；`Fields::from_g6("targetNode") -> Some(PATH)`；`"badgeFill"` -> `None`。
    pub fn from_g6(name: &str) -> Option<Fields> {
        crate::motion_table::field(name)
    }
}

impl std::ops::BitOr for Fields {
    type Output = Fields;
    /// 并集。示例：`POSITION | FILL` -> 两位都在。
    fn bitor(self, o: Fields) -> Fields {
        Fields(self.0 | o.0)
    }
}

impl std::ops::BitOrAssign for Fields {
    /// 原地并集。示例：`f |= Fields::SIZE`。
    fn bitor_assign(&mut self, o: Fields) {
        self.0 |= o.0;
    }
}

/// 动效作用于元素的哪一部分（G6 `shape`：`key` 是主图形，`label` 是标签；不写是整个元素）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Part {
    /// 整个元素（主图形、标签、图标、光晕）。
    #[default]
    All,
    /// 主图形（G6 `shape: 'key'`）。
    Key,
    /// 标签（G6 `shape: 'label'`）。
    Label,
}

impl Part {
    /// G6 `shape` 名 → 作用部分；不认识的子图形返回 `None`（调用方按整个元素或忽略）。
    ///
    /// 示例：`Part::from_g6("key") -> Some(Key)`；`"label"` -> `Some(Label)`；`"halo"` -> `None`。
    pub fn from_g6(name: &str) -> Option<Part> {
        match name.trim() {
            "key" => Some(Part::Key),
            "label" => Some(Part::Label),
            _ => None,
        }
    }
}

/// 一条动效（G6 `AnimationOptions`）：哪些属性、作用于哪部分、按什么时序。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Effect {
    /// 插值的属性。
    pub fields: Fields,
    /// 作用部分。
    pub part: Part,
    /// 时序。
    pub timing: Timing,
}

impl Effect {
    /// G6 命名动画 → 动效列表：内置 `fade`（OPACITY）、`translate` / `node-collapse` / `node-expand`（POSITION）、
    /// `path-in` / `path-out`（PATH）、`combo-collapse` / `combo-expand`（POSITION | PATH），gsdv 扩展
    /// `zoom-in` / `zoom-out`（SIZE | OPACITY：放在 enter 上从近 0 尺寸长出、放在 exit 上缩到近 0）。
    /// 时序由调用方按 G6 规则合并好传入；不认识的名字返回 `None`。
    ///
    /// 示例：`Effect::named("fade", Timing::G6_DEFAULT)` -> `Some([Effect { fields: OPACITY, part: All, .. }])`；
    /// `Effect::named("wave", t) -> None`。
    pub fn named(name: &str, timing: Timing) -> Option<Vec<Effect>> {
        crate::motion_table::named(name, timing)
    }
}

/// 动画阶段（G6 `AnimationStage`）。判别值同时是 [`StageEffects`] 的下标。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Stage {
    /// 新出现的元素。
    Enter = 0,
    /// 消失的元素。
    Exit = 1,
    /// 两边都有、属性变了的元素。
    Update = 2,
    /// 从隐藏变可见。
    Show = 3,
    /// 从可见变隐藏。
    Hide = 4,
    /// 折叠：后代收进目标的位置。
    Collapse = 5,
    /// 展开：后代从目标的位置出来。
    Expand = 6,
    /// 平移（G6 `translate`：拖动、重新布局后元素移到新位置）。
    Translate = 7,
}

/// 阶段数。
pub const STAGES: usize = 8;

/// 一类元素（节点 / 边 / combo）在各阶段的动效。`None` = 这个阶段不动画（G6 写 `false`）。
///
/// 示例：`StageEffects::default().get(Stage::Enter) -> None`。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StageEffects {
    /// 按 [`Stage`] 下标。
    pub stages: [Option<Vec<Effect>>; STAGES],
}

impl StageEffects {
    /// 某阶段的动效；不动画时 `None`。
    ///
    /// 示例：设了 `enter` 为 `[fade]` -> `get(Stage::Enter) == Some(&[fade][..])`。
    pub fn get(&self, stage: Stage) -> Option<&[Effect]> {
        self.stages[stage as usize].as_deref()
    }

    /// 设置某阶段（`None` 关闭）。
    ///
    /// 示例：`set(Stage::Exit, None)` -> 消失的元素直接移除。
    pub fn set(&mut self, stage: Stage, effects: Option<Vec<Effect>>) {
        self.stages[stage as usize] = effects;
    }
}

/// 一张图的过渡配置。挂在 [`crate::geom::Geometry::motion`] 上，`None` 表示这张图不做过渡。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Motion {
    /// 首次显示时是否播放 enter（G6 `render` 默认播；mermaid 不播）。
    pub initial_enter: bool,
    /// 节点（含树节点、时序图参与者等"其他"元素）。
    pub node: StageEffects,
    /// 边（含边标签）。
    pub edge: StageEffects,
    /// combo / 子图。
    pub combo: StageEffects,
}

impl Motion {
    /// G6 v5 主题的默认动效（`themes/base.ts`：enter / exit / show / hide 淡入淡出，update 平移 + 变色，
    /// collapse / expand 收放，translate 平移），时序是 G6 元素默认（1000 ms）与图级 `animation` 合并后的结果
    /// 由前端填；这里给图级未设置时的值。
    ///
    /// 示例：`Motion::g6_default().node.get(Stage::Enter)` -> `Some([Effect { fields: OPACITY, .. }])`。
    pub fn g6_default() -> Motion {
        crate::motion_table::g6_default()
    }

    /// mermaid 块重写时的默认过渡（mermaid 本身没有过渡；gsdv 给一套短的：平移 + 淡入淡出，不播首次 enter）。
    ///
    /// 示例：`Motion::mermaid_default().initial_enter -> false`。
    pub fn mermaid_default() -> Motion {
        crate::motion_table::mermaid_default()
    }
}

/// 边流动：虚线沿路径移动（单位随几何：GUI 像素、终端格）。
///
/// 示例：mermaid `animation: fast` -> `Flow { dash: [9.0, 5.0], speed: 45.0 }`（`stroke-dasharray: 9,5`，
/// 20 s 走 900 px）；G6 `ant-line` -> `Flow { dash: [10.0, 10.0], speed: 40.0 }`（500 ms 走 20 px）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Flow {
    /// 虚线的实 / 空长度。
    pub dash: [f32; 2],
    /// 速度（每秒走多少单位）；正数从路径起点流向终点，负数反向。
    pub speed: f32,
}

/// 节点循环动效。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pulse {
    /// 呼吸：光晕宽度在 0 和 `width` 之间往返（G6 `breathing-circle`：halo lineWidth 0 → 20，1000 ms，alternate）。
    Breathe {
        /// 单程周期（毫秒）。
        period: f32,
        /// 最大光晕宽度。
        width: f32,
        /// 光晕色；`None` 用节点的填充色。
        color: Option<Rgb>,
    },
    /// 涟漪：`rings` 个圆环从节点边缘向外扩 `spread` 并淡出，依次错开（G6 `ripple-circle`：5 环、各 5000 ms、
    /// 错开 1000 ms、外扩 25 px、透明度 0.5 → 0）。
    Ripple {
        /// 每个圆环的周期（毫秒）。
        period: f32,
        /// 圆环数。
        rings: u8,
        /// 外扩距离。
        spread: f32,
        /// 圆环色；`None` 用节点的填充色。
        color: Option<Rgb>,
    },
}
