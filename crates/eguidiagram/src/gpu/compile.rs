//! 几何 → GPU 实例（纯 CPU，可在后台线程跑；设计见 `docs/g6-design.md` §9.1）。
//!
//! 每个图元先用 CPU 路径的同一份代码（[`crate::paint::shapes_into`]，变换 = 档位 `scale`、原点 0）生成 egui
//! 形状，再按形状分类成 vizgpu 实例：矩形 → [`RectInstance`]，圆 → [`PointInstance`]，折线 / 线段 / 闭合描边 →
//! [`SegmentInstance`]，凸多边形与网格填充 → 网格（egui 细分），文字 → [`GlyphVertex`]（覆盖率块复制进颜料图集）。
//! 普通的圆 / 矩形 / 圆角矩形节点直接出 SDF 实例（不细分轮廓多边形），颜色仍取自 CPU 路径生成的形状。
//!
//! 绘制顺序：图元序列按"层"切开（[`layer_key`]：Role 种类 + 是不是折线相同的连续一段），层内按种类画
//! （[`kind_order`]）。每个实例带元素号（[`Elements`]），交互状态按元素查。

use crate::paint::{Transform, shapes_into};
use crate::style::Style;
use egui::emath::GuiRounding;
use egui::epaint::{
    ColorMode, CornerRadiusF32, Mesh, PathShape, PathStroke, RectShape, TessellationOptions,
    Tessellator, TextShape,
};
use egui::{Color32, ColorImage, Pos2, Rect, Shape, StrokeKind, TextureId};
use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;
use vizgpu::instance::{
    GlyphVertex, PointInstance, RectInstance, SegmentInstance, pack, point_shape,
};
use vizgpu::paint::PaintTable;
use vizgpu::state::ElemInfo;
use vizshape::geom::{Geometry, Prim, Role, ShapeKind, Symbol};

/// 节点元素的状态槽（[`ElemInfo::meta`] 低 8 位）。
pub const SLOT_NODE: u32 = 0;
/// 边（含边标签）的状态槽。
pub const SLOT_EDGE: u32 = 1;
/// combo / 子图的状态槽。
pub const SLOT_COMBO: u32 = 2;
/// 其他元素（时序图参与者、消息……）的状态槽。
pub const SLOT_OTHER: u32 = 3;
/// 拖动槽：被拖的元素临时换进来，槽的 `window` 平移整个元素（vizgpu `ZOOM_MOVE_ALL`）。
pub const SLOT_DRAG: u32 = 4;
/// 槽数。
pub const SLOTS: usize = 5;

/// 实例种类：一条绘制命令画一种。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Kind {
    /// 网格（egui 顶点 + 索引）：多边形填充、箭头、复杂形状。
    Mesh,
    /// 圆角矩形 SDF。
    Rects,
    /// 点（圆）SDF。
    Points,
    /// 线段（斜接、端头）。
    Segments,
    /// 文字底色的矩形（同矩形 pipeline，另一段实例）：总在字形之前、层里其他图形之后画。
    /// 为什么单独一种：圆节点（点实例）里的标签底色若按"矩形 → 点"的顺序会被节点盖住。
    LabelRects,
    /// 字形四边形（三角形列表）。
    Glyphs,
}

/// 一条绘制命令：一种实例的一段（网格是索引范围，字形是顶点范围，其余是实例范围）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draw {
    /// 种类。
    pub kind: Kind,
    /// 范围。
    pub range: Range<u32>,
}

/// 元素表：Role → 稳定的元素号（节点 i → i，边 j → N + j，combo c → N + E + c，其余按出现顺序），
/// 每个元素一条 [`ElemInfo`]（中心、状态槽）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Elements {
    /// 节点数（最大节点下标 + 1）。
    pub nodes: u32,
    /// 边数。
    pub edges: u32,
    /// combo / 子图数。
    pub clusters: u32,
    /// 其余元素的 Role（元素号 `N + E + C + k`）。
    pub others: Vec<Role>,
    /// 其余元素 Role → 元素号。
    other_ids: HashMap<Role, u32>,
    /// 每个元素的静态记录。
    pub info: Vec<ElemInfo>,
}

