//! 与后端无关的几何 IR：布局的输出，渲染器的输入。
//!
//! 坐标是抽象单位，由 [`crate::metrics::Metrics`] 决定：终端后端里 1 单位 = 1 列 / 1 行，
//! GUI 后端里 1 单位 = 1 像素。约定：
//!
//! - 矩形是半开区间 `[x, x + w) × [y, y + h)`。字符格后端里矩形的四个值都是整数，正好覆盖
//!   `w × h` 个格子。
//! - 折线顶点在字符格后端里落在格子中心（`k + 0.5`），端点落在节点边框上（整数坐标），所以
//!   "线覆盖中心在线段上的格子"即可：终点在上边框 `y` 时最后一格是 `y - 1`，起点在下边框
//!   `y + h` 时第一格是 `y + h`。GUI 直接按坐标画线，箭头尖端正好在边框上。
//! - `prims` 按绘制顺序排列（先背景框，再边，再节点，最后文字）。

use crate::style::Rgb;
use crate::text::Label;

/// 点。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    /// 横坐标。
    pub x: f64,
    /// 纵坐标（向下为正）。
    pub y: f64,
}

impl Point {
    /// 构造。
    pub fn new(x: f64, y: f64) -> Point {
        Point { x, y }
    }
}

/// 矩形（半开区间）。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    /// 左。
    pub x: f64,
    /// 上。
    pub y: f64,
    /// 宽。
    pub w: f64,
    /// 高。
    pub h: f64,
}

impl Rect {
    /// 构造。
    pub fn new(x: f64, y: f64, w: f64, h: f64) -> Rect {
        Rect { x, y, w, h }
    }
    /// 右边界（不含）。
    pub fn right(&self) -> f64 {
        self.x + self.w
    }
    /// 下边界（不含）。
    pub fn bottom(&self) -> f64 {
        self.y + self.h
    }
    /// 中心。
    pub fn center(&self) -> Point {
        Point::new(self.x + self.w / 2.0, self.y + self.h / 2.0)
    }
    /// 两个矩形内部是否相交（只共享边界不算）。
    pub fn overlaps(&self, o: &Rect) -> bool {
        self.x < o.right() && o.x < self.right() && self.y < o.bottom() && o.y < self.bottom()
    }
    /// `o` 是否完全在内部（允许贴边）。
    pub fn contains_rect(&self, o: &Rect) -> bool {
        o.x >= self.x - 1e-9
            && o.y >= self.y - 1e-9
            && o.right() <= self.right() + 1e-9
            && o.bottom() <= self.bottom() + 1e-9
    }
    /// 点是否在内部或边界上。
    pub fn contains(&self, p: Point) -> bool {
        p.x >= self.x - 1e-9
            && p.x <= self.right() + 1e-9
            && p.y >= self.y - 1e-9
            && p.y <= self.bottom() + 1e-9
    }
    /// 两个矩形的并。
    pub fn union(&self, o: &Rect) -> Rect {
        let x = self.x.min(o.x);
        let y = self.y.min(o.y);
        Rect::new(
            x,
            y,
            self.right().max(o.right()) - x,
            self.bottom().max(o.bottom()) - y,
        )
    }
}

