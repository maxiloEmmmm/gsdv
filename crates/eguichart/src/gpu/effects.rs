//! GPU 效果（P4）：阴影与透明组（docs/eguichart-gpu-design.md §3.4 阴影一行）。
//!
//! 场景 IR 里的 [`Prim::Effect`] … [`Prim::EndEffect`] 是一组带效果的图元（一个图元的全部绘制）。CPU 路径忽略它们
//! （不画阴影、`opacity` 乘在每种颜料上）；GPU 后端在后台编译时按组的内容选画法：
//!
//! | 效果 | 内容 | 画法 |
//! |---|---|---|
//! | 阴影 | 一个有填充的矩形 / 圆角矩形 / 圆 / 圆点 / 方点 | 解析式模糊阴影（`shadows.wgsl`，每个实例一个四边形：直角矩形是两个 erf 的积，圆角按行积分），画在图元之前 |
//! | 阴影 | 其余（线、面积、多边形、扇形、路径、文字） | 离屏：遮罩（G：有填充时只取填充）画进效果图集的一块 → 两遍可分离高斯（`blur.wgsl`）→ 染色合成（`composite.wgsl`） |
//! | 透明组 | 一个点标记 | 点 SDF 里精确合成（实例 `shape` 的高 16 位是 opacity） |
//! | 透明组 | 一个矩形（填充与描边不相交） | 不需要（与逐颜料相乘相同） |
//! | 透明组 | 其余（扇形、多边形 + 描边、路径） | 离屏：组内图元（颜色除回 opacity）画进图集的一块，合成时整体乘 opacity |
//!
//! 图集（两张图表格式的纹理 A / B）在 [`GpuScene::upload`]（后台）分配；`prepare` 里只在内容还没画时画一次
//! （内容 → A，文字遮罩从 C 复制进 A，横向模糊 A → B，纵向模糊 B → A），用自己的 encoder 立即提交（跳帧安全，
//! 与层缓存相同）。没有效果的场景不分配、不加 pass。

use super::{Draw, GpuScene, GpuSceneData, Item, pack};
use crate::gpu::{ChartGpu, ViewUniform};
use crate::scene::{Effect, Marker, MarkerShape, Prim, Shadow};
use egui::epaint::{Mesh, TextShape};
use egui::{Color32, Pos2, Rect, Shape, Vec2};
use std::ops::Range;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

thread_local! {
    static SHARE_REGIONS: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// 对照测试用：这个线程上编译的场景是否按内容共用离屏阴影块（默认开）。
#[doc(hidden)]
pub fn set_region_sharing(on: bool) {
    SHARE_REGIONS.with(|c| c.set(on));
}

/// 解析阴影实例（48 B；`shadows.wgsl` 的 `Inst`）：模糊前的阴影形状（已平移）、四角半径、σ、颜色。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ShadowInstance {
    /// 左上（局部坐标，已加偏移）。
    pub min: [f32; 2],
    /// 右下。
    pub max: [f32; 2],
    /// 四角半径（左上、右上、右下、左下）。
    pub radius: [f32; 4],
    /// 高斯 σ（逻辑像素，= shadowBlur / 2）。
    pub sigma: f32,
    /// 颜色（预乘 sRGB，已乘填充的 alpha）。
    pub color: u32,
    /// 对齐。
    pub _pad: [u32; 2],
}

/// 合成实例（48 B；`composite.wgsl` 的 `Inst`）：把效果图集的一块贴到局部矩形。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct CompositeInstance {
    /// 目标左上（局部坐标）。
    pub min: [f32; 2],
    /// 目标右下。
    pub max: [f32; 2],
    /// 图集里的像素范围（左上、右下）。
    pub uv: [f32; 4],
    /// 阴影颜色（预乘；`mode` 1）。
    pub color: u32,
    /// 整体不透明度（`mode` 0）。
    pub factor: f32,
    /// 0 透明组（取样 × factor），1 阴影（color × 取样的 alpha）。
    pub mode: u32,
    /// 对齐。
    pub _pad: u32,
}

/// 模糊实例（32 B；`blur.wgsl` 的 `Inst`）：图集里的一块（像素），σ（像素），方向。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct BlurInstance {
    /// 左上（像素）。
    pub min: [f32; 2],
    /// 右下。
    pub max: [f32; 2],
    /// σ（像素）。
    pub sigma: f32,
    /// 0 横向，1 纵向。
    pub dir: u32,
    /// 对齐。
    pub _pad: [u32; 2],
}

/// 效果图集里的一块（后台编译时定尺寸，上传时定位置）。
#[derive(Clone, Debug)]
pub(super) struct FxRegion {
    /// 内容的局部坐标范围（图集像素 = 位置 + (局部 - bounds.min) × ppp / down）。
    bounds: Rect,
    /// 下采样倍数（阴影：σ 大时降分辨率，模糊核不超过 ±9 像素；透明组为 1）。
    down: f32,
    /// 像素尺寸。
    px: [u32; 2],
    /// 内容（`FxData::items` 的范围）。
    items: Range<usize>,
    /// 模糊 σ（区域像素）；0 不模糊（透明组）。
    sigma: f32,
    /// CPU 光栅的文字遮罩（alpha，`px[0] × px[1]`；只有文字阴影）。
    mask: Option<Vec<u8>>,
}

/// 后台编译出的效果数据（[`GpuSceneData::fx`]）。
#[derive(Default)]
pub(super) struct FxData {
    pub(super) shadows: Vec<ShadowInstance>,
    pub(super) composites: Vec<CompositeInstance>,
    /// 每个合成实例对应的区域。
    pub(super) composite_region: Vec<u32>,
    pub(super) regions: Vec<FxRegion>,
    /// 区域内容的绘制（编译结束时并到 `GpuSceneData::items` 的末尾，不属于任何层）。
    pub(super) items: Vec<Item>,
    /// `items` 在 `GpuSceneData::items` 里的起点（并入后）。
    pub(super) base: usize,
}

impl FxData {
    /// 有阴影或透明组。
    pub(super) fn has_any(&self) -> bool {
        !self.shadows.is_empty() || !self.composites.is_empty() || !self.regions.is_empty()
    }
}

impl GpuSceneData {
    /// 解析阴影实例数。
    pub fn shadow_count(&self) -> usize {
        self.fx.shadows.len()
    }
    /// 离屏效果的块数（阴影、透明组；每块合成一次）。
    pub fn fx_region_count(&self) -> usize {
        self.fx.regions.len()
    }
    /// 全部离屏块的局部范围的并（动画中的效果组：起点内容的范围）。
    pub(crate) fn fx_region_bounds(&self) -> Rect {
        self.fx
            .regions
            .iter()
            .fold(Rect::NOTHING, |a, r| a.union(r.bounds))
    }
    /// 离屏的阴影块数（要模糊的）。
    pub fn fx_blur_count(&self) -> usize {
        self.fx.regions.iter().filter(|r| r.sigma > 0.0).count()
    }
}