/// 归一化 Role：边标签算作它的边、底部参与者算作顶部那个；装饰与标题不是元素。
///
/// 示例：`EdgeLabel(3)` -> `Some(Edge(3))`；`Participant { index: 1, top: false }` -> `Some(Participant { index: 1, top: true })`；
/// `Decoration` -> `None`。
pub fn element_role(role: Role) -> Option<Role> {
    match role {
        Role::EdgeLabel(i) => Some(Role::Edge(i)),
        Role::Participant { index, .. } => Some(Role::Participant { index, top: true }),
        Role::Decoration | Role::Title => None,
        r => Some(r),
    }
}

impl Elements {
    /// 从几何建元素表（中心取元素第一个图元的外框中心）。
    ///
    /// 示例：两个节点、一条边 -> `nodes 2, edges 1`，`len() == 3`，`id(Edge(0)) == Some(2)`。
    pub fn of(geom: &Geometry) -> Elements {
        let mut e = Elements::default();
        for p in &geom.prims {
            match element_role(p.role()) {
                Some(Role::Node(i)) => e.nodes = e.nodes.max(i as u32 + 1),
                Some(Role::Edge(i)) => e.edges = e.edges.max(i as u32 + 1),
                Some(Role::Cluster(i)) => e.clusters = e.clusters.max(i as u32 + 1),
                _ => {}
            }
        }
        let base = e.nodes + e.edges + e.clusters;
        for p in &geom.prims {
            if let Some(r) = element_role(p.role())
                && !matches!(r, Role::Node(_) | Role::Edge(_) | Role::Cluster(_))
                && !e.other_ids.contains_key(&r)
            {
                e.other_ids.insert(r, base + e.others.len() as u32);
                e.others.push(r);
            }
        }
        let n = base as usize + e.others.len();
        e.info = vec![ElemInfo::default(); n];
        let mut seen = vec![false; n];
        for p in &geom.prims {
            let Some(id) = e.id(p.role()) else { continue };
            let id = id as usize;
            if seen[id] {
                continue;
            }
            seen[id] = true;
            let c = prim_center(p);
            e.info[id] = ElemInfo {
                cx: c.0 as f32,
                cy: c.1 as f32,
                meta: e.slot(id as u32),
            };
        }
        e
    }

    /// 元素数。示例：两个节点一条边 -> `3`。
    pub fn len(&self) -> usize {
        self.info.len()
    }

    /// 没有元素。示例：空几何 -> `true`。
    pub fn is_empty(&self) -> bool {
        self.info.is_empty()
    }

    /// Role 的元素号；装饰、标题、越界返回 `None`。
    ///
    /// 示例：`nodes 2, edges 1`：`id(Node(1)) == Some(1)`、`id(EdgeLabel(0)) == Some(2)`、`id(Decoration) == None`。
    pub fn id(&self, role: Role) -> Option<u32> {
        let r = element_role(role)?;
        let id = match r {
            Role::Node(i) => (i < self.nodes as usize).then_some(i as u32)?,
            Role::Edge(i) => (i < self.edges as usize).then_some(self.nodes + i as u32)?,
            Role::Cluster(i) => {
                (i < self.clusters as usize).then_some(self.nodes + self.edges + i as u32)?
            }
            other => *self.other_ids.get(&other)?,
        };
        Some(id)
    }

    /// 元素号的 Role（归一化后的）。示例：`nodes 2, edges 1`：`role(2) == Some(Edge(0))`。
    pub fn role(&self, id: u32) -> Option<Role> {
        let (n, e, c) = (self.nodes, self.edges, self.clusters);
        Some(if id < n {
            Role::Node(id as usize)
        } else if id < n + e {
            Role::Edge((id - n) as usize)
        } else if id < n + e + c {
            Role::Cluster((id - n - e) as usize)
        } else {
            *self.others.get((id - n - e - c) as usize)?
        })
    }

    /// 元素号的状态槽（节点 / 边 / combo / 其他）。示例：`nodes 2`：`slot(0) == SLOT_NODE`。
    pub fn slot(&self, id: u32) -> u32 {
        let (n, e, c) = (self.nodes, self.edges, self.clusters);
        if id < n {
            SLOT_NODE
        } else if id < n + e {
            SLOT_EDGE
        } else if id < n + e + c {
            SLOT_COMBO
        } else {
            SLOT_OTHER
        }
    }
}

