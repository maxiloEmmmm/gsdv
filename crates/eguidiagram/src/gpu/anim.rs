//! GPU 过渡与循环动效（`docs/vizgpu-design.md` 第三轮）。思路同 eguichart 的 P6（`eguichart::gpu::anim`）：后台把
//! 起点 / 终点各编译一次、按实例下标配对，连同每实例的记录与缓动 LUT 上传；UI 线程每帧只写时间、派发 vizgpu
//! `anim_mix`，用各图元 pipeline 的动画变体画。
//!
//! - 过渡：[`build`] 用 [`CompileOpts::stable`] 编译 `tween.from` 与 `tween.to`（同一份流动），[`pair`] 比对两份结构
//!   （每种实例数、每个图元的实例区间、元素号、绘制表），每个实例的记录取它所属图元的 [`Track`]。结构对不上的图元
//!   改成交叉淡化（[`crossfade`]：起点图元与终点图元各留一份、各自静止、一个淡出一个淡入）后重编；还对不上就
//!   返回错误，宿主这次过渡走 CPU 逐帧路径。
//! - 循环动效：环的起止实例（[`super::compile::PulseData`]）+ 循环记录（vizgpu `fx::LOOP` / `fx::ALTERNATE`），
//!   每帧按循环时间派发（[`PulseBuffers`]）。环用自己的槽表（全是恒等样式，拖动槽与场景同步平移），选中 / 悬停
//!   不改环的外观，拖动时环跟着节点走。

use super::compile::{CompileOpts, KINDS, Kind, SLOT_DRAG, SLOTS, SceneData, compile_with};
use super::scene::{GpuScene, Part};
use crate::style::Style;
use std::sync::Mutex;
use std::time::{Duration, Instant};
use vizgpu::anim::{MixParams, REC_FLOATS, ease_row, fx, word};
use vizgpu::state::{self, SlotStyle};
use vizgpu::wgpu;
use vizgpu::wgpu::util::DeviceExt;
use vizgpu::{PipelineKind, VizGpu};
use vizshape::geom::Geometry;
use vizshape::motion::Ease;
use vizshape::tween::{Track, Tween};

/// 一条动画记录（`anim_mix.wgsl` 的 `rec`）：延迟、时长、缓动行、效果字、透明度起止，其余为 0。
pub type Rec = [f32; REC_FLOATS];

/// 每种实例（[`Kind::index`] 顺序）的 32 位字数与每个字的插值类型。
pub const LAYOUT: [(u32, &[u32]); KINDS] = [
    // egui Vertex：pos(2) uv(2，都是 WHITE_UV) color
    (
        5,
        &[word::LERP, word::LERP, word::END, word::END, word::COLOR],
    ),
    // RectInstance：min(2) max(2) radius(4) stroke_width fill stroke paint
    (
        12,
        &[
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::COLOR,
            word::COLOR,
            word::END,
        ],
    ),
    // PointInstance：center(2) radius stroke_width fill stroke shape
    (
        7,
        &[
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::COLOR,
            word::COLOR,
            word::END,
        ],
    ),
    // SegmentInstance：a(2) b(2) prev(2) next(2) width color flags paint（着色器虚线的 s0，插值）
    (
        12,
        &[
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::COLOR,
            word::END,
            word::LERP,
        ],
    ),
    // 文字底色：同矩形
    (
        12,
        &[
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::LERP,
            word::COLOR,
            word::COLOR,
            word::END,
        ],
    ),
    // GlyphVertex：pos(2) uv(2，两份编译的图集不同，取终点的) color paint
    (
        6,
        &[
            word::LERP,
            word::LERP,
            word::END,
            word::END,
            word::COLOR,
            word::END,
        ],
    ),
];

/// 每种实例画用的 pipeline 种类（[`Kind::index`] 顺序）。
const PIPELINES: [PipelineKind; KINDS] = [
    PipelineKind::Mesh,
    PipelineKind::Rects,
    PipelineKind::Points,
    PipelineKind::Segments,
    PipelineKind::Rects,
    PipelineKind::Glyphs,
];

