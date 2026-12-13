//! 运行时各阶段之间传递的数据：通道、准备好的 mark 与视图、布局后的图元。

use crate::color::Rgb;
use crate::coord::{CoordKind, Coordinate};
use crate::data::{Column, Table, Value};
use crate::mark::Mark;
use crate::opts::Opt;
use crate::scale::{Scale, ScaleDesc};
use crate::theme::Theme;
use std::collections::HashMap;
use std::sync::Arc;

/// 一个编码通道在全部数据行上的值。
#[derive(Debug, Clone)]
pub struct Channel {
    /// 通道名（`x`、`y1`、`color`…）。
    pub name: Arc<str>,
    /// 每行一个值（长度等于数据行数）。
    pub column: Arc<Column>,
    /// 来源字段（坐标轴、图例标题）。
    pub field: Option<Arc<str>>,
    /// 常量通道（使用 constant 比例尺）。
    pub constant: bool,
    /// 视觉通道（值本身就是颜色等视觉值，使用 identity 比例尺）。
    pub visual: bool,
}

/// prepare 阶段的 mark 状态（mark 变换读写它）。
#[derive(Debug, Clone)]
pub struct MarkState {
    /// 数据。
    pub data: Arc<Table>,
    /// 参与绘制的行。
    pub index: Vec<u32>,
    /// 通道。
    pub channels: Vec<Channel>,
    /// mark 选项（style、labels、tooltip、scale 等）。
    pub opts: Opt,
    /// 比例尺定义域用的行；`None` 时用 `index`。G2 的 sample 变换只改绘制的行（`I`），
    /// 通道值仍是整列，定义域按采样前的行算：坐标轴范围与图例类别不随采样变化。
    pub domain_index: Option<Vec<u32>>,
}

impl MarkState {
    /// 取通道。
    pub fn channel(&self, name: &str) -> Option<&Channel> {
        self.channels.iter().find(|c| &*c.name == name)
    }

    /// 设置通道（替换同名）。
    pub fn set_channel(&mut self, channel: Channel) {
        match self.channels.iter_mut().find(|c| c.name == channel.name) {
            Some(slot) => *slot = channel,
            None => self.channels.push(channel),
        }
    }

    /// 删除通道。
    pub fn remove_channel(&mut self, name: &str) {
        self.channels.retain(|c| &*c.name != name);
    }

    /// 通道在某行的值。
    pub fn value(&self, name: &str, row: u32) -> Value {
        self.channel(name)
            .map_or(Value::Null, |c| c.column.get(row as usize))
    }

    /// 通道在某行的数值。
    pub fn num(&self, name: &str, row: u32) -> f64 {
        self.channel(name)
            .map_or(f64::NAN, |c| c.column.num(row as usize))
    }
}

/// 准备好的 mark。
#[derive(Clone)]
pub struct MarkPrep {
    /// 类型名。
    pub kind: Arc<str>,
    /// 实现。
    pub mark: Arc<dyn Mark>,
    /// 唯一 key（动画与状态匹配用）。
    pub key: Arc<str>,
    /// 变换后的状态。
    pub state: MarkState,
    /// 每个通道对应的比例尺下标（`view.scales`）。
    pub scale_of: Vec<(Arc<str>, usize)>,
    /// 不影响渲染的提示（例如 encode 里像是拼错的字段名：按 G2 语义当常量渲染，但多半是写错了）。
    pub warnings: Vec<crate::prepare::SpecError>,
}

impl std::fmt::Debug for MarkPrep {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MarkPrep")
            .field("kind", &self.kind)
            .field("key", &self.key)
            .field("rows", &self.state.index.len())
            .finish()
    }
}

/// 视图在父区域中的相对位置（0..1）。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    /// 左。
    pub x: f64,
    /// 上。
    pub y: f64,
    /// 宽。
    pub w: f64,
    /// 高。
    pub h: f64,
}

impl Area {
    /// 整个区域。
    pub const FULL: Area = Area {
        x: 0.0,
        y: 0.0,
        w: 1.0,
        h: 1.0,
    };

    /// 子区域。
    pub fn sub(&self, x: f64, y: f64, w: f64, h: f64) -> Area {
        Area {
            x: self.x + x * self.w,
            y: self.y + y * self.h,
            w: w * self.w,
            h: h * self.h,
        }
    }
}