/// 图元外框的中心（内容坐标）。示例：形状 `(0, 0, 10, 20)` -> `(5, 10)`；折线 `(0,0)→(10,0)` -> `(5, 0)`。
fn prim_center(p: &Prim) -> (f64, f64) {
    match p {
        Prim::Shape { rect, .. } | Prim::Text { rect, .. } => {
            (rect.x + rect.w / 2.0, rect.y + rect.h / 2.0)
        }
        Prim::Path { points, .. } | Prim::Polygon { points, .. } => {
            let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
            for q in points {
                (x0, y0, x1, y1) = (x0.min(q.x), y0.min(q.y), x1.max(q.x), y1.max(q.y));
            }
            if x0 > x1 {
                return (0.0, 0.0);
            }
            ((x0 + x1) / 2.0, (y0 + y1) / 2.0)
        }
    }
}

/// 编译结果（CPU 侧数组，[`crate::gpu::GpuScene::upload`] 上传）。坐标是"档位空间"：内容坐标 × `scale`。
#[derive(Default)]
pub struct SceneData {
    /// 圆角矩形实例。
    pub rects: Vec<RectInstance>,
    /// 每个矩形实例的 inst 字（元素号 + 1，0 = 不属于元素）。
    pub rect_ids: Vec<u32>,
    /// 文字底色矩形实例（[`Kind::LabelRects`]）。
    pub label_rects: Vec<RectInstance>,
    /// 每个文字底色矩形的 inst 字。
    pub label_rect_ids: Vec<u32>,
    /// 点实例。
    pub points: Vec<PointInstance>,
    /// 每个点实例的 inst 字。
    pub point_ids: Vec<u32>,
    /// 线段实例。
    pub segments: Vec<SegmentInstance>,
    /// 每个线段实例的 inst 字。
    pub segment_ids: Vec<u32>,
    /// 网格（egui 顶点格式，uv 是 WHITE_UV）。
    pub mesh: Mesh,
    /// 每个网格顶点的 inst 字。
    pub mesh_ids: Vec<u32>,
    /// 字形顶点（三角形列表）。
    pub glyphs: Vec<GlyphVertex>,
    /// 每个字形顶点的 inst 字。
    pub glyph_ids: Vec<u32>,
    /// 颜料表（只用字形覆盖率图集）。
    pub paints: PaintTable,
    /// 绘制命令（按顺序）。
    pub draws: Vec<Draw>,
    /// 元素表。
    pub elements: Elements,
    /// 档位（编译时的缩放）。
    pub scale: f32,
    /// 编译时的像素密度（字形按它光栅化）。
    pub ppp: f32,
    /// 图的尺寸（档位空间）。
    pub size: [f32; 2],
}

impl SceneData {
    /// 实例统计 `[矩形, 点, 线段, 网格顶点, 字形顶点]`。示例：一个圆节点 → `[0, 1, 0, 0, 0]`。
    pub fn counts(&self) -> [usize; 5] {
        [
            self.rects.len() + self.label_rects.len(),
            self.points.len(),
            self.segments.len(),
            self.mesh.vertices.len(),
            self.glyphs.len(),
        ]
    }
}

/// 层的键：Role 种类 × 2 + 是不是折线（折线层先画线段、再画网格里的箭头）。
///
/// 示例：节点形状与节点文字 -> 同一个键；边的折线 -> 另一个键。
pub fn layer_key(prim: &Prim) -> u8 {
    let role = match prim.role() {
        Role::Node(_) => 0,
        Role::Edge(_) => 1,
        Role::EdgeLabel(_) => 2,
        Role::Cluster(_) => 3,
        Role::Participant { .. } => 4,
        Role::Lifeline(_) => 5,
        Role::Message(_) => 6,
        Role::Note(_) => 7,
        Role::Activation(_) => 8,
        Role::Fragment(_) => 9,
        Role::Group(_) => 10,
        Role::Title => 11,
        Role::Decoration => 12,
    };
    role * 2 + u8::from(matches!(prim, Prim::Path { .. }))
}

/// 层内的种类顺序：折线层 线段 → 网格（箭头盖住线头）→ 点 → 矩形 → 字形；其余 网格（填充）→ 矩形 → 点 →
/// 线段（描边）→ 字形（文字在最上）。
///
/// 示例：`kind_order(3)`（边的折线层）-> `[Segments, Mesh, Points, Rects, LabelRects, Glyphs]`。
pub fn kind_order(key: u8) -> [Kind; 6] {
    if key % 2 == 1 {
        [
            Kind::Segments,
            Kind::Mesh,
            Kind::Points,
            Kind::Rects,
            Kind::LabelRects,
            Kind::Glyphs,
        ]
    } else {
        [
            Kind::Mesh,
            Kind::Rects,
            Kind::Points,
            Kind::Segments,
            Kind::LabelRects,
            Kind::Glyphs,
        ]
    }
}

