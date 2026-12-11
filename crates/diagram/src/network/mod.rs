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

mod animate;
mod edge;
mod frame;
mod label;
mod layout;
mod orth;
mod plugins;
mod port;
mod shape;

pub use layout::{CELL_SCALES, CellScale, layout, layout_cells, layout_cells_placed, place};

use graphlayout::{
    CircularLayout, ComboCombinedLayout, ConcentricLayout, D3ForceLayout, FishboneLayout,
    ForceAtlas2Layout, ForceLayout, FruchtermanLayout, GridLayout, LayeredLayout, MdsLayout,
    RadialLayout, SnakeLayout, TreeLayout,
};
use std::sync::Arc;
use vizshape::geom::{Marker, Paint, Stroke, Symbol};
use vizshape::motion::{Flow, Motion, Pulse};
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
    /// 静态可画的插件（G6 `plugins` 里的 `title` / `legend` / `hull`）；装箱：多数图没有插件，模型保持小。
    pub plugins: Box<NetPlugins>,
    /// 折叠着的节点（[`Network::nodes`] 的下标）：画成节点的折叠 combo 与收起了子树的树节点，交互式宿主
    /// 据此让它们可以展开。
    pub folded: Vec<usize>,
    /// 过渡配置（G6 图级 / 元素级 `animation` 合并后的结果）；`None` 是不做过渡（图级 `animation: false`）。
    /// 布局原样放到 `Geometry::motion`。
    pub motion: Option<Arc<Motion>>,
}

/// 静态可画的插件：标题、图例、轮廓。都是前端算好的纯外观数据（文字、颜色、成员下标），布局只负责摆放；
/// 几何里它们的角色是 `Role::Title`（标题）、`Role::Legend(i)`（图例第 i 项的标记与文字）与 `Role::Decoration`
/// （图例标题、轮廓）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct NetPlugins {
    /// 标题（G6 `title` 插件）。
    pub title: Option<NetTitle>,
    /// 图例（G6 `legend` 插件）。
    pub legend: Option<NetLegend>,
    /// 轮廓（G6 `hull` 插件，可以有多个），按顺序画在所有元素下面。
    pub hulls: Vec<NetHull>,
}

/// 水平对齐。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HAlign {
    /// 左对齐（G6 `title` 默认）。
    #[default]
    Left,
    /// 居中。
    Center,
    /// 右对齐。
    Right,
}

/// 标题插件：主标题与副标题，画在图的上方。
#[derive(Debug, Clone, PartialEq)]
pub struct NetTitle {
    /// 主标题（粗体）。
    pub title: NetLabel,
    /// 副标题。
    pub subtitle: Option<NetLabel>,
    /// 对齐（相对整张图的宽度）。
    pub align: HAlign,
    /// 主副标题之间的距离（px，G6 `spacing` 默认 8）。
    pub spacing: f64,
    /// 标题区与图之间的距离（px，G6 `padding` 的下边加上 `size` 余下的高度）。
    pub gap: f64,
}

/// 图例的位置（G6 `position`，相对整张图）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LegendSide {
    /// 上方（标题之下）。
    Top,
    /// 下方（G6 默认 `bottom`）。
    #[default]
    Bottom,
    /// 左侧（竖排）。
    Left,
    /// 右侧（竖排）。
    Right,
}

/// 图例项的标记。
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum LegendMarker {
    /// 节点 / combo：形状（G6 把元素类型映射成图例标记）。
    Shape(Symbol),
    /// 边：一小段线。
    Line,
}

/// 图例的一项：一个分类。
#[derive(Debug, Clone, PartialEq)]
pub struct LegendItem {
    /// 分类名（元素 `data[字段]` 的值）。
    pub label: String,
    /// 颜色（这个分类第一个元素的填充色，边是描边色）。
    pub color: Rgb,
    /// 标记。
    pub marker: LegendMarker,
    /// 这个分类的元素（`Role::Node(i)` / `Role::Edge(i)` / `Role::Cluster(c)`，下标同 [`Network`]），布局原样放到
    /// `Geometry::legend`，交互式宿主点 / 悬停这一项时改它们的状态。
    pub members: Vec<vizshape::geom::Role>,
}

/// 图例插件：按数据字段分组的分类表。
#[derive(Debug, Clone, PartialEq)]
pub struct NetLegend {
    /// 图例标题（G6 `titleText`，粗体，在分类上面）。
    pub title: Option<NetLabel>,
    /// 分类（节点、combo、边依次，与 G6 相同；各自按 JS `Object.values` 的顺序）。
    pub items: Vec<LegendItem>,
    /// 位置。
    pub side: LegendSide,
    /// 文字色。
    pub text: Rgb,
    /// 字号（px，G6 `itemLabelFontSize` 默认 16）。
    pub font_size: f64,
    /// 标记边长（px，G6 `itemMarkerSize` 默认 16）。
    pub marker_size: f64,
    /// 项之间的距离（px，G6 `colPadding` / `rowPadding` 默认 10）。
    pub spacing: f64,
}