/// 组内一个（忽略裁剪 / 不透明度切换后）唯一的图元。
fn single(group: &[Prim]) -> Option<&Prim> {
    let mut it = group
        .iter()
        .filter(|p| !matches!(p, Prim::Clip(_) | Prim::Alpha(_)));
    match (it.next(), it.next()) {
        (Some(p), None) => Some(p),
        _ => None,
    }
}

/// 预乘颜色乘一个可以大于 1 的系数（透明组还原 opacity；饱和到 255）。
pub(super) fn scale_color(c: Color32, k: f32) -> Color32 {
    let [r, g, b, a] = c.to_array();
    let f = |v: u8| (f32::from(v) * k + 0.5).min(255.0) as u8;
    Color32::from_rgba_premultiplied(f(r), f(g), f(b), f(a))
}

/// 去掉描边的图元（G：有填充时阴影只随填充画）。`None` 表示整个图元只有描边。
fn fill_part(p: &Prim) -> Option<Prim> {
    Some(match p {
        Prim::Stroke { .. } => return None,
        Prim::Rect {
            rect, radius, fill, ..
        } => Prim::Rect {
            rect: *rect,
            radius: *radius,
            fill: Some((*fill)?),
            stroke: None,
        },
        Prim::Circle {
            center,
            radius,
            fill,
            ..
        } => Prim::Circle {
            center: *center,
            radius: *radius,
            fill: Some((*fill)?),
            stroke: None,
        },
        Prim::Markers(list) => Prim::Markers(
            list.iter()
                .filter(|m| m.fill.is_some())
                .map(|m| Marker { stroke: None, ..*m })
                .collect(),
        ),
        Prim::Sector { sector, pts, .. } => {
            let mut s = *sector;
            s.fill?;
            s.stroke = None;
            Prim::Sector {
                sector: s,
                pts: pts.clone(),
                stroke: None,
            }
        }
        other => other.clone(),
    })
}