/// 编译一张图：`ctx` 提供字体（与屏幕同一像素密度），`scale` 是档位（CPU 路径在这个缩放下的形状）。
/// 可在后台线程调用（只读 `ctx` 的字体，排版时可能往字体图集加字形）。
///
/// 示例：两个圆节点、一条带箭头的边、两个标签，`scale 1` -> 2 个点实例、若干线段、一个箭头网格、两段字形。
pub fn compile(ctx: &egui::Context, geom: &Geometry, style: &Style, scale: f32) -> SceneData {
    let ppp = ctx.pixels_per_point();
    let painter = egui::Painter::new(ctx.clone(), egui::LayerId::background(), Rect::EVERYTHING);
    let mut shapes = Vec::new();
    let mut starts = Vec::with_capacity(geom.prims.len() + 1);
    shapes_into(
        &painter,
        geom,
        Transform {
            origin: Pos2::ZERO,
            scale,
        },
        style,
        &mut shapes,
        &mut |_, at| starts.push(at),
    );
    // 排版之后再取字体图集：排版会往图集里加新字形。
    let atlas = Arc::new(ctx.fonts(|f| f.image()));
    let elements = Elements::of(geom);
    let mut c = Compiler::new(ppp, atlas);
    c.data.scale = scale;
    c.data.ppp = ppp;
    c.data.size = [geom.width as f32 * scale, geom.height as f32 * scale];
    let mut layer: Option<(u8, [u32; 6])> = None;
    for (i, prim) in geom.prims.iter().enumerate() {
        let (Some(&a), Some(&b)) = (starts.get(i), starts.get(i + 1)) else {
            break;
        };
        let key = layer_key(prim);
        if layer.is_none_or(|(k, _)| k != key) {
            if let Some((k, at)) = layer {
                c.close_layer(k, at);
            }
            layer = Some((key, c.lens()));
        }
        let id = elements.id(prim.role()).map_or(0, |e| e + 1);
        let list = &shapes[a..b];
        c.in_text = matches!(prim, Prim::Text { .. });
        if c.sdf_node(prim, list, scale, id) {
            continue;
        }
        if key.is_multiple_of(2) && needs_strict(list) {
            // 图元自己有"描边之后又填充"（叠放的文档、叠放的矩形）：层内按种类画会让后面的描边透过前面的
            // 填充。这个图元按形状顺序逐个出绘制命令，之后重新开层。
            if let Some((k, at)) = layer {
                c.close_layer(k, at);
            }
            for s in list {
                let at = c.lens();
                c.shape(s, id);
                c.close_layer(0, at);
            }
            layer = Some((key, c.lens()));
            continue;
        }
        for s in list {
            c.shape(s, id);
        }
    }
    if let Some((k, at)) = layer {
        c.close_layer(k, at);
    }
    c.data.elements = elements;
    c.data
}

/// 编译状态：细分器、字体图集与输出。
struct Compiler {
    /// 输出。
    data: SceneData,
    /// egui 细分器（填充、文字）。
    tess: Tessellator,
    /// 字体图集（文字覆盖率的来源）。
    atlas: Arc<ColorImage>,
    /// 像素密度。
    ppp: f32,
    /// 正在编译文字图元（矩形是文字底色，进 [`Kind::LabelRects`]）。
    in_text: bool,
}

impl Compiler {
    /// 新编译器。示例：`Compiler::new(2.0, atlas)` -> 空输出。
    fn new(ppp: f32, atlas: Arc<ColorImage>) -> Compiler {
        Compiler {
            data: SceneData::default(),
            tess: Tessellator::new(
                ppp,
                TessellationOptions::default(),
                atlas.resolution(),
                Vec::new(),
            ),
            atlas,
            ppp,
            in_text: false,
        }
    }

    /// 各种类当前的长度（层的起点）：`[网格索引, 矩形, 点, 线段, 文字底色, 字形顶点]`。示例：空 -> `[0; 6]`。
    fn lens(&self) -> [u32; 6] {
        [
            self.data.mesh.indices.len() as u32,
            self.data.rects.len() as u32,
            self.data.points.len() as u32,
            self.data.segments.len() as u32,
            self.data.label_rects.len() as u32,
            self.data.glyphs.len() as u32,
        ]
    }

