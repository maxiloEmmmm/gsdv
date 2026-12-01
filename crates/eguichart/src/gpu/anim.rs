//! 动画上 GPU（P6，`docs/eguichart-gpu-design.md` §3.5、§2.16）。
//!
//! 后台把 [`AnimIr`] 编译成一份普通的 GPU 场景（终点实例）+ 每种实例一份起点实例与 48 B 的动画记录
//! （延迟、时长、缓动行、效果、透明度与裁剪进度的起止、范围、路径长度），连同缓动 LUT 一起上传。
//! UI 线程每帧只构造 paint 回调并带上毫秒数；回调的 `prepare` 里写 16 B 时间、派发计算着色器
//! （`anim_mix.wgsl`）把起点 / 终点混合进绘制用的实例 buffer，并写出逐实例的片元效果（露出的裁剪线、
//! pathIn 的目标长度）。绘制用各图元 pipeline 的动画变体（`vs_anim`），片元按效果丢弃。
//! 与数据量无关：UI 线程 O(1)，没有逐帧的重新布局或细分。

use super::scene::{Compiler, GpuScene, GpuSceneData, TextRun};
use super::{ChartGpu, PipelineKind};
use crate::animate::{AnimIr, FxKind, STATIC};
use crate::scene::Prim;
use crate::text::{Fonts, TextMetrics};
use egui::epaint::{Mesh, Vertex};
use egui::{Color32, Pos2, Vec2};
use std::sync::{Arc, Mutex};
use termchart::image::ImageStore;
use wgpu::util::DeviceExt;

/// 效果 buffer 的顶点属性（`vs_anim` 的 `@location(15)`）。
pub(super) const FX_ATTRS: [wgpu::VertexAttribute; 1] = wgpu::vertex_attr_array![15 => Float32x4];

/// 有动画变体的 pipeline。
pub(super) fn animatable(kind: PipelineKind) -> bool {
    matches!(
        kind,
        PipelineKind::Mesh
            | PipelineKind::Points
            | PipelineKind::PaintedPoints
            | PipelineKind::Segments
            | PipelineKind::Rects
            | PipelineKind::Sectors
            | PipelineKind::Trails
            | PipelineKind::Glyphs
    )
}

/// 实例种类（[`super::scene::kind_counts`]：网格顶点、点、线段、矩形、扇形、trail、字形顶点）。
const KINDS: usize = super::scene::INST_KINDS;

/// 每种实例的字数与每个字的插值类型（0 取终点，1 f32 插值，2 颜色插值并乘透明度）。
const LAYOUT: [(u32, &[u32]); KINDS] = [
    // egui Vertex：pos(2) uv(2) color
    (5, &[1, 1, 4, 0, 2]),
    // PointInstance：center(2) radius stroke_width fill stroke shape（含相对颜料号，取终点的）
    (7, &[1, 1, 1, 1, 2, 2, 0]),
    // SegmentInstance：a(2) b(2) prev(2) next(2) width color flags paint
    (12, &[1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 0, 3]),
    // RectInstance：min(2) max(2) radius(4) stroke_width fill stroke paint
    (12, &[1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 3]),
    // SectorInstance：center(2) bmin(2) bmax(2) geom(4) corner stroke_width fill stroke paint
    (15, &[1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 3]),
    // TrailInstance：a(2) b(2) half_widths(2) color flags paint
    (9, &[1, 1, 1, 1, 1, 1, 2, 0, 3]),
    // GlyphVertex：pos(2) uv(2，图片图集的像素坐标，起点 / 终点编译的图集不同，取终点的) color paint
    (6, &[1, 1, 0, 0, 2, 3]),
];

/// 记录的效果字（`rec[3]`）加上它表示"带可见窗口"（§2.25：过渡文字的各段 galley）：`rec[10..12]` 是缓动进度的
/// 窗口 [lo, hi)，窗口外的实例透明且移出裁剪体（`anim_mix.wgsl`）。窗口与 pathIn 的长度共用这两个字，文字没有 pathIn。
const WINDOW_FLAG: f32 = 16.0;

/// 给记录加上字形段的可见窗口（[`super::scene::ALWAYS`] 不加）。
/// 例：`[.., fx 0, .., 0, 0]` + 窗口 [0.2, 0.4) → `[.., fx 16, .., 0.2, 0.4]`。
fn with_window(mut r: Rec, w: [f32; 2]) -> Rec {
    if w != super::scene::ALWAYS {
        r[3] += WINDOW_FLAG;
        r[10] = w[0];
        r[11] = w[1];
    }
    r
}

/// 一条动画记录（`anim_mix.wgsl` 的 `rec`）。
type Rec = [f32; 12];

/// 静止实例的记录（计算着色器直接取终点）。
const STATIC_REC: Rec = [0.0, -1.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 0.0];

/// 动画中的文字形状（UI 线程每帧移动 / 改透明度；O(动画中的文字数)）。
#[derive(Clone, Debug)]
pub struct TextAnim {
    /// `GpuScene` 的形状下标。
    pub shape: usize,
    /// 槽。
    pub slot: u32,
    /// 起点位置（离散轴刻度、标签从旧位置移来；`None` = 不动）。
    pub from: Option<Pos2>,
    /// 终点位置。
    pub to: Pos2,
    /// 数值标签的过渡文字。
    pub tween: Option<Arc<crate::animate::Tween>>,
}

/// 编译好的 CPU 侧动画数据（还没上传）。
#[derive(Default)]
pub struct AnimData {
    from: [Vec<u32>; KINDS],
    recs: [Vec<Rec>; KINDS],
    /// 动画中的文字。
    pub texts: Vec<TextAnim>,
    /// 起点没能逐实例对上、退回静止终点的图元数（测试 / 诊断）。
    pub fallbacks: usize,
    /// 动画中的效果组数（阴影、透明组跟着插值后的实例每帧重画图集）。
    pub fx_groups: usize,
    /// 动画中的像素场层（见 [`AnimBuffers::field_layers`]）。
    pub field_layers: Vec<(usize, [f32; 4], Arc<Vec<f32>>)>,
    /// 每帧按当前包围盒重算的颜料记录（§2.22）。
    pub(super) paint_anim: Vec<PaintEntry>,
}

fn counts(d: &GpuSceneData) -> [usize; KINDS] {
    super::scene::kind_counts(d)
}

