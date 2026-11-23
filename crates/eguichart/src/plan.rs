//! 像素布局的结果：视图、组件、图元、标签（单位 px，原点在图表左上角）。

use egui::{Pos2, Rect, Vec2};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use termchart::coord::{CoordKind, Coordinate};
use termchart::data::Value;
use termchart::mark::Mark;
use termchart::model::Element;
use termchart::opts::Opt;
use termchart::scale::Scale;

/// 组件在视图中的位置（G2 `GuideComponentPosition`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Side {
    /// 上。
    Top,
    /// 下。
    Bottom,
    /// 左。
    Left,
    /// 右。
    Right,
    /// 中心（极坐标的径向轴、雷达轴、平行坐标轴）。
    Center,
    /// 圆弧内侧。
    Inner,
    /// 圆弧外侧。
    Outer,
}

impl Side {
    /// 解析。
    pub fn parse(s: &str) -> Option<Side> {
        Some(match s {
            "top" => Side::Top,
            "bottom" => Side::Bottom,
            "left" => Side::Left,
            "right" => Side::Right,
            "center" => Side::Center,
            "inner" => Side::Inner,
            "outer" => Side::Outer,
            _ => return None,
        })
    }

    /// 是否在上下（横向排列）。
    pub fn horizontal(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }

    /// 是否在四周的留白里（占空间）。
    pub fn padding_area(self) -> bool {
        matches!(self, Side::Top | Side::Bottom | Side::Left | Side::Right)
    }
}

/// 组件类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CompKind {
    /// 标题。
    Title,
    /// 直角坐标轴（横、竖）、平行坐标轴。
    Axis,
    /// 圆弧轴（极坐标的角度）。
    AxisArc,
    /// 径向轴（极坐标的半径，按角度方向画）。
    AxisLinear,
    /// 雷达轴（每个维度一条）。
    AxisRadar,
    /// 分类图例。
    LegendCategory,
    /// 连续图例（色带）。
    LegendContinuous,
    /// 分段图例（quantize / quantile / threshold 的色块）。
    LegendBlock,
    /// 大小图例。
    LegendSize,
    /// 缩略轴。
    Slider,
    /// 滚动条。
    Scrollbar,
}

impl CompKind {
    /// 是否是图例。
    pub fn is_legend(self) -> bool {
        matches!(
            self,
            CompKind::LegendCategory
                | CompKind::LegendContinuous
                | CompKind::LegendBlock
                | CompKind::LegendSize
        )
    }

    /// 是否是坐标轴。
    pub fn is_axis(self) -> bool {
        matches!(
            self,
            CompKind::Axis | CompKind::AxisArc | CompKind::AxisLinear | CompKind::AxisRadar
        )
    }

    /// G2 `isLarge`：标题、图例在上下时横跨整个视图宽度。
    pub fn is_large(self) -> bool {
        self == CompKind::Title || self.is_legend()
    }
}

/// 坐标轴刻度。
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    /// 值。
    pub value: Value,
    /// 刻度在轴线上的点。
    pub anchor: Pos2,
    /// 指向标签一侧的单位法向（刻度线、标签沿它向外）。
    pub normal: Vec2,
    /// 文字。
    pub label: String,
    /// 文字框（避让后的位置；`show` 为假时不画）。
    pub bbox: Rect,
    /// 文字旋转（弧度）。
    pub rotate: f32,
    /// 是否显示文字（避让后）。
    pub show: bool,
    /// 网格线（点列；直线两点，圆弧多点）。
    pub grid: Vec<Pos2>,
}

/// 图例项。
#[derive(Debug, Clone, PartialEq)]
pub struct LegendItem {
    /// 值（图例过滤用）。
    pub value: Value,
    /// 文字。
    pub label: String,
    /// 颜色。
    pub color: egui::Color32,
    /// 标记形状（G2 symbol 名）。
    pub marker: Arc<str>,
    /// 项区域（标记 + 文字）。
    pub rect: Rect,
    /// 所在页（分页图例）。
    pub page: usize,
}

/// 组件。
#[derive(Debug, Clone)]
pub struct Comp {
    /// 类型。
    pub kind: CompKind,
    /// 位置。
    pub side: Side,
    /// 极坐标径向轴的方向（弧度）。
    pub angle: Option<f64>,
    /// 排列顺序（小的靠近绘图区）。
    pub order: f64,
    /// 厚度（垂直于排列方向）。
    pub size: f32,
    /// 长度（沿排列方向，图例成组用）。
    pub length: Option<f32>,
    /// 与内侧相邻组件之间的距离。
    pub cross_padding: f32,
    /// 区域。
    pub bbox: Rect,
    /// 合并后的样式（主题 + 用户选项）。
    pub style: Opt,
    /// 关联的比例尺（视图 `scales` 下标）。
    pub scales: Vec<usize>,
    /// 标题文字。
    pub title: Option<String>,
    /// 坐标轴刻度。
    pub ticks: Vec<Tick>,
    /// 坐标轴标签旋转（弧度，G2 `labelTransform: rotate(90)`）。
    pub label_rotate: f32,
    /// 是否画网格。
    pub grid: bool,
    /// 图例项。
    pub items: Vec<LegendItem>,
    /// 图例分页：（当前页，总页数）。
    pub pages: (usize, usize),
    /// slider / scrollbar：控制的通道（`x` / `y`）与窗口。
    pub channel: &'static str,
    /// slider / scrollbar 窗口（沿控件方向 0..1）。
    pub window: (f64, f64),
    /// slider 两端的文字。
    pub handle_labels: Option<(String, String)>,
    /// slider 轨道里的缩略折线（每个系列一组归一化 y，0 在下）。
    pub spark: Vec<Vec<f32>>,
    /// 雷达轴的序号与总数。
    pub radar: Option<(usize, usize)>,
    /// 坐标轴线（点列）。
    pub line: Vec<Pos2>,
    /// 坐标轴标题：锚点（文字中心）与旋转。
    pub title_at: Option<(Pos2, f32)>,
}

