//! 场景 IR：图元词汇 [`Sink`] 与它的两个实现。
//!
//! - [`TessSink`]（原 `Canvas`）：CPU 路径，把图元直接细分成 egui `Mesh` / `Shape`。它也是离屏 PNG 的参照。
//! - [`SceneSink`]：把图元记录成 [`SceneIr`]（与后端无关的图元列表）。[`SceneIr::replay`] 可以把它重放到
//!   任意 `Sink`；重放到 `TessSink` 的结果与直接画逐字节相同（测试保证）。GPU 后端（P2 起）消费同一份 IR。
//!
//! `shape.rs`、`paint.rs`、`axis.rs`、`legend.rs`、`label.rs`、`gtree.rs`、`liquid.rs`、`tooltip.rs`
//! 都面向 `&mut dyn Sink` 编程：每种 mark × shape 的画法只写一份。设计见 `docs/eguichart-gpu-design.md` §3.2。

use crate::canvas::{Gradient, LineStyle};
use crate::text::{Fonts, TextMetrics};
use egui::epaint::Mesh;
use egui::{Color32, Pos2, Rect, Shape, Vec2};
use termchart::image::ImageStore;

pub use crate::canvas::TessSink;

/// 图元接收者（方法与原 `Canvas` 一致）。`'a` 是字体 / 图片仓库的借用期。
pub trait Sink<'a> {
    /// 字体（排版、测量）。
    fn fonts(&self) -> &'a dyn Fonts;
    /// 文字框度量。
    fn metrics(&self) -> TextMetrics;
    /// 宿主提供的图片。
    fn images(&self) -> Option<&'a ImageStore>;
    /// 整体不透明度（动画、淡入）。
    fn alpha(&self) -> f32;
    /// 设整体不透明度（之后的图元生效）。
    fn set_alpha(&mut self, alpha: f32);
    /// 多行文字行距（G `lineHeight`）；`None` 用字体行高。
    fn line_height(&self) -> Option<f32>;
    /// 设多行文字行距。
    fn set_line_height(&mut self, line_height: Option<f32>);
    /// 当前裁剪区域。
    fn clip(&self) -> Rect;
    /// 换裁剪区域。
    fn set_clip(&mut self, clip: Rect);
    /// 直接加一个形状（保持顺序）。
    fn shape(&mut self, shape: Shape);
    /// 点标记（point mark、图例符号）。返回 `true` 表示已记录（[`SceneSink`] 记录成 [`Prim::Markers`]，
    /// GPU 后端用 SDF 实例画）；默认返回 `false`，调用方按多边形 / 圆 / 线段画（CPU 路径）。
    fn marker(&mut self, _marker: &Marker) -> bool {
        false
    }
    /// 登记一个相对点中心的颜料（列式点超过逐点着色上限时，§2.23），返回 [`Marker::paint`] 用的编号
    /// （从 1 起；0 = 不着色）。只有 [`SceneSink`] 记录（GPU 路径按它给点实例着色），其余 sink 返回 0、
    /// 照旧画代表色。例：`marker_paint(&渐变)` → 1，再登记同一个 `Arc` → 1。
    fn marker_paint(&mut self, _fill: &std::sync::Arc<crate::fill::GpuFill>) -> u32 {
        0
    }
    /// 动画标签：之后记录的图元属于哪个动画槽（[`crate::animate`]；0 = 不动画）。只有 [`SceneSink`]
    /// 开了标签时记录，其余 sink 忽略。
    fn set_tag(&mut self, _tag: u32) {}
    /// 标签 `first..=last` 的图元合成一个画（亚像素柱合成一列；画出来的带 `first`）。只有记录标签的
    /// [`SceneSink`] 记下（交互状态：其中任何一个高亮，合成的那个就高亮）。
    fn alias_tags(&mut self, _first: u32, _last: u32) {}
    /// 记录状态描边（P7 GPU 交互状态：只有填充的图元在 active / selected 下的描边）。只有记录图元号的
    /// [`SceneSink`] 要。
    fn ghost_strokes(&self) -> bool {
        false
    }
    /// 之后画的只留折线、记成状态描边（[`SceneIr::ghosts`]），到 [`Sink::end_ghost`]。
    fn begin_ghost(&mut self) {}
    /// 结束状态描边。
    fn end_ghost(&mut self) {}
    /// 扇形 / 扇环（极坐标 interval：饼、环、玫瑰、径向柱）。`pts` 是 CPU 路径要画的多边形（填充后描边闭合线，
    /// `stroke` 是描边线型，只有实线）。返回 `true` 表示已记录（[`SceneSink`] 记录成 [`Prim::Sector`]，GPU 后端用
    /// 扇形 SDF 实例画）；默认返回 `false`，调用方照旧画多边形（CPU 路径逐字节不变）。
    fn sector(&mut self, _sector: &Sector, _pts: &[Pos2], _stroke: Option<&LineStyle>) -> bool {
        false
    }
    /// trail（变宽线）：`pts[i]` 处的半宽 `half_widths[i]`，每段是两端按各自半宽沿法线展开的梯形，加上段终点
    /// （第一段还有起点）的圆（G2 trail 的圆头）。返回 `true` 表示已记录（[`SceneSink`] 记录成 [`Prim::Trail`]，
    /// GPU 后端用变宽线段实例画）；默认返回 `false`，调用方照旧画多边形与圆（[`crate::shape::draw_trail`]，
    /// CPU 路径逐字节不变）。
    fn trail(&mut self, _pts: &[Pos2], _half_widths: &[f32], _color: Color32) -> bool {
        false
    }
    /// 开始一组带效果的图元（G 的阴影、G2 `opacity` 的透明组；到 [`Sink::end_effect`] 为止，不嵌套）。
    /// 返回 `true` 表示已记录（[`SceneSink`] 记录成 [`Prim::Effect`]，GPU 后端画阴影 / 整体合成）；默认返回
    /// `false`：CPU 路径不画阴影、`opacity` 照旧乘在每种颜料上，调用方照常画组内图元（逐字节不变）。
    fn begin_effect(&mut self, _fx: &Effect) -> bool {
        false
    }
    /// 结束 [`Sink::begin_effect`] 开始的一组。
    fn end_effect(&mut self) {}
    /// 按像素着色的几何（渐变、图案；[`crate::fill`]）：`parts` 是 GPU 画的几何与颜料，`cpu` 画 CPU 路径的图元
    /// （渐变按网格顶点色、图案按代表色）。返回 `true` 表示已记录（[`SceneSink`] 把 `cpu` 画的图元录进
    /// [`Prim::Painted`]，GPU 后端逐像素着色，CPU 重放 `cpu` 的图元）；默认返回 `false`，调用方执行 `cpu`
    /// （CPU 路径逐字节不变）。
    fn painted(
        &mut self,
        _parts: &[crate::fill::PaintPart],
        _cpu: &mut dyn FnMut(&mut dyn Sink<'a>),
    ) -> bool {
        false
    }
    /// 像素场（密度、heatmap；[`crate::field`]）：[`TessSink`] 在 CPU 上算成图像贴上去，[`SceneSink`] 记录成
    /// [`Prim::Field`]，GPU 后端累积进浮点纹理再着色。
    fn field(&mut self, field: std::sync::Arc<crate::field::Field>);
    /// 并入一块已细分的网格（[`Prim::Mesh`]，与前后的几何同一批次）。
    fn append_mesh(&mut self, mesh: &Mesh);
    /// 立即细分的 sink 的像素比（tooltip 浮层据此复用细分好的阴影网格）；记录图元的 sink 是 `None`。
    ///
    /// 例：`Canvas::new(.., 2.0, ..).pixels_per_point()` → `Some(2.0)`；`SceneSink` → `None`。
    fn pixels_per_point(&self) -> Option<f32> {
        None
    }
    /// 画一张图片到四边形（左上、右上、右下、左下）；图片还没就绪时返回 `false`。
    fn image(&mut self, src: &str, quad: [Pos2; 4], opacity: f32) -> bool;
    /// 图片的像素宽高（就绪时）。
    fn image_size(&mut self, src: &str) -> Option<[usize; 2]>;
    /// 填充任意简单多边形。
    fn fill(&mut self, pts: &[Pos2], color: Color32);
    /// 按奇偶规则填充多个环。
    fn fill_rings(&mut self, rings: &[Vec<Pos2>], color: Color32);
    /// 按点着色填充。
    fn fill_with(&mut self, pts: &[Pos2], color: &dyn Fn(Pos2) -> Color32);
    /// 渐变填充。
    fn fill_gradient(&mut self, pts: &[Pos2], gradient: &Gradient);
    /// 折线 / 闭合线。
    fn stroke(&mut self, pts: &[Pos2], closed: bool, style: &LineStyle);
    /// 线段。
    fn line(&mut self, a: Pos2, b: Pos2, style: &LineStyle) {
        self.stroke(&[a, b], false, style);
    }
    /// 圆。
    fn circle(&mut self, c: Pos2, r: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>);
    /// 矩形（四角半径：左上、右上、右下、左下）。
    fn rect(
        &mut self,
        r: Rect,
        radius: [f32; 4],
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
    );
    /// 文字：`anchor` 是文字框上的比例点（0,0 左上），旋转绕锚点。返回文字框（旋转时为包围盒）。
    fn text(
        &mut self,
        text: &str,
        pos: Pos2,
        size: f32,
        color: Color32,
        anchor: Vec2,
        rotate: f32,
        bold: bool,
    ) -> Rect;
}