/// 框的形状符号（矩形、圆角、菱形、圆柱……，覆盖 mermaid 经典写法与 v11 形状表的常用形状）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Symbol {
    /// `[text]`，`rect` / `proc`。
    Rect,
    /// `(text)`，`rounded` / `event`。
    Round,
    /// `([text])`，`stadium` / `pill` / `terminal`。
    Stadium,
    /// `[[text]]`，`subroutine` / `fr-rect`。
    Subroutine,
    /// `[(text)]`，`cyl` / `db` / `database`。
    Cylinder,
    /// 横放的圆柱，`h-cyl` / `das`。
    HorizontalCylinder,
    /// 带横线的圆柱，`lin-cyl` / `disk`。
    LinedCylinder,
    /// `((text))`，`circle`。
    Circle,
    /// `(((text)))`，`dbl-circ`。
    DoubleCircle,
    /// 小实心圆（起点），`sm-circ` / `start`。
    SmallCircle,
    /// 实心圆（汇合点），`f-circ` / `junction`。
    FilledCircle,
    /// 带框的圆（终点），`fr-circ` / `stop`。
    FramedCircle,
    /// 带叉的圆，`cross-circ` / `summary`。
    CrossCircle,
    /// `>text]`，`odd`。
    Asymmetric,
    /// `{text}`，`diam` / `decision`。
    Diamond,
    /// `{{text}}`，`hex` / `prepare`。
    Hexagon,
    /// `[/text/]`，`lean-r` / `in-out`。
    LeanRight,
    /// `[\text\]`，`lean-l` / `out-in`。
    LeanLeft,
    /// `[/text\]`，底边宽，`trap-b` / `priority`。
    Trapezoid,
    /// `[\text/]`，顶边宽，`trap-t` / `manual`。
    TrapezoidTop,
    /// 只有文字，`text`。
    Text,
    /// 文档（波浪底边），`doc`。
    Document,
    /// 叠放的文档，`docs`。
    Documents,
    /// 叠放的矩形，`st-rect` / `procs`。
    StackedRect,
    /// 左侧带竖线的矩形，`lin-rect`。
    LinedRect,
    /// 顶部带分隔线的矩形，`div-rect`。
    DividedRect,
    /// 切角矩形，`notch-rect` / `card`。
    NotchedRect,
    /// 右半边圆角，`delay`。
    Delay,
    /// 粗横条（分叉 / 汇合），`fork` / `join`。
    Fork,
    /// 三角形，`tri` / `extract`。
    Triangle,
    /// 倒三角形，`flip-tri` / `manual-file`。
    FlippedTriangle,
    /// 沙漏，`hourglass` / `collate`。
    Hourglass,
    /// 左花括号（注释），`brace` / `comment`。
    BraceLeft,
    /// 右花括号，`brace-r`。
    BraceRight,
    /// 两侧花括号，`braces`。
    Braces,
    /// 闪电（通信链路），`bolt`。
    Bolt,
    /// 旗形（纸带），`flag` / `paper-tape`。
    Flag,
    /// 领结矩形（存储数据），`bow-rect`。
    BowRect,
    /// 窗格（内部存储），`win-pane`。
    WindowPane,
    /// 斜顶矩形（手工输入），`sl-rect`。
    SlopedRect,
    /// 曲边梯形（显示），`curv-trap`。
    CurvedTrapezoid,
    /// 切角五边形（循环界限），`notch-pent`。
    NotchedPentagon,
    /// 带标签的矩形，`tag-rect`。
    TaggedRect,
    /// 带标签的文档，`tag-doc`。
    TaggedDocument,
    /// 带横线的文档，`lin-doc`。
    LinedDocument,
    /// 云，`cloud`。
    Cloud,
    /// 椭圆（G6 `ellipse`）：内切于外接矩形。
    Ellipse,
    /// 五角星（G6 `star`）：外半径是短边的一半，内半径是外半径的 3/8。
    Star,
    /// 尖顶朝上的正六边形（G6 `hexagon`；mermaid 的 [`Symbol::Hexagon`] 是左右尖的长条）。
    PointyHexagon,
    /// 尖朝左的三角形（G6 `triangle` + `direction: left`）。
    TriangleLeft,
    /// 尖朝右的三角形（G6 `direction: right`）。
    TriangleRight,
    /// 圆环（G6 `donut`）：外圆 + 内圆（内半径是外半径的一半）；分段着色另有 [`Prim::Path`]。
    Donut,
}

/// 形状种类：flowchart 节点之外还有子图、序列图元素。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ShapeKind {
    /// flowchart 节点（序列图参与者也复用：`participant` 是 `Rect`，`database` 是 `Cylinder` 等）。
    Node(Symbol),
    /// 子图框（标题另有 [`Prim::Text`]）。
    Cluster,
    /// 序列图的 actor（小人）。
    Actor,
    /// 序列图 boundary。
    Boundary,
    /// 序列图 control。
    Control,
    /// 序列图 entity。
    Entity,
    /// 便签（序列图 note）。
    Note,
    /// 激活条。
    Activation,
    /// 片段框（`loop` / `alt` …）；左上角的标签另有 [`Prim::Text`]。
    Fragment,
    /// `box` 分组的背景框。
    Group,
    /// `rect` 背景块。
    Block,
    /// 自动编号的圆圈。
    NumberBadge,
    /// 中心连接点（序列图 `A->>()B`：消息接在生命线中心的小圆点）。
    Junction,
}

/// 填充与描边。`None` 表示用主题默认值。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Paint {
    /// 填充色。
    pub fill: Option<Rgb>,
    /// 显式不填充。
    pub no_fill: bool,
    /// 描边色。
    pub stroke: Option<Rgb>,
    /// 描边宽度（px）。
    pub stroke_width: Option<f32>,
    /// 虚线描边。
    pub dashed: bool,
    /// 文字色。
    pub text: Option<Rgb>,
}