    /// 结束一层：按 [`kind_order`] 给每种非空的范围出一条绘制命令（与上一条同种且相接时合并）。
    ///
    /// 示例：层里只有两个点实例 -> 一条 `Draw { Points, 0..2 }`。
    fn close_layer(&mut self, key: u8, at: [u32; 6]) {
        let now = self.lens();
        for kind in kind_order(key) {
            let k = match kind {
                Kind::Mesh => 0,
                Kind::Rects => 1,
                Kind::Points => 2,
                Kind::Segments => 3,
                Kind::LabelRects => 4,
                Kind::Glyphs => 5,
            };
            if now[k] <= at[k] {
                continue;
            }
            if let Some(last) = self.data.draws.last_mut()
                && last.kind == kind
                && last.range.end == at[k]
            {
                last.range.end = now[k];
                continue;
            }
            self.data.draws.push(Draw {
                kind,
                range: at[k]..now[k],
            });
        }
    }

    /// 普通的圆 / 矩形 / 圆角矩形 / 胶囊节点直接出 SDF 实例（CPU 路径是"填充多边形 + 闭合描边"两个形状，
    /// 颜色从它们取）；不是这种形状、虚线描边或形状不对时返回 `false`（走通用分类）。
    ///
    /// 为什么：节点轮廓多边形（圆是 48 边形）细分成网格 + 48 条线段，5000 个节点就是 24 万条线段；SDF 一个实例，
    /// 放大后边缘仍然清晰。
    ///
    /// 示例：`Node(Circle)`、外框 `(0, 0, 40, 40)`、描边 1 -> 一个半径 19.5、描边 1 的点实例。
    fn sdf_node(&mut self, prim: &Prim, shapes: &[Shape], scale: f32, id: u32) -> bool {
        let Prim::Shape {
            rect,
            kind: ShapeKind::Node(sym),
            paint,
            ..
        } = prim
        else {
            return false;
        };
        if paint.dashed {
            return false;
        }
        let stroke_of = |s: &PathShape| match s.stroke.color {
            ColorMode::Solid(c) if s.closed && s.fill == Color32::TRANSPARENT => {
                Some((s.stroke.width, c))
            }
            _ => None,
        };
        let (fill, (sw, sc)) = match shapes {
            [Shape::Path(f), Shape::Path(s)] if f.closed && f.stroke.width == 0.0 => {
                match stroke_of(s) {
                    Some(st) => (f.fill, st),
                    None => return false,
                }
            }
            [Shape::Path(s)] => match stroke_of(s) {
                Some(st) => (Color32::TRANSPARENT, st),
                None => return false,
            },
            _ => return false,
        };
        let r = Rect::from_min_size(
            Pos2::new(rect.x as f32 * scale, rect.y as f32 * scale),
            egui::vec2(rect.w as f32 * scale, rect.h as f32 * scale),
        );
        let (sw, sc) = if sw > 0.0 {
            (sw, sc)
        } else {
            (0.0, Color32::TRANSPARENT)
        };
        match sym {
            Symbol::Circle | Symbol::SmallCircle | Symbol::FilledCircle => {
                // 圆实例的描边在半径外侧（egui 圆），CPU 路径的描边居中于轮廓：半径收进半个描边。
                let d = r.width().min(r.height());
                self.data.points.push(PointInstance {
                    center: [r.center().x, r.center().y],
                    radius: (d / 2.0 - sw / 2.0).max(0.0),
                    stroke_width: sw,
                    fill: pack(fill),
                    stroke: pack(sc),
                    shape: point_shape::CIRCLE,
                });
                self.data.point_ids.push(id);
            }
            Symbol::Rect | Symbol::Round | Symbol::Stadium => {
                // 与 `outline::node_outline` 的圆角相同（屏幕单位）；矩形实例的描边在外框内侧：外扩半个描边。
                let cr = match sym {
                    Symbol::Round => (r.height() * 0.2).min(8.0),
                    Symbol::Stadium => r.height() / 2.0,
                    _ => 0.0,
                };
                let outer = r.expand(sw / 2.0);
                let rad = if cr > 0.0 { cr + sw / 2.0 } else { 0.0 };
                self.data.rects.push(RectInstance {
                    min: [outer.min.x, outer.min.y],
                    max: [outer.max.x, outer.max.y],
                    radius: [rad; 4],
                    stroke_width: sw,
                    fill: pack(fill),
                    stroke: pack(sc),
                    paint: 0,
                });
                self.data.rect_ids.push(id);
            }
            _ => return false,
        }
        true
    }