impl super::Compiler<'_> {
    /// 一组带效果的图元（`group` 是 [`Prim::Effect`] 与 [`Prim::EndEffect`] 之间的图元）。
    pub(super) fn effect(&mut self, fx: &Effect, group: &[Prim]) {
        self.drain();
        let (clip, alpha) = (self.clip, self.alpha);
        if let Some(sh) = &fx.shadow
            && !self.analytic_shadow(sh, group)
        {
            self.offscreen_shadow(sh, group);
            self.restore(clip, alpha);
        }
        if fx.opacity < 1.0 && fx.opacity > 0.0 {
            match single(group) {
                Some(Prim::Markers(list)) if list.len() == 1 => {
                    self.group_opacity = fx.opacity;
                    for (m, p) in group.iter().enumerate() {
                        self.member_prim(m, p);
                    }
                    self.group_opacity = 1.0;
                    return;
                }
                Some(Prim::Circle { .. }) => {
                    self.group_opacity = fx.opacity;
                    for (m, p) in group.iter().enumerate() {
                        self.member_prim(m, p);
                    }
                    self.group_opacity = 1.0;
                    return;
                }
                // 矩形的填充与描边不相交：整体乘与逐颜料乘相同。只有一种颜料的单个图元（trail、一条线、一块
                // 填充）也一样（组内没有第二种颜料与它叠）。
                Some(
                    Prim::Rect { .. }
                    | Prim::Trail { .. }
                    | Prim::Stroke { .. }
                    | Prim::Fill { .. }
                    | Prim::FillRings { .. }
                    | Prim::FillGradient { .. }
                    | Prim::Mesh(_),
                ) => {}
                _ if group
                    .iter()
                    .all(|p| matches!(p, Prim::Clip(_) | Prim::Alpha(_))) => {}
                _ => {
                    if self.offscreen_group(fx.opacity, group) {
                        return;
                    }
                    self.restore(clip, alpha);
                }
            }
        }
        for (m, p) in group.iter().enumerate() {
            self.member_prim(m, p);
        }
        self.drain();
    }

    fn restore(&mut self, clip: Rect, alpha: f32) {
        crate::scene::Sink::set_clip(&mut self.tess, clip);
        crate::scene::Sink::set_alpha(&mut self.tess, alpha);
        self.clip = clip;
        self.alpha = alpha;
    }

    /// 解析阴影（一个有填充的矩形 / 圆 / 圆点 / 方点）。
    fn analytic_shadow(&mut self, sh: &Shadow, group: &[Prim]) -> bool {
        if !sh.fill_only || self.fx_anim {
            return false;
        }
        let (rect, radius, fill) = match single(group) {
            Some(Prim::Rect {
                rect,
                radius,
                fill: Some(f),
                ..
            }) => (*rect, *radius, *f),
            Some(Prim::Circle {
                center,
                radius,
                fill: Some(f),
                ..
            }) => (
                Rect::from_center_size(*center, Vec2::splat(2.0 * radius)),
                [*radius; 4],
                *f,
            ),
            Some(Prim::Markers(list)) if list.len() == 1 => {
                let m = &list[0];
                let Some(f) = m.fill else {
                    return false;
                };
                let r = match m.shape {
                    MarkerShape::Circle => m.radius,
                    MarkerShape::Square => 0.0,
                    _ => return false,
                };
                (
                    Rect::from_center_size(m.center, Vec2::splat(2.0 * m.radius)),
                    [r; 4],
                    f,
                )
            }
            _ => return false,
        };
        if !rect.is_finite() || rect.width() <= 0.0 || rect.height() <= 0.0 {
            return true;
        }
        // 组内的裁剪 / 不透明度在图元之前生效。
        for p in group {
            if matches!(p, Prim::Clip(_) | Prim::Alpha(_)) {
                self.prim(p);
            }
        }
        let fill = self.a(fill);
        let color = sh.color.gamma_multiply(f32::from(fill.a()) / 255.0);
        if color.a() == 0 {
            return true;
        }
        let half = rect.size() * 0.5;
        let r = radius.map(|v| v.clamp(0.0, half.x.min(half.y)));
        let rect = rect.translate(sh.offset);
        let start = self.data.fx.shadows.len() as u32;
        self.data.fx.shadows.push(ShadowInstance {
            min: [rect.min.x, rect.min.y],
            max: [rect.max.x, rect.max.y],
            radius: r,
            sigma: (sh.blur * 0.5).max(1e-3),
            color: pack(color),
            _pad: [0; 2],
        });
        self.push_item(self.clip, Draw::Shadows(start..start + 1));
        true
    }

    /// 编译组员 `member`（组内下标）的一个图元。动画编译记组员表时（[`super::Compiler::member_marks`]）
    /// 先把细分缓冲排空、记下此刻每种实例的数目：之后到下一个标记之前的实例都属于这个组员（组员可以在
    /// 不同的动画槽里，§2.24）。静止编译不记，行为不变。
    /// 例：组员 2 的一个折线 → 标记 (2, [网格顶点数, 点数, 线段数, …])，再编译出线段实例。
    fn member_prim(&mut self, member: usize, p: &Prim) {
        if self.member_marks.is_some() {
            self.drain();
            let counts = super::kind_counts(&self.data);
            if let Some(marks) = &mut self.member_marks {
                marks.push((member, counts));
            }
        }
        // 文字组员按它自己的字形段画（[`super::Compiler::text_runs`]，§2.25）。
        self.text_member = member;
        self.prim(p);
        self.text_member = 0;
    }

    /// 编译 `prims` 到效果图集的内容（不进层）；返回 `FxData::items` 的范围。`members[j]` 是 `prims[j]`
    /// 的组员下标（[`Self::member_prim`]）。
    fn capture(&mut self, prims: &[Prim], members: &[usize], unbake: f32) -> Range<usize> {
        self.drain();
        let prev = self.capture.replace(Vec::new());
        self.unbake = unbake;
        for (p, &m) in prims.iter().zip(members) {
            self.member_prim(m, p);
        }
        self.drain();
        self.unbake = 1.0;
        let items = std::mem::replace(&mut self.capture, prev).unwrap_or_default();
        let start = self.data.fx.items.len();
        self.data.fx.items.extend(items);
        start..self.data.fx.items.len()
    }

    /// 内容的局部包围盒（每个绘制的保守外框 ∩ 裁剪）。
    fn fx_bounds(&self, items: Range<usize>) -> Rect {
        let mut b = Rect::NOTHING;
        for item in &self.data.fx.items[items] {
            let r = self
                .data
                .draw_bounds(&item.draw, self.ppp)
                .intersect(item.clip);
            if r.is_positive() {
                b = b.union(r);
            }
        }
        b
    }

    /// 区域内容的键（平移不变）：每个绘制的种类、实例数据（位置相对 `origin`、按 1/256 逻辑像素取整，其余按位），
    /// 裁剪（相对），再加尺寸、下采样、σ；颜料（渐变、图案按各自的包围盒）换成平移到 `origin` 之后的记录内容
    /// （[`super::paint::PaintTable::relative_key`]）。`None`：不共用。
    fn content_key(
        &mut self,
        items: Range<usize>,
        origin: Pos2,
        px: [u32; 2],
        down: f32,
        sigma: f32,
    ) -> Option<Vec<u32>> {
        let mut paints = Vec::new();
        let mut k = self.instance_key(items, origin, px, down, sigma, &mut paints);
        for p in paints {
            k.push(u32::MAX - 1);
            k.extend(self.data.paints.relative_key(p, origin, self.images)?);
        }
        Some(k)
    }

    fn instance_key(
        &self,
        items: Range<usize>,
        origin: Pos2,
        px: [u32; 2],
        down: f32,
        sigma: f32,
        paints: &mut Vec<u32>,
    ) -> Vec<u32> {
        let q = |v: f32, o: f32| ((v - o) * 256.0).round() as i32 as u32;
        let qp = |k: &mut Vec<u32>, p: [f32; 2]| {
            k.push(q(p[0], origin.x));
            k.push(q(p[1], origin.y));
        };
        let d = &self.data;
        let mut k = vec![px[0], px[1], down.to_bits(), sigma.to_bits()];
        // 裁剪只看落在这一块里的部分（视图的裁剪框对每根柱是同一个绝对矩形）。
        let area = Rect::from_min_size(
            origin,
            Vec2::new(px[0] as f32, px[1] as f32) * down / self.ppp,
        );
        for item in &self.data.fx.items[items] {
            k.push(item.draw.kind() as u32);
            let c = item.clip.intersect(area);
            qp(&mut k, [c.min.x, c.min.y]);
            qp(&mut k, [c.max.x, c.max.y]);
            let span = |r: &Range<u32>| r.start as usize..r.end as usize;
            match &item.draw {
                Draw::Points(r) | Draw::PaintedPoints(r) => {
                    for p in &d.points[span(r)] {
                        qp(&mut k, p.center);
                        k.extend([
                            p.radius.to_bits(),
                            p.stroke_width.to_bits(),
                            p.fill,
                            p.stroke,
                            p.shape,
                        ]);
                    }
                }
                Draw::Segments(r) => {
                    for s in &d.segments[span(r)] {
                        for p in [s.a, s.b, s.prev, s.next] {
                            qp(&mut k, p);
                        }
                        k.extend([s.width.to_bits(), s.color, s.flags, u32::from(s.paint != 0)]);
                        if s.paint != 0 {
                            paints.push(s.paint);
                        }
                    }
                }
                Draw::Rects(r) => {
                    for s in &d.rects[span(r)] {
                        qp(&mut k, s.min);
                        qp(&mut k, s.max);
                        k.extend(s.radius.map(f32::to_bits));
                        k.extend([
                            s.stroke_width.to_bits(),
                            s.fill,
                            s.stroke,
                            u32::from(s.paint != 0),
                        ]);
                        if s.paint != 0 {
                            paints.push(s.paint);
                        }
                    }
                }
                Draw::Sectors(r) => {
                    for s in &d.sectors[span(r)] {
                        for p in [s.center, s.bmin, s.bmax] {
                            qp(&mut k, p);
                        }
                        k.extend(s.geom.map(f32::to_bits));
                        k.extend([
                            s.corner.to_bits(),
                            s.stroke_width.to_bits(),
                            s.fill,
                            s.stroke,
                            u32::from(s.paint != 0),
                        ]);
                        if s.paint != 0 {
                            paints.push(s.paint);
                        }
                    }
                }
                Draw::Trails(r) => {
                    for s in &d.trails[span(r)] {
                        qp(&mut k, s.a);
                        qp(&mut k, s.b);
                        k.extend(s.half_widths.map(f32::to_bits));
                        k.extend([s.color, s.flags]);
                    }
                }
                Draw::Mesh(r) => {
                    let idx = &d.mesh.indices[span(r)];
                    let base = idx.iter().copied().min().unwrap_or(0);
                    for &i in idx {
                        k.push(i - base);
                        let v = &d.mesh.vertices[i as usize];
                        qp(&mut k, [v.pos.x, v.pos.y]);
                        k.extend([v.uv.x.to_bits(), v.uv.y.to_bits()]);
                        k.push(u32::from_le_bytes(v.color.to_array()));
                    }
                }
                // 区域内容里没有这些（阴影、合成、像素场、着色文字：捕获内容时文字画成 egui 形状）；有就不共用。
                Draw::Shadows(_) | Draw::Composite(_) | Draw::Field(_) | Draw::Glyphs(_) => {
                    k.push(u32::MAX)
                }
            }
        }
        k
    }

    /// 新的一块：`bounds` 取整到区域像素，返回下标。
    fn region(
        &mut self,
        bounds: Rect,
        down: f32,
        items: Range<usize>,
        sigma: f32,
    ) -> Option<usize> {
        self.region_shared(bounds, down, items, sigma, false)
            .map(|(i, _)| i)
    }

    /// [`Self::region`]；`share` 时内容与之前的某块相同（只差平移）就用那一块（丢掉这次的内容），返回
    /// （区域号，这一块自己的取整范围：合成的目标位置）。重复的柱子阴影等因此只占一块图集。
    fn region_shared(
        &mut self,
        bounds: Rect,
        down: f32,
        items: Range<usize>,
        sigma: f32,
        share: bool,
    ) -> Option<(usize, Rect)> {
        let bounds = if self.fx_extra.is_positive() {
            bounds.union(self.fx_extra)
        } else {
            bounds
        };
        if !bounds.is_positive() || !bounds.is_finite() {
            return None;
        }
        let s = self.ppp / down;
        let px = [
            (bounds.width() * s).ceil().max(1.0) as u32,
            (bounds.height() * s).ceil().max(1.0) as u32,
        ];
        // 单块超过 4096 像素（极大的图元）不做效果。
        if px[0] > 4096 || px[1] > 4096 {
            return None;
        }
        let bounds = Rect::from_min_size(bounds.min, Vec2::new(px[0] as f32, px[1] as f32) / s);
        let key = if share && !self.fx_anim && SHARE_REGIONS.with(|c| c.get()) {
            self.content_key(items.clone(), bounds.min, px, down, sigma)
        } else {
            None
        };
        if let Some(&i) = key.as_ref().and_then(|k| self.fx_shared.get(k)) {
            // 这次的内容不画（内容在 `fx.items` 的末尾，丢掉）。
            if items.end == self.data.fx.items.len() {
                self.data.fx.items.truncate(items.start);
            }
            return Some((i, bounds));
        }
        self.data.fx.regions.push(FxRegion {
            bounds,
            down,
            px,
            items,
            sigma,
            mask: None,
        });
        let i = self.data.fx.regions.len() - 1;
        if let Some(k) = key {
            self.fx_shared.insert(k, i);
        }
        Some((i, bounds))
    }

    fn push_composite(&mut self, region: usize, inst: CompositeInstance) {
        let start = self.data.fx.composites.len() as u32;
        self.data.fx.composites.push(inst);
        self.data.fx.composite_region.push(region as u32);
        // 合成不合批：每个合成实例一次绘制（纹理不可用时按区域回退）。
        self.push_item_unmerged(self.clip, Draw::Composite(start..start + 1));
    }

    /// 离屏阴影：遮罩 → 模糊 → 染色合成。
    fn offscreen_shadow(&mut self, sh: &Shadow, group: &[Prim]) {
        // 遮罩图元与它们的组员下标（动画编译按组员找动画槽）。
        let (mask, members): (Vec<Prim>, Vec<usize>) = if sh.fill_only {
            group
                .iter()
                .enumerate()
                .filter_map(|(m, p)| fill_part(p).map(|q| (q, m)))
                .unzip()
        } else {
            (group.to_vec(), (0..group.len()).collect())
        };
        // 文字（egui 形状）不能画进图集：在后台按字体图集光栅成遮罩。动画中的效果组里有字形段的文字
        // 画成字形（遮罩内容里有它、跟着插值移动，§2.25），不光栅。
        let texts: Vec<(Rect, TextShape)> = {
            let mut clip = self.clip;
            let mut out = Vec::new();
            for (p, &m) in mask.iter().zip(&members) {
                let glyphs = self.anim && self.text_runs.get(m).is_some_and(Option::is_some);
                match p {
                    Prim::Clip(r) => clip = *r,
                    Prim::Shape(Shape::Text(t)) if !glyphs => out.push((clip, t.clone())),
                    // 着色文字（§2.24）在图集内容里画成 egui 文字（丢弃），遮罩同样按它的文字形状光栅
                    // （之前漏了：静止的渐变文字没有阴影，动画中有，§2.25）。
                    Prim::Painted { parts, cpu }
                        if !glyphs
                            && parts
                                .iter()
                                .any(|x| matches!(x.geom, crate::fill::PaintGeom::Text { .. })) =>
                    {
                        for q in cpu {
                            if let Prim::Shape(Shape::Text(t)) = q {
                                out.push((clip, t.clone()));
                            }
                        }
                    }
                    _ => {}
                }
            }
            out
        };
        let sigma = (sh.blur * 0.5).max(1e-3);
        let sigma_px = sigma * self.ppp;
        let down = (sigma_px / 3.0).ceil().max(1.0);
        let (start_clip, start_alpha) = (self.clip, self.alpha);
        let items = self.capture(&mask, &members, 1.0);
        let mut b = self.fx_bounds(items.clone());
        for (clip, t) in &texts {
            b = b.union(t.visual_bounding_rect().expand(1.0).intersect(*clip));
        }
        let pad = 3.0 * sigma + 2.0 * down / self.ppp;
        let limit = start_clip.expand(pad + sh.offset.length());
        let bounds = b.expand(pad).intersect(limit);
        // 没有文字（文字遮罩是 CPU 光栅、不在内容键里）的阴影块按内容共用。
        let Some((region, own)) =
            self.region_shared(bounds, down, items, sigma_px / down, texts.is_empty())
        else {
            return;
        };
        if !texts.is_empty() {
            let r = &self.data.fx.regions[region];
            let mask = raster_text_mask(
                crate::scene::Sink::fonts(&self.tess),
                &texts,
                r.bounds,
                self.ppp,
                down,
                r.px,
            );
            self.data.fx.regions[region].mask = mask;
        }
        let dst = own.translate(sh.offset);
        let px = self.data.fx.regions[region].px;
        self.restore(start_clip, start_alpha);
        self.push_composite(
            region,
            CompositeInstance {
                min: [dst.min.x, dst.min.y],
                max: [dst.max.x, dst.max.y],
                uv: [0.0, 0.0, px[0] as f32, px[1] as f32],
                color: pack(sh.color),
                factor: 1.0,
                mode: 1,
                _pad: 0,
            },
        );
    }

    /// 离屏透明组：组内图元（颜色除回 opacity）画进图集，合成时整体乘 opacity。组里有 egui 形状（文字、图片）时
    /// 不做（返回 `false`，按逐颜料画）。
    fn offscreen_group(&mut self, opacity: f32, group: &[Prim]) -> bool {
        if group.iter().any(|p| matches!(p, Prim::Shape(_))) {
            return false;
        }
        let start_clip = self.clip;
        let members: Vec<usize> = (0..group.len()).collect();
        let items = self.capture(group, &members, 1.0 / opacity);
        let bounds = self.fx_bounds(items.clone()).expand(1.0);
        let end = (self.clip, self.alpha);
        let Some(region) = self.region(bounds, 1.0, items, 0.0) else {
            return false;
        };
        let r = &self.data.fx.regions[region];
        let dst = r.bounds;
        let px = r.px;
        self.clip = start_clip;
        self.push_composite(
            region,
            CompositeInstance {
                min: [dst.min.x, dst.min.y],
                max: [dst.max.x, dst.max.y],
                uv: [0.0, 0.0, px[0] as f32, px[1] as f32],
                color: 0,
                factor: opacity,
                mode: 0,
                _pad: 0,
            },
        );
        self.restore(end.0, end.1);
        true
    }

    /// 编译结束：区域内容并到 `items` 末尾。
    pub(super) fn finish_fx(&mut self) {
        let base = self.data.items.len();
        let items = std::mem::take(&mut self.data.fx.items);
        self.data.items.extend(items);
        self.data.fx.base = base;
        for r in &mut self.data.fx.regions {
            r.items = r.items.start + base..r.items.end + base;
        }
    }
}