fn words(d: &GpuSceneData, kind: usize, range: std::ops::Range<usize>) -> &[u32] {
    let (stride, _) = LAYOUT[kind];
    let stride = stride as usize;
    let all: &[u32] = match kind {
        0 => bytemuck::cast_slice(&d.mesh.vertices),
        1 => bytemuck::cast_slice(&d.points),
        2 => bytemuck::cast_slice(&d.segments),
        3 => bytemuck::cast_slice(&d.rects),
        4 => bytemuck::cast_slice(&d.sectors),
        5 => bytemuck::cast_slice(&d.trails),
        _ => bytemuck::cast_slice(&d.glyphs),
    };
    &all[range.start * stride..range.end * stride]
}

/// 形状不同的 morph（两边已重采样成同样点数的多边形）：两边用同一套三角形（按中间形状三角化）
/// 与 1 px 羽化环，GPU 逐顶点插值。CPU 路径每帧按插值后的多边形重新细分（精确）。
fn pair_fill(a: &[Pos2], ca: Color32, b: &[Pos2], cb: Color32, ppp: f32) -> (Mesh, Mesh) {
    let n = a.len().min(b.len());
    let mid: Vec<Pos2> = (0..n).map(|i| a[i] + (b[i] - a[i]) * 0.5).collect();
    let tris = crate::canvas::triangulate(&mid);
    let area: f32 = (0..n)
        .map(|i| {
            let (p, q) = (mid[i], mid[(i + 1) % n]);
            p.x * q.y - q.x * p.y
        })
        .sum();
    let outward = if area >= 0.0 { -1.0 } else { 1.0 };
    let half = 0.5 / ppp;
    let build = |pts: &[Pos2], color: Color32| -> Mesh {
        let mut m = Mesh::default();
        for i in 0..n {
            let (p, q, r) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            let e0 = (q - p).normalized();
            let e1 = (r - q).normalized();
            let nrm = Vec2::new(e0.y + e1.y, -(e0.x + e1.x));
            let nrm = if nrm.length_sq() > 1e-12 {
                nrm.normalized() * outward
            } else {
                Vec2::ZERO
            };
            m.vertices.push(Vertex {
                pos: q - nrm * half,
                uv: egui::epaint::WHITE_UV,
                color,
            });
            m.vertices.push(Vertex {
                pos: q + nrm * half,
                uv: egui::epaint::WHITE_UV,
                color: Color32::TRANSPARENT,
            });
        }
        for t in &tris {
            m.indices.extend(t.iter().map(|&k| 2 * k));
        }
        for i in 0..n as u32 {
            let j = (i + 1) % n as u32;
            m.indices
                .extend([2 * i, 2 * j, 2 * i + 1, 2 * i + 1, 2 * j, 2 * j + 1]);
        }
        m
    };
    (build(a, ca), build(b, cb))
}

/// 起点 / 终点都是着色图元时：颜料是否不同（`None` = 不是着色图元对）。
fn paint_change(from: &Prim, to: &Prim) -> Option<bool> {
    match (from, to) {
        (Prim::Painted { parts: a, .. }, Prim::Painted { parts: b, .. }) => {
            Some(a.len() != b.len() || a.iter().zip(b).any(|(x, y)| x.fill != y.fill))
        }
        _ => None,
    }
}

/// 重算颜料记录的 GPU 资源（[`AnimBuffers::paint`]）。
struct PaintBuffers {
    /// `cs_paint` pipeline。
    pipeline: wgpu::ComputePipeline,
    /// 参数（时间的位模式、条数）。
    params: wgpu::Buffer,
    /// 参数、条目、缓动 LUT、可写颜料表。
    bind: wgpu::BindGroup,
    /// 条数。
    count: u32,
}

/// 动画中的一条颜料记录（`anim_paint.wgsl` 的 `Entry`）：每帧按插值后的参照包围盒重算记录几何。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct PaintEntry {
    /// 延迟、时长、缓动行、模式（[`super::paint::anim_params`]）。
    t: [f32; 4],
    /// 起点参照包围盒（min.x, min.y, max.x, max.y）。
    from_box: [f32; 4],
    /// 终点参照包围盒。
    to_box: [f32; 4],
    /// 模式参数。
    p: [f32; 4],
    /// 记录号（x；其余补齐）。
    rec_at: [u32; 4],
}

/// 着色图元 morph 时给它的颜料记录各建一条 [`PaintEntry`]（G 每帧按当前形状算渐变 / 图案原点；§2.22）：
/// 终点记录从 `rec_to` 起按终点各块几何的颜料顺序排；颜料不同时起点记录在 `rec_from`，同样按当前包围盒重算
/// （片元仍按进度混合两种颜料）。几何块数对不上、或颜料不随包围盒变（纯色）时不建。
///
/// 例：渐变柱 scaleInY → 1 条（起点包围盒高 0、终点是柱）；纯色柱 → 0 条。
fn paint_entries(
    ad: &mut AnimData,
    it: &crate::animate::AnimItem,
    s: &crate::animate::Slot,
    rec_to: u32,
    rec_from: Option<std::ops::Range<u32>>,
) {
    let (Some(Prim::Painted { parts: fp, .. }), Prim::Painted { parts: tp, .. }) =
        (&it.from, &it.to)
    else {
        return;
    };
    if fp.len() != tp.len() {
        return;
    }
    let rect = |r: egui::Rect| [r.min.x, r.min.y, r.max.x, r.max.y];
    let mut push = |rec: u32, fill: &crate::fill::GpuFill, a: egui::Rect, b: egui::Rect| {
        if let Some((mode, p)) = super::paint::anim_params(fill)
            && a != b
        {
            ad.paint_anim.push(PaintEntry {
                t: [s.delay, s.duration.max(0.0), s.easing as f32, mode as f32],
                from_box: rect(a),
                to_box: rect(b),
                p,
                rec_at: [rec, 0, 0, 0],
            });
        }
    };
    // 终点记录：有颜料的块各一条，顺序与 `Compiler::painted` 建记录的顺序相同。
    let mut rec = rec_to;
    for (f, t) in fp.iter().zip(tp) {
        if let Some(fill) = &t.fill {
            push(rec, fill, f.bbox, t.bbox);
            rec += 1;
        }
    }
    if let Some(range) = rec_from {
        let mut rec = range.start;
        for (f, t) in fp.iter().zip(tp) {
            if let Some(fill) = &f.fill
                && rec < range.end
            {
                push(rec, fill, f.bbox, t.bbox);
                rec += 1;
            }
        }
    }
}