    /// 一个 egui 形状 → 实例。示例：`Shape::Circle` -> 一个点实例；`Shape::Text` -> 一段字形顶点。
    fn shape(&mut self, s: &Shape, id: u32) {
        match s {
            Shape::Noop | Shape::Callback(_) => {}
            Shape::Vec(v) => {
                for s in v {
                    self.shape(s, id);
                }
            }
            Shape::Circle(c) => {
                if c.fill.a() == 0 && (c.stroke.width <= 0.0 || c.stroke.color.a() == 0) {
                    return;
                }
                self.data.points.push(PointInstance {
                    center: [c.center.x, c.center.y],
                    radius: c.radius,
                    stroke_width: c.stroke.width.max(0.0),
                    fill: pack(c.fill),
                    stroke: pack(c.stroke.color),
                    shape: point_shape::CIRCLE,
                });
                self.data.point_ids.push(id);
            }
            Shape::LineSegment { points, stroke } => {
                self.polyline(points, false, stroke.width, stroke.color, id);
            }
            Shape::Path(p) => self.path(p, id),
            Shape::Rect(r) => self.rect(r, id),
            Shape::Text(t) => self.text(t, id),
            Shape::Mesh(m) => {
                if m.texture_id == TextureId::default() {
                    self.mesh(m, id);
                }
            }
            other => self.tessellate(other.clone(), id),
        }
    }

    /// 折线形状：凸多边形填充细分成网格，描边出线段。示例：闭合的菱形 + 描边 -> 网格 + 4 条线段。
    fn path(&mut self, p: &PathShape, id: u32) {
        if p.closed && p.points.len() >= 3 && p.fill.a() > 0 {
            self.tessellate(
                Shape::Path(PathShape {
                    stroke: PathStroke::NONE,
                    ..p.clone()
                }),
                id,
            );
        }
        if p.stroke.width > 0.0 {
            match p.stroke.color {
                ColorMode::Solid(c) => {
                    self.polyline(&p.points, p.closed, p.stroke.width, c, id);
                }
                ColorMode::UV(_) => self.tessellate(
                    Shape::Path(PathShape {
                        fill: Color32::TRANSPARENT,
                        ..p.clone()
                    }),
                    id,
                ),
            }
        }
    }

    /// 细分成网格追加（egui 规则，带羽化）。示例：一个凸多边形 -> 网格顶点与三角形。
    fn tessellate(&mut self, shape: Shape, id: u32) {
        let mut m = Mesh::default();
        self.tess.tessellate_shape(shape, &mut m);
        if m.texture_id == TextureId::default() {
            self.mesh(&m, id);
        }
    }

    /// 追加一块网格（索引平移），每个顶点记元素号。示例：3 个顶点的三角形 -> `mesh_ids` 加 3 个 `id`。
    fn mesh(&mut self, m: &Mesh, id: u32) {
        let base = self.data.mesh.vertices.len() as u32;
        self.data.mesh.vertices.extend_from_slice(&m.vertices);
        self.data
            .mesh
            .indices
            .extend(m.indices.iter().map(|i| i + base));
        self.data
            .mesh_ids
            .extend(std::iter::repeat_n(id, m.vertices.len()));
    }