/// 把文字形状按字体图集光栅成遮罩（alpha，区域像素；`scale` = 每逻辑像素的区域像素数）。
fn raster_text_mask(
    fonts: &dyn crate::text::Fonts,
    texts: &[(Rect, TextShape)],
    bounds: Rect,
    ppp: f32,
    down: f32,
    px: [u32; 2],
) -> Option<Vec<u8>> {
    let scale = ppp / down;
    let mut out = vec![0f32; px[0] as usize * px[1] as usize];
    let mut ok = false;
    fonts.with_font_atlas(&mut |img| {
        ok = true;
        let size = img.size;
        let mut tess = egui::epaint::Tessellator::new(
            ppp,
            egui::epaint::TessellationOptions::default(),
            size,
            Vec::new(),
        );
        for (clip, t) in texts {
            let mut mesh = Mesh::default();
            tess.tessellate_text(t, &mut mesh);
            raster_mesh(&mesh, img, *clip, bounds, scale, px, &mut out);
        }
    });
    ok.then(|| out.iter().map(|a| (a * 255.0 + 0.5) as u8).collect())
}

/// 光栅一块带字体图集 UV 的网格（像素中心取样，图集双线性取样），按 over 累积 alpha。
fn raster_mesh(
    mesh: &Mesh,
    img: &egui::ColorImage,
    clip: Rect,
    bounds: Rect,
    scale: f32,
    px: [u32; 2],
    out: &mut [f32],
) {
    let [tw, th] = img.size;
    let sample = |u: f32, v: f32| -> f32 {
        let x = u * tw as f32 - 0.5;
        let y = v * th as f32 - 0.5;
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let at = |xi: f32, yi: f32| -> f32 {
            if xi < 0.0 || yi < 0.0 || xi >= tw as f32 || yi >= th as f32 {
                return 0.0;
            }
            f32::from(img.pixels[yi as usize * tw + xi as usize].a()) / 255.0
        };
        let a = at(x0, y0) * (1.0 - fx) + at(x0 + 1.0, y0) * fx;
        let b = at(x0, y0 + 1.0) * (1.0 - fx) + at(x0 + 1.0, y0 + 1.0) * fx;
        a * (1.0 - fy) + b * fy
    };
    let to_px = |p: Pos2| ((p - bounds.min) * scale).to_pos2();
    let clip_px = Rect::from_min_max(to_px(clip.min), to_px(clip.max));
    for tri in mesh.indices.chunks_exact(3) {
        let v = [
            &mesh.vertices[tri[0] as usize],
            &mesh.vertices[tri[1] as usize],
            &mesh.vertices[tri[2] as usize],
        ];
        let p = [to_px(v[0].pos), to_px(v[1].pos), to_px(v[2].pos)];
        let area = (p[1] - p[0]).x * (p[2] - p[0]).y - (p[1] - p[0]).y * (p[2] - p[0]).x;
        if area.abs() < 1e-6 {
            continue;
        }
        let mut bb = Rect::from_points(&p).intersect(clip_px);
        bb = bb.intersect(Rect::from_min_size(
            Pos2::ZERO,
            Vec2::new(px[0] as f32, px[1] as f32),
        ));
        if !bb.is_positive() {
            continue;
        }
        let (x0, x1) = (bb.min.x.floor() as u32, (bb.max.x.ceil() as u32).min(px[0]));
        let (y0, y1) = (bb.min.y.floor() as u32, (bb.max.y.ceil() as u32).min(px[1]));
        for y in y0..y1 {
            for x in x0..x1 {
                let c = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((p[1] - c).x * (p[2] - c).y - (p[1] - c).y * (p[2] - c).x) / area;
                let w1 = ((p[2] - c).x * (p[0] - c).y - (p[2] - c).y * (p[0] - c).x) / area;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let u = v[0].uv.x * w0 + v[1].uv.x * w1 + v[2].uv.x * w2;
                let t = v[0].uv.y * w0 + v[1].uv.y * w1 + v[2].uv.y * w2;
                let ca = f32::from(v[0].color.a()) / 255.0;
                let a = sample(u, t) * ca;
                let o = &mut out[y as usize * px[0] as usize + x as usize];
                *o = a + *o * (1.0 - a);
            }
        }
    }
}

