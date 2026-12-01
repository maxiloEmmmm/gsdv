//! 数据驱动的节点-边图（G6 的 graph）：节点、边、combo（可嵌套的分组）与布局选择。
//!
//! 前端（`g6` crate）把选项解析成这里的模型：样式已经按主题、色板、数据样式、全局样式合并好，
//! 透明度已按画布背景预混，回调已求值。布局与几何在 [`layout`]：
//!
//! ```text
//! Network ──graphlayout（网格 / 环形 / 同心圆 / 径向 / 分层 / 预设坐标）──▶ 节点中心（px）
//!   ──单位换算（像素 1:1，字符格按 [`CellScale`]）──▶ combo 框、边路径（按边类型）、标签
//!   ──▶ vizshape Geometry（每个节点 / 边 / combo 的图元带稳定下标的 Role）
//! ```

mod edge;
mod label;
mod layout;
mod shape;

pub use layout::{CELL_SCALES, CellScale, layout, layout_cells};

use graphlayout::{CircularLayout, ConcentricLayout, GridLayout, LayeredLayout, RadialLayout};
use vizshape::geom::{Marker, Paint, Stroke, Symbol};
use vizshape::style::Rgb;

/// 一张节点-边图。
#[derive(Debug, Clone, Default)]
pub struct Network {
    /// 节点（下标即 `Role::Node(i)`）。
    pub nodes: Vec<NetNode>,
    /// 边（下标即 `Role::Edge(i)` / `Role::EdgeLabel(i)`）。
    pub edges: Vec<NetEdge>,
    /// combo（下标即 `Role::Cluster(i)`）。
    pub combos: Vec<NetCombo>,
    /// 布局。
    pub layout: NetLayout,
    /// 画布。
    pub canvas: Canvas,
    /// 暗色主题（G6 `theme: 'dark'`）：颜色已按暗色解析，宿主据此选背景。
    pub dark: bool,
    /// 画布背景色（透明度预混用的底色，宿主可以用它铺背景）。
    pub background: Option<Rgb>,
}

/// 画布选项。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Canvas {
    /// 宽（px，布局的视口；G6 `width`）。
    pub width: f64,
    /// 高（px，G6 `height`）。
    pub height: f64,
    /// 内容四周留白（px，上右下左；G6 `padding`）。
    pub padding: [f64; 4],
    /// 适应画布（G6 `autoFit`）：几何总是紧贴内容，宿主据此决定是否缩放到画布。
    pub auto_fit: bool,
}

/// 默认画布：640×480，四周留 8px，不自动适应。
impl Default for Canvas {
    fn default() -> Canvas {
        Canvas {
            width: 640.0,
            height: 480.0,
            padding: [8.0; 4],
            auto_fit: false,
        }
    }
}

/// 节点。
#[derive(Debug, Clone, PartialEq)]
pub struct NetNode {
    /// 数据里的 id。
    pub id: String,
    /// 形状。
    pub shape: Symbol,
    /// 尺寸（宽, 高，px）。
    pub size: (f64, f64),
    /// 数据里给的坐标（中心，px；G6 `style.x/y`）：没有布局时用它。
    pub position: Option<(f64, f64)>,
    /// 所在 combo（[`Network::combos`] 的下标）。
    pub combo: Option<usize>,
    /// 填充与描边（已解析的颜色）。
    pub paint: Paint,
    /// 标签。
    pub label: Option<NetLabel>,
    /// 图标文字（G6 `iconText`）：画在节点正中，与标签无关。
    pub icon: Option<NetLabel>,
    /// 圆环节点的分段（值, 颜色），按顺序从正上方顺时针排；空表示只画圆环。
    pub donut: Vec<(f64, Rgb)>,
    /// 光晕（G6 `halo`，选中 / 激活状态）：沿轮廓的宽描边（宽度 px, 已预混的颜色），画在节点下面。
    pub halo: Option<(f64, Rgb)>,
}

/// 标签。
#[derive(Debug, Clone, PartialEq)]
pub struct NetLabel {
    /// 文字（`\n` 换行）。
    pub text: String,
    /// 位置。
    pub placement: Placement,
    /// 偏移（px，G6 `labelOffsetX/Y`）。
    pub offset: (f64, f64),
    /// 字号（px）。
    pub font_size: f64,
    /// 粗体。
    pub bold: bool,
    /// 文字色。
    pub color: Option<Rgb>,
    /// 画背景（G6 `labelBackground`）。
    pub background: bool,
    /// 折行宽度（px；G6 `labelWordWrap` 开时的 `labelMaxWidth`）。
    pub wrap: Option<f64>,
}