impl<'a> dyn Sink<'a> + '_ {
    /// 在 `line_height` 行距下执行 `f`（G 文字的 `lineHeight` 样式），之后恢复。
    pub fn with_line_height<R>(&mut self, lh: Option<f64>, f: impl FnOnce(&mut Self) -> R) -> R {
        let prev = self.line_height();
        if let Some(lh) = lh.filter(|v| *v > 0.0) {
            self.set_line_height(Some(lh as f32));
        }
        let out = f(self);
        self.set_line_height(prev);
        out
    }
}

/// 点标记的形状（G2 point 的全部 shape；hollow 版本由 [`Marker`] 的填充 / 描边表达）。
/// GPU 实例里的形状号归 `vizgpu::instance::point_shape`（`gpu::scene` 换算）。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MarkerShape {
    /// 圆（point / circle）。
    Circle,
    /// 正方形（square / rect）。
    Square,
    /// 菱形。
    Diamond,
    /// 三角形（尖朝上）。
    Triangle,
    /// 三角形（尖朝下）。
    TriangleDown,
    /// 六边形。
    Hexagon,
    /// 领结（两个相对的三角形）。
    Bowtie,
    /// 竖线。
    Line,
    /// 叉（×）。
    Cross,
    /// 工字（tick）。
    Tick,
    /// 加号。
    Plus,
    /// 横线（hyphen / dot / dash）。
    Hyphen,
}