/// 效果图集的纹理 A、B（[`FxAtlas::tex`]）：预算回收时整个丢掉，下次要画之前按同样的尺寸重新分配、重画。
#[derive(Clone)]
struct AtlasTex {
    /// 纹理 A（内容、纵向模糊的目标；合成从它取样）。
    a: wgpu::Texture,
    /// A 的视图。
    a_view: wgpu::TextureView,
    /// B 的视图（横向模糊的目标）。
    b_view: wgpu::TextureView,
    /// 纹理 A 的 bind group（合成、纵向模糊取样）。
    a_bind: wgpu::BindGroup,
    /// 纹理 B 的 bind group（纵向模糊取样）。
    b_bind: wgpu::BindGroup,
    /// 纹理 B（只为持有）。
    _b: wgpu::Texture,
}

impl AtlasTex {
    /// 分配 `size` 大小的 A、B 两张纹理与它们的 bind group。
    ///
    /// 例：`AtlasTex::new(device, [512, 256], Bgra8Unorm, layout, sampler)` → 两张 512×256 的纹理（共 1 MiB）。
    fn new(
        device: &wgpu::Device,
        size: [u32; 2],
        format: wgpu::TextureFormat,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
    ) -> AtlasTex {
        let texture = |label: &str| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let a = texture("eguichart fx atlas A");
        let b = texture("eguichart fx atlas B");
        let a_view = a.create_view(&Default::default());
        let b_view = b.create_view(&Default::default());
        let bind = |view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("eguichart fx atlas"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                ],
            })
        };
        AtlasTex {
            a_bind: bind(&a_view),
            b_bind: bind(&b_view),
            a,
            a_view,
            b_view,
            _b: b,
        }
    }
}