/// 轮廓的拐角（G6 `corner`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum HullCorner {
    /// 圆角（默认）：凸包向外扩 `padding`，拐角是圆弧。
    #[default]
    Rounded,
    /// 尖角：凸包的边向外平移 `padding`，拐角延长相交。
    Sharp,
}

/// 轮廓插件：把一组节点圈起来（凸包向外扩），画在所有元素下面。
#[derive(Debug, Clone, PartialEq)]
pub struct NetHull {
    /// 成员（[`Network::nodes`] 的下标）。
    pub members: Vec<usize>,
    /// 填充（已按画布预混的颜色；`None` 不填充）。
    pub fill: Option<Rgb>,
    /// 描边（已预混；`None` 不描边）。
    pub stroke: Option<Rgb>,
    /// 描边宽（px）。
    pub stroke_width: f32,
    /// 成员框之外再留的距离（px，G6 `padding` 默认 10）。
    pub padding: f64,
    /// 拐角。
    pub corner: HullCorner,
    /// 标签（画在轮廓下方）。
    pub label: Option<NetLabel>,
    /// 标签的底色（G6 `labelBackgroundFill`；`None` 没有底）。
    pub label_bg: Option<Rgb>,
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
    /// 连接桩（G6 `ports`）：边可以连到这些点上。
    pub ports: Vec<NetPort>,
    /// 循环动效（G6 `breathing-circle` / `ripple-circle`、gsdv 样式键 `breathe` / `ripple`；长度单位 px），
    /// 布局放到 `Geometry::pulses`（字符格换算到格）。呼吸取代静态光晕 [`NetNode::halo`]。
    pub pulses: Vec<Pulse>,
}

/// 连接桩：节点框上的一个点（按比例定位），半径大于 0 时画成小圆。
#[derive(Debug, Clone, PartialEq)]
pub struct NetPort {
    /// 名字（G6 `key`，边的 `sourcePort` / `targetPort` 引用它）。
    pub key: String,
    /// 在节点外接框里的位置（0..1 的比例，`(0, 0.5)` 是左边中点）。
    pub at: (f64, f64),
    /// 半径（px）；0 是"简单桩"：只是一个连接点，不画。
    pub r: f64,
    /// 填充与描边。
    pub paint: Paint,
    /// 边连到桩的中心（G6 `linkToCenter`），否则停在桩的圆周上。
    pub link_to_center: bool,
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
    /// 旋转（只在矢量后端；终端总是横排）。
    pub turn: LabelTurn,
}

/// 标签的旋转方式（G6 `labelAutoRotate`、节点 `transform: rotate`、`labelTransform`、`place-radial-labels`）。
/// 角度都是弧度，屏幕坐标里顺时针为正。
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum LabelTurn {
    /// 水平（默认）。
    #[default]
    None,
    /// 沿边的方向（边标签，G6 `labelAutoRotate: true`）：取标签所在处的切向，朝左时再转半圈，不倒着读。
    AlongEdge,
    /// 整个元素转了这个角（节点 `transform: [['rotate', 度]]`）：标签按位置放好后绕元素中心一起转。
    Element(f64),
    /// 标签自己转（`labelTransform`）：绕标签贴着元素的那一点（锚点，如 `right` 时是标签左边中点）转 `angle`，
    /// 再沿转过的坐标轴平移 `shift`（px，G 的 `rotate(…) translate(…)` 顺序）。
    Label {
        /// 旋转角。
        angle: f64,
        /// 转后的平移（沿文字方向, 垂直文字方向）。
        shift: (f64, f64),
    },
    /// 径向（G6 `place-radial-labels` 变换）：标签沿"第一个根节点 → 本节点"的方向，叶子（没有出边）在外侧、
    /// 其余在内侧，左半边转半圈不倒读；`offset` 是离节点框的距离（px，G6 默认 5）。根节点自己不转。
    Radial {
        /// 离节点框的距离（px）。
        offset: f64,
    },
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
        /// 正交路由（G6 `router: {type: 'orth'}`）：节点框四周的留白（px，上右下左，G6 `padding` 默认 10）；
        /// `None` 是不路由（直接经过控制点）。
        orth: Option<[f64; 4]>,
    },
    /// 三次贝塞尔（`cubic`）：控制点在两端连线的 `position` 处、垂直偏 `offset`。
    Cubic {
        /// 两个控制点在连线上的位置比例。
        position: (f64, f64),
        /// 两个控制点的垂直偏移（px）。
        offset: (f64, f64),
    },
    /// 径向三次贝塞尔（`cubic-radial`）：控制点沿源节点相对圆心（第一个根节点）的径向方向。
    CubicRadial {
        /// 两个控制点在径向距离上的位置比例。
        position: (f64, f64),
        /// 径向偏移（px，G6 只用第一个）。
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

/// 边的一端：节点或 combo（G6 允许边连到 combo 上）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// 节点（[`Network::nodes`] 的下标）。
    Node(usize),
    /// combo（[`Network::combos`] 的下标）：连到 combo 的外框上，不参与布局。
    Combo(usize),
}