/// 起点实例的颜料号换成终点实例的（同一种颜料：不混合，按终点的参照包围盒着色）。
fn copy_paint_words(
    from: &mut [u32],
    to: &GpuSceneData,
    kind: usize,
    range: std::ops::Range<usize>,
) {
    let (stride, types) = LAYOUT[kind];
    let stride = stride as usize;
    let src = words(to, kind, range);
    for (w, &ty) in types.iter().enumerate() {
        if ty == 3 || ty == 4 {
            for (dst, s) in from.chunks_mut(stride).zip(src.chunks(stride)) {
                dst[w] = s[w];
            }
        }
    }
}

/// 编译一段动画：终点进普通的 GPU 场景数据，起点与记录进 [`AnimData`]。
pub fn compile(
    ir: &AnimIr,
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    ppp: f32,
    images: Option<&ImageStore>,
) -> (GpuSceneData, AnimData) {
    compile_with(ir, fonts, metrics, ppp, images, None)
}

/// [`compile`]，带交互状态（P7：动画中的实例按终点图元的标签记图元号，状态变化作用在插值后的实例上）。
pub fn compile_with(
    ir: &AnimIr,
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    ppp: f32,
    images: Option<&ImageStore>,
    state: Option<&Arc<super::state::StateMeta>>,
) -> (GpuSceneData, AnimData) {
    let mut c = Compiler::new(fonts, metrics, ppp, ir.base_clip, images);
    c.anim = true;
    // 终点的点标记相对颜料（插值后的标记取终点编号）；起点编译 `sc` 不着色：点实例的形状字（含颜料号）
    // 按 LAYOUT 取终点的，不混合。
    c.set_marker_paints(&ir.marker_paints);
    if let Some(meta) = state {
        c.ids = Some(super::scene::IdTrack::new(meta.clone(), &[]));
    }
    let mut sc = Compiler::new(fonts, metrics, ppp, ir.base_clip, images);
    sc.anim = true;
    // 起点草稿：字形段画在起点位置（§2.25）。
    sc.text_from = true;
    let mut ad = AnimData::default();
    let set_state = |c: &mut Compiler<'_>, clip, alpha| {
        if c.clip != clip {
            c.prim(&Prim::Clip(clip));
        }
        if c.alpha != alpha {
            c.prim(&Prim::Alpha(alpha));
        }
    };
    let mut i = 0;
    while i < ir.items.len() {
        let it = &ir.items[i];
        set_state(&mut c, it.clip, it.alpha);
        c.end_prim();
        c.set_state_tag(it.tag);
        let before = counts(&c.data);
        let rec_before = c.data.paints.record_count();
        // 起点颜料不同时记进同一张表的起点记录（[起, 止)）。
        let mut from_recs = None;
        let shapes_before = c.data.shapes.len();
        if let Prim::Effect(fx) = &it.to {
            // 静止的效果组（阴影、透明组）：按原样编译。
            let end = ir.items[i + 1..]
                .iter()
                .position(|x| matches!(x.to, Prim::EndEffect | Prim::Effect(_)))
                .map_or(ir.items.len(), |p| i + 1 + p);
            let members = &ir.items[i + 1..end];
            let group: Vec<Prim> = members.iter().map(|x| x.to.clone()).collect();
            match members.iter().find(|m| m.slot != STATIC) {
                None => {
                    c.effect_group(fx, &group);
                    c.drain();
                    c.end_prim();
                    push_static(&mut ad, &c.data, before);
                }
                Some(m) => {
                    // 动画中的效果组：起点 / 终点各编译一遍整组（阴影都走离屏，块的范围取两边的并），图集每帧
                    // 按插值后的实例重画。文字组员（实色与着色）两边都按同一份字形段画（§2.25：字形数相同，
                    // 起点只差平移），遮罩与正式内容都是字形，跟着动。
                    let from: Vec<Prim> = members
                        .iter()
                        .map(|x| x.from.clone().unwrap_or_else(|| x.to.clone()))
                        .collect();
                    let runs: Vec<Option<Arc<[TextRun]>>> = members.iter().map(text_runs).collect();
                    sc.text_runs = runs.clone();
                    c.text_runs = runs;
                    sc.reset(it.clip, it.alpha);
                    sc.fx_anim = true;
                    let swap = members.iter().any(|x| {
                        x.from.as_ref().and_then(|f| paint_change(f, &x.to)) == Some(true)
                    });
                    if swap {
                        std::mem::swap(&mut sc.data.paints, &mut c.data.paints);
                    }
                    sc.effect_group(fx, &from);
                    sc.drain();
                    if swap {
                        std::mem::swap(&mut sc.data.paints, &mut c.data.paints);
                    }
                    sc.fx_anim = false;
                    c.fx_extra = sc.data.fx_region_bounds();
                    c.fx_anim = true;
                    // 组员表：每个实例属于哪个组员（遮罩内容与正式内容各一份），按组员的槽给记录（§2.24：
                    // 组员可以在不同的槽里，pathIn 的组员带各自的路径长度）。
                    c.member_marks = Some(Vec::new());
                    c.effect_group(fx, &group);
                    c.drain();
                    c.end_prim();
                    let marks = c.member_marks.take().unwrap_or_default();
                    c.fx_anim = false;
                    c.fx_extra = egui::Rect::NOTHING;
                    let after = counts(&c.data);
                    let got = counts(&sc.data);
                    let ok = (0..KINDS).all(|k| got[k] == after[k] - before[k]);
                    if !ok {
                        ad.fallbacks += 1;
                    }
                    let first = members.iter().position(|x| x.slot == m.slot).unwrap_or(0);
                    for k in 0..KINDS {
                        if ok {
                            let at = ad.from[k].len();
                            ad.from[k].extend_from_slice(words(&sc.data, k, 0..got[k]));
                            // 颜料相同（没有交换颜料表）：起点草稿的颜料号属于它自己的表，换成终点的
                            // （不混合）。
                            if !swap {
                                copy_paint_words(
                                    &mut ad.from[k][at..],
                                    &c.data,
                                    k,
                                    before[k]..after[k],
                                );
                            }
                        } else {
                            let w = words(&c.data, k, before[k]..after[k]).to_vec();
                            ad.from[k].extend(w);
                            ad.recs[k]
                                .extend(std::iter::repeat_n(STATIC_REC, after[k] - before[k]));
                            continue;
                        }
                        let owners = member_owners(&marks, k, before[k]..after[k], first);
                        let span = Span {
                            kind: k,
                            start: before[k],
                        };
                        member_recs(&mut ad.recs[k], &owners, members, ir, &c, span);
                    }
                    sc.text_runs.clear();
                    c.text_runs.clear();
                    ad.fx_groups += 1;
                }
            }
            i = end
                + usize::from(matches!(
                    ir.items.get(end).map(|x| &x.to),
                    Some(Prim::EndEffect)
                ));
            continue;
        }
        let animated = it.slot != STATIC;
        if animated && let Prim::Field(_) = &it.to {
            // 像素场：单独成层，贴图时按槽的透明度淡入淡出（新旧两个场交叉淡化）。
            c.prim(&it.to);
            c.end_prim();
            let s = &ir.slots[it.slot as usize];
            let lut = Arc::new(
                ir.easings
                    .get(s.easing as usize)
                    .cloned()
                    .unwrap_or_default(),
            );
            ad.field_layers.push((
                c.data.layers.len().saturating_sub(1),
                [s.delay, s.duration.max(0.0), s.alpha[0], s.alpha[1]],
                lut,
            ));
            i += 1;
            continue;
        }
        // 动画中的着色文字（§2.25）：画成带动画数据的字形（平移、淡入淡出、颜料都在 GPU 上），不再退回代表色的
        // egui 文字。实色文字仍是 egui 形状、UI 线程每帧移动（便宜，且与 egui 自己的文字逐像素相同）。
        let runs = match &it.to {
            Prim::Painted { .. } if animated => text_runs(it),
            _ => None,
        };
        c.text_runs = runs.iter().cloned().map(Some).collect();
        sc.text_runs = c.text_runs.clone();
        c.text_member = 0;
        sc.text_member = 0;
        let mut from_mesh = None;
        match (&it.from, &it.to) {
            (Some(Prim::Fill { pts: fa, color: ca }), Prim::Fill { pts: ta, color: tc })
                if animated && fa.len() == ta.len() && fa.len() >= 3 =>
            {
                let (mf, mt) = pair_fill(fa, *ca, ta, *tc, ppp);
                c.prim(&Prim::Mesh(mt));
                from_mesh = Some(mf);
            }
            _ => c.prim(&it.to),
        }
        c.drain();
        c.end_prim();
        let after = counts(&c.data);
        // 起点：同样状态下单独编译起点图元，逐种实例数相同才用（否则这个图元退回静止终点）。
        let mut from_ok = false;
        if animated {
            if let Some(m) = &from_mesh {
                if after[0] - before[0] == m.vertices.len()
                    && (1..KINDS).all(|k| after[k] == before[k])
                {
                    ad.from[0].extend_from_slice(bytemuck::cast_slice(&m.vertices));
                    from_ok = true;
                }
            } else if let Some(f) = &it.from {
                sc.reset(it.clip, it.alpha);
                // 着色图元：颜料不同（颜色过渡）时起点的颜料记进同一张颜料表（片元按进度混合两种颜料）；
                // 相同时起点用终点的颜料号（不混合）。
                let paints = paint_change(f, &it.to);
                if paints == Some(true) {
                    std::mem::swap(&mut sc.data.paints, &mut c.data.paints);
                }
                let from_rec0 = if paints == Some(true) {
                    sc.data.paints.record_count()
                } else {
                    0
                };
                sc.prim(f);
                if paints == Some(true) {
                    from_recs = Some(from_rec0..sc.data.paints.record_count());
                }
                sc.drain();
                if paints == Some(true) {
                    std::mem::swap(&mut sc.data.paints, &mut c.data.paints);
                }
                let got = counts(&sc.data);
                if (0..KINDS).all(|k| got[k] == after[k] - before[k]) {
                    for (k, &n) in got.iter().enumerate() {
                        if n > 0 {
                            let at = ad.from[k].len();
                            ad.from[k].extend_from_slice(words(&sc.data, k, 0..n));
                            if paints == Some(false) {
                                copy_paint_words(
                                    &mut ad.from[k][at..],
                                    &c.data,
                                    k,
                                    before[k]..after[k],
                                );
                            }
                        }
                    }
                    from_ok = true;
                }
            } else {
                for k in 0..KINDS {
                    let w = words(&c.data, k, before[k]..after[k]).to_vec();
                    ad.from[k].extend(w);
                }
                from_ok = true;
            }
            if !from_ok {
                ad.fallbacks += 1;
            }
        }
        if !animated || !from_ok {
            for k in 0..KINDS {
                if !animated || it.from.is_some() {
                    let w = words(&c.data, k, before[k]..after[k]).to_vec();
                    ad.from[k].extend(w);
                }
            }
        }
        // 记录。
        let slot = (animated).then(|| &ir.slots[it.slot as usize]);
        if let Some(s) = slot.filter(|_| from_ok) {
            paint_entries(&mut ad, it, s, rec_before, from_recs.clone());
        }
        for k in 0..KINDS {
            let path = match slot {
                Some(s) if s.fx == FxKind::Path => {
                    path_s(&c.data, k, before[k]..after[k], it.s0, s)
                }
                _ => Vec::new(),
            };
            for j in before[k]..after[k] {
                let rec = match slot {
                    None => STATIC_REC,
                    Some(s) => {
                        let row = s.easing as f32;
                        let mut r: Rec = [
                            s.delay,
                            s.duration.max(0.0),
                            row,
                            s.fx as u32 as f32,
                            s.alpha[0],
                            s.alpha[1],
                            s.frac[0],
                            s.frac[1],
                            s.lo,
                            s.hi,
                            0.0,
                            0.0,
                        ];
                        if let Some(p) = path.get(j - before[k]) {
                            r[10..12].copy_from_slice(p);
                        }
                        if k == GLYPH_KIND {
                            let w = c.glyph_windows.get(j).copied();
                            r = with_window(r, w.unwrap_or(super::scene::ALWAYS));
                        }
                        r
                    }
                };
                ad.recs[k].push(rec);
            }
        }
        c.text_runs.clear();
        sc.text_runs.clear();
        if animated {
            for shape in shapes_before..c.data.shapes.len() {
                if let egui::Shape::Text(ts) = &c.data.shapes[shape].1 {
                    let from = match &it.from {
                        Some(Prim::Shape(egui::Shape::Text(f))) if from_ok => Some(f.pos),
                        _ => None,
                    };
                    ad.texts.push(TextAnim {
                        shape,
                        slot: it.slot,
                        from,
                        to: ts.pos,
                        tween: it.tween.clone(),
                    });
                }
            }
        }
        i += 1;
    }
    c.set_state_tag(0);
    c.end_prim();
    let ids = c.ids.take().map(|t| t.kinds);
    let mut data = c.finish();
    data.paint_storage = !ad.paint_anim.is_empty();
    if let Some(mut ids) = ids {
        // 收尾的网格不属于图元。
        for (k, n) in super::scene::kind_counts(&data).into_iter().enumerate() {
            ids[k].resize(n, 0);
        }
        data.ids = Some(ids);
    }
    data.animated = true;
    // 收尾可能还加了网格（drain）：补静止记录与起点。
    let end = counts(&data);
    for (k, &n) in end.iter().enumerate() {
        while ad.recs[k].len() < n {
            let j = ad.recs[k].len();
            ad.recs[k].push(STATIC_REC);
            let w = words(&data, k, j..j + 1).to_vec();
            ad.from[k].extend(w);
        }
    }
    (data, ad)
}