/// 一段过渡最多占用的 GPU buffer 字节（起点 + 终点副本 + 记录 + 效果，约为实例字节的 3～4 倍）；超出时这次过渡
/// 走 CPU 逐帧路径。
pub const ANIM_BYTE_BUDGET: u64 = 256 << 20;

/// 缓动 LUT：每种缓动一行（相同的共用）。
#[derive(Debug, Clone, Default)]
pub struct Lut {
    /// 已有的缓动（行号 = 下标）。
    eases: Vec<Ease>,
    /// LUT 数据（每行 [`vizgpu::anim::LUT_SIZE`] 格）。
    pub data: Vec<f32>,
}

impl Lut {
    /// 缓动的行号（第一次见到时采样一行）。示例：`row(Linear)` -> `0.0`，再来一次 -> `0.0`。
    pub fn row(&mut self, e: Ease) -> f32 {
        if let Some(i) = self.eases.iter().position(|x| *x == e) {
            return i as f32;
        }
        self.eases.push(e);
        self.data.extend(ease_row(|x| e.at(x)));
        (self.eases.len() - 1) as f32
    }
}

/// 配对好的过渡数据（CPU 侧）：每种实例的起点（32 位字）与记录、缓动 LUT。
#[derive(Debug, Clone, Default)]
pub struct AnimData {
    /// 起点实例（按 [`LAYOUT`] 的字）。
    pub from: [Vec<u32>; KINDS],
    /// 每个实例的记录。
    pub recs: [Vec<Rec>; KINDS],
    /// 缓动 LUT。
    pub lut: Lut,
    /// 总时长（毫秒）。
    pub total: f32,
}

/// 两份编译结构对不上的地方。
#[derive(Debug, Clone, PartialEq)]
pub enum Mismatch {
    /// 这些图元的实例数不同（可以交叉淡化）。
    Prims(Vec<usize>),
    /// 别的差异（元素号、绘制表）：整次过渡不能在 GPU 上配对。
    Global(String),
}

/// 一份编译的每种实例按 [`LAYOUT`] 的 32 位字（终点副本、测试）。示例：2 个点 -> `[.., 14 个字, ..]`。
pub fn to_words(d: &SceneData) -> [Vec<u32>; KINDS] {
    [
        bytemuck::cast_slice(&d.mesh.vertices).to_vec(),
        bytemuck::cast_slice(&d.rects).to_vec(),
        bytemuck::cast_slice(&d.points).to_vec(),
        bytemuck::cast_slice(&d.segments).to_vec(),
        bytemuck::cast_slice(&d.label_rects).to_vec(),
        bytemuck::cast_slice(&d.glyphs).to_vec(),
    ]
}

/// 每种实例的 inst 字（元素号 + 1）。
fn ids(d: &SceneData) -> [&[u32]; KINDS] {
    [
        &d.mesh_ids,
        &d.rect_ids,
        &d.point_ids,
        &d.segment_ids,
        &d.label_rect_ids,
        &d.glyph_ids,
    ]
}

/// 每个图元在一种实例里的实例数（`runs` 展开成 图元 → 个数）。示例：`[(0, 2), (3, 5)]` -> `{0: 2, 3: 3}`。
fn per_prim(runs: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut start = 0;
    runs.iter()
        .map(|&(p, end)| {
            let n = end - start;
            start = end;
            (p, n)
        })
        .collect()
}

/// 一条轨道的记录。示例：`delay 100, duration 300, alpha [0, 1]` -> `[100, 300, 行, 0, 0, 1, 0, …]`。
fn rec_of(t: &Track, lut: &mut Lut) -> Rec {
    let mut r = [0.0; REC_FLOATS];
    r[0] = t.delay.max(0.0);
    r[1] = t.duration.max(0.0);
    r[2] = lut.row(t.ease);
    r[4] = t.alpha[0];
    r[5] = t.alpha[1];
    r
}