    /// 折线 → 线段实例（与 eguichart `polyline` 相同：去掉重合点，相邻段做斜接，开放折线两端平头）。
    ///
    /// 示例：`[(0,0), (10,0), (10,10)]`、开放 -> 两个实例，第一个 flags 有"后一段"，第二个有"前一段"。
    fn polyline(&mut self, pts: &[Pos2], closed: bool, width: f32, color: Color32, id: u32) {
        if width <= 0.0 || color.a() == 0 {
            return;
        }
        let mut pts: Vec<Pos2> = pts.to_vec();
        pts.dedup_by(|a, b| (*a - *b).length_sq() < 1e-6);
        while closed && pts.len() > 2 && (pts[0] - pts[pts.len() - 1]).length_sq() < 1e-4 {
            pts.pop();
        }
        if pts.len() < 2 {
            return;
        }
        let n = pts.len();
        let count = if closed && n > 2 { n } else { n - 1 };
        let p = |i: usize| [pts[i].x, pts[i].y];
        for i in 0..count {
            let (ia, ib) = (i, (i + 1) % n);
            let mut flags = 0u32;
            let prev = if closed && n > 2 {
                flags |= 1;
                p((i + n - 1) % n)
            } else if i > 0 {
                flags |= 1;
                p(i - 1)
            } else {
                p(ia)
            };
            let next = if closed && n > 2 {
                flags |= 2;
                p((i + 2) % n)
            } else if i + 2 < n {
                flags |= 2;
                p(i + 2)
            } else {
                p(ib)
            };
            self.data.segments.push(SegmentInstance {
                a: p(ia),
                b: p(ib),
                prev,
                next,
                width,
                color: pack(color),
                flags,
                paint: 0,
            });
            self.data.segment_ids.push(id);
        }
    }

    /// egui 矩形 → 矩形实例，规则同 egui `tessellate_rect`：描边盖住填充时改成描边色填充；细于两个羽化宽的
    /// 无描边矩形画成线段；按描边方式取整到物理像素；外框按描边外扩、圆角加 0.4 且不小于描边宽 + 0.1。
    ///
    /// 示例：`(0,0)-(100,40)`、圆角 6、Inside 描边 1 -> 外框不变、四角半径 6.4、描边 1。
    fn rect(&mut self, rs: &RectShape, id: u32) {
        let feather = 1.0 / self.ppp;
        let mut rect = rs.rect;
        if !(rect.width() >= 0.0 && rect.height() >= 0.0) {
            return;
        }
        rect.min = rect.min.max(Pos2::new(-1e7, -1e7));
        rect.max = rect.max.min(Pos2::new(1e7, 1e7));
        let mut fill = rs.fill;
        let mut stroke = rs.stroke;
        let mut kind = rs.stroke_kind;
        if stroke.width == 0.0 {
            stroke.color = Color32::TRANSPARENT;
        }
        let cr0 = CornerRadiusF32::from(rs.corner_radius);
        if !stroke.is_empty() {
            let with = match kind {
                StrokeKind::Inside => rect,
                StrokeKind::Middle => rect.expand(stroke.width * 0.5),
                StrokeKind::Outside => rect.expand(stroke.width),
            };
            if with.size().min_elem() <= 2.0 * stroke.width + 0.5 * feather {
                rect = with;
                fill = stroke.color;
                stroke = egui::Stroke::NONE;
                kind = StrokeKind::Inside;
            }
        }
        if stroke.is_empty() {
            if fill.a() == 0 {
                return;
            }
            // 细矩形：egui 画成一条线段（细于一像素时按宽度变淡）。
            if rect.width() <= 2.0 * feather {
                self.polyline(
                    &[rect.center_top(), rect.center_bottom()],
                    false,
                    rect.width(),
                    fill,
                    id,
                );
                return;
            }
            if rect.height() <= 2.0 * feather {
                self.polyline(
                    &[rect.left_center(), rect.right_center()],
                    false,
                    rect.height(),
                    fill,
                    id,
                );
                return;
            }
        }
        let sw = if stroke.is_empty() { 0.0 } else { stroke.width };
        if rs.round_to_pixels.unwrap_or(true) {
            let odd = |x: f32| (x * 0.5 + 0.25).fract() > 0.5;
            rect = match kind {
                StrokeKind::Middle if sw > 0.0 && (sw <= feather || odd(self.ppp * sw)) => {
                    rect.round_to_pixel_center(self.ppp)
                }
                _ => rect.round_to_pixels(self.ppp),
            };
        }
        let grow = match kind {
            StrokeKind::Inside => 0.0,
            StrokeKind::Middle => sw * 0.5,
            StrokeKind::Outside => sw,
        };
        rect = rect.expand(grow);
        let half = rect.size().min_elem() * 0.5;
        let corner = |v: f32| {
            if v == 0.0 {
                0.0
            } else {
                (v + grow + 0.4).max(sw + 0.1).min(half)
            }
        };
        let inst = RectInstance {
            min: [rect.min.x, rect.min.y],
            max: [rect.max.x, rect.max.y],
            radius: [
                corner(cr0.nw),
                corner(cr0.ne),
                corner(cr0.se),
                corner(cr0.sw),
            ],
            stroke_width: sw,
            fill: pack(fill),
            stroke: pack(if sw > 0.0 {
                stroke.color
            } else {
                Color32::TRANSPARENT
            }),
            paint: 0,
        };
        if self.in_text {
            self.data.label_rects.push(inst);
            self.data.label_rect_ids.push(id);
        } else {
            self.data.rects.push(inst);
            self.data.rect_ids.push(id);
        }
    }