fn push_static(ad: &mut AnimData, d: &GpuSceneData, before: [usize; KINDS]) {
    let after = counts(d);
    for k in 0..KINDS {
        for j in before[k]..after[k] {
            ad.recs[k].push(STATIC_REC);
            let w = words(d, k, j..j + 1).to_vec();
            ad.from[k].extend(w);
        }
    }
}

/// pathIn：这个图元的各个实例在路径上的起止长度。线段 / trail 按实例顺序累计（段与段之间的空隙——
/// 虚线、断点——按直线距离计入）；网格顶点按面积上边线的 x → 长度表。
/// 效果组里种类 `kind` 的实例 `range` 各属于哪个组员（组内下标）：按编译时的组员表
/// （[`Compiler::member_marks`]，每个组员图元之前的每种实例数）分段；第一个标记之前的实例记成 `first`。
/// 例：标记 [(0, [..,0,..]), (1, [..,3,..]), (0, [..,5,..])]、线段 0..8 → [0, 0, 0, 1, 1, 0, 0, 0]。
fn member_owners(
    marks: &[(usize, [usize; KINDS])],
    kind: usize,
    range: std::ops::Range<usize>,
    first: usize,
) -> Vec<usize> {
    let mut owners = vec![first; range.len()];
    for (j, (member, at)) in marks.iter().enumerate() {
        let lo = at[kind].max(range.start);
        let hi = marks
            .get(j + 1)
            .map_or(range.end, |x| x.1[kind])
            .min(range.end);
        for o in lo..hi.max(lo) {
            owners[o - range.start] = *member;
        }
    }
    owners
}