/// 线型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LineKind {
    /// 实线。
    #[default]
    Solid,
    /// 点线 / 虚线（`-.->`、序列图的 `-->>`）。
    Dotted,
    /// 粗线（`==>`）。
    Thick,
    /// 不可见（`~~~`），只占布局。
    Invisible,
}

/// 线的描边。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Stroke {
    /// 线型。
    pub kind: LineKind,
    /// 颜色。
    pub color: Option<Rgb>,
    /// 宽度（px）。
    pub width: Option<f32>,
}

/// 线端标记。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Marker {
    /// 无。
    #[default]
    None,
    /// 实心箭头。
    Arrow,
    /// 开放箭头（序列图异步消息 `-)`）。
    OpenArrow,
    /// 叉（`--x`、序列图 `-x`）。
    Cross,
    /// 圆（`--o`）。
    Circle,
    /// 半个实心箭头（序列图 `-|\` / `-|/`）：`top` 为真时在线的上侧（竖线时在左侧）。
    HalfArrow {
        /// 在上侧。
        top: bool,
    },
    /// 半个线状箭头（序列图 `-\\` / `-//`）。
    HalfStick {
        /// 在上侧。
        top: bool,
    },
    /// 实心菱形（G6 `diamond` 箭头）。
    Diamond,
    /// 实心方块（G6 `rect` 箭头）。
    Square,
}

/// 文字对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Align {
    /// 左对齐。
    Left,
    /// 居中。
    #[default]
    Center,
    /// 右对齐。
    Right,
}

/// 字号：唯一的表示是像素（字符格后端里 1 = 一格）。
///
/// 存 `f64` 的位模式，而不是 `f64` 本身或档位：
/// - 精确：图表字号来自 spec（`labelFontSize: 11.5`，egui 后端按 `f32` 用），图示字号由主题按 em 换算
///   （`em × 0.86`，`diagram` 按 `f64` 算，egui 后端按 `f32` 算）。`f32` 与 `f64` 都能无损放进 `f64`，取回时
///   原样还原，所以迁移前后各后端拿到的字号逐位相同（整数 1/100 px 表示不了 `11.123` 这类 spec 值，
///   `f32` 位表示不了 `diagram` 的 `f64` 乘积）。
/// - 可比较、可做键：`f64` 不是 `Eq` / `Hash`；位模式是。`-0.0` 归一成 `0.0`、NaN 归一成同一个值，
///   相等的字号位模式也相等（测量缓存按它做键）。
///
/// 示例：`FontSize::px(13.76).get() -> 13.76`；`FontSize::px(f64::from(12.5f32)).get() as f32 -> 12.5`。
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct FontSize(u64);

impl FontSize {
    /// 按像素构造。
    ///
    /// 示例：`FontSize::px(16.0)` -> 16px；`FontSize::px(-0.0) == FontSize::px(0.0)`。
    /// 1 像素 / 1 格（字符格后端的正文字号：格里的字宽与字号无关，字号只是标记）。
    pub const CELL: FontSize = FontSize(1.0f64.to_bits());

    pub fn px(v: f64) -> FontSize {
        // 位模式相等 ⇔ 值相等：-0.0 与 0.0、各种 NaN 位模式各自归一。
        let v = if v == 0.0 {
            0.0
        } else if v.is_nan() {
            f64::NAN
        } else {
            v
        };
        FontSize(v.to_bits())
    }

    /// 像素值。
    ///
    /// 示例：`FontSize::px(20.8).get() -> 20.8`。
    pub fn get(self) -> f64 {
        f64::from_bits(self.0)
    }
}

impl std::fmt::Debug for FontSize {
    /// 示例：`FontSize::px(13.76)` -> `13.76px`。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}px", self.get())
    }
}

/// 字体。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Font {
    /// 字号。
    pub size: FontSize,
    /// 整体粗体（Markdown 的段内粗体在 [`crate::text::Span`] 上）。
    pub bold: bool,
}

impl Font {
    /// 常规字重。
    ///
    /// 示例：`Font::regular(FontSize::px(16.0))` -> `Font { size: 16px, bold: false }`。
    pub fn regular(size: FontSize) -> Font {
        Font { size, bold: false }
    }

    /// 粗体。
    ///
    /// 示例：`Font::strong(FontSize::px(20.8))` -> `Font { size: 20.8px, bold: true }`。
    pub fn strong(size: FontSize) -> Font {
        Font { size, bold: true }
    }
}