/// 配对：两份结构稳定的编译按实例下标配对，记录取实例所属图元的轨道。结构不一致时返回 [`Mismatch`]。
///
/// 示例：节点从 (0,0) 移到 (100,0)，两份编译都是 1 个点实例 -> `from[2]` 是起点点实例的 7 个字，`recs[2][0]`
/// 是节点轨道的记录。
pub fn pair(from: &SceneData, to: &SceneData, tween: &Tween) -> Result<AnimData, Mismatch> {
    // 每种实例每个图元的实例数：不同的图元可以交叉淡化。
    let mut bad: Vec<usize> = Vec::new();
    for k in 0..KINDS {
        if from.runs[k] == to.runs[k] {
            continue;
        }
        let (a, b) = (per_prim(&from.runs[k]), per_prim(&to.runs[k]));
        let mut count = std::collections::HashMap::<u32, (u32, u32)>::new();
        for (p, n) in a {
            count.entry(p).or_default().0 = n;
        }
        for (p, n) in b {
            count.entry(p).or_default().1 = n;
        }
        bad.extend(
            count
                .into_iter()
                .filter(|(_, (x, y))| x != y)
                .map(|(p, _)| p as usize),
        );
    }
    if !bad.is_empty() {
        bad.sort_unstable();
        bad.dedup();
        return Err(Mismatch::Prims(bad));
    }
    if from.lens() != to.lens() {
        return Err(Mismatch::Global("instance counts".into()));
    }
    if ids(from) != ids(to) {
        return Err(Mismatch::Global("element ids".into()));
    }
    if from.draws != to.draws || from.mesh.indices.len() != to.mesh.indices.len() {
        return Err(Mismatch::Global("draw table".into()));
    }
    let mut out = AnimData {
        from: to_words(from),
        total: tween.total,
        ..AnimData::default()
    };
    // 不在任何轨道里的实例（越界）静止取终点。
    let mut still = [0.0; REC_FLOATS];
    still[1] = -1.0;
    for k in 0..KINDS {
        let n = from.lens()[k];
        let mut recs = Vec::with_capacity(n);
        let mut start = 0u32;
        for &(p, end) in &to.runs[k] {
            let r = match tween.tracks.get(p as usize) {
                Some(t) => rec_of(t, &mut out.lut),
                None => still,
            };
            recs.extend(std::iter::repeat_n(r, (end - start) as usize));
            start = end;
        }
        recs.resize(n, still);
        out.recs[k] = recs;
    }
    if out.lut.data.is_empty() {
        out.lut.row(Ease::Linear);
    }
    Ok(out)
}

/// 交叉淡化：`prims` 里的每个图元在两份几何里各换成两份——起点图元（静止、淡出）与终点图元（静止、淡入），
/// 于是两边结构一致。时序沿用原轨道。
///
/// 示例：图元 1 的结构对不上 -> 新的过渡有 `n + 1` 个图元，图元 1 是旧的（alpha `[a0, 0]`）、图元 2 是新的
/// （alpha `[0, a1]`）。
pub fn crossfade(tw: &Tween, prims: &[usize]) -> Tween {
    let mut from = Geometry {
        prims: Vec::with_capacity(tw.from.prims.len() + prims.len()),
        ..tw.from.clone_meta()
    };
    let mut to = Geometry {
        prims: Vec::with_capacity(tw.to.prims.len() + prims.len()),
        ..tw.to.clone_meta()
    };
    let mut tracks = Vec::with_capacity(tw.tracks.len() + prims.len());
    let mut bad = prims.iter().peekable();
    for (i, (a, b)) in tw.from.prims.iter().zip(&tw.to.prims).enumerate() {
        let t = tw.tracks.get(i).copied().unwrap_or(Track {
            delay: 0.0,
            duration: 0.0,
            ease: Ease::Linear,
            alpha: [1.0, 1.0],
            fields: vizshape::motion::Fields::NONE,
            leaving: false,
        });
        if bad.next_if(|&&p| p == i).is_some() {
            from.prims.push(a.clone());
            to.prims.push(a.clone());
            tracks.push(Track {
                alpha: [t.alpha[0], 0.0],
                ..t
            });
            from.prims.push(b.clone());
            to.prims.push(b.clone());
            tracks.push(Track {
                alpha: [0.0, t.alpha[1]],
                ..t
            });
        } else {
            from.prims.push(a.clone());
            to.prims.push(b.clone());
            tracks.push(t);
        }
    }
    Tween {
        from,
        to,
        tracks,
        total: tw.total,
    }
}