/// 上传后的效果图集（[`GpuScene`] 持有）。
pub(super) struct FxAtlas {
    ppp: f32,
    /// 纹理 A、B；被预算回收（[`FxAtlas::evict`]）时为 `None`，`ensure` / `encode` 前重新分配。
    tex: Mutex<Option<AtlasTex>>,
    /// 重新分配 A、B 用：纹理格式、bind group 布局与取样器。
    format: wgpu::TextureFormat,
    /// 同上：bind group 布局。
    layout: wgpu::BindGroupLayout,
    /// 同上：取样器。
    sampler: wgpu::Sampler,
    /// 最近一次用到它的预算时钟（[`super::scene::CacheBudget`] 按它挑最久没用的回收）。
    pub(super) last: std::sync::atomic::AtomicU64,
    /// 最近一次用到它的帧序号（这一帧、上一帧用过的不回收）。
    pub(super) epoch: std::sync::atomic::AtomicU64,
    /// 被回收过几次（诊断、探针）。
    pub(super) evictions: AtomicUsize,
    /// 文字遮罩（复制进 A）。
    masks: Option<(wgpu::Texture, Vec<[u32; 4]>)>,
    /// 每块的内容视图（统一变量 + bind group）与位置（像素）。
    regions: Vec<(wgpu::Buffer, wgpu::BindGroup, [u32; 2])>,
    region_data: Vec<FxRegion>,
    blur_view: wgpu::BindGroup,
    _blur_uniform: wgpu::Buffer,
    blurs_h: Option<wgpu::Buffer>,
    blurs_v: Option<wgpu::Buffer>,
    blur_count: u32,
    size: [u32; 2],
    /// 图集已画好。
    valid: AtomicBool,
    /// 画图集时持有（`prepare` 串行；画的过程中 `draw_with` 要读 `valid`，所以不用同一把锁）。
    busy: Mutex<()>,
    /// 每块是否放进了图集。
    placed: Vec<bool>,
    /// 画过几次（测试：没有效果时为 0，静止帧不重画）。
    pub(super) renders: AtomicUsize,
}

/// 开一个画进效果图集的 pass（`clear`：先清成透明）。
fn fx_pass<'e>(
    encoder: &'e mut wgpu::CommandEncoder,
    label: &str,
    view: &wgpu::TextureView,
    clear: bool,
) -> wgpu::RenderPass<'e> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some(label),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: if clear {
                    wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                } else {
                    wgpu::LoadOp::Load
                },
                store: wgpu::StoreOp::Store,
            },
        })],
        depth_stencil_attachment: None,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    })
}

/// 一张图的效果图集（A、B、文字遮罩 C 合计）最多占用的字节（§2.20）。放不下的块：透明组直接画（逐颜料
/// opacity，与图集不可用时相同），阴影不画。之前图集按需长到 8192²，两张约 512 MB，且随场景常驻。
pub const FX_ATLAS_BYTES_MAX: u64 = 96 << 20;

/// 架子装箱（行高取该行最高的块）；超出 `max` 边长、或让图集面积超过 `max_area` 像素的块放不下（`None`）。
fn shelf_pack(sizes: &[[u32; 2]], max: u32, max_area: u64) -> (Vec<Option<[u32; 2]>>, [u32; 2]) {
    let area: u64 = sizes
        .iter()
        .map(|s| u64::from(s[0] + 2) * u64::from(s[1] + 2))
        .sum();
    let width = sizes
        .iter()
        .map(|s| s[0] + 2)
        .max()
        .unwrap_or(1)
        .max((area as f64).sqrt().ceil() as u32)
        .min(max);
    let (mut x, mut y, mut row) = (0u32, 0u32, 0u32);
    let mut used = [1u32, 1u32];
    let mut out = Vec::with_capacity(sizes.len());
    for s in sizes {
        let (w, h) = (s[0] + 2, s[1] + 2);
        if w > width {
            out.push(None);
            continue;
        }
        let (mut cx, mut cy, mut crow) = (x, y, row);
        if cx + w > width {
            cx = 0;
            cy += crow;
            crow = 0;
        }
        if cy + h > max {
            out.push(None);
            continue;
        }
        let next = [used[0].max(cx + w), used[1].max(cy + crow.max(h))];
        if u64::from(next[0]) * u64::from(next[1]) > max_area {
            out.push(None);
            continue;
        }
        out.push(Some([cx + 1, cy + 1]));
        (x, y, row) = (cx + w, cy, crow.max(h));
        used = next;
    }
    (out, used)
}