/// 图元的语义角色，GUI 用来做悬停 / 选中，测试用来检查不变量。下标指向解析结果里的对应元素。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Role {
    /// flowchart 节点。
    Node(usize),
    /// flowchart 边。
    Edge(usize),
    /// flowchart 边的标签。
    EdgeLabel(usize),
    /// 子图。
    Cluster(usize),
    /// 参与者（`top` 为 false 时是底部镜像）。
    Participant {
        /// 参与者下标。
        index: usize,
        /// 是否是顶部那个。
        top: bool,
    },
    /// 生命线。
    Lifeline(usize),
    /// 消息。
    Message(usize),
    /// 便签。
    Note(usize),
    /// 激活条（参与者下标）。
    Activation(usize),
    /// 片段。
    Fragment(usize),
    /// box 分组。
    Group(usize),
    /// 标题。
    Title,
    /// 其他装饰。
    Decoration,
    /// 图例的一项（G6 `legend` 插件的分类；下标见 [`Geometry::legend`]）：外观同装饰，交互式宿主据此命中、
    /// 按图例状态改外观。
    Legend(usize),
}

/// 图元。
#[derive(Debug, Clone, PartialEq)]
pub enum Prim {
    /// 形状。
    Shape {
        /// 外接矩形。
        rect: Rect,
        /// 种类。
        kind: ShapeKind,
        /// 样式。
        paint: Paint,
        /// 角色。
        role: Role,
    },
    /// 折线。
    Path {
        /// 顶点（至少两个）。
        points: Vec<Point>,
        /// 描边。
        stroke: Stroke,
        /// 起点标记。
        start: Marker,
        /// 终点标记。
        end: Marker,
        /// 角色。
        role: Role,
    },
    /// 文字块：标签在 `rect` 里按 `align` 排，垂直居中。
    Text {
        /// 文字区域。
        rect: Rect,
        /// 内容。
        label: Label,
        /// 对齐。
        align: Align,
        /// 字体。
        font: Font,
        /// 文字色。
        color: Option<Rgb>,
        /// 是否画背景（边标签盖在线上）。
        background: bool,
        /// 旋转角（弧度，屏幕坐标里顺时针为正）：文字与背景绕 `rect` 的中心转；`rect` 是转之前的框。
        /// 0 是水平。字符格后端忽略（终端画不了斜字）。
        angle: f64,
        /// 角色。
        role: Role,
    },
    /// 闭合多边形（G6 `hull` 插件的轮廓）：按 `paint` 填充与描边，`fill` 为 `None` 时不填充。
    /// 顶点按顺序首尾相连（至少三个），可以是凹的；字符格后端只给内部的格子铺底色。
    Polygon {
        /// 顶点。
        points: Vec<Point>,
        /// 填充与描边。
        paint: Paint,
        /// 角色。
        role: Role,
    },
}

impl Prim {
    /// 角色。
    pub fn role(&self) -> Role {
        match self {
            Prim::Shape { role, .. }
            | Prim::Path { role, .. }
            | Prim::Text { role, .. }
            | Prim::Polygon { role, .. } => *role,
        }
    }
}

/// 边的曲线插值（flowchart 的 `curve` 配置 / `linkStyle … interpolate`）。只影响矢量后端怎么画
/// [`Role::Edge`] 折线：顶点是控制点。字符格后端总是画正交折线。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Curve {
    /// 均匀三次 B 样条（mermaid 默认 `basis`）：起止于首尾点，中间点是控制点。
    #[default]
    Basis,
    /// 直线段（`linear`）。
    Linear,
    /// 阶梯（`step` / `stepBefore` / `stepAfter`）。
    Step,
    /// 过所有顶点的平滑曲线（`cardinal` / `catmullRom` / `natural` / `monotoneX|Y` / `bumpX|Y`，
    /// 统一画成 Catmull-Rom）。
    Smooth,
    /// 正交折线，拐角画小圆角（phase 2 的画法）。
    Rounded,
    /// 三次贝塞尔（G6 `cubic` / `quadratic` 边）：顶点依次是 `起点, 控制点 1, 控制点 2, 终点`，
    /// 多段时首尾相接（`P0 C1 C2 P1 C3 C4 P2 …`）；点数不是 `3k + 1` 时退回直线段。
    Bezier,
}