/// 按组员的动画槽给效果组的实例写记录（[`member_owners`] 的结果，从 `start` 起）：同一组员的一段实例
/// 用它的槽；静止的组员用 [`STATIC_REC`]；pathIn 的组员按这一段实例算路径长度（[`path_s`]，起点 `s0`）。
/// 字形顶点再带上各自字形段的可见窗口（[`with_window`]；`c.glyph_windows`）。
/// 例：owners [0, 0, 1]，组员 0 淡入、组员 1 静止 → 两条淡入记录 + 一条静止记录。
fn member_recs(
    recs: &mut Vec<Rec>,
    owners: &[usize],
    members: &[crate::animate::AnimItem],
    ir: &AnimIr,
    c: &Compiler<'_>,
    span: Span,
) {
    let (d, kind, start) = (&c.data, span.kind, span.start);
    let mut j = 0;
    while j < owners.len() {
        let who = owners[j];
        let e = (j..owners.len())
            .find(|&q| owners[q] != who)
            .unwrap_or(owners.len());
        let x = &members[who];
        if x.slot == STATIC {
            recs.extend(std::iter::repeat_n(STATIC_REC, e - j));
            j = e;
            continue;
        }
        let s = &ir.slots[x.slot as usize];
        let base: Rec = [
            s.delay,
            s.duration.max(0.0),
            s.easing as f32,
            s.fx as u32 as f32,
            s.alpha[0],
            s.alpha[1],
            s.frac[0],
            s.frac[1],
            s.lo,
            s.hi,
            0.0,
            0.0,
        ];
        let path = if s.fx == FxKind::Path {
            path_s(d, kind, start + j..start + e, x.s0, s)
        } else {
            Vec::new()
        };
        for q in 0..e - j {
            let mut r = base;
            if let Some(p) = path.get(q) {
                r[10..12].copy_from_slice(p);
            }
            if kind == GLYPH_KIND {
                let w = c.glyph_windows.get(start + j + q).copied();
                r = with_window(r, w.unwrap_or(super::scene::ALWAYS));
            }
            recs.push(r);
        }
        j = e;
    }
}

/// 字形顶点在动画实例种类里的下标（[`super::scene::kind_counts`] 的最后一种）。
const GLYPH_KIND: usize = 6;

/// 一段实例：种类与在实例 buffer 里的起点（[`member_recs`]）。
#[derive(Clone, Copy)]
struct Span {
    /// 实例种类（[`KINDS`] 之一）。
    kind: usize,
    /// 第一个实例的下标。
    start: usize,
}

/// 文字图元（实色文字形状，或着色文字里的文字形状）。例：`Prim::Painted { cpu: [文字 "A"] }` → `Some(文字 "A")`。
fn text_of(p: &Prim) -> Option<&egui::epaint::TextShape> {
    match p {
        Prim::Shape(egui::Shape::Text(t)) => Some(t),
        Prim::Painted { parts, cpu }
            if parts
                .iter()
                .any(|x| matches!(x.geom, crate::fill::PaintGeom::Text { .. })) =>
        {
            cpu.iter().find_map(|q| match q {
                Prim::Shape(egui::Shape::Text(t)) => Some(t),
                _ => None,
            })
        }
        _ => None,
    }
}