/// 准备好的视图。
#[derive(Debug, Clone)]
pub struct ViewPrep {
    /// key。
    pub key: Arc<str>,
    /// 位置。
    pub area: Area,
    /// 视图选项（合并了 mark 上的 axis / legend / coordinate / interaction 等）。
    pub opts: Opt,
    /// mark。
    pub marks: Vec<MarkPrep>,
    /// 比例尺描述。
    pub scales: Vec<ScaleDesc>,
    /// 主题。
    pub theme: Theme,
}

/// prepare 的结果：与尺寸无关，可以在后台线程计算。
#[derive(Debug, Clone)]
pub struct Prepared {
    /// 视图。
    pub views: Vec<ViewPrep>,
    /// 主题（根）。
    pub theme: Theme,
    /// 根选项。
    pub root: Opt,
}

/// mark 几何：归一化坐标的点。
#[derive(Debug, Clone, Default)]
pub struct Geom {
    /// 代表行。
    pub index: u32,
    /// 归一化点。
    pub points: Vec<(f64, f64)>,
    /// 系列包含的行（折线、面积）。
    pub series: Vec<u32>,
    /// 3D mark 每个点的归一化 z（cartesian3D）；2D mark 为空。
    pub z: Vec<f64>,
}

/// tooltip 里的一项（结构在 vizcomp，两个后端共用）：名字、已格式化的值、颜色标记
/// （`None` 不画色块）。
pub type TooltipItem = vizcomp::tooltip::Row<Option<Rgb>>;

/// 布局后的图元。
#[derive(Debug, Clone)]
pub struct Element {
    /// 全局 id（命中表里存它）。
    pub id: u32,
    /// 所在视图。
    pub view: usize,
    /// 所在 mark（视图内下标）。
    pub mark: usize,
    /// 匹配 key：同一图元在两次布局之间不变（动画、状态）。
    pub key: Arc<str>,
    /// 代表行。
    pub index: u32,
    /// 系列行。
    pub series: Vec<u32>,
    /// 归一化点。
    pub norm: Vec<(f64, f64)>,
    /// 格坐标点。
    pub points: Vec<(f64, f64)>,
    /// 包围盒（格坐标）：x0, y0, x1, y1。
    pub bbox: (f64, f64, f64, f64),
    /// 颜色。
    pub color: Rgb,
    /// 透明度。
    pub opacity: f64,
    /// 形状名。
    pub shape: Arc<str>,
    /// 大小（点半径等）。
    pub size: f64,
    /// 文字（text mark）。
    pub text: Option<String>,
    /// 颜色通道的原始值（图例过滤、按颜色高亮）。
    pub color_value: Value,
    /// x 通道的原始值（按 x 高亮）。
    pub x_value: Value,
    /// tooltip 标题。
    pub title: String,
    /// tooltip 项。
    pub items: Vec<TooltipItem>,
    /// 子像素分辨率。
    pub resolution: crate::canvas::Resolution,
    /// 系列图元每个点的颜色（`style.gradient`：一条线内颜色随点变化）；通常为空。
    pub point_colors: Vec<Rgb>,
    /// 系列图元每个点的大小（px；`trail` 形状：线宽随点变化）；通常为空。
    pub point_sizes: Vec<f64>,
    /// 纹理填充（渐变、图案）；`color` 是它的代表色。
    pub texture: Option<Arc<crate::texture::Texture>>,
    /// 3D mark 每个点的归一化 z（与 `norm` 对应）；2D mark 为空。
    pub z: Vec<f64>,
    /// 按图元指定的动画参数（`enterType` / `enterDelay` / `enterDuration` / `enterEasing` 等通道）。
    pub anim: Option<Arc<crate::animate::ElementAnim>>,
    /// pack 修饰器把单位缩到一格以下时单位格的视觉边长（格）：点画成单位格里的一块子像素，
    /// 不再一格一个字形互相覆盖。通常为 `None`。
    pub packed: Option<f64>,
    /// 这一行求值后的 style 覆盖值（只含与行有关的键，G2 样式回调 `dy: d => d.dy`，见
    /// [`crate::row_style::resolve_row`]）；终端绘制时优先于 mark 的 `style`。没有这样的键时为 `None`。
    pub style: Option<Arc<Opt>>,
}