/// 几何除图元以外的部分（尺寸、曲线、主题、键、流动、动效、图例成员）。
trait CloneMeta {
    /// 示例：`g.clone_meta().prims.is_empty() -> true`、`width` 相同。
    fn clone_meta(&self) -> Geometry;
}

impl CloneMeta for Geometry {
    fn clone_meta(&self) -> Geometry {
        Geometry {
            width: self.width,
            height: self.height,
            prims: Vec::new(),
            curve: self.curve,
            edge_curves: self.edge_curves.clone(),
            theme: self.theme.clone(),
            theme_variables: self.theme_variables.clone(),
            keys: self.keys.clone(),
            flows: self.flows.clone(),
            pulses: self.pulses.clone(),
            motion: self.motion.clone(),
            legend: self.legend.clone(),
        }
    }
}

/// 过渡场景的构建统计（探针、关卡）。
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct BuildStats {
    /// 两份编译（含交叉淡化重编）的耗时。
    pub compile: Duration,
    /// 上传耗时。
    pub upload: Duration,
    /// 交叉淡化的图元数。
    pub crossfaded: usize,
}

/// 编译 + 配对 + 上传一个过渡场景（后台）。`scale` 是档位；结构对不上的图元交叉淡化后重编，仍对不上、超出
/// [`ANIM_BYTE_BUDGET`] 或设备的 storage 绑定上限时返回原因（这次过渡走 CPU）。
///
/// 示例：`build(ctx, &gpu, &tween, &style, 1.0, &styles)` -> `Ok((场景, 统计))`，`scene.is_tween()`。
pub fn build(
    ctx: &egui::Context,
    gpu: &VizGpu,
    tween: &Tween,
    style: &Style,
    scale: f32,
    styles: &[SlotStyle; SLOTS],
) -> Result<(GpuScene, BuildStats), String> {
    let t0 = Instant::now();
    let mut stats = BuildStats::default();
    let compile_pair = |tw: &Tween| {
        let opts = CompileOpts {
            stable: true,
            flows: Some(&tw.to.flows),
            pulses: false,
        };
        (
            compile_with(ctx, &tw.from, style, scale, opts),
            compile_with(ctx, &tw.to, style, scale, opts),
        )
    };
    let (mut a, mut b) = compile_pair(tween);
    let anim = match pair(&a, &b, tween) {
        Ok(x) => x,
        Err(Mismatch::Prims(bad)) => {
            stats.crossfaded = bad.len();
            let tw = crossfade(tween, &bad);
            (a, b) = compile_pair(&tw);
            pair(&a, &b, &tw).map_err(|m| format!("structure mismatch after crossfade: {m:?}"))?
        }
        Err(m) => return Err(format!("structure mismatch: {m:?}")),
    };
    stats.compile = t0.elapsed();
    let instance_bytes: u64 = a
        .lens()
        .iter()
        .zip(LAYOUT)
        .map(|(n, (stride, _))| *n as u64 * u64::from(stride) * 4)
        .sum();
    let largest = a
        .lens()
        .iter()
        .zip(LAYOUT)
        .map(|(n, (stride, _))| *n as u64 * u64::from(stride) * 4)
        .chain(anim.recs.iter().map(|r| (r.len() * REC_FLOATS * 4) as u64))
        .max()
        .unwrap_or(0);
    let estimate = instance_bytes * 3
        + anim
            .recs
            .iter()
            .map(|r| (r.len() * REC_FLOATS * 4) as u64)
            .sum::<u64>();
    if estimate > ANIM_BYTE_BUDGET {
        return Err(format!(
            "transition needs ~{estimate} B of GPU buffers (budget {ANIM_BYTE_BUDGET})"
        ));
    }
    let limit = gpu.device.limits().max_storage_buffer_binding_size;
    if largest > limit {
        return Err(format!(
            "instance buffer {largest} B > storage limit {limit} B"
        ));
    }
    let t1 = Instant::now();
    let scene = GpuScene::upload_with(gpu, b, styles, Some(anim));
    stats.upload = t1.elapsed();
    Ok((scene, stats))
}