/// 动画项的文字改画成的字形段（§2.25；不是文字时 `None`）。没有过渡文字：一段（终点 galley，起点平移到旧位置）。
/// 数值标签的过渡文字：每个预排的 galley 一段，可见窗口按 [`crate::animate::Tween::window`]，位置按锚点修正——
/// CPU 的位置是 `lerp(f, t, p) − a·(w_i − lerp(w0, w1, p))·方向`，对进度 p 仍是线性的，所以每段的起点 / 终点
/// 各自修正后 GPU 线性插值就是同一个位置；再加终点文字一段（窗口 [1, ∞)）。
/// 例：标签 "10" → "12"（按数值三步）→ 4 段：10、11、12 各在自己的窗口里，终点 "12" 在 [1, ∞)。
fn text_runs(it: &crate::animate::AnimItem) -> Option<Arc<[TextRun]>> {
    let to = text_of(&it.to)?;
    let from = it.from.as_ref().and_then(text_of);
    let off = from.map_or(Vec2::ZERO, |f| f.pos - to.pos);
    let mut runs = Vec::new();
    if let (Some(tw), Some(f)) = (&it.tween, from) {
        let (sin, cos) = to.angle.sin_cos();
        let dir = Vec2::new(cos, sin) * tw.anchor_x;
        for (i, g) in tw.steps.iter().enumerate() {
            let Some(window) = tw.window(i) else { continue };
            let w = g.rect.width();
            let to_pos = to.pos - dir * (w - tw.widths[1]);
            let from_pos = f.pos - dir * (w - tw.widths[0]);
            let mut shape = to.clone();
            shape.galley = g.clone();
            shape.pos = to_pos;
            runs.push(TextRun {
                shape,
                from_off: from_pos - to_pos,
                window,
            });
        }
        runs.push(TextRun {
            shape: to.clone(),
            from_off: off,
            window: [1.0, super::scene::ALWAYS[1]],
        });
    } else {
        runs.push(TextRun {
            shape: to.clone(),
            from_off: off,
            window: super::scene::ALWAYS,
        });
    }
    Some(runs.into())
}

fn path_s(
    d: &GpuSceneData,
    kind: usize,
    range: std::ops::Range<usize>,
    s0: f32,
    slot: &crate::animate::Slot,
) -> Vec<[f32; 2]> {
    match kind {
        0 => range
            .map(|j| {
                let s = slot.s_at_x(d.mesh.vertices[j].pos.x);
                [s, s]
            })
            .collect(),
        2 | 5 => {
            let mut acc = s0;
            let mut last: Option<Pos2> = None;
            range
                .map(|i| {
                    let (a, b) = if kind == 2 {
                        (Pos2::from(d.segments[i].a), Pos2::from(d.segments[i].b))
                    } else {
                        (Pos2::from(d.trails[i].a), Pos2::from(d.trails[i].b))
                    };
                    if let Some(l) = last {
                        acc += (a - l).length();
                    }
                    let s = [acc, acc + (b - a).length()];
                    acc = s[1];
                    last = Some(b);
                    s
                })
                .collect()
        }
        _ => Vec::new(),
    }
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Params {
    time: f32,
    count: u32,
    stride: u32,
    kind: u32,
    types: [u32; 16],
}

struct KindBuffers {
    params: wgpu::Buffer,
    bind: wgpu::BindGroup,
    fx: wgpu::Buffer,
    count: u32,
    base: Params,
}

/// 上传好的动画 buffer（随 [`GpuScene`] 共享）。
pub struct AnimBuffers {
    kinds: [Option<KindBuffers>; KINDS],
    /// 按当前包围盒重算颜料记录（§2.22；没有着色图元 morph 时 `None`）。
    paint: Option<PaintBuffers>,
    pipeline: wgpu::ComputePipeline,
    pipelines: [wgpu::RenderPipeline; KINDS],
    /// 带相对颜料的点的动画 pipeline（`Draw::PaintedPoints`；场景里没有时不取）。
    painted_points: Option<wgpu::RenderPipeline>,
    /// 派发记录：（已确认画出的毫秒数，这一帧已录制的（毫秒数，帧号））。
    last: Mutex<(Option<f32>, Option<(f32, u64)>)>,
    /// 上传的字节数。
    pub bytes: u64,
    /// 动画中的文字。
    pub texts: Vec<TextAnim>,
    /// 退回静止终点的图元数。
    pub fallbacks: usize,
    /// 动画中的效果组数（每帧插值后重画效果图集）。
    pub fx_groups: usize,
    /// 动画中的像素场层：层号、（延迟、时长、透明度起止）、缓动 LUT（贴图时按它淡入淡出）。
    pub field_layers: Vec<(usize, [f32; 4], Arc<Vec<f32>>)>,
}

impl AnimBuffers {
    /// 像素场层 `layer` 在 `ms` 时的不透明度（不是动画中的像素场层时为 1）。
    pub fn layer_alpha(&self, layer: usize, ms: f32) -> f32 {
        let Some((_, [delay, duration, a0, a1], lut)) =
            self.field_layers.iter().find(|f| f.0 == layer)
        else {
            return 1.0;
        };
        let raw = if *duration <= 0.0 {
            if ms >= *delay { 1.0 } else { 0.0 }
        } else {
            ((ms - delay) / duration).clamp(0.0, 1.0)
        };
        let t = if lut.len() >= 2 {
            crate::animate::lut_at(lut, raw)
        } else {
            raw
        };
        (a0 + (a1 - a0) * t).clamp(0.0, 1.0)
    }
}

impl std::fmt::Debug for AnimBuffers {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AnimBuffers")
            .field("bytes", &self.bytes)
            .finish_non_exhaustive()
    }
}