impl FxAtlas {
    /// 上传（后台）：装箱、分配图集、建每块的视图统一变量；`composites` 的 uv 加上块的位置（放不下的块的合成
    /// 实例标成无效：区域为 `u32::MAX`）。没有离屏块时 `None`。
    pub(super) fn upload(
        gpu: &ChartGpu,
        fx: &mut FxData,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        ppp: f32,
    ) -> Option<FxAtlas> {
        if fx.regions.is_empty() {
            return None;
        }
        let device = &gpu.device;
        let max = device.limits().max_texture_dimension_2d.min(8192);
        let sizes: Vec<[u32; 2]> = fx.regions.iter().map(|r| r.px).collect();
        let textures = if fx.regions.iter().any(|r| r.mask.is_some()) {
            3
        } else {
            2
        };
        let (pos, size) = shelf_pack(&sizes, max, FX_ATLAS_BYTES_MAX / (4 * textures));
        // 一块都放不下时图集是 1×1（只为让合成按区域回退：透明组直接画、阴影不画）。
        for (inst, region) in fx.composites.iter_mut().zip(&fx.composite_region) {
            if let Some(o) = pos.get(*region as usize).copied().flatten() {
                inst.uv[0] += o[0] as f32;
                inst.uv[1] += o[1] as f32;
                inst.uv[2] += o[0] as f32;
                inst.uv[3] += o[1] as f32;
            }
        }
        let texture = |label: &str, usage: wgpu::TextureUsages| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: gpu.target_format,
                usage,
                view_formats: &[],
            })
        };
        let tex = AtlasTex::new(device, size, gpu.target_format, layout, sampler);
        let mut regions = Vec::with_capacity(fx.regions.len());
        let (mut blurs_h, mut blurs_v) = (Vec::new(), Vec::new());
        let mut mask_rects = Vec::new();
        let mut mask_px: Vec<(usize, [u32; 2])> = Vec::new();
        for (i, r) in fx.regions.iter().enumerate() {
            let o = pos[i].unwrap_or([0, 0]);
            let rp = ppp / r.down;
            let view = ViewUniform {
                screen_points: [size[0] as f32 / rp, size[1] as f32 / rp],
                ppp: rp,
                _pad: 0.0,
                translate: [
                    o[0] as f32 / rp - r.bounds.min.x,
                    o[1] as f32 / rp - r.bounds.min.y,
                ],
                scale: [1.0, 1.0],
            };
            let (buf, bg) = gpu.view_bind_group(view);
            regions.push((buf, bg, o));
            if pos[i].is_none() {
                continue;
            }
            if r.sigma > 0.0 {
                let min = [o[0] as f32, o[1] as f32];
                let max = [(o[0] + r.px[0]) as f32, (o[1] + r.px[1]) as f32];
                for (list, dir) in [(&mut blurs_h, 0), (&mut blurs_v, 1)] {
                    list.push(BlurInstance {
                        min,
                        max,
                        sigma: r.sigma,
                        dir,
                        _pad: [0; 2],
                    });
                }
            }
            if r.mask.is_some() {
                mask_px.push((i, o));
            }
        }
        // 文字遮罩：写进 C（与 A 同格式，RGBA 都是 alpha），prepare 里复制进 A。
        let masks = (!mask_px.is_empty()).then(|| {
            let c = texture(
                "eguichart fx text masks",
                wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
            );
            for (i, o) in &mask_px {
                let r = &fx.regions[*i];
                let Some(m) = &r.mask else { continue };
                let bytes: Vec<u8> = m.iter().flat_map(|a| [*a; 4]).collect();
                gpu.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &c,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: o[0],
                            y: o[1],
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(r.px[0] * 4),
                        rows_per_image: Some(r.px[1]),
                    },
                    wgpu::Extent3d {
                        width: r.px[0],
                        height: r.px[1],
                        depth_or_array_layers: 1,
                    },
                );
                mask_rects.push([o[0], o[1], r.px[0], r.px[1]]);
            }
            (c, std::mem::take(&mut mask_rects))
        });
        let blur_uniform_value = ViewUniform::identity([size[0] as f32, size[1] as f32], 1.0);
        let (blur_uniform, blur_view) = gpu.view_bind_group(blur_uniform_value);
        let buffer = |label: &str, list: &[BlurInstance]| {
            use wgpu::util::DeviceExt;
            (!list.is_empty()).then(|| {
                device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                    label: Some(label),
                    contents: bytemuck::cast_slice(list),
                    usage: wgpu::BufferUsages::VERTEX,
                })
            })
        };
        Some(FxAtlas {
            ppp,
            tex: Mutex::new(Some(tex)),
            format: gpu.target_format,
            layout: layout.clone(),
            sampler: sampler.clone(),
            last: Default::default(),
            epoch: Default::default(),
            evictions: AtomicUsize::new(0),
            masks,
            regions,
            region_data: fx.regions.clone(),
            placed: pos.iter().map(Option::is_some).collect(),
            blur_view,
            _blur_uniform: blur_uniform,
            blurs_h: buffer("eguichart fx blur h", &blurs_h),
            blurs_v: buffer("eguichart fx blur v", &blurs_v),
            blur_count: blurs_h.len() as u32,
            size,
            valid: AtomicBool::new(false),
            busy: Mutex::new(()),
            renders: AtomicUsize::new(0),
        })
    }

    /// 图集内容是否可用（`paint` 里查：不可用时阴影不画、透明组直接画内容）。
    pub(super) fn is_valid(&self) -> bool {
        self.valid.load(Ordering::Acquire)
    }

    /// 区域内容的绘制范围（回退时直接画）。
    pub(super) fn region_items(&self, region: usize) -> Option<Range<usize>> {
        self.region_data.get(region).map(|r| r.items.clone())
    }

    /// 区域是透明组（不模糊）。
    pub(super) fn is_group(&self, region: usize) -> bool {
        self.region_data.get(region).is_some_and(|r| r.sigma <= 0.0)
    }

    /// 画图集（`prepare` 里调用；已画好、或 ppp / 拉伸与上传时不同时什么也不做）。返回图集是否可用。
    pub(super) fn ensure(
        &self,
        scene: &GpuScene,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        ppp: f32,
        scale: Vec2,
    ) -> bool {
        let _busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        if self.valid.load(Ordering::Acquire) {
            return true;
        }
        if ppp != self.ppp || scale != Vec2::splat(1.0) {
            return false;
        }
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("eguichart fx"),
        });
        let t = self.resident_tex(device);
        self.record(scene, &mut encoder, ppp, &t);
        queue.submit([encoder.finish()]);
        self.renders.fetch_add(1, Ordering::Relaxed);
        self.valid.store(true, Ordering::Release);
        true
    }

    /// 动画场景：每次插值之后在帧的 encoder 里重画图集（`ScenePaint::prepare`）。ppp / 拉伸与上传时不同时不画
    /// （图集不可用，阴影不画、透明组直接画内容）。
    pub(super) fn encode(
        &self,
        scene: &GpuScene,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        ppp: f32,
        scale: Vec2,
    ) {
        let _busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        if ppp != self.ppp || scale != Vec2::splat(1.0) {
            self.valid.store(false, Ordering::Release);
            return;
        }
        let t = self.resident_tex(device);
        self.record(scene, encoder, ppp, &t);
        self.renders.fetch_add(1, Ordering::Relaxed);
        self.valid.store(true, Ordering::Release);
    }

    /// 被回收之后重新分配 A、B（同样的尺寸、格式；内容由调用方接着重画）。
    ///
    /// 例：回收后又滚回来的图 → `prepare` 里 `ensure` → `realloc` + 重画一次图集。
    fn realloc(&self, device: &wgpu::Device) -> AtlasTex {
        AtlasTex::new(device, self.size, self.format, &self.layout, &self.sampler)
    }

    /// 在显存里的 A、B（被回收过就先重新分配）；返回句柄的副本，画的时候不持有锁（内容里的绘制可能要读
    /// [`FxAtlas::atlas_bind`]）。
    ///
    /// 例：没被回收 → 现有纹理的句柄；回收过 → 新分配的两张纹理（内容待画）。
    fn resident_tex(&self, device: &wgpu::Device) -> AtlasTex {
        self.tex
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get_or_insert_with(|| self.realloc(device))
            .clone()
    }

    /// 预算回收：`recent(帧序号)` 为假（这一帧、上一帧都没用过）时丢掉 A、B，返回释放的字节数。
    /// 文字遮罩 C 留着（重画要从它复制，内容只在上传时有）。
    ///
    /// 例：滚出视口两帧以上的带阴影的图 → 释放 2 × 宽 × 高 × 4 字节；正在显示的图 → 0。
    pub(super) fn evict(&self, recent: impl Fn(u64) -> bool) -> u64 {
        // 与 `ensure` / `encode` 互斥：持有 `busy` 再看是否最近用过，`prepare` 先记下使用再拿 `busy`，
        // 所以一张这一帧要画的图集不会在 `prepare` 与 `paint` 之间被回收。
        let _busy = self.busy.lock().unwrap_or_else(|e| e.into_inner());
        if recent(self.epoch.load(Ordering::Relaxed)) {
            return 0;
        }
        let mut tex = self.tex.lock().unwrap_or_else(|e| e.into_inner());
        if tex.take().is_none() {
            return 0;
        }
        self.valid.store(false, Ordering::Release);
        self.evictions.fetch_add(1, Ordering::Relaxed);
        self.tex_bytes()
    }

    /// A、B 是否在显存里（没被回收）。
    pub(super) fn resident(&self) -> bool {
        self.tex.lock().unwrap_or_else(|e| e.into_inner()).is_some()
    }

    /// 合成取样用的纹理 A 的 bind group（被回收时 `None`；那时 `is_valid` 也是假，合成不走图集）。
    pub(super) fn atlas_bind(&self) -> Option<wgpu::BindGroup> {
        self.tex
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_ref()
            .map(|t| t.a_bind.clone())
    }

    /// A、B 两张纹理的字节数。
    fn tex_bytes(&self) -> u64 {
        u64::from(self.size[0]) * u64::from(self.size[1]) * 4 * 2
    }

    /// 记录画图集的 pass（内容 → A，文字遮罩 C → A，横向模糊 A → B，纵向模糊 B → A）。
    fn record(&self, scene: &GpuScene, encoder: &mut wgpu::CommandEncoder, ppp: f32, t: &AtlasTex) {
        {
            let mut pass = fx_pass(encoder, "eguichart fx content", &t.a_view, true);
            for (i, r) in self.region_data.iter().enumerate() {
                let (_, bind, o) = &self.regions[i];
                let rp = ppp / r.down;
                let clip = Rect::from_min_size(
                    Pos2::new(o[0] as f32, o[1] as f32) / rp,
                    Vec2::new(r.px[0] as f32, r.px[1] as f32) / rp,
                );
                let view = ViewUniform {
                    screen_points: [self.size[0] as f32 / rp, self.size[1] as f32 / rp],
                    ppp: rp,
                    _pad: 0.0,
                    translate: [
                        o[0] as f32 / rp - r.bounds.min.x,
                        o[1] as f32 / rp - r.bounds.min.y,
                    ],
                    scale: [1.0, 1.0],
                };
                scene.draw_with(
                    &mut pass,
                    r.items.clone(),
                    &view,
                    clip,
                    self.size,
                    bind,
                    None,
                );
            }
        }
        if let Some((c, rects)) = &self.masks {
            for [x, y, w, h] in rects {
                let at = |t| wgpu::TexelCopyTextureInfo {
                    texture: t,
                    mip_level: 0,
                    origin: wgpu::Origin3d { x: *x, y: *y, z: 0 },
                    aspect: wgpu::TextureAspect::All,
                };
                encoder.copy_texture_to_texture(
                    at(c),
                    at(&t.a),
                    wgpu::Extent3d {
                        width: *w,
                        height: *h,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        if self.blur_count > 0 {
            let blur = &scene.fx_blur;
            {
                let mut pass = fx_pass(encoder, "eguichart fx blur h", &t.b_view, true);
                pass.set_pipeline(blur);
                pass.set_bind_group(0, &self.blur_view, &[]);
                pass.set_bind_group(1, &t.a_bind, &[]);
                if let Some(b) = &self.blurs_h {
                    pass.set_vertex_buffer(0, b.slice(..));
                }
                pass.draw(0..6, 0..self.blur_count);
            }
            {
                let mut pass = fx_pass(encoder, "eguichart fx blur v", &t.a_view, false);
                pass.set_pipeline(blur);
                pass.set_bind_group(0, &self.blur_view, &[]);
                pass.set_bind_group(1, &t.b_bind, &[]);
                if let Some(b) = &self.blurs_v {
                    pass.set_vertex_buffer(0, b.slice(..));
                }
                pass.draw(0..6, 0..self.blur_count);
            }
        }
    }

    /// 图集现在占用的纹理字节数（A、B 被回收后只剩文字遮罩 C）。
    pub(super) fn bytes(&self) -> u64 {
        let one = u64::from(self.size[0]) * u64::from(self.size[1]) * 4;
        let masks = if self.masks.is_some() { one } else { 0 };
        masks + if self.resident() { self.tex_bytes() } else { 0 }
    }
}

/// 一次合成怎么画。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CompositeKind {
    /// 贴图集。
    Atlas,
    /// 图集不可用的透明组：直接画内容（逐颜料的 opacity，与 CPU 路径相同）。
    Direct,
    /// 图集不可用的阴影：不画。
    Skip,
}

impl FxAtlas {
    /// 区域 `region` 的合成怎么画（`atlas_ok`：这一帧图集可用）。
    pub(super) fn composite_kind(&self, region: usize, atlas_ok: bool) -> CompositeKind {
        if atlas_ok && self.placed.get(region).copied().unwrap_or(false) {
            CompositeKind::Atlas
        } else if self.is_group(region) {
            CompositeKind::Direct
        } else {
            CompositeKind::Skip
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shelf_pack_keeps_the_atlas_under_the_area_cap() {
        // 40 块 1000² 的区域（不封顶时约 8000 × 5000，两张图集 ~320 MB）。
        let sizes = vec![[1000u32, 1000u32]; 40];
        let cap = FX_ATLAS_BYTES_MAX / 8;
        let (pos, size) = shelf_pack(&sizes, 8192, cap);
        assert!(u64::from(size[0]) * u64::from(size[1]) <= cap, "{size:?}");
        let placed = pos.iter().filter(|p| p.is_some()).count();
        assert!(placed > 0 && placed < 40, "{placed}");
        // 不重叠。
        let rects: Vec<_> = pos.iter().flatten().collect();
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                let overlap_x = a[0] < b[0] + 1000 && b[0] < a[0] + 1000;
                let overlap_y = a[1] < b[1] + 1000 && b[1] < a[1] + 1000;
                assert!(!(overlap_x && overlap_y), "{a:?} {b:?}");
            }
        }
        // 没有面积上限时全部放下（行为与之前相同）。
        let (pos, _) = shelf_pack(&sizes, 8192, u64::MAX);
        assert!(pos.iter().all(Option::is_some));
    }
}