/// 一组派发共用的参数 buffer：每种实例一格（按 uniform 偏移对齐），每帧只写一次（UI 线程的写入次数与种类数无关）。
pub(crate) struct ParamBlock {
    /// buffer（`UNIFORM | COPY_DST`）。
    buffer: wgpu::Buffer,
    /// 每格的字节数（设备的 uniform 偏移对齐，至少一份参数大）。
    align: u64,
}

impl ParamBlock {
    /// `slots` 格的参数 buffer。示例：6 种实例、对齐 256 -> 1536 B。
    fn new(gpu: &VizGpu, slots: usize) -> ParamBlock {
        let align = u64::from(gpu.device.limits().min_uniform_buffer_offset_alignment)
            .max(std::mem::size_of::<MixParams>() as u64);
        let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eguidiagram anim params"),
            size: align * slots.max(1) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ParamBlock { buffer, align }
    }

    /// 把这些派发在时刻 `ms` 的参数一次写进去。示例：两种实例 -> 一次 `write_buffer`。
    fn write<'a>(&self, queue: &wgpu::Queue, parts: impl Iterator<Item = &'a MixPart>, ms: f32) {
        let mut bytes = Vec::new();
        for m in parts {
            let at = (m.slot as u64 * self.align) as usize;
            let p = MixParams { time: ms, ..m.base };
            bytes.resize(at, 0);
            bytes.extend_from_slice(bytemuck::bytes_of(&p));
        }
        if !bytes.is_empty() {
            queue.write_buffer(&self.buffer, 0, &bytes);
        }
    }
}

/// 一种实例的 `anim_mix` 派发：参数格、bind group、片元效果 buffer。
pub(crate) struct MixPart {
    /// 在 [`ParamBlock`] 里的格号。
    slot: usize,
    /// bind group（起点、终点、记录、LUT、输出实例、输出效果）。
    bind: wgpu::BindGroup,
    /// 片元效果（动画 pipeline 的 buffer 1）。
    pub fx: wgpu::Buffer,
    /// 实例数。
    count: u32,
    /// 参数（时间之外）。
    base: MixParams,
    /// 上传的字节数。
    bytes: u64,
}

impl MixPart {
    /// 建一种实例的派发：`cur` 是绘制用的实例 buffer（`STORAGE`），`(from, to)` 是按 [`LAYOUT`] 的字，参数在
    /// `block` 的第 `slot` 格。
    ///
    /// 示例：3 个线段 -> `count 3`、`stride 12`。
    fn new(
        gpu: &VizGpu,
        cur: &wgpu::Buffer,
        (stride, types): (u32, &[u32]),
        (from, to): (&[u32], &[u32]),
        recs: &[Rec],
        lut: &wgpu::Buffer,
        (block, slot): (&ParamBlock, usize),
    ) -> MixPart {
        let device = &gpu.device;
        let count = recs.len() as u32;
        let init = |label: &str, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let from = init(
            "eguidiagram anim from",
            bytemuck::cast_slice(from),
            wgpu::BufferUsages::STORAGE,
        );
        let to = init(
            "eguidiagram anim to",
            bytemuck::cast_slice(to),
            wgpu::BufferUsages::STORAGE,
        );
        let rec = init(
            "eguidiagram anim rec",
            bytemuck::cast_slice(recs),
            wgpu::BufferUsages::STORAGE,
        );
        let fx = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("eguidiagram anim fx"),
            size: u64::from(count.max(1)) * 16,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::VERTEX,
            mapped_at_creation: false,
        });
        let mut t = [0u32; 16];
        t[..types.len()].copy_from_slice(types);
        let base = MixParams {
            time: 0.0,
            count,
            stride,
            kind: 0,
            types: t,
        };
        let (_, layout) = gpu.anim_mix();
        let params = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &block.buffer,
            offset: slot as u64 * block.align,
            size: wgpu::BufferSize::new(std::mem::size_of::<MixParams>() as u64),
        });
        let rest = [&from, &to, &rec, lut, cur, &fx];
        let mut entries = vec![wgpu::BindGroupEntry {
            binding: 0,
            resource: params,
        }];
        entries.extend(rest.iter().enumerate().map(|(i, b)| wgpu::BindGroupEntry {
            binding: i as u32 + 1,
            resource: b.as_entire_binding(),
        }));
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("eguidiagram anim mix"),
            layout: &layout,
            entries: &entries,
        });
        let bytes = from.size() + to.size() + rec.size() + fx.size() + block.align;
        MixPart {
            slot,
            bind,
            fx,
            count,
            base,
            bytes,
        }
    }

    /// 派发（参数已由 [`ParamBlock::write`] 写好；每 64 个实例一个工作组）。示例：100 个实例 -> 2 个工作组。
    fn dispatch(&self, pass: &mut wgpu::ComputePass<'_>) {
        pass.set_bind_group(0, &self.bind, &[]);
        let groups = self.count.div_ceil(64);
        pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
    }
}