impl MarkerShape {
    /// 填充类点形状名（去掉 `hollow` 前缀后，大小写不敏感）→ 形状；其余名字是圆。
    ///
    /// 示例：`"triangleDown"` -> `TriangleDown`；`"rect"` -> `Square`；`"star"` -> `Circle`。
    pub fn from_name(name: &str) -> MarkerShape {
        match name.to_ascii_lowercase().as_str() {
            "square" | "rect" => MarkerShape::Square,
            "diamond" => MarkerShape::Diamond,
            "triangle" => MarkerShape::Triangle,
            "triangledown" => MarkerShape::TriangleDown,
            "hexagon" => MarkerShape::Hexagon,
            "bowtie" => MarkerShape::Bowtie,
            _ => MarkerShape::Circle,
        }
    }

    /// 线类形状（只描边）。
    pub fn is_line(self) -> bool {
        matches!(
            self,
            MarkerShape::Line
                | MarkerShape::Cross
                | MarkerShape::Tick
                | MarkerShape::Plus
                | MarkerShape::Hyphen
        )
    }
}

/// 一个点标记：形状、圆心、半径与已经解析好的填充 / 描边（hollow → 只有描边；线类 → 只有描边）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Marker {
    /// 形状。
    pub shape: MarkerShape,
    /// 圆心。
    pub center: Pos2,
    /// 半径。
    pub radius: f32,
    /// 填充。
    pub fill: Option<Color32>,
    /// 描边（宽度、颜色）。
    pub stroke: Option<(f32, Color32)>,
    /// 相对点中心的填充颜料：[`SceneIr::marker_paints`] 的编号 + 1（0 = 实色 `fill`）。只有 GPU 路径用
    /// （渐变按点的包围盒 `center ± radius` 逐像素着色）；CPU 路径画 `fill`（代表色）。
    pub paint: u32,
}