    /// 文字 → 字形顶点：按 egui 的规则细分成字形四边形，每个四边形的覆盖率块从字体图集复制进颜料图集
    /// （相同的块共用），uv 改成颜料图集的像素坐标。与 eguichart 着色文字的做法相同。
    ///
    /// 示例：`"ab"` -> 12 个顶点（两个四边形 × 两个三角形）。
    fn text(&mut self, t: &TextShape, id: u32) {
        let mut mesh = Mesh::default();
        self.tess.tessellate_text(t, &mut mesh);
        let [tw, th] = self.atlas.resolution();
        let mut quads = Vec::with_capacity(mesh.vertices.len() / 4);
        for q in mesh.vertices.chunks_exact(4) {
            let (mut u0, mut v0, mut u1, mut v1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
            for v in q {
                u0 = u0.min(v.uv.x * tw as f32);
                v0 = v0.min(v.uv.y * th as f32);
                u1 = u1.max(v.uv.x * tw as f32);
                v1 = v1.max(v.uv.y * th as f32);
            }
            // 外扩 1 像素：双线性取样在块边上读到图集里的真实邻居。
            let x0 = (u0.floor() as i64 - 1).clamp(0, tw as i64) as u32;
            let y0 = (v0.floor() as i64 - 1).clamp(0, th as i64) as u32;
            let x1 = (u1.ceil() as i64 + 1).clamp(0, tw as i64) as u32;
            let y1 = (v1.ceil() as i64 + 1).clamp(0, th as i64) as u32;
            let key = [x0, y0, (x1 - x0).max(1), (y1 - y0).max(1)];
            let atlas = &self.atlas;
            let alpha = || {
                let mut out = Vec::with_capacity((key[2] * key[3]) as usize);
                for y in key[1]..key[1] + key[3] {
                    for x in key[0]..key[0] + key[2] {
                        let i = y as usize * tw + x as usize;
                        out.push(atlas.pixels().get(i).map_or(0, |c| c.a()));
                    }
                }
                out
            };
            // 图集满了：丢掉这一段文字（极端大的图在大档位上；文字不画好过画错）。
            let Some(pos) = self.data.paints.glyph(key, alpha) else {
                return;
            };
            quads.push([pos[0] as f32 - x0 as f32, pos[1] as f32 - y0 as f32]);
        }
        for &i in &mesh.indices {
            let i = i as usize;
            let (Some(v), Some(off)) = (mesh.vertices.get(i), quads.get(i / 4)) else {
                continue;
            };
            self.data.glyphs.push(GlyphVertex {
                pos: [v.pos.x, v.pos.y],
                uv: [v.uv.x * tw as f32 + off[0], v.uv.y * th as f32 + off[1]],
                color: pack(v.color),
                paint: 0,
            });
            self.data.glyph_ids.push(id);
        }
    }
}

/// 一个图元的形状里有没有"描边之后又出现填充"（层内按种类画会改变遮挡关系）。
///
/// 示例：`[填充, 描边, 填充, 描边]`（叠放的文档）-> `true`；`[填充, 描边, 装饰线]` -> `false`。
fn needs_strict(list: &[Shape]) -> bool {
    let mut stroked = false;
    let walk = |s: &Shape, stroked: &mut bool| -> bool {
        let (fill, stroke) = match s {
            Shape::Path(p) => (p.closed && p.fill.a() > 0, p.stroke.width > 0.0),
            Shape::Mesh(_) => (true, false),
            Shape::Rect(r) => (r.fill.a() > 0, r.stroke.width > 0.0),
            Shape::Circle(c) => (c.fill.a() > 0, c.stroke.width > 0.0),
            Shape::LineSegment { .. } => (false, true),
            _ => (false, false),
        };
        let bad = fill && *stroked;
        *stroked |= stroke;
        bad
    };
    list.iter().any(|s| match s {
        Shape::Vec(v) => v.iter().any(|s| walk(s, &mut stroked)),
        s => walk(s, &mut stroked),
    })
}