/// 同一帧同一时刻只派发一次（一个场景一帧画在几处时）。返回这次要不要派发。
///
/// 示例：`(frame 3, 100 ms)` 第一次 -> `true`，再来一次 -> `false`；下一帧 -> `true`。
fn once(last: &Mutex<Option<(u64, u32)>>, frame: u64, ms: f32) -> bool {
    let mut l = last.lock().unwrap_or_else(|e| e.into_inner());
    if *l == Some((frame, ms.to_bits())) {
        return false;
    }
    *l = Some((frame, ms.to_bits()));
    true
}

/// 过渡场景的插值 buffer（随 [`GpuScene`] 共享）。
pub(crate) struct AnimBuffers {
    /// 每种实例的派发（没有这种实例时 `None`）。
    kinds: [Option<MixPart>; KINDS],
    /// 参数。
    params: ParamBlock,
    /// `anim_mix` 计算 pipeline。
    pipeline: wgpu::ComputePipeline,
    /// 每种实例的动画渲染 pipeline。
    pipelines: [wgpu::RenderPipeline; KINDS],
    /// 最后派发的（帧号，毫秒数位）。
    last: Mutex<Option<(u64, u32)>>,
    /// 总时长（毫秒）。
    pub total: f32,
    /// 上传的字节数。
    pub bytes: u64,
}

impl AnimBuffers {
    /// 上传（后台）：`parts` 是终点场景的实例 buffer（每帧被覆盖），`to` 是终点的字（另存一份）。
    ///
    /// 示例：`AnimBuffers::upload(gpu, &parts, pair(..)?, to_words(&to))`。
    pub fn upload(
        gpu: &VizGpu,
        parts: &[Option<Part>; KINDS],
        anim: AnimData,
        to: [Vec<u32>; KINDS],
    ) -> AnimBuffers {
        let (pipeline, _) = gpu.anim_mix();
        let lut = gpu
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguidiagram anim lut"),
                contents: bytemuck::cast_slice(&anim.lut.data),
                usage: wgpu::BufferUsages::STORAGE,
            });
        let params = ParamBlock::new(gpu, KINDS);
        let mut bytes = lut.size();
        let kinds: [Option<MixPart>; KINDS] = std::array::from_fn(|k| {
            let cur = parts[k].as_ref()?;
            if anim.recs[k].is_empty() {
                return None;
            }
            let m = MixPart::new(
                gpu,
                &cur.buffer,
                LAYOUT[k],
                (&anim.from[k], &to[k]),
                &anim.recs[k],
                &lut,
                (&params, k),
            );
            bytes += m.bytes;
            Some(m)
        });
        AnimBuffers {
            kinds,
            params,
            pipeline,
            pipelines: PIPELINES.map(|k| gpu.pipeline_anim(k)),
            last: Mutex::new(None),
            total: anim.total,
            bytes,
        }
    }

    /// 种类 `k` 的动画 pipeline 与效果 buffer（这种实例没有动画数据时 `None`）。
    ///
    /// 示例：过渡场景有线段 -> `part(3) == Some((线段动画 pipeline, 效果))`。
    pub fn part(&self, k: usize) -> Option<(&wgpu::RenderPipeline, &wgpu::Buffer)> {
        let m = self.kinds.get(k)?.as_ref()?;
        Some((&self.pipelines[k], &m.fx))
    }

    /// 按过渡时间插值（录进 `encoder`）。返回派发的种类数（同一帧同一时刻第二次 -> 0）。
    ///
    /// 示例：`dispatch(q, enc, 250.0, frame)` -> 各种实例插值到 250 ms。
    pub fn dispatch(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        ms: f32,
        frame: u64,
    ) -> usize {
        if !once(&self.last, frame, ms) {
            return 0;
        }
        self.params.write(queue, self.kinds.iter().flatten(), ms);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("eguidiagram anim mix"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        let mut n = 0;
        for m in self.kinds.iter().flatten() {
            m.dispatch(&mut pass);
            n += 1;
        }
        n
    }
}