/// 边。
#[derive(Debug, Clone, PartialEq)]
pub struct NetEdge {
    /// 稳定 id（数据里的 `id`，没写时是 G6 的默认 id `source-target`，重复时加后缀；过渡按它配对）。
    pub id: String,
    /// 起点。
    pub source: End,
    /// 终点。
    pub target: End,
    /// 起点用的连接桩（[`NetNode::ports`] 的下标）；`None` 且节点有桩时用离对端最近的桩。
    pub source_port: Option<usize>,
    /// 终点用的连接桩。
    pub target_port: Option<usize>,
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
    /// 边流动（G6 `ant-line`、gsdv 样式键 `flow`；长度单位 px），布局放到 `Geometry::flows`（字符格换算到格）。
    pub flow: Option<Flow>,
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
    /// G6 `force`。
    Force(Box<ForceLayout>),
    /// `d3-force`。
    D3Force(Box<D3ForceLayout>),
    /// `fruchterman`。
    Fruchterman(Box<FruchtermanLayout>),
    /// `force-atlas2`。
    Atlas2(Box<ForceAtlas2Layout>),
    /// `mds`。
    Mds(MdsLayout),
    /// `combo-combined`。
    Combined(Box<ComboCombinedLayout>),
    /// 树布局（`compact-box` / `dendrogram` / `indented` / `mindmap`）。
    Tree(Box<TreeLayout>),
    /// 鱼骨图（`fishbone`）：边经过布局给的拐点。
    Fishbone(Box<FishboneLayout>),
    /// 蛇形（`snake`）。
    Snake(Box<SnakeLayout>),
    /// 流水线（G6 的 `layout` 数组）：依次运行，后一个以前一个的结果为初值（力导向族用得上）。
    Pipeline(Vec<NetLayout>),
}

impl NetLayout {
    /// 迭代式（贵）的布局：力导向族、MDS、组合布局与含它们的流水线。终端各换算档复用同一次像素布局
    /// （见 `TermDiagram`），不按档重跑。
    ///
    /// 示例：`Force(..)` -> true；`Grid(..)` -> false。
    pub fn is_iterative(&self) -> bool {
        match self {
            NetLayout::Force(_)
            | NetLayout::D3Force(_)
            | NetLayout::Fruchterman(_)
            | NetLayout::Atlas2(_)
            | NetLayout::Mds(_)
            | NetLayout::Combined(_) => true,
            NetLayout::Radial(_) => true,
            NetLayout::Pipeline(ls) => ls.iter().any(NetLayout::is_iterative),
            _ => false,
        }
    }

    /// 树布局族（树、鱼骨图、蛇形）：终端里按字符格的节点框（含框外标签）重排，见 [`NetLayout::with_fit`]。
    ///
    /// 示例：`Tree(..)` -> true；`Grid(..)` -> false。
    pub fn is_tree(&self) -> bool {
        matches!(
            self,
            NetLayout::Tree(_) | NetLayout::Fishbone(_) | NetLayout::Snake(_)
        )
    }

    /// 终端适配的树布局：盒子至少是节点框、间距至少 `gap` px（字符格里框比像素大，按 G6 的像素盒子排会
    /// 压在一起）；其他布局原样。
    ///
    /// 示例：`Tree(t).with_fit(16)` -> `t.fit = Some(16)`；`Grid(g).with_fit(16)` -> `Grid(g)`。
    pub fn with_fit(&self, gap: f64) -> NetLayout {
        let mut l = self.clone();
        match &mut l {
            NetLayout::Tree(t) => t.fit = Some(gap),
            NetLayout::Fishbone(t) => t.fit = Some(gap),
            NetLayout::Snake(t) => t.fit = Some(gap),
            _ => {}
        }
        l
    }
}

impl Network {
    /// 拖动之后的图（G6 `drag-element` / `drag-element-force`）：每个节点放到给定的中心（px，`None` 保持原样）。
    /// `relayout` 为假时改成预设坐标（不重跑布局，只重算 combo 框与边）；为真时保留原布局、以这些坐标为初值
    /// 重跑（力导向族把坐标当初值，`drag-element-force`）。
    ///
    /// 示例：两个节点、`centers [Some((0, 0)), Some((100, 0))]`、`relayout false` -> 布局 `Preset`，节点坐标是这两个点。
    pub fn with_centers(&self, centers: &[Option<(f64, f64)>], relayout: bool) -> Network {
        let mut net = self.clone();
        for (n, c) in net.nodes.iter_mut().zip(centers) {
            if let Some(c) = c {
                n.position = Some(*c);
            }
        }
        if !relayout {
            net.layout = NetLayout::Preset;
        }
        net
    }
}