impl Curve {
    /// 曲线名（d3 / mermaid 的写法）→ 曲线；不认识时返回 `None`。
    ///
    /// 示例：`"basis"` -> `Basis`；`"stepAfter"` -> `Step`；`"spline"` -> `None`。
    pub fn from_name(name: &str) -> Option<Curve> {
        Some(match name.trim() {
            "basis" => Curve::Basis,
            "linear" => Curve::Linear,
            "step" | "stepBefore" | "stepAfter" => Curve::Step,
            "cardinal" | "catmullRom" | "natural" | "monotoneX" | "monotoneY" | "bumpX"
            | "bumpY" | "bump" => Curve::Smooth,
            "rounded" => Curve::Rounded,
            _ => return None,
        })
    }
}

/// 布局结果。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Geometry {
    /// 总宽。
    pub width: f64,
    /// 总高。
    pub height: f64,
    /// 图元，按绘制顺序。
    pub prims: Vec<Prim>,
    /// flowchart 边的曲线（矢量后端用；默认 `Basis`，与 mermaid 一致）。
    pub curve: Curve,
    /// 单条边的曲线（`e1@{ curve: linear }`、`linkStyle 0 interpolate step`），按边下标；覆盖 `curve`。
    pub edge_curves: Vec<(usize, Curve)>,
    /// 图里指定的 mermaid 主题名（`theme: forest`）；后端自行决定是否跟随。
    pub theme: Option<String>,
    /// 图里指定的 `themeVariables` 颜色（`primaryColor` 等），后端按 mermaid 的含义覆盖配色。
    pub theme_variables: Vec<(String, crate::style::Rgb)>,
    /// 元素的稳定 id（过渡按它配对）；为空时按 Role 下标配对。
    pub keys: Keys,
    /// 边流动（ant-line），按边下标；画家按 [`crate::motion::Flow`] 画移动的虚线，覆盖这条边的实 / 虚线型。
    pub flows: Vec<(usize, crate::motion::Flow)>,
    /// 节点循环动效（呼吸、涟漪），按节点下标。
    pub pulses: Vec<(usize, crate::motion::Pulse)>,
    /// 过渡配置；`None` 表示这张图不做过渡（新几何直接替换旧几何）。
    pub motion: Option<std::sync::Arc<crate::motion::Motion>>,
    /// 图例项（`Role::Legend(i)`）对应的元素（`Node` / `Edge` / `Cluster`），按项下标；交互式宿主点 / 悬停
    /// 图例项时改这些元素的状态（G6 legend 插件的 `fieldMap`）。
    pub legend: Vec<Vec<Role>>,
}

/// 元素的稳定 id，按 Role 下标（节点 `Node(i)` → `nodes[i]`……）。前端给数据里的 id（G6 `id`、mermaid 节点 id /
/// 边 id / 子图 id），同一块重写、折叠重排后同一个元素的 id 不变，过渡据此配对。
///
/// 示例：`Keys { nodes: ["a", "b"], .. }.of(Role::Node(1)) -> Some("b")`；`of(Role::EdgeLabel(0))` 取边的 id。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keys {
    /// 节点 id。
    pub nodes: Vec<std::sync::Arc<str>>,
    /// 边 id。
    pub edges: Vec<std::sync::Arc<str>>,
    /// combo / 子图 id。
    pub clusters: Vec<std::sync::Arc<str>>,
}

impl Keys {
    /// Role 的 id（边标签取它的边；其他 Role 没有 id）。
    ///
    /// 示例：`nodes ["a"]`：`of(Role::Node(0)) -> Some("a")`、`of(Role::Node(5)) -> None`、`of(Role::Title) -> None`。
    pub fn of(&self, role: Role) -> Option<&str> {
        match role {
            Role::Node(i) => self.nodes.get(i).map(|s| &**s),
            Role::Edge(i) | Role::EdgeLabel(i) => self.edges.get(i).map(|s| &**s),
            Role::Cluster(i) => self.clusters.get(i).map(|s| &**s),
            _ => None,
        }
    }

    /// 是否没有任何 id。示例：`Keys::default().is_empty() -> true`。
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty() && self.edges.is_empty() && self.clusters.is_empty()
    }
}

impl Geometry {
    /// 平移所有图元。
    pub fn translate(&mut self, dx: f64, dy: f64) {
        for p in &mut self.prims {
            match p {
                Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
                    rect.x += dx;
                    rect.y += dy;
                }
                Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
                    for pt in points {
                        pt.x += dx;
                        pt.y += dy;
                    }
                }
            }
        }
    }
}