/// 扇形 / 扇环：圆心、内外半径、起止角（屏幕坐标下 `atan2(y, x)`，y 向下；`a1 > a0`，
/// `a1 - a0 ≥ 2π` 为整环）、圆角（G2 `radius`，d3 `arc().cornerRadius` 的语义）与已解析的填充 / 描边。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sector {
    /// 圆心。
    pub center: Pos2,
    /// 内半径。
    pub r0: f32,
    /// 外半径。
    pub r1: f32,
    /// 起始角（弧度）。
    pub a0: f32,
    /// 终止角（弧度）。
    pub a1: f32,
    /// 圆角半径。
    pub corner: f32,
    /// 填充。
    pub fill: Option<Color32>,
    /// 描边（宽度、颜色；居中于边）。
    pub stroke: Option<(f32, Color32)>,
}

/// 阴影（G / canvas 语义：组内图元的 alpha 遮罩平移 `offset`、按 σ = `blur` / 2 高斯模糊、染成 `color`，
/// 画在图元之下）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shadow {
    /// 阴影颜色（预乘，未乘组内颜料的 alpha）。
    pub color: Color32,
    /// G `shadowBlur`（σ = blur / 2，逻辑像素）。
    pub blur: f32,
    /// G `shadowOffsetX` / `shadowOffsetY`（逻辑像素）。
    pub offset: Vec2,
    /// 遮罩只取填充（G 的 canvas 渲染器：有填充时阴影随填充画一次，没有填充时随描边画）。
    pub fill_only: bool,
}

/// 一组图元的效果（[`Sink::begin_effect`]）。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Effect {
    /// 阴影。
    pub shadow: Option<Shadow>,
    /// 透明组（G2 `opacity`）：组内颜色已经乘过它（CPU 路径按颜料各乘一次）；GPU 后端先把组内图元合成，
    /// 再整体乘它（填充与描边重叠处不叠两次）。1 表示不是透明组。
    pub opacity: f32,
}

/// 一个图元（[`SceneSink`] 记录、[`SceneIr::replay`] 重放）。颜色是记录时的原值，
/// 整体不透明度由前面的 [`Prim::Alpha`] 给出（文字、图片、`fill_with` 记录时已乘上）。
#[derive(Clone, Debug)]
pub enum Prim {
    /// 换裁剪区域。
    Clip(Rect),
    /// 换整体不透明度。
    Alpha(f32),
    /// 已定位的 egui 形状（文字、图片、宿主形状）。
    Shape(Shape),
    /// 开始一组带效果的图元（到 [`Prim::EndEffect`]）。CPU 重放时忽略。
    Effect(Effect),
    /// 结束一组。
    EndEffect,
    /// 一批点标记（连续记录的标记合成一批）。
    Markers(Vec<Marker>),
    /// 扇形（CPU 重放时画 `pts` 多边形：填充、再按 `stroke` 描边闭合线）。
    Sector {
        /// 扇形参数（GPU）。
        sector: Sector,
        /// CPU 路径的多边形。
        pts: Vec<Pos2>,
        /// CPU 路径的描边线型。
        stroke: Option<LineStyle>,
    },
    /// trail（CPU 重放时按 [`crate::shape::draw_trail`] 画梯形与圆）。
    Trail {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 每个顶点处的半宽（与 `pts` 等长）。
        half_widths: Vec<f32>,
        /// 颜色。
        color: Color32,
    },
    /// 按像素着色的几何（[`Sink::painted`]）：GPU 画 `parts`，CPU 重放 `cpu`。
    Painted {
        /// GPU 几何与颜料。
        parts: Vec<crate::fill::PaintPart>,
        /// CPU 路径的图元。
        cpu: Vec<Prim>,
    },
    /// 像素场（密度、heatmap；[`Sink::field`]）。
    Field(std::sync::Arc<crate::field::Field>),
    /// 记录时已细分好的网格（`fill_with`：按点着色的闭包不能记录），并进当前批次。
    Mesh(Mesh),
    /// 多边形填充。
    Fill {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 颜色。
        color: Color32,
    },
    /// 多环填充（奇偶规则）。
    FillRings {
        /// 环。
        rings: Vec<Vec<Pos2>>,
        /// 颜色。
        color: Color32,
    },
    /// 渐变填充。
    FillGradient {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 渐变。
        gradient: Gradient,
    },
    /// 折线。
    Stroke {
        /// 顶点。
        pts: Vec<Pos2>,
        /// 是否闭合。
        closed: bool,
        /// 线型。
        style: LineStyle,
    },
    /// 圆。
    Circle {
        /// 圆心。
        center: Pos2,
        /// 半径。
        radius: f32,
        /// 填充。
        fill: Option<Color32>,
        /// 描边（宽度、颜色）。
        stroke: Option<(f32, Color32)>,
    },
    /// 矩形。
    Rect {
        /// 矩形。
        rect: Rect,
        /// 四角半径。
        radius: [f32; 4],
        /// 填充。
        fill: Option<Color32>,
        /// 描边（宽度、颜色）。
        stroke: Option<(f32, Color32)>,
    },
}