/// 标签位置：节点 / combo 用九宫格，边用起点 / 中点 / 终点或比例。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Placement {
    /// 正中。
    Center,
    /// 上方。
    Top,
    /// 下方（G6 节点、combo 的默认）。
    Bottom,
    /// 左侧。
    Left,
    /// 右侧。
    Right,
    /// 左上。
    TopLeft,
    /// 右上。
    TopRight,
    /// 左下。
    BottomLeft,
    /// 右下。
    BottomRight,
    /// 边上的比例位置（0 起点、0.5 中点、1 终点）。
    Ratio(f64),
}

/// 边的类型（G6 内置边）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum EdgeKind {
    /// 直线（`line`）。
    Line,
    /// 折线（`polyline`）：经过控制点，拐角半径 `radius`。
    Polyline {
        /// 拐角圆角半径（px）。
        radius: f64,
    },
    /// 三次贝塞尔（`cubic`）：控制点在两端连线的 `position` 处、垂直偏 `offset`。
    Cubic {
        /// 两个控制点在连线上的位置比例。
        position: (f64, f64),
        /// 两个控制点的垂直偏移（px）。
        offset: (f64, f64),
    },
    /// 横向三次贝塞尔（`cubic-horizontal`）：控制点与端点同高。
    CubicHorizontal {
        /// 控制点横向位置比例。
        position: (f64, f64),
        /// 控制点横向偏移（px）。
        offset: (f64, f64),
    },
    /// 纵向三次贝塞尔（`cubic-vertical`）：控制点与端点同列。
    CubicVertical {
        /// 控制点纵向位置比例。
        position: (f64, f64),
        /// 控制点纵向偏移（px）。
        offset: (f64, f64),
    },
    /// 二次贝塞尔（`quadratic`）：一个控制点。
    Quadratic {
        /// 控制点在连线上的位置比例。
        position: f64,
        /// 控制点的垂直偏移（px）。
        offset: f64,
    },
}

/// 边。
#[derive(Debug, Clone, PartialEq)]
pub struct NetEdge {
    /// 起点节点下标。
    pub source: usize,
    /// 终点节点下标。
    pub target: usize,
    /// 类型。
    pub kind: EdgeKind,
    /// 描边。
    pub stroke: Stroke,
    /// 起点标记。
    pub start: Marker,
    /// 终点标记。
    pub end: Marker,
    /// 标签。
    pub label: Option<NetLabel>,
    /// 数据里给的控制点（px，`polyline` 的拐点；`cubic` 的两个控制点；`quadratic` 的一个）。
    pub control_points: Vec<(f64, f64)>,
    /// 光晕：沿边的宽描边（宽度 px, 已预混的颜色），画在边下面。
    pub halo: Option<(f64, Rgb)>,
}

/// combo 的形状。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComboShape {
    /// 圆（G6 `circle`，默认）：半径是内容框对角线的一半。
    Circle,
    /// 矩形（`rect`）。
    Rect,
}

/// combo：框住成员节点与子 combo。
#[derive(Debug, Clone, PartialEq)]
pub struct NetCombo {
    /// 数据里的 id。
    pub id: String,
    /// 父 combo。
    pub parent: Option<usize>,
    /// 形状。
    pub shape: ComboShape,
    /// 内边距（px，上右下左）。
    pub padding: [f64; 4],
    /// 填充与描边。
    pub paint: Paint,
    /// 标签。
    pub label: Option<NetLabel>,
}

/// 布局。
#[derive(Debug, Clone, PartialEq, Default)]
pub enum NetLayout {
    /// 用节点自己的坐标（没有 `layout` 时；缺坐标的节点在原点）。
    #[default]
    Preset,
    /// 网格。
    Grid(GridLayout),
    /// 环形。
    Circular(CircularLayout),
    /// 同心圆。
    Concentric(ConcentricLayout),
    /// 径向。
    Radial(RadialLayout),
    /// 分层（`dagre` / `antv-dagre`）。
    Dagre {
        /// 分层参数。
        layered: LayeredLayout,
        /// 边沿分层结果的拐点走（G6 `controlPoints: true`，折线边用）。
        control_points: bool,
        /// 布局时每个节点四周额外占的空间（横, 纵，px）：`antv-dagre` 把节点宽高各加 2 × nodesep / ranksep
        /// 再分层（层间距另为 0），`dagre` 为 0。
        node_pad: (f64, f64),
    },
}