/// 图元参与高亮 / 选中分组与键盘焦点（vizcomp 的规则，两个后端都用 `termchart` 的图元）。
impl vizcomp::select::Member for Element {
    type Value = Value;
    fn key(&self) -> &Arc<str> {
        &self.key
    }
    fn view(&self) -> usize {
        self.view
    }
    fn color_value(&self) -> &Value {
        &self.color_value
    }
    fn x_value(&self) -> &Value {
        &self.x_value
    }
    fn corner(&self) -> (f64, f64) {
        (self.bbox.0, self.bbox.1)
    }
    fn has_tip(&self) -> bool {
        !self.items.is_empty() || !self.title.is_empty()
    }
}

/// 列式快路径的结果（`layout::build_columns`）：大 point / interval / cell mark 每行一项，不建 [`Element`]。
#[derive(Debug, Clone, Default)]
pub struct Columns {
    /// 每项的数据行（按几何的顺序，跳过 x / y 缺失的行）。
    pub rows: Vec<u32>,
    /// 每项的点数（point 1，interval / cell 4）。
    pub stride: usize,
    /// 每项的坐标（坐标系单位，像素后端是 px），第 `i` 项是 `points[i * stride..(i + 1) * stride]`：
    /// 与对应图元的 `points` 相同（转成 f32）。
    pub points: Vec<(f32, f32)>,
    /// 每项的大小（与对应图元的 `size` 相同）。
    pub sizes: Vec<f32>,
    /// 每项的视觉类（`classes` 的下标）；为空时都是第 0 类。
    pub class: Vec<u32>,
    /// 每个视觉类的代表图元（按代表行完整求值；同类各行的颜色、透明度、形状、纹理与它相同）。
    pub classes: Vec<Element>,
}

impl Columns {
    /// 项数。
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    /// 没有项。
    pub fn is_empty(&self) -> bool {
        self.rows.is_empty()
    }

    /// 第 `i` 项的点。
    pub fn item_points(&self, i: usize) -> &[(f32, f32)] {
        &self.points[i * self.stride..(i + 1) * self.stride]
    }

    /// 第 `i` 项的视觉类。
    pub fn class_of(&self, i: usize) -> usize {
        self.class.get(i).map_or(0, |&c| c as usize)
    }
}

/// 坐标轴的一个刻度。
#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    /// 值。
    pub value: Value,
    /// 沿轴的位置（格坐标）。
    pub pos: f64,
    /// 标签。
    pub label: String,
    /// 是否显示标签（避让后）。
    pub show: bool,
    /// 标签颜色（G2 `labelFill`，常量或按刻度求值的表达式）。
    pub fill: Option<Rgb>,
    /// 刻度线颜色（G2 `tickStroke`）。
    pub stroke: Option<Rgb>,
}

/// 布局后的坐标轴。
#[derive(Debug, Clone)]
pub struct AxisPlan {
    /// 方向：`bottom` `top` `left` `right` `arc` `radius`。
    pub position: &'static str,
    /// 比例尺下标。
    pub scale: usize,
    /// 刻度。
    pub ticks: Vec<Tick>,
    /// 标题。
    pub title: Option<String>,
    /// 是否画网格。
    pub grid: bool,
    /// 是否画轴线。
    pub line: bool,
    /// 标签区域（格）：x, y, w, h。
    pub rect: (i32, i32, i32, i32),
    /// 轴线、标题的颜色（`lineStroke`、`titleFill`）。
    pub colors: AxisStyle,
}

/// 图例项。
#[derive(Debug, Clone, PartialEq)]
pub struct LegendItem {
    /// 值。
    pub value: Value,
    /// 标签。
    pub label: String,
    /// 颜色。
    pub color: Rgb,
    /// 标记字形。
    pub marker: char,
    /// 位置（格）。
    pub x: i32,
    /// 位置（行）。
    pub y: i32,
    /// 宽度（格）。
    pub width: i32,
}

/// 布局后的图例。
#[derive(Debug, Clone)]
pub struct LegendPlan {
    /// 比例尺下标。
    pub scale: usize,
    /// 通道名。
    pub channel: Arc<str>,
    /// 标题。
    pub title: Option<String>,
    /// 连续图例。
    pub continuous: bool,
    /// 项（分类）。
    pub items: Vec<LegendItem>,
    /// 区域（格）。
    pub rect: (i32, i32, i32, i32),
    /// 图例选项（`itemMarker` 等在绘制时按项求值）。
    pub opts: crate::opts::Opt,
}