impl ChartGpu {
    /// 动画插值的计算 pipeline（第一次用到时编译）。
    fn anim_mix(&self) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = &p.anim_mix {
            return x.clone();
        }
        let storage = |binding: u32, read_only: bool| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("eguichart anim mix"),
                entries: &[
                    wgpu::BindGroupLayoutEntry {
                        binding: 0,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::Buffer {
                            ty: wgpu::BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    storage(1, true),
                    storage(2, true),
                    storage(3, true),
                    storage(4, true),
                    storage(5, false),
                    storage(6, false),
                ],
            });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("eguichart anim mix"),
                source: wgpu::ShaderSource::Wgsl(include_str!("anim_mix.wgsl").into()),
            });
        let groups = [Some(&layout)];
        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("eguichart anim mix"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            });
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("eguichart anim mix"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("cs_mix"),
                compilation_options: Default::default(),
                cache: None,
            });
        p.anim_mix = Some((pipeline.clone(), layout.clone()));
        (pipeline, layout)
    }

    /// 动画中重算颜料记录的计算 pipeline（`anim_paint.wgsl`）与 bind group 布局：参数、条目、缓动 LUT、
    /// 颜料表（RGBA32F 存储纹理，只写）。
    ///
    /// 例：第一次调用编译 pipeline，之后返回缓存的克隆。
    fn anim_paint(&self) -> (wgpu::ComputePipeline, wgpu::BindGroupLayout) {
        let mut p = self.pipelines.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = &p.anim_paint {
            return x.clone();
        }
        let buffer = |binding: u32, ty: wgpu::BufferBindingType| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let layout = self
            .device
            .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("eguichart anim paint"),
                entries: &[
                    buffer(0, wgpu::BufferBindingType::Uniform),
                    buffer(1, read),
                    buffer(2, read),
                    wgpu::BindGroupLayoutEntry {
                        binding: 3,
                        visibility: wgpu::ShaderStages::COMPUTE,
                        ty: wgpu::BindingType::StorageTexture {
                            access: wgpu::StorageTextureAccess::WriteOnly,
                            format: wgpu::TextureFormat::Rgba32Float,
                            view_dimension: wgpu::TextureViewDimension::D2,
                        },
                        count: None,
                    },
                ],
            });
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("eguichart anim paint"),
                source: wgpu::ShaderSource::Wgsl(include_str!("anim_paint.wgsl").into()),
            });
        let groups = [Some(&layout)];
        let pl = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("eguichart anim paint"),
                bind_group_layouts: &groups,
                immediate_size: 0,
            });
        let pipeline = self
            .device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some("eguichart anim paint"),
                layout: Some(&pl),
                module: &module,
                entry_point: Some("cs_paint"),
                compilation_options: Default::default(),
                cache: None,
            });
        p.anim_paint = Some((pipeline.clone(), layout.clone()));
        (pipeline, layout)
    }

    /// 预编译动画用的 pipeline（后台）。
    pub fn warm_up_anim(&self) {
        let _ = self.anim_mix();
        for k in [
            PipelineKind::Mesh,
            PipelineKind::Points,
            PipelineKind::Segments,
            PipelineKind::Rects,
            PipelineKind::Sectors,
            PipelineKind::Trails,
            PipelineKind::Glyphs,
        ] {
            let _ = self.pipeline_anim(k);
        }
    }
}

/// 上传一个动画场景（后台）：终点是普通 GPU 场景（实例 buffer 同时是计算输出），再加起点、记录、LUT。
pub fn upload(
    gpu: &ChartGpu,
    data: GpuSceneData,
    anim: AnimData,
    ir: &AnimIr,
    size: Vec2,
    ppp: f32,
) -> (GpuScene, crate::canvas::Output) {
    upload_with_state(gpu, data, anim, ir, size, ppp, None)
}

/// [`upload`]，与静止场景共用交互状态（[`super::state::GpuState`]）。
pub fn upload_with_state(
    gpu: &ChartGpu,
    data: GpuSceneData,
    anim: AnimData,
    ir: &AnimIr,
    size: Vec2,
    ppp: f32,
    state: Option<Arc<super::state::GpuState>>,
) -> (GpuScene, crate::canvas::Output) {
    let (mut scene, shapes) = GpuScene::upload_with_state(gpu, data, size, ppp, state);
    let device = &gpu.device;
    let (pipeline, layout) = gpu.anim_mix();
    let mut lut: Vec<f32> = ir.easings.iter().flatten().copied().collect();
    if lut.is_empty() {
        lut = crate::animate::lut("linear");
    }
    let lut_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("eguichart anim lut"),
        contents: bytemuck::cast_slice(&lut),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let mut bytes = lut_buf.size();
    let cur: [Option<&wgpu::Buffer>; KINDS] = [
        scene.mesh.as_ref().map(|m| &m.0),
        scene.points.as_ref(),
        scene.segments.as_ref(),
        scene.rects.as_ref(),
        scene.sectors.as_ref(),
        scene.trails.as_ref(),
        scene.glyphs.as_ref(),
    ];
    let mut kinds: [Option<KindBuffers>; KINDS] = Default::default();
    for k in 0..KINDS {
        let Some(cur) = cur[k] else { continue };
        let (stride, types) = LAYOUT[k];
        let count = anim.recs[k].len() as u32;
        if count == 0 || anim.from[k].len() != (count * stride) as usize {
            continue;
        }
        let init = |label: &str, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let from = init(
            "eguichart anim from",
            bytemuck::cast_slice(&anim.from[k]),
            wgpu::BufferUsages::STORAGE,
        );
        // 终点：绘制 buffer 每帧被覆盖，另存一份。
        let to = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eguichart anim to"),
            size: cur.size(),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("eguichart anim to"),
        });
        enc.copy_buffer_to_buffer(cur, 0, &to, 0, cur.size());
        gpu.queue.submit([enc.finish()]);
        let rec = init(
            "eguichart anim rec",
            bytemuck::cast_slice(&anim.recs[k]),
            wgpu::BufferUsages::STORAGE,
        );
        let fx = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eguichart anim fx"),
            size: u64::from(count) * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        let mut t = [0u32; 16];
        t[..types.len()].copy_from_slice(types);
        let base = Params {
            time: 0.0,
            count,
            stride,
            kind: k as u32,
            types: t,
        };
        let params = init(
            "eguichart anim params",
            bytemuck::bytes_of(&base),
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguichart anim mix"),
            layout: &layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: params.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: from.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: to.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: rec.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: lut_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: cur.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: fx.as_entire_binding(),
                },
            ],
        });
        bytes += from.size() + to.size() + rec.size() + fx.size() + params.size();
        kinds[k] = Some(KindBuffers {
            params,
            bind,
            fx,
            count,
            base,
        });
    }
    let paint = match (&scene.paint_table, anim.paint_anim.is_empty()) {
        (Some(table), false) => {
            let (pipeline, layout) = gpu.anim_paint();
            let entries = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart anim paint entries"),
                contents: bytemuck::cast_slice(&anim.paint_anim),
                usage: wgpu::BufferUsages::STORAGE,
            });
            let count = anim.paint_anim.len() as u32;
            let params = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart anim paint params"),
                contents: bytemuck::cast_slice(&[0u32, count, 0, 0]),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
            let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("eguichart anim paint"),
                layout: &layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: entries.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: lut_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(table),
                    },
                ],
            });
            bytes += entries.size() + params.size();
            Some(PaintBuffers {
                pipeline,
                params,
                bind,
                count,
            })
        }
        _ => None,
    };
    scene.bytes += bytes;
    scene.anim = Some(AnimBuffers {
        kinds,
        paint,
        pipeline,
        pipelines: [
            gpu.pipeline_anim(PipelineKind::Mesh),
            gpu.pipeline_anim(PipelineKind::Points),
            gpu.pipeline_anim(PipelineKind::Segments),
            gpu.pipeline_anim(PipelineKind::Rects),
            gpu.pipeline_anim(PipelineKind::Sectors),
            gpu.pipeline_anim(PipelineKind::Trails),
            gpu.pipeline_anim(PipelineKind::Glyphs),
        ],
        painted_points: scene
            .painted_points
            .is_some()
            .then(|| gpu.pipeline_anim(PipelineKind::PaintedPoints)),
        last: Mutex::new((None, None)),
        bytes,
        texts: anim.texts,
        fallbacks: anim.fallbacks,
        fx_groups: anim.fx_groups,
        field_layers: anim.field_layers,
    });
    (scene, shapes)
}