impl Comp {
    /// 新组件。
    pub fn new(kind: CompKind, side: Side, order: f64, cross_padding: f32, style: Opt) -> Comp {
        Comp {
            kind,
            side,
            angle: None,
            order,
            size: 0.0,
            length: None,
            cross_padding,
            bbox: Rect::NOTHING,
            style,
            scales: Vec::new(),
            title: None,
            ticks: Vec::new(),
            label_rotate: 0.0,
            grid: false,
            items: Vec::new(),
            pages: (0, 1),
            channel: "x",
            window: (0.0, 1.0),
            handle_labels: None,
            spark: Vec::new(),
            radar: None,
            line: Vec::new(),
            title_at: None,
        }
    }
}

/// 数据标签。
#[derive(Debug, Clone)]
pub struct Label {
    /// 所属图元。
    pub element: u32,
    /// 文字（可多行）。
    pub text: String,
    /// 锚点。
    pub pos: Pos2,
    /// 水平对齐：0 左、0.5 中、1 右（锚点在文字框上的比例）。
    pub align: f32,
    /// 垂直对齐：0 上、0.5 中、1 下。
    pub baseline: f32,
    /// 旋转（弧度）。
    pub rotate: f32,
    /// 合并后的样式（fill、fontSize、stroke 描边…）。
    pub style: Opt,
    /// 颜色。
    pub color: egui::Color32,
    /// 字号。
    pub size: f32,
    /// 文字框（避让、命中用）。
    pub bbox: Rect,
    /// 是否显示。
    pub show: bool,
    /// 引线（折线）。
    pub connector: Vec<Pos2>,
    /// 背景框颜色。
    pub background: Option<egui::Color32>,
}

/// 布局后的视图。
#[derive(Debug, Clone)]
pub struct ViewPlan {
    /// 视图区域。
    pub rect: Rect,
    /// 去掉 margin 后的区域。
    pub main: Rect,
    /// 内容区（去掉 padding）。
    pub inner: Rect,
    /// 坐标系区域（内容区去掉 inset）。
    pub plot: Rect,
    /// 坐标系（px）。
    pub coord: Coordinate,
    /// 坐标系类型。
    pub kind: CoordKind,
    /// 比例尺（与 `ViewPrep::scales` 同序）。
    pub scales: Vec<Scale>,
    /// 通道名 → 比例尺下标。
    pub scale_by_name: HashMap<Arc<str>, usize>,
    /// 每个 mark 的图元范围。
    pub marks: Vec<Range<u32>>,
    /// 组件。
    pub comps: Vec<Comp>,
    /// 数据标签。
    pub labels: Vec<Label>,
    /// 主题树（G2 `theme`）。
    pub theme: Opt,
    /// 视图背景（`viewFill`）。
    pub view_fill: Option<egui::Color32>,
    /// 区域背景（viewStyle：view / plot / main / content），按层叠顺序。
    pub fills: Vec<(Rect, egui::Color32)>,
    /// 主区域描边（G2 view `frame: true`：`mainStroke` #000、`mainLineWidth` 1）。
    pub frame: Option<Rect>,
    /// 图元裁剪到绘图区（`clip: true`）。
    pub clip: bool,
}

/// 布局结果。
#[derive(Clone)]
pub struct Plan {
    /// 尺寸。
    pub size: Vec2,
    /// 视图。
    pub views: Vec<ViewPlan>,
    /// 全部图元（id = 下标，点为 px）。
    pub elements: Vec<Element>,
    /// 每个视图的 mark：实现、选项、类型名。
    pub marks: Vec<Vec<(Arc<dyn Mark>, Opt, Arc<str>)>>,
    /// 系列图元每一行的 tooltip（标题，值）。
    pub series_values: HashMap<(u32, u32), (String, String)>,
    /// 图元样式（与 `elements` 同序）。
    pub styles: Vec<crate::style::ElemStyle>,
    /// termchart 主题（每个视图）。
    pub themes: Vec<termchart::Theme>,
    /// 拾取用的空间索引（图元超过 [`crate::index::MIN_ELEMENTS`] 时 `layout` 建好；
    /// 小图为 `None`，`interact::pick` 逐个扫描）。
    pub index: Option<Arc<crate::index::SpatialIndex>>,
}

impl std::fmt::Debug for Plan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Plan")
            .field("size", &self.size)
            .field("views", &self.views.len())
            .field("elements", &self.elements.len())
            .field("index", &self.index.is_some())
            .finish()
    }
}

impl Plan {
    /// 图元所在 mark 的（选项，类型名）。
    pub fn mark_of(&self, el: &Element) -> Option<(&Opt, &str)> {
        self.marks
            .get(el.view)
            .and_then(|m| m.get(el.mark))
            .map(|(_, o, k)| (o, &**k))
    }
}