/// 数据标签。
#[derive(Debug, Clone, PartialEq)]
pub struct LabelPlan {
    /// 所属图元。
    pub element: u32,
    /// 文字。
    pub text: String,
    /// 左上角（格）。
    pub x: i32,
    /// 行。
    pub y: i32,
    /// 宽（格）。
    pub width: i32,
    /// 颜色（`None` 用主题文字色）。
    pub color: Option<Rgb>,
    /// 背景色（contrastReverse / 标签放在图元内部时）。
    pub background: Option<Rgb>,
    /// 是否显示。
    pub show: bool,
    /// 连接线（格坐标折线）。
    pub connector: Vec<(f64, f64)>,
}

/// 布局后的视图。
#[derive(Debug, Clone)]
pub struct ViewPlan {
    /// 视图区域（格）：x, y, w, h。
    pub rect: (i32, i32, i32, i32),
    /// 绘图区（格）。
    pub plot: (f64, f64, f64, f64),
    /// 坐标系。
    pub coord: Coordinate,
    /// 坐标系类型。
    pub kind: CoordKind,
    /// 实例化的比例尺（与 `ViewPrep::scales` 同序）。
    pub scales: Vec<Scale>,
    /// 按通道名查比例尺下标（第一个 mark 的通道）。
    pub scale_by_name: HashMap<Arc<str>, usize>,
    /// 每个 mark 的图元范围。
    pub marks: Vec<std::ops::Range<u32>>,
    /// 坐标轴。
    pub axes: Vec<AxisPlan>,
    /// 图例。
    pub legends: Vec<LegendPlan>,
    /// 标题。
    pub title: Option<TitlePlan>,
    /// 数据标签。
    pub labels: Vec<LabelPlan>,
    /// 额外的文字（分面的行列标题）：x, y, 最大宽度, 文字。
    pub captions: Vec<(i32, i32, i32, String)>,
    /// 缩略轴 / 滚动条（G2 slider / scrollbar）。
    pub widgets: Vec<WidgetPlan>,
    /// 视图各区域的样式（G2 `viewStyle`：`viewFill`、`plotStroke`、`mainFill`、`contentFill`…，
    /// 以及主题的 `view`）。
    pub style: Opt,
    /// 文字区（格）：x, y, w, h。数据标签与锚点在区内的 text mark 收进这里，不压住坐标轴标签、
    /// 标题与图例（直角坐标是绘图区加右侧留边，没画坐标轴的一边到视图边；极坐标是视图）。
    pub text_area: (i32, i32, i32, i32),
}

/// 视图标题（G2 `title`）：主标题一行、副标题一行。
#[derive(Debug, Clone, PartialEq)]
pub struct TitlePlan {
    /// 主标题。
    pub title: String,
    /// 副标题。
    pub subtitle: Option<String>,
    /// 所在区域（格）：x, y（主标题那一行）, 宽。
    pub rect: (i32, i32, i32),
    /// 对齐：`left`（默认）/ `center` / `right`（G2 `align`）。
    pub align: vizcomp::title::Align,
    /// 主标题颜色（G2 `titleFill`），没有时用主题色。
    pub fill: Option<crate::color::Rgb>,
    /// 副标题颜色（G2 `subtitleFill`）。
    pub subtitle_fill: Option<crate::color::Rgb>,
    /// 标题放大倍数（`titleFontSize` ≥ 24 且放得下时为 2：占两行，见 [`crate::raster::ScaledText`]）。
    pub scale: u8,
}

/// 缩略轴（slider）或滚动条（scrollbar）：一行（x）或一列（y）的控件，显示并控制视口。
#[derive(Debug, Clone)]
pub struct WidgetPlan {
    /// `true` 为 slider（带两端手柄和数值），`false` 为 scrollbar。
    pub slider: bool,
    /// 控制的位置通道：`x` 或 `y`（数据通道，转置时 x 画成竖向）。
    pub channel: &'static str,
    /// 是否竖向（一列）。
    pub vertical: bool,
    /// 区域（格）：x, y, w, h。
    pub rect: (i32, i32, i32, i32),
    /// 当前窗口（沿控件方向的归一化区间，0 在左 / 上）。
    pub window: (f64, f64),
    /// 控件方向与数据方向相反（竖向控件从上往下画，而数据从下往上增长）：交互时要翻回去。
    pub reversed: bool,
    /// 窗口两端的数值标签（slider）。
    pub labels: Option<(String, String)>,
    /// 控件选项（`slider.x` / `scrollbar.y` 等：`handleIconShape`、`handleIconFill`、`trackFill`…）。
    pub opts: crate::opts::Opt,
}