/// 记录下来的一张图的图元（局部坐标，原点为图表左上角）。
#[derive(Clone, Debug)]
pub struct SceneIr {
    /// 图元，按绘制顺序。
    pub prims: Vec<Prim>,
    /// 记录开始时的裁剪区域。
    pub base_clip: Rect,
    /// 每个图元的动画标签（与 `prims` 等长；没开标签时为空）。
    pub tags: Vec<u32>,
    /// 交互状态（P7，[`SceneSink::with_ids`]）：按记录顺序每个点标记一个标签（标记跨图元合批时逐个区分）。
    pub marker_tags: Vec<u32>,
    /// 合成一个图元画的标签区间（亚像素柱合成一列：`(第一个, 最后一个)`，画出来的图元带第一个的标签）。
    pub aliases: Vec<(u32, u32)>,
    /// 状态描边（P7）：只有填充的图元在 active / selected 样式下的描边（`(插在第几个图元之前, 标签, 折线)`）。
    /// 不在 `prims` 里（CPU 重放、动画都不画）；GPU 编译成平时不可见、状态加描边时才显示的线段。
    pub ghosts: Vec<(u32, u32, Prim)>,
    /// 文字形状的水平锚点比例（`(图元号, anchor.x)`，按图元号递增；只在开了标签时记录）。
    /// 数值标签的过渡文字换了宽度后按它保持锚点（[`crate::animate::Tween`]）。
    pub text_anchors: Vec<(u32, f32)>,
    /// 点标记的相对颜料（[`Marker::paint`] 指向这里；[`Sink::marker_paint`] 登记，按 `Arc` 去重）。
    pub marker_paints: Vec<std::sync::Arc<crate::fill::GpuFill>>,
}

impl SceneIr {
    /// 把图元按顺序重放到 `sink`（`sink` 的裁剪区域与不透明度会被改写，结束时恢复成记录开始时的值）。
    pub fn replay(&self, sink: &mut dyn Sink<'_>) {
        sink.set_clip(self.base_clip);
        sink.set_alpha(1.0);
        for prim in &self.prims {
            replay_prim(prim, sink);
        }
        sink.set_alpha(1.0);
        sink.set_clip(self.base_clip);
    }

    /// 图元个数（不含裁剪 / 不透明度切换；一批标记按个数计）。
    pub fn len(&self) -> usize {
        self.prims
            .iter()
            .map(|p| match p {
                Prim::Clip(_) | Prim::Alpha(_) | Prim::Effect(_) | Prim::EndEffect => 0,
                Prim::Markers(list) => list.len(),
                _ => 1,
            })
            .sum()
    }