/// 一组环（点或矩形）上传后的 buffer。
struct PulsePart {
    /// 绘制用的实例（`anim_mix` 输出）。
    cur: wgpu::Buffer,
    /// 派发。
    mix: MixPart,
    /// group 2（inst 字 = 节点元素号 + 1；槽表是环自己的）。
    state: wgpu::BindGroup,
    /// 动画渲染 pipeline。
    pipeline: wgpu::RenderPipeline,
}

/// 循环动效的 buffer（随 [`GpuScene`] 共享）。
pub(crate) struct PulseBuffers {
    /// 矩形环。
    rects: Option<PulsePart>,
    /// 点环。
    points: Option<PulsePart>,
    /// 参数（矩形环一格、点环一格）。
    params: ParamBlock,
    /// 环的槽表（全是恒等样式；拖动槽与场景同步平移）。
    slots: wgpu::Buffer,
    /// 环的槽表（CPU 副本）。
    slot_styles: Vec<SlotStyle>,
    /// `anim_mix` 计算 pipeline。
    pipeline: wgpu::ComputePipeline,
    /// 最后派发的（帧号，毫秒数位）。
    last: Mutex<Option<(u64, u32)>>,
    /// 上传的字节数。
    pub bytes: u64,
}

/// 环的槽表：每个槽四种状态都是恒等样式（选中 / 悬停不改环），拖动槽平移整个元素。
///
/// 示例：`pulse_slots(&styles)[SLOT_DRAG].zoom == ZOOM_MOVE_ALL`，其余槽 `zoom == 0`。
fn pulse_slots(styles: &[SlotStyle; SLOTS]) -> Vec<SlotStyle> {
    styles
        .iter()
        .map(|s| SlotStyle {
            st: [state::StateStyle::IDENTITY; 4],
            ..*s
        })
        .collect()
}