/// 坐标轴自己的样式：颜色（G2 `lineStroke`、`titleFill`；渐变取代表色，按白色页面选、在终端底色上
/// 看不清的颜色绘制时退回主题色，同 `labelFill` / `tickStroke`）与文字方向（`labelTransform` /
/// `titleTransform` 的 `rotate(±90)`：竖排）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct AxisStyle {
    /// 轴线。
    pub line: Option<Rgb>,
    /// 标题。
    pub title: Option<Rgb>,
    /// 网格线颜色（G2 `gridStroke`）。
    pub grid: Option<Rgb>,
    /// 网格线字形：G2 `gridLineWidth` / `gridLineDash` 换成终端字形（见 [`GridLine`]）。
    pub grid_line: GridLine,
    /// 刻度标签竖排：1 从上往下读（顺时针 90°），-1 从下往上读（逆时针 90°），0 横排。
    pub label_dir: i8,
    /// 标题竖排（同上）。
    pub title_dir: i8,
}

/// `transform` 字符串里的旋转 → 竖排方向（接近 ±90° 时 ±1，其余 0：终端只能横排或竖排）。
pub fn rotate_dir(transform: Option<&str>) -> i8 {
    let Some(t) = transform else { return 0 };
    let a = crate::shape::parse_transform(t, (0.0, 0.0))
        .angle()
        .rem_euclid(360.0);
    if (45.0..135.0).contains(&a) {
        1
    } else if (225.0..315.0).contains(&a) {
        -1
    } else {
        0
    }
}

/// 直角坐标网格线的字形：终端里线宽只有"细 / 粗"，虚实由字形决定。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum GridLine {
    /// 主题默认（虚线 `┄ ┆`）。
    #[default]
    Default,
    /// 实线 `─ │`（`gridLineDash: [0, 0]` 或 `gridLineWidth` ≥ 2）。
    Solid,
    /// 粗线 `━ ┃`（`gridLineWidth` ≥ 4）。
    Heavy,
    /// 不画（`gridLineWidth: 0`、`gridStrokeOpacity: 0`）。
    Hidden,
}

impl GridLine {
    /// 从坐标轴选项读取（`gridLineWidth` 也接受 `gridStrokeWidth` 的写法）。
    pub fn of(o: &crate::opts::Opt) -> GridLine {
        let width = o
            .get("gridLineWidth")
            .num()
            .or_else(|| o.get("gridStrokeWidth").num());
        let opacity = o
            .get("gridStrokeOpacity")
            .num()
            .or_else(|| o.get("gridOpacity").num());
        let dash = o.get("gridLineDash").arr();
        let dash_solid = !dash.is_empty() && dash.iter().all(|d| d.num() == Some(0.0));
        match width {
            Some(w) if w <= 0.0 => GridLine::Hidden,
            _ if opacity.is_some_and(|a| a <= 0.0) => GridLine::Hidden,
            Some(w) if w >= 4.0 => GridLine::Heavy,
            Some(w) if w >= 2.0 => GridLine::Solid,
            _ if dash_solid => GridLine::Solid,
            _ => GridLine::Default,
        }
    }

    /// 横、竖网格线的字形；`Default` 用主题的。
    pub fn glyphs(self, theme_h: char, theme_v: char) -> (char, char) {
        match self {
            GridLine::Solid => ('─', '│'),
            GridLine::Heavy => ('━', '┃'),
            GridLine::Default | GridLine::Hidden => (theme_h, theme_v),
        }
    }
}

impl AxisStyle {
    /// 从坐标轴选项读取。
    pub fn of(o: &crate::opts::Opt) -> AxisStyle {
        let color = |k: &str| {
            o.get(k)
                .str()
                .and_then(crate::mark::special::color_or_gradient)
        };
        AxisStyle {
            line: color("lineStroke"),
            title: color("titleFill"),
            grid: color("gridStroke"),
            grid_line: GridLine::of(o),
            label_dir: rotate_dir(o.get("labelTransform").str()),
            title_dir: rotate_dir(o.get("titleTransform").str()),
        }
    }
}