    /// 没有图元。
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// 重放一个图元到 `sink`。
pub fn replay_prim(prim: &Prim, sink: &mut dyn Sink<'_>) {
    match prim {
        Prim::Clip(r) => sink.set_clip(*r),
        Prim::Alpha(a) => sink.set_alpha(*a),
        Prim::Shape(s) => sink.shape(s.clone()),
        Prim::Effect(fx) => {
            sink.begin_effect(fx);
        }
        Prim::EndEffect => sink.end_effect(),
        Prim::Markers(list) => {
            for m in list {
                crate::shape::draw_marker(sink, m);
            }
        }
        Prim::Sector {
            sector,
            pts,
            stroke,
        } => {
            if let Some(c) = sector.fill {
                sink.fill(pts, c);
            }
            if let Some(ls) = stroke {
                sink.stroke(pts, true, ls);
            }
        }
        Prim::Trail {
            pts,
            half_widths,
            color,
        } => crate::shape::draw_trail(sink, pts, half_widths, *color),
        Prim::Painted { cpu, .. } => {
            for p in cpu {
                replay_prim(p, sink);
            }
        }
        Prim::Mesh(m) => sink.append_mesh(m),
        Prim::Field(f) => sink.field(f.clone()),
        Prim::Fill { pts, color } => sink.fill(pts, *color),
        Prim::FillRings { rings, color } => sink.fill_rings(rings, *color),
        Prim::FillGradient { pts, gradient } => sink.fill_gradient(pts, gradient),
        Prim::Stroke { pts, closed, style } => sink.stroke(pts, *closed, style),
        Prim::Circle {
            center,
            radius,
            fill,
            stroke,
        } => sink.circle(*center, *radius, *fill, *stroke),
        Prim::Rect {
            rect,
            radius,
            fill,
            stroke,
        } => sink.rect(*rect, *radius, *fill, *stroke),
    }
}

/// 记录图元的 `Sink`（场景构建）。
pub struct SceneSink<'a> {
    fonts: &'a dyn Fonts,
    metrics: TextMetrics,
    images: Option<&'a ImageStore>,
    alpha: f32,
    line_height: Option<f32>,
    clip: Rect,
    feather: f32,
    ir: SceneIr,
    /// 有图片还在后台解码。
    pub pending_images: bool,
    /// 还缺的图片地址。
    pub missing_images: Vec<String>,
    /// 当前动画标签（`None` = 不记录标签）。
    tag: Option<u32>,
    /// 记录交互状态（图元号、状态描边）。
    ids: bool,
    /// 只为交互状态记录标签：点标记跨标签合批。
    batch: bool,
    /// 正在记录状态描边（[`Sink::begin_ghost`]）：只留折线。
    ghost: bool,
}

impl<'a> SceneSink<'a> {
    /// 新记录器（参数与 [`TessSink::new`] 相同）。
    pub fn new(
        fonts: &'a dyn Fonts,
        metrics: TextMetrics,
        pixels_per_point: f32,
        clip: Rect,
        images: Option<&'a ImageStore>,
    ) -> Self {
        SceneSink {
            fonts,
            metrics,
            images,
            alpha: 1.0,
            line_height: None,
            clip,
            feather: 1.0 / pixels_per_point,
            ir: SceneIr {
                prims: Vec::new(),
                base_clip: clip,
                tags: Vec::new(),
                marker_tags: Vec::new(),
                aliases: Vec::new(),
                ghosts: Vec::new(),
                text_anchors: Vec::new(),
                marker_paints: Vec::new(),
            },
            pending_images: false,
            missing_images: Vec::new(),
            tag: None,
            ids: false,
            batch: false,
            ghost: false,
        }
    }

    /// 记录交互状态用的标签（P7：GPU 状态 buffer 按标签找图元）。与 [`SceneSink::with_tags`] 不同，点标记照样
    /// 跨图元合批（每个标记的标签记在 [`SceneIr::marker_tags`]）；两者都开时按动画的规则（不跨标签合批）。
    pub fn with_ids(mut self) -> Self {
        self.ids = true;
        if self.tag.is_none() {
            self.tag = Some(0);
            self.batch = true;
        }
        self
    }

    /// 打开动画标签（[`SceneIr::tags`]）。
    pub fn with_tags(mut self) -> Self {
        self.tag = Some(0);
        self
    }

    /// 结束，返回记录的图元。
    pub fn finish(self) -> SceneIr {
        self.ir
    }

    fn push(&mut self, prim: Prim) {
        if self.ghost {
            if matches!(prim, Prim::Stroke { .. }) {
                let at = self.ir.prims.len() as u32;
                self.ir.ghosts.push((at, self.tag.unwrap_or(0), prim));
            }
            return;
        }
        self.ir.prims.push(prim);
        if let Some(t) = self.tag {
            self.ir.tags.push(t);
        }
    }
}