impl AnimBuffers {
    /// 绘制种类 `kind`（`Draw::kind`）用的动画 pipeline 与效果 buffer（这种实例没有动画数据时 `None`）。
    /// 着色点用点的实例与效果 buffer、自己的 pipeline；字形（`GLYPHS`）是第 7 种实例。
    /// 例：`pipeline(9)` → (着色点 pipeline, 点的效果 buffer)；`pipeline(7)`（合成）→ `None`。
    pub(super) fn pipeline(&self, kind: usize) -> Option<(&wgpu::RenderPipeline, &wgpu::Buffer)> {
        let inst = super::scene::inst_of(kind)?;
        let k = self.kinds.get(inst)?.as_ref()?;
        let p = if kind == super::scene::PAINTED_POINTS {
            self.painted_points.as_ref()?
        } else {
            &self.pipelines[inst]
        };
        Some((p, &k.fx))
    }

    /// 按时间插值（paint 回调的 `prepare` 里，录进 egui 的帧 encoder）。同一帧（`frame`）的多个层只派发一次；
    /// 返回这一次是否派发了。
    ///
    /// 只有 `paint` 确认画出（[`AnimBuffers::confirm`]）的毫秒数才算完成：eframe 在 `prepare` 之后还可能跳过这一帧
    /// （surface Timeout / Outdated 时丢弃 encoder 不提交），之前按毫秒数记"已派发"，跳过的帧之后同一毫秒数
    /// （暂停、钉住的动画）永远不再派发，实例 buffer 停在上一个时刻（§2.20）。
    pub fn dispatch(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        ms: f32,
        frame: u64,
    ) -> bool {
        {
            let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
            if last.0 == Some(ms) || last.1 == Some((ms, frame)) {
                return false;
            }
            last.1 = Some((ms, frame));
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("eguichart anim mix"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        for k in self.kinds.iter().flatten() {
            let p = Params { time: ms, ..k.base };
            queue.write_buffer(&k.params, 0, bytemuck::bytes_of(&p));
            pass.set_bind_group(0, &k.bind, &[]);
            let groups = k.count.div_ceil(64);
            pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
        }
        // 着色图元的颜料记录按这一帧的包围盒重算（之后的渲染 pass 取样颜料表）。
        if let Some(pb) = &self.paint {
            queue.write_buffer(
                &pb.params,
                0,
                bytemuck::cast_slice(&[ms.to_bits(), pb.count]),
            );
            pass.set_pipeline(&pb.pipeline);
            pass.set_bind_group(0, &pb.bind, &[]);
            let groups = pb.count.div_ceil(64);
            pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
        }
        true
    }

    /// `paint` 里调用：这一帧录制的派发随 egui 的 encoder 提交了，毫秒数 `ms` 的插值结果有效。
    pub fn confirm(&self, ms: f32) {
        let mut last = self.last.lock().unwrap_or_else(|e| e.into_inner());
        if last.1.is_some_and(|(m, _)| m == ms) {
            last.0 = Some(ms);
        }
    }

    /// 作废派发记录（下一次 `dispatch` 一定派发；计时用）。
    pub fn invalidate(&self) {
        *self.last.lock().unwrap_or_else(|e| e.into_inner()) = (None, None);
    }

    /// 已确认画出的毫秒数（测试）。
    pub fn confirmed_ms(&self) -> Option<f32> {
        self.last.lock().unwrap_or_else(|e| e.into_inner()).0
    }
}

/// 一段 GPU 动画最多占用的 buffer 字节（起点 + 终点 + 记录 + 效果，约为实例字节的 3～4 倍）。超出时不播 GPU 动画
/// （直接换成终点；§2.20）。
pub const ANIM_BYTE_BUDGET: u64 = 256 << 20;

/// 动画场景（GPU）：编译 + 上传，供 `SceneJob::build` 在后台调用。实例 buffer 超过设备的 storage 绑定上限、
/// 或整段动画超过 [`ANIM_BYTE_BUDGET`] 时返回原因，不上传（调用方不播这段动画）。
#[allow(clippy::too_many_arguments)]
pub fn build(
    gpu: &ChartGpu,
    ir: &Arc<AnimIr>,
    fonts: &dyn Fonts,
    metrics: TextMetrics,
    ppp: f32,
    images: Option<&ImageStore>,
    size: Vec2,
    state: Option<Arc<super::state::GpuState>>,
) -> Result<(Arc<GpuScene>, crate::canvas::Output), String> {
    // 不合并层：合并会挪动文字形状，[`TextAnim`] 的下标要保持。
    let meta = state.as_ref().map(|s| s.meta.clone());
    let (data, anim) = compile_with(ir, fonts, metrics, ppp, images, meta.as_ref());
    data.check_limits(&gpu.device.limits())?;
    let instance_bytes: u64 = data.buffer_sizes().iter().map(|(_, n)| n).sum();
    let estimate = instance_bytes * 3
        + anim
            .recs
            .iter()
            .map(|r| std::mem::size_of_val(&r[..]) as u64)
            .sum::<u64>();
    if estimate > ANIM_BYTE_BUDGET {
        return Err(format!(
            "animation needs ~{estimate} B of GPU buffers (budget {ANIM_BYTE_BUDGET})"
        ));
    }
    let (scene, shapes) = upload_with_state(gpu, data, anim, ir, size, ppp, state);
    Ok((Arc::new(scene), shapes))
}