impl PulseBuffers {
    /// 上传（后台）：`shared` 是场景的元素记录、动态字、全局（环与节点同元素号：隐藏、拖动跟着节点）。
    ///
    /// 示例：3 个呼吸的圆节点 -> 一组 3 个点环。
    pub fn upload(
        gpu: &VizGpu,
        data: &super::compile::PulseData,
        shared: [&wgpu::Buffer; 3],
        styles: &[SlotStyle; SLOTS],
    ) -> PulseBuffers {
        let device = &gpu.device;
        let slot_styles = pulse_slots(styles);
        let slots = state::storage(
            device,
            "eguidiagram pulse slots",
            bytemuck::cast_slice(&slot_styles),
            true,
        );
        let mut lut = Lut::default();
        let mut bytes = 0u64;
        let recs = |rings: &[crate::pulse::Ring], lut: &mut Lut| -> Vec<Rec> {
            rings
                .iter()
                .map(|r| {
                    let mut x = [0.0; REC_FLOATS];
                    x[0] = r.delay;
                    x[1] = r.period.max(1.0);
                    x[2] = lut.row(r.ease);
                    x[3] = (fx::LOOP | if r.alternate { fx::ALTERNATE } else { 0 }) as f32;
                    x[4] = 1.0;
                    x[5] = 1.0;
                    x
                })
                .collect()
        };
        let rect_recs = recs(&data.rects.rings, &mut lut);
        let point_recs = recs(&data.points.rings, &mut lut);
        let lut_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("eguidiagram pulse lut"),
            contents: bytemuck::cast_slice(&lut.data),
            usage: wgpu::BufferUsages::STORAGE,
        });
        bytes += lut_buf.size();
        let params = ParamBlock::new(gpu, 2);
        let mut part = |set_from: &[u32],
                        set_to: &[u32],
                        ids: &[u32],
                        recs: &[Rec],
                        k: usize|
         -> Option<PulsePart> {
            if ids.is_empty() {
                return None;
            }
            let cur = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguidiagram pulse instances"),
                contents: bytemuck::cast_slice(set_to),
                usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::STORAGE,
            });
            let slot = usize::from(k == 2);
            let mix = MixPart::new(
                gpu,
                &cur,
                LAYOUT[k],
                (set_from, set_to),
                recs,
                &lut_buf,
                (&params, slot),
            );
            let inst = state::inst_buffer(gpu, ids);
            let [elems, dyn_buf, global] = shared;
            bytes += cur.size() + mix.bytes + inst.size();
            Some(PulsePart {
                state: state::bind(gpu, &inst, elems, dyn_buf, &slots, global),
                pipeline: gpu.pipeline_anim(PIPELINES[k]),
                cur,
                mix,
            })
        };
        let rects = part(
            bytemuck::cast_slice(&data.rects.from),
            bytemuck::cast_slice(&data.rects.to),
            &data.rects.ids,
            &rect_recs,
            1,
        );
        let points = part(
            bytemuck::cast_slice(&data.points.from),
            bytemuck::cast_slice(&data.points.to),
            &data.points.ids,
            &point_recs,
            2,
        );
        PulseBuffers {
            rects,
            points,
            params,
            slots,
            slot_styles,
            pipeline: gpu.anim_mix().0,
            last: Mutex::new(None),
            bytes,
        }
    }

    /// 拖动槽平移 `offset`（档位空间）。示例：拖动节点时与场景的拖动槽同步写。
    pub fn write_drag(&self, queue: &wgpu::Queue, offset: [f32; 2]) {
        let i = SLOT_DRAG as usize;
        let mut s = self.slot_styles[i];
        s.window = [1.0, 1.0, offset[0], offset[1]];
        queue.write_buffer(
            &self.slots,
            (i * std::mem::size_of::<SlotStyle>()) as u64,
            bytemuck::bytes_of(&s),
        );
    }

    /// 按循环时间插值（录进 `encoder`）。返回派发的组数。示例：点环与矩形环都有 -> `2`。
    pub fn dispatch(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        ms: f32,
        frame: u64,
    ) -> usize {
        if !once(&self.last, frame, ms) {
            return 0;
        }
        let parts = || [&self.rects, &self.points].into_iter().flatten();
        self.params.write(queue, parts().map(|p| &p.mix), ms);
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("eguidiagram pulse mix"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&self.pipeline);
        let mut n = 0;
        for p in parts() {
            p.mix.dispatch(&mut pass);
            n += 1;
        }
        n
    }

    /// 画一组环。示例：`draw(pass, Kind::PulsePoints, 0..3)` -> 3 个点实例。
    pub fn draw(&self, pass: &mut wgpu::RenderPass<'_>, kind: Kind, range: std::ops::Range<u32>) {
        let p = match kind {
            Kind::PulseRects => &self.rects,
            Kind::PulsePoints => &self.points,
            _ => return,
        };
        let Some(p) = p else { return };
        pass.set_pipeline(&p.pipeline);
        pass.set_bind_group(2, &p.state, &[]);
        pass.set_vertex_buffer(0, p.cur.slice(..));
        pass.set_vertex_buffer(1, p.mix.fx.slice(..));
        pass.draw(0..6, range);
    }
}

#[cfg(test)]
#[path = "anim_test.rs"]
mod tests;