impl<'a> Sink<'a> for SceneSink<'a> {
    fn field(&mut self, field: std::sync::Arc<crate::field::Field>) {
        self.push(Prim::Field(field));
    }
    fn fonts(&self) -> &'a dyn Fonts {
        self.fonts
    }
    fn metrics(&self) -> TextMetrics {
        self.metrics
    }
    fn images(&self) -> Option<&'a ImageStore> {
        self.images
    }
    fn alpha(&self) -> f32 {
        self.alpha
    }
    fn set_alpha(&mut self, alpha: f32) {
        if alpha != self.alpha {
            self.alpha = alpha;
            self.push(Prim::Alpha(alpha));
        }
    }
    fn line_height(&self) -> Option<f32> {
        self.line_height
    }
    fn set_line_height(&mut self, line_height: Option<f32>) {
        self.line_height = line_height;
    }
    fn clip(&self) -> Rect {
        self.clip
    }
    fn set_clip(&mut self, clip: Rect) {
        if clip != self.clip {
            self.clip = clip;
            self.push(Prim::Clip(clip));
        }
    }
    fn shape(&mut self, shape: Shape) {
        self.push(Prim::Shape(shape));
    }
    fn set_tag(&mut self, tag: u32) {
        if self.tag.is_some() {
            self.tag = Some(tag);
        }
    }
    fn alias_tags(&mut self, first: u32, last: u32) {
        if self.tag.is_some() && last != first {
            self.ir.aliases.push((first, last));
        }
    }
    fn ghost_strokes(&self) -> bool {
        self.ids
    }
    fn begin_ghost(&mut self) {
        self.ghost = true;
    }
    fn end_ghost(&mut self) {
        self.ghost = false;
    }
    fn marker(&mut self, marker: &Marker) -> bool {
        if self.ghost {
            return true;
        }
        let same_tag = self.batch || self.tag.is_none_or(|t| self.ir.tags.last() == Some(&t));
        if let Some(t) = self.tag {
            self.ir.marker_tags.push(t);
        }
        if let Some(Prim::Markers(list)) = self.ir.prims.last_mut()
            && same_tag
        {
            list.push(*marker);
        } else {
            self.push(Prim::Markers(vec![*marker]));
        }
        true
    }
    fn marker_paint(&mut self, fill: &std::sync::Arc<crate::fill::GpuFill>) -> u32 {
        let list = &mut self.ir.marker_paints;
        let i = match list.iter().position(|f| std::sync::Arc::ptr_eq(f, fill)) {
            Some(i) => i,
            None => {
                list.push(fill.clone());
                list.len() - 1
            }
        };
        i as u32 + 1
    }
    fn sector(&mut self, sector: &Sector, pts: &[Pos2], stroke: Option<&LineStyle>) -> bool {
        self.push(Prim::Sector {
            sector: *sector,
            pts: pts.to_vec(),
            stroke: stroke.cloned(),
        });
        true
    }
    fn begin_effect(&mut self, fx: &Effect) -> bool {
        self.push(Prim::Effect(*fx));
        true
    }
    fn end_effect(&mut self) {
        // 空组不记录。
        if matches!(self.ir.prims.last(), Some(Prim::Effect(_))) {
            self.ir.prims.pop();
        } else {
            self.push(Prim::EndEffect);
        }
    }
    fn trail(&mut self, pts: &[Pos2], half_widths: &[f32], color: Color32) -> bool {
        self.push(Prim::Trail {
            pts: pts.to_vec(),
            half_widths: half_widths.to_vec(),
            color,
        });
        true
    }
    fn painted(
        &mut self,
        parts: &[crate::fill::PaintPart],
        cpu: &mut dyn FnMut(&mut dyn Sink<'a>),
    ) -> bool {
        let (clip, alpha) = (self.clip, self.alpha);
        // `cpu` 画进一份空列表（与前后的标记批次分开），录成 `Painted` 的 CPU 图元。
        let outer = std::mem::take(&mut self.ir.prims);
        let (tags, anchors) = (self.ir.tags.len(), self.ir.text_anchors.len());
        cpu(self);
        let inner = std::mem::replace(&mut self.ir.prims, outer);
        // 内层图元的标签不进外层的标签表（标签与 `prims` 一一对应；以前这里多出的标签让之后的
        // 图元全部错位一格，GPU 状态 / 动画配对认错图元）。
        self.ir.tags.truncate(tags);
        self.ir.text_anchors.truncate(anchors);
        self.push(Prim::Painted {
            parts: parts.to_vec(),
            cpu: inner,
        });
        // `cpu` 改了状态时（通常不会）补上，让 GPU 编译（不重放 `cpu`）看到同样的状态。
        if self.alpha != alpha {
            self.push(Prim::Alpha(self.alpha));
        }
        if self.clip != clip {
            self.push(Prim::Clip(self.clip));
        }
        // 图片图案：还没提供的图片报给宿主。
        for part in parts {
            if let Some(f) = &part.fill
                && let crate::fill::FillKind::Texture(t) = &f.kind
            {
                for src in t.image_sources() {
                    if termchart::image::needs_host(src)
                        && !self.images.is_some_and(|s| s.has(src))
                        && !self.missing_images.iter().any(|m| m == src)
                    {
                        self.missing_images.push(src.to_string());
                    }
                }
            }
        }
        true
    }
    fn append_mesh(&mut self, mesh: &Mesh) {
        if !mesh.is_empty() {
            self.push(Prim::Mesh(mesh.clone()));
        }
    }
    fn image(&mut self, src: &str, quad: [Pos2; 4], opacity: f32) -> bool {
        match crate::canvas::image_mesh(
            self.fonts,
            self.images,
            self.alpha,
            src,
            quad,
            opacity,
            &mut self.pending_images,
            &mut self.missing_images,
        ) {
            Some(mesh) => {
                self.shape(mesh);
                true
            }
            None => false,
        }
    }
    fn image_size(&mut self, src: &str) -> Option<[usize; 2]> {
        crate::canvas::image_size(self.fonts, self.images, src)
    }
    fn fill(&mut self, pts: &[Pos2], color: Color32) {
        self.push(Prim::Fill {
            pts: pts.to_vec(),
            color,
        });
    }
    fn fill_rings(&mut self, rings: &[Vec<Pos2>], color: Color32) {
        self.push(Prim::FillRings {
            rings: rings.to_vec(),
            color,
        });
    }
    fn fill_with(&mut self, pts: &[Pos2], color: &dyn Fn(Pos2) -> Color32) {
        let mut mesh = Mesh::default();
        crate::canvas::fill_with_into(&mut mesh, pts, color, self.alpha, self.feather);
        if !mesh.is_empty() {
            self.push(Prim::Mesh(mesh));
        }
    }
    fn fill_gradient(&mut self, pts: &[Pos2], gradient: &Gradient) {
        self.push(Prim::FillGradient {
            pts: pts.to_vec(),
            gradient: gradient.clone(),
        });
    }
    fn stroke(&mut self, pts: &[Pos2], closed: bool, style: &LineStyle) {
        self.push(Prim::Stroke {
            pts: pts.to_vec(),
            closed,
            style: style.clone(),
        });
    }
    fn circle(&mut self, c: Pos2, r: f32, fill: Option<Color32>, stroke: Option<(f32, Color32)>) {
        self.push(Prim::Circle {
            center: c,
            radius: r,
            fill,
            stroke,
        });
    }
    fn rect(
        &mut self,
        r: Rect,
        radius: [f32; 4],
        fill: Option<Color32>,
        stroke: Option<(f32, Color32)>,
    ) {
        self.push(Prim::Rect {
            rect: r,
            radius,
            fill,
            stroke,
        });
    }
    fn text(
        &mut self,
        text: &str,
        pos: Pos2,
        size: f32,
        color: Color32,
        anchor: Vec2,
        rotate: f32,
        bold: bool,
    ) -> Rect {
        let (shapes, rect) = crate::canvas::layout_text(
            self.fonts,
            self.metrics,
            self.line_height,
            self.alpha,
            text,
            pos,
            size,
            color,
            anchor,
            rotate,
            bold,
        );
        for s in shapes {
            if self.tag.is_some() && !self.ghost {
                let at = self.ir.prims.len() as u32;
                self.ir.text_anchors.push((at, anchor.x));
            }
            self.push(Prim::Shape(Shape::Text(s)));
        }
        rect
    }
}
