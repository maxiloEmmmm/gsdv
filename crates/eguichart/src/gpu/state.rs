//! 交互状态上 GPU（P7，`docs/eguichart-gpu-design.md` §3.8、§2.17）。
//!
//! GPU 场景按"普通"状态编译一次（不烘焙高亮 / 选中 / 图例高亮）；每个实例（网格逐顶点）带它所属图元的号
//! （`inst` 字，见 `state.wgsl`），每个图元一条静态记录（外框中心、mark 槽、颜色类）和一个动态状态字节，
//! 每个颜色类一个动态字，每个 mark 槽一份状态样式（G2 `state.active` / `inactive` / `selected` / `unselected`
//! 的透明度、填充 / 描边覆盖、线宽，默认的 1 px 黑色描边）。shader 在顶点阶段解析状态、改颜色与线宽。
//!
//! 状态变化时 UI 线程只比较交互状态、记下变化的那几个字（[`GpuState::sync`]），
//! paint 回调在 `prepare` 里经共用的暂存带录进命令（[`GpuState::flush`]），
//! 不重建场景；层缓存按状态版本失效。框选高亮是区域（shader 里按外框中心判断，O(1)），图例过滤是颜色类的
//! 隐藏位（宿主随后在后台重新布局）。缩放 / 平移 / slider 改每个槽的定义域窗口仿射（[`GpuState::sync`] 的
//! `windows`），后台重建之前画面已经跟手。

use super::ChartGpu;
use crate::paint::ElemState;
use crate::plan::Plan;
use egui::Color32;
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use termchart::opts::Opt;
use termchart::state::ChartState;
use wgpu::util::DeviceExt;

/// `inst` 字里图元号 + 1 的位。
pub const ID_MASK: u32 = 0x00FF_FFFF;
/// `inst` 字：描边轮廓（只在状态样式加描边时可见）。
pub const GHOST: u32 = 1 << 24;
/// `inst` 字：细矩形的网格（CPU 细分；状态加描边时整块画成描边色，与 CPU 的"描边盖住填充"相同）。
pub const THIN: u32 = 1 << 25;
/// mark 槽的上限（`meta` 低 8 位；255 = 没有槽）。
pub const MAX_SLOTS: usize = 255;

/// 状态样式标志：填充覆盖。
pub const FILL_OV: u32 = 1;
/// 描边覆盖。
pub const STROKE_OV: u32 = 2;
/// 线宽覆盖。
pub const WIDTH_OV: u32 = 4;
/// 默认描边（不透明黑色、线宽至少 1；G2 active / selected 没写样式时）。
pub const DEFAULT_STROKE: u32 = 8;

/// 一种状态的样式（`state.wgsl` 的 `StStyle`，32 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct StateStyle {
    /// 填充透明度倍数。
    pub fill_k: f32,
    /// 描边透明度倍数。
    pub stroke_k: f32,
    /// 填充覆盖色（预乘）。
    pub fill: u32,
    /// 描边覆盖色（预乘）。
    pub stroke: u32,
    /// 线宽覆盖。
    pub width: f32,
    /// 标志（[`FILL_OV`] 等）。
    pub flags: u32,
    _pad: [u32; 2],
}

impl StateStyle {
    /// 不改变。
    pub const IDENTITY: StateStyle = StateStyle {
        fill_k: 1.0,
        stroke_k: 1.0,
        fill: 0,
        stroke: 0,
        width: 0.0,
        flags: 0,
        _pad: [0; 2],
    };
}

/// 一个 mark 槽（`state.wgsl` 的 `StSlot`，176 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct SlotStyle {
    /// active、inactive、selected、unselected。
    pub st: [StateStyle; 4],
    /// 缩放：局部 `p' = p * window.xy + window.zw`。
    pub window: [f32; 4],
    /// 绘图区（缩放时裁剪）。
    pub plot: [f32; 4],
    /// 所在视图。
    pub view: u32,
    /// 是否缩放。
    pub zoom: u32,
    _pad: [u32; 2],
}

/// 一个图元的静态记录（`state.wgsl` 的 `StElem`，12 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
pub struct ElemInfo {
    /// 外框中心（区域高亮的判据）。
    pub cx: f32,
    /// 外框中心。
    pub cy: f32,
    /// 低 8 位 mark 槽，高 24 位颜色类。
    pub meta: u32,
}

/// 全局状态（`state.wgsl` 的 `StGlobal`，64 B）。
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, bytemuck::Pod, bytemuck::Zeroable)]
struct StateGlobal {
    flags: u32,
    region_view: u32,
    class_base: u32,
    _pad: u32,
    region: [f32; 4],
    /// 热集合（图元号 + 1，升序，0 = 空）：不超过 [`HOT_IDS`] 个图元的高亮集合放在这里，不写状态字节。
    hot: [u32; HOT_IDS],
}

/// 热集合容量：悬停高亮通常是一个图元（合成区间再加一个）。
const HOT_IDS: usize = 8;

/// 把一种状态的 G2 样式（`state.<key>`）换成 shader 的倍数 / 覆盖，与 [`crate::paint::apply_state`] 相同。
/// 填充 / 描边覆盖是渐变时返回 `None`（GPU 状态表达不了，场景退回烘焙状态）。
pub fn state_style(mark_opts: &Opt, s: ElemState, default_stroke: Color32) -> Option<StateStyle> {
    let (key, adds_stroke) = match s {
        ElemState::Normal => return Some(StateStyle::IDENTITY),
        ElemState::Active => ("active", true),
        ElemState::Selected => ("selected", true),
        ElemState::Inactive => ("inactive", false),
        ElemState::Unselected => ("unselected", false),
    };
    let o = mark_opts.at("state").get(key);
    let mut st = StateStyle::IDENTITY;
    if adds_stroke && o.is_null() {
        st.flags = DEFAULT_STROKE;
        st.stroke = super::scene::pack(default_stroke);
        return Some(st);
    }
    let opacity = o.get("opacity").num().map(|v| v as f32);
    st.fill_k = o
        .get("fillOpacity")
        .num()
        .map(|v| v as f32)
        .or(opacity)
        .unwrap_or(1.0);
    st.stroke_k = o
        .get("strokeOpacity")
        .num()
        .map(|v| v as f32)
        .or(opacity)
        .unwrap_or(1.0);
    let solid = |name: &str| -> Option<Option<u32>> {
        match o.get(name).str() {
            None => Some(None),
            Some(text) => match crate::style::parse_paint(text, 1.0) {
                Some(crate::style::Paint::Solid(c)) => Some(Some(super::scene::pack(c))),
                Some(_) => None,
                None => Some(None),
            },
        }
    };
    if let Some(c) = solid("fill")? {
        st.fill = c;
        st.flags |= FILL_OV;
    }
    if let Some(c) = solid("stroke")? {
        st.stroke = c;
        st.flags |= STROKE_OV;
    }
    if let Some(w) = o
        .get("lineWidth")
        .num()
        .or_else(|| o.get("lineWidth").str().and_then(|s| s.parse().ok()))
    {
        st.width = w as f32;
        st.flags |= WIDTH_OV;
    }
    Some(st)
}

/// 列式 mark 的 key → 项号。
#[derive(Debug)]
struct ColumnKeys {
    /// `{mark key}/#`。
    prefix: String,
    /// 第一项的稠密号。
    base: u32,
    /// 行号不是递增时的行 → 项号表（递增时按二分查找）。
    rows: Option<HashMap<u32, u32>>,
    /// 递增的行号（二分查找用）。
    sorted: Option<Arc<Vec<u32>>>,
}

/// 后台从布局算出的状态元数据（与 GPU 场景一起上传；UI 线程同步状态时查表）。
#[derive(Debug, Default)]
pub struct StateMeta {
    /// 每个图元（稠密号）的静态记录：`plan.elements` 在前，列式项按 mark 接着排。
    pub elems: Vec<ElemInfo>,
    /// mark 槽的样式。
    pub slots: Vec<SlotStyle>,
    /// 槽的 active / selected 样式会加描边（只有填充的图元要补描边轮廓）。
    pub ghost_slots: Vec<bool>,
    /// `plan.elements.len()`。
    n_el: u32,
    /// 列式 mark 的稠密号起点（`plan.columns` 下标）。
    col_base: Vec<u32>,
    keys: HashMap<Arc<str>, u32>,
    /// 同一个 key 的其余图元。
    dup_keys: HashMap<Arc<str>, Vec<u32>>,
    cols: Vec<ColumnKeys>,
    /// 颜色类：（视图，值的 key）。
    classes: Vec<(usize, Arc<str>)>,
    /// 合成画的区间（稠密号，`first..=last`，按 `first` 升序）。
    aliases: Vec<(u32, u32)>,
    /// 每个视图：构建时的窗口（x、y）、spec 的初始窗口、绘图区、能否按仿射缩放。
    views: Vec<ViewWindow>,
    /// GPU 状态能表达这张图的全部状态样式。
    pub ok: bool,
}

/// 视图的定义域窗口（缩放走统一变量）。
#[derive(Debug, Clone, Copy)]
pub struct ViewWindow {
    /// 构建场景时的 x / y 窗口。
    pub built: [(f64, f64); 2],
    /// spec 的初始窗口（slider `values`、scrollbar `ratio`；交互状态里没有时用它）。
    pub initial: [Option<(f64, f64)>; 2],
    /// 绘图区（局部坐标）。
    pub plot: [f32; 4],
    /// 直角、非转置坐标系（窗口变化在像素空间是仿射）。
    pub affine: bool,
}

impl StateMeta {
    /// 由布局建（后台）。`windows` 是每个视图的窗口信息，`aliases` 是 IR 记录的合成区间（标签）。
    pub fn build(plan: &Plan, windows: Vec<ViewWindow>, aliases: &[(u32, u32)]) -> StateMeta {
        let mut m = StateMeta {
            n_el: plan.elements.len() as u32,
            ok: true,
            views: windows,
            ..StateMeta::default()
        };
        let mut base = plan.elements.len() as u32;
        for c in &plan.columns {
            m.col_base.push(base);
            base = base.saturating_add(c.cols.len() as u32);
        }
        if base as usize >= ID_MASK as usize {
            m.ok = false;
            return m;
        }
        m.elems = vec![
            ElemInfo {
                cx: 0.0,
                cy: 0.0,
                meta: MAX_SLOTS as u32,
            };
            base as usize
        ];
        let mut class_of: HashMap<(usize, Arc<str>), u32> = HashMap::new();
        let mut class = |m: &mut StateMeta, view: usize, key: Arc<str>| -> u32 {
            *class_of.entry((view, key.clone())).or_insert_with(|| {
                m.classes.push((view, key));
                (m.classes.len() - 1) as u32
            })
        };
        for (vi, view) in plan.views.iter().enumerate() {
            for (mi, range) in view.marks.iter().enumerate() {
                let Some((_, opts, _)) = plan.marks.get(vi).and_then(|x| x.get(mi)) else {
                    continue;
                };
                if m.slots.len() >= MAX_SLOTS {
                    m.ok = false;
                    return m;
                }
                let slot = m.slots.len() as u32;
                let mut st = [StateStyle::IDENTITY; 4];
                for (j, s) in [
                    ElemState::Active,
                    ElemState::Inactive,
                    ElemState::Selected,
                    ElemState::Unselected,
                ]
                .into_iter()
                .enumerate()
                {
                    match state_style(opts, s, crate::paint::state_stroke(view)) {
                        Some(x) => st[j] = x,
                        None => m.ok = false,
                    }
                }
                let adds = |x: &StateStyle| x.flags & (DEFAULT_STROKE | STROKE_OV) != 0;
                m.ghost_slots.push(adds(&st[0]) || adds(&st[2]));
                // 缩放时不额外裁剪：与 CPU 路径按新窗口重新布局的结果一致（窗口外的图元照常画，
                // 视图 / mark 开了裁剪时由绘制的裁剪区处理）。
                m.slots.push(SlotStyle {
                    st,
                    window: [1.0, 1.0, 0.0, 0.0],
                    plot: [-1e9, -1e9, 1e9, 1e9],
                    view: vi as u32,
                    zoom: 0,
                    _pad: [0; 2],
                });
                if let Some(ci) = plan.column_of(vi, mi) {
                    let cm = &plan.columns[ci];
                    let cols = &cm.cols;
                    let b = m.col_base[ci];
                    let class_keys: Vec<u32> = cols
                        .classes
                        .iter()
                        .map(|e| class(&mut m, vi, e.color_value.to_key()))
                        .collect();
                    for i in 0..cols.len() {
                        let (cx, cy) = crate::paint::item_center(cols, i);
                        let c = class_keys
                            .get(cols.class_of(i))
                            .copied()
                            .unwrap_or_default();
                        m.elems[(b as usize) + i] = ElemInfo {
                            cx,
                            cy,
                            meta: slot | (c << 8),
                        };
                    }
                    let sorted = cols.rows.windows(2).all(|w| w[0] < w[1]);
                    m.cols.push(ColumnKeys {
                        prefix: cm.key_prefix(),
                        base: b,
                        rows: (!sorted).then(|| {
                            cols.rows
                                .iter()
                                .enumerate()
                                .map(|(i, &r)| (r, i as u32))
                                .collect()
                        }),
                        sorted: sorted.then(|| Arc::new(cols.rows.clone())),
                    });
                    continue;
                }
                for id in range.clone() {
                    let Some(el) = plan.elements.get(id as usize) else {
                        continue;
                    };
                    let (cx, cy) = crate::interact::element_center(el);
                    let c = class(&mut m, el.view, el.color_value.to_key());
                    m.elems[id as usize] = ElemInfo {
                        cx,
                        cy,
                        meta: slot | (c << 8),
                    };
                }
            }
        }
        if m.classes.len() >= (1 << 24) {
            m.ok = false;
        }
        for (id, el) in plan.elements.iter().enumerate() {
            match m.keys.entry(el.key.clone()) {
                std::collections::hash_map::Entry::Vacant(v) => {
                    v.insert(id as u32);
                }
                std::collections::hash_map::Entry::Occupied(_) => {
                    m.dup_keys
                        .entry(el.key.clone())
                        .or_default()
                        .push(id as u32);
                }
            }
        }
        m.aliases = aliases
            .iter()
            .filter_map(|&(a, b)| {
                let (a, b) = (m.word(a), m.word(b));
                (a != 0 && b > a).then(|| (a - 1, b - 1))
            })
            .collect();
        m.aliases.sort_unstable();
        m
    }

    /// 标签（[`crate::animate::tag`]）→ `inst` 字（稠密号 + 1；不是图元时 0）。
    pub fn word(&self, tag: u32) -> u32 {
        use crate::animate::tag as t;
        if tag == 0 || tag & t::AXIS == t::AXIS {
            return 0;
        }
        if tag & t::COLUMN != 0 {
            let ci = ((tag & !t::COLUMN) >> 24) as usize;
            let item = tag & t::COLUMN_FIELD;
            if item == t::COLUMN_FIELD {
                return 0;
            }
            return match self.col_base.get(ci) {
                Some(&b) if ((b + item) as usize) < self.elems.len() => b + item + 1,
                _ => 0,
            };
        }
        let id = tag - 1;
        if id < self.n_el { id + 1 } else { 0 }
    }

    /// 这个 `inst` 字的图元要不要补描边轮廓（只有填充、槽的状态样式会加描边）。
    pub fn wants_ghost(&self, word: u32) -> bool {
        let id = (word & ID_MASK) as usize;
        if id == 0 {
            return false;
        }
        let slot = (self.elems.get(id - 1).map_or(MAX_SLOTS as u32, |e| e.meta) & 255) as usize;
        self.ghost_slots.get(slot).copied().unwrap_or(false)
    }

    /// key → 稠密号（列式 key 按行号）。
    fn ids_of(&self, key: &Arc<str>, out: &mut Vec<u32>) {
        if let Some(&id) = self.keys.get(key) {
            out.push(id);
            if let Some(d) = self.dup_keys.get(key) {
                out.extend_from_slice(d);
            }
            return;
        }
        for c in &self.cols {
            let Some(rest) = key.strip_prefix(c.prefix.as_str()) else {
                continue;
            };
            let Ok(row) = rest.parse::<u32>() else {
                continue;
            };
            let item = match (&c.sorted, &c.rows) {
                (Some(rows), _) => rows.binary_search(&row).ok().map(|i| i as u32),
                (None, Some(map)) => map.get(&row).copied(),
                _ => None,
            };
            if let Some(i) = item {
                out.push(c.base + i);
            }
            return;
        }
    }

    /// 稠密号所在的合成区间（`first..=last`）。
    fn alias_of(&self, id: u32) -> Option<(u32, u32)> {
        let i = self.aliases.partition_point(|a| a.0 <= id);
        let a = *self.aliases.get(i.checked_sub(1)?)?;
        (id <= a.1).then_some(a)
    }
}

/// UI 线程上次写进 GPU 的状态（比较用）与 GPU 内容的副本。
#[derive(Default)]
struct Shadow {
    synced: bool,
    active: HashSet<Arc<str>>,
    selected: HashSet<Arc<str>>,
    legend_active: HashMap<(usize, Arc<str>), Arc<str>>,
    hidden: HashMap<(usize, Arc<str>), HashSet<Arc<str>>>,
    region: Option<(usize, [f32; 4])>,
    windows: Vec<[f32; 4]>,
    /// 每个图元自己的状态位（不含合成区间的并）。
    own: Vec<u8>,
    /// GPU 上的 `dyn`（状态字节 + 颜色类字）。
    dyn_words: Vec<u32>,
    global: StateGlobal,
    scratch: Vec<u32>,
    /// 还没录进 GPU 命令的改动（`sync` 记下，`prepare` 里 [`GpuState::flush`] 录制）。
    pending: Pending,
}

/// 待写的状态（字区间、全局、槽），内容在录制时从副本里取。
#[derive(Default)]
struct Pending {
    /// `dyn` 的字区间（闭区间）。
    dyn_ranges: Vec<(u32, u32)>,
    global: bool,
    slots: Vec<u32>,
    /// 每次 `sync` 加了改动就加一。
    generation: u64,
    /// 已录进 `frame` 帧的 egui encoder、等 `paint` 确认的（代数，帧号）。
    recorded: Option<(u64, u64)>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.dyn_ranges.is_empty() && !self.global && self.slots.is_empty()
    }

    fn clear(&mut self) {
        self.dyn_ranges.clear();
        self.global = false;
        self.slots.clear();
        self.recorded = None;
    }

    fn push_dyn(&mut self, w0: u32, w1: u32) {
        self.dyn_ranges.push((w0, w1));
        // 一直没有 `prepare`（图表不在屏幕上）时不无限增长：合成一个区间。
        if self.dyn_ranges.len() > MAX_PENDING_RANGES {
            let lo = self.dyn_ranges.iter().map(|r| r.0).min().unwrap_or(w0);
            let hi = self.dyn_ranges.iter().map(|r| r.1).max().unwrap_or(w1);
            self.dyn_ranges.clear();
            self.dyn_ranges.push((lo, hi));
        }
    }
}

/// 待写区间超过这么多时合成一个。
const MAX_PENDING_RANGES: usize = 64;
/// 暂存带的块大小：更大的单次写入（大集合的状态字节）直接 `queue.write_buffer`。
pub(crate) const BELT_CHUNK: u64 = 64 * 1024;

/// 一张 GPU 场景的交互状态资源（静止场景与它的动画场景共用）。
pub struct GpuState {
    /// 元数据。
    pub meta: Arc<StateMeta>,
    elems: wgpu::Buffer,
    dyn_buf: wgpu::Buffer,
    slots: wgpu::Buffer,
    global: wgpu::Buffer,
    class_base: u32,
    shadow: Mutex<Shadow>,
    /// 共用的暂存带（[`ChartGpu`] 的；`flush` 用）。
    belt: Arc<Mutex<wgpu::util::StagingBelt>>,
    version: AtomicU64,
    /// 热集合的版本（只有热集合变了时加；层缓存的底图不随它重画，见 `state.wgsl` 的绘制模式）。
    hot_version: AtomicU64,
    /// 热集合非空。
    hot: std::sync::atomic::AtomicBool,
    /// 上一次同步写了多少字节（测试 / 诊断）。
    pub last_write: AtomicU64,
}

impl std::fmt::Debug for GpuState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuState")
            .field("elems", &self.meta.elems.len())
            .field("slots", &self.meta.slots.len())
            .finish_non_exhaustive()
    }
}

fn storage(device: &wgpu::Device, label: &str, bytes: &[u8], copy: bool) -> wgpu::Buffer {
    let mut usage = wgpu::BufferUsages::STORAGE;
    if copy {
        usage |= wgpu::BufferUsages::COPY_DST;
    }
    let pad = [0u8; 16];
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: if bytes.is_empty() { &pad } else { bytes },
        usage,
    })
}

impl GpuState {
    /// 上传（后台）。
    pub fn upload(gpu: &ChartGpu, meta: Arc<StateMeta>) -> GpuState {
        let device = &gpu.device;
        let n = meta.elems.len();
        let class_base = n.div_ceil(4) as u32;
        let dyn_words = vec![0u32; class_base as usize + meta.classes.len().max(1)];
        let global = StateGlobal {
            class_base,
            ..StateGlobal::default()
        };
        GpuState {
            elems: storage(
                device,
                "eguichart state elems",
                bytemuck::cast_slice(&meta.elems),
                false,
            ),
            dyn_buf: storage(
                device,
                "eguichart state dyn",
                bytemuck::cast_slice(&dyn_words),
                true,
            ),
            slots: storage(
                device,
                "eguichart state slots",
                bytemuck::cast_slice(&meta.slots),
                true,
            ),
            global: device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("eguichart state global"),
                contents: bytemuck::bytes_of(&global),
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            }),
            class_base,
            shadow: Mutex::new(Shadow {
                own: vec![0; n],
                dyn_words,
                global,
                windows: vec![[1.0, 1.0, 0.0, 0.0]; meta.slots.len()],
                ..Shadow::default()
            }),
            belt: gpu.belt.clone(),
            version: AtomicU64::new(0),
            hot_version: AtomicU64::new(0),
            hot: std::sync::atomic::AtomicBool::new(false),
            last_write: AtomicU64::new(0),
            meta,
        }
    }

    /// 占用的 buffer 字节数。
    pub fn bytes(&self) -> u64 {
        self.elems.size() + self.dyn_buf.size() + self.slots.size() + self.global.size()
    }

    /// 状态版本（每次同步改了 GPU 内容加一；层缓存按它失效）。
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Acquire)
    }

    /// 一种实例的 bind group（group 2）：`inst` 是这种实例的图元号 buffer。
    pub fn bind_group(&self, gpu: &ChartGpu, inst: &wgpu::Buffer) -> wgpu::BindGroup {
        bind(
            gpu,
            inst,
            &self.elems,
            &self.dyn_buf,
            &self.slots,
            &self.global,
        )
    }

    /// 把交互状态同步到 GPU 副本（UI 线程，每帧调用）：状态没变时只做几次比较；变了只记下变化的字，
    /// 由这张图的 paint 回调在 `prepare` 里录进命令（[`GpuState::flush`]），UI 线程不调 `queue.write_buffer`
    /// （Metal 上每次都新建一个暂存 buffer，是悬停 p99 尖峰的来源，§2.21）。
    /// `zoom` 是每个视图当前的 x / y 窗口（[`current_windows`]）。返回是否有改动。
    pub fn sync(&self, state: &ChartState, zoom: &[[(f64, f64); 2]]) -> bool {
        let mut sh = self.shadow.lock().unwrap_or_else(|e| e.into_inner());
        let sh = &mut *sh;
        let meta = &*self.meta;
        let first = !sh.synced;
        sh.synced = true;
        let mut wrote = 0u64;
        // 状态字节：高亮集合（bit0）与选中（bit1）。
        let mut dirty: Vec<u32> = std::mem::take(&mut sh.scratch);
        dirty.clear();
        let mut ids = Vec::new();
        // 热集合：小的高亮集合（悬停）放进全局统一变量，状态字节里不放（悬停移动只写 64 B 的全局，
        // 层缓存的底图不重画）。合成区间画出来的是第一个，一起放进去。
        let mut hot = [0u32; HOT_IDS];
        let mut hot_n = 0;
        let mut fits = !state.active.is_empty();
        for k in &state.active {
            ids.clear();
            meta.ids_of(k, &mut ids);
            for &d in &ids {
                for x in [Some(d), meta.alias_of(d).map(|a| a.0)]
                    .into_iter()
                    .flatten()
                {
                    if hot[..hot_n].contains(&(x + 1)) {
                        continue;
                    }
                    if hot_n == HOT_IDS {
                        fits = false;
                        break;
                    }
                    hot[hot_n] = x + 1;
                    hot_n += 1;
                }
            }
            if !fits {
                break;
            }
        }
        if !fits {
            hot = [0; HOT_IDS];
        }
        hot[..hot_n.min(HOT_IDS)].sort_unstable();
        let no_active = HashSet::new();
        let active_bytes = if fits { &no_active } else { &state.active };
        for (set, applied, bit) in [
            (active_bytes, &mut sh.active, 1u8),
            (&state.selected, &mut sh.selected, 2u8),
        ] {
            if set == applied {
                continue;
            }
            for k in applied.difference(set) {
                ids.clear();
                meta.ids_of(k, &mut ids);
                for &d in &ids {
                    if let Some(f) = sh.own.get_mut(d as usize) {
                        *f &= !bit;
                        dirty.push(d);
                    }
                }
            }
            for k in set.difference(applied) {
                ids.clear();
                meta.ids_of(k, &mut ids);
                for &d in &ids {
                    if let Some(f) = sh.own.get_mut(d as usize) {
                        *f |= bit;
                        dirty.push(d);
                    }
                }
            }
            applied.clone_from(set);
        }
        if !dirty.is_empty() {
            // 合成区间：画出来的那个（第一个）的状态是区间内的并。
            let n = dirty.len();
            for j in 0..n {
                if let Some(a) = meta.alias_of(dirty[j]) {
                    dirty.push(a.0);
                }
            }
            dirty.sort_unstable();
            dirty.dedup();
            for &d in &dirty {
                let mut f = sh.own[d as usize];
                if let Some((a, b)) = meta.alias_of(d)
                    && a == d
                {
                    for m in a..=b {
                        f |= sh.own[m as usize];
                    }
                }
                let w = &mut sh.dyn_words[(d >> 2) as usize];
                let shift = (d & 3) * 8;
                *w = (*w & !(0xFF << shift)) | (u32::from(f) << shift);
            }
            // 连续的字一起写。
            let mut i = 0;
            while i < dirty.len() {
                let w0 = dirty[i] >> 2;
                let mut w1 = w0;
                while i < dirty.len() && dirty[i] >> 2 <= w1 + 1 {
                    w1 = dirty[i] >> 2;
                    i += 1;
                }
                sh.pending.push_dyn(w0, w1);
                wrote += u64::from(w1 - w0 + 1) * 4;
            }
        }
        sh.scratch = dirty;
        // 颜色类：图例高亮（bit0 视图有、bit1 是这个值）、图例过滤（bit2）。
        if first || state.legend_active != sh.legend_active || state.hidden != sh.hidden {
            let base = self.class_base as usize;
            let mut lo = usize::MAX;
            let mut hi = 0;
            for (c, (view, value)) in meta.classes.iter().enumerate() {
                let mut w = 0u32;
                if let Some(((_, _), v)) =
                    state.legend_active.iter().find(|((vv, _), _)| vv == view)
                {
                    w |= 1;
                    if v == value {
                        w |= 2;
                    }
                }
                if state
                    .hidden
                    .iter()
                    .any(|((vv, _), set)| vv == view && set.contains(value))
                {
                    w |= 4;
                }
                if sh.dyn_words[base + c] != w {
                    sh.dyn_words[base + c] = w;
                    lo = lo.min(base + c);
                    hi = hi.max(base + c);
                }
            }
            if lo <= hi {
                sh.pending.push_dyn(lo as u32, hi as u32);
                wrote += (hi - lo + 1) as u64 * 4;
            }
            sh.legend_active.clone_from(&state.legend_active);
            sh.hidden.clone_from(&state.hidden);
        }
        // 全局：有选中、有高亮集合、区域高亮。
        let mut g = sh.global;
        g.flags = u32::from(!state.selected.is_empty())
            | (u32::from(!state.active.is_empty()) << 1)
            | (u32::from(state.active_region.is_some()) << 2);
        if let Some((v, r)) = state.active_region {
            g.region_view = v as u32;
            g.region = r;
        }
        g.hot = hot;
        let hot_changed = g.hot != sh.global.hot;
        let base_changed = StateGlobal {
            hot: [0; HOT_IDS],
            ..g
        } != StateGlobal {
            hot: [0; HOT_IDS],
            ..sh.global
        };
        if hot_changed || base_changed || first {
            sh.global = g;
            sh.pending.global = true;
            if base_changed || first {
                wrote += std::mem::size_of::<StateGlobal>() as u64;
            }
        }
        if hot_changed {
            self.hot_version.fetch_add(1, Ordering::AcqRel);
            self.hot.store(g.hot[0] != 0, Ordering::Release);
        }
        sh.region = state.active_region;
        // 缩放：每个槽的仿射。
        for (si, slot) in meta.slots.iter().enumerate() {
            let w = meta
                .views
                .get(slot.view as usize)
                .zip(zoom.get(slot.view as usize))
                .map_or([1.0, 1.0, 0.0, 0.0], |(v, cur)| window_affine(v, cur));
            if sh.windows[si] != w {
                sh.windows[si] = w;
                if !sh.pending.slots.contains(&(si as u32)) {
                    sh.pending.slots.push(si as u32);
                }
                wrote += std::mem::size_of::<SlotStyle>() as u64;
            }
        }
        if wrote > 0 {
            self.version.fetch_add(1, Ordering::AcqRel);
        }
        let hot_bytes = if hot_changed && wrote == 0 {
            std::mem::size_of::<StateGlobal>() as u64
        } else {
            0
        };
        self.last_write.store(wrote + hot_bytes, Ordering::Relaxed);
        if wrote > 0 || hot_changed || first {
            sh.pending.generation += 1;
        }
        wrote > 0 || hot_changed
    }

    /// 有还没提交给 GPU 的状态改动。
    pub fn has_pending(&self) -> bool {
        !self
            .shadow
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pending
            .is_empty()
    }

    /// 把 `sync` 记下的改动录进 `encoder`（paint 回调的 `prepare`、层缓存、离屏计时里调用）：从共用的暂存带
    /// （`StagingBelt`，映射好的块复用，提交后自动重新映射）取空间、`copy_buffer_to_buffer`，不新建暂存 buffer。
    /// 超过一块的单次写入走 `queue.write_buffer`（大集合的状态字节，不在悬停路径上）。
    ///
    /// `frame` 是 egui 帧号：录进 egui 的 encoder 时改动留到 [`GpuState::confirm`]（`paint` 里）才算写完——eframe
    /// 跳过的帧丢弃 encoder，下一帧重新录；同一帧里这张图的其他回调不重复录。`None`：调用方随即自己提交 `encoder`，
    /// 录完就算写完。返回是否录了。
    pub fn flush(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        frame: Option<u64>,
    ) -> bool {
        let mut guard = self.shadow.lock().unwrap_or_else(|e| e.into_inner());
        let Shadow {
            pending,
            dyn_words,
            global,
            windows,
            ..
        } = &mut *guard;
        if pending.is_empty() {
            return false;
        }
        if let Some(f) = frame
            && pending.recorded == Some((pending.generation, f))
        {
            return false;
        }
        let mut belt = self.belt.lock().unwrap_or_else(|e| e.into_inner());
        let mut put = |target: &wgpu::Buffer, offset: u64, bytes: &[u8]| {
            let Some(size) = std::num::NonZeroU64::new(bytes.len() as u64) else {
                return;
            };
            if size.get() > BELT_CHUNK {
                queue.write_buffer(target, offset, bytes);
            } else {
                belt.write_buffer(encoder, target, offset, size)
                    .copy_from_slice(bytes);
            }
        };
        for &(w0, w1) in &pending.dyn_ranges {
            let words = &dyn_words[w0 as usize..=(w1 as usize).min(dyn_words.len() - 1)];
            put(
                &self.dyn_buf,
                u64::from(w0) * 4,
                bytemuck::cast_slice(words),
            );
        }
        if pending.global {
            put(&self.global, 0, bytemuck::bytes_of(global));
        }
        for &si in &pending.slots {
            let si = si as usize;
            let (Some(slot), Some(&w)) = (self.meta.slots.get(si), windows.get(si)) else {
                continue;
            };
            let mut s = *slot;
            s.window = w;
            s.zoom = u32::from(w != [1.0, 1.0, 0.0, 0.0]);
            let off = (si * std::mem::size_of::<SlotStyle>()) as u64;
            put(&self.slots, off, bytemuck::bytes_of(&s));
        }
        belt.finish_and_recall_on_submit(encoder);
        match frame {
            Some(f) => pending.recorded = Some((pending.generation, f)),
            None => pending.clear(),
        }
        true
    }

    /// `paint` 里调用：`frame` 帧录进 egui encoder 的改动随这一帧提交了（之后没有新的改动时清掉待写）。
    pub fn confirm(&self, frame: u64) {
        let mut sh = self.shadow.lock().unwrap_or_else(|e| e.into_inner());
        let p = &mut sh.pending;
        if p.recorded == Some((p.generation, frame)) {
            p.clear();
        }
    }

    /// 热集合（悬停的图元，含合成区间画出来的那个；空集合时为空），与 `inst` 字的图元号同一编码
    /// （稠密号 + 1，0 = 不属于图元）。
    pub fn hot_ids(&self) -> Vec<u32> {
        let sh = self.shadow.lock().unwrap_or_else(|e| e.into_inner());
        sh.global
            .hot
            .iter()
            .copied()
            .take_while(|&h| h != 0)
            .collect()
    }

    /// 热集合非空（走层缓存的层要画覆盖层）。
    pub fn has_hot(&self) -> bool {
        self.hot.load(Ordering::Acquire)
    }

    /// 热集合的版本（悬停移动时加）。
    pub fn hot_version(&self) -> u64 {
        self.hot_version.load(Ordering::Acquire)
    }
}

/// 构建时与当前的窗口 → 局部坐标的仿射（`[sx, sy, tx, ty]`；不能仿射、没变时是恒等）。
fn window_affine(v: &ViewWindow, cur: &[(f64, f64); 2]) -> [f32; 4] {
    if !v.affine {
        return [1.0, 1.0, 0.0, 0.0];
    }
    let [x0, y0, x1, y1] = v.plot;
    let (w, h) = (f64::from(x1 - x0), f64::from(y1 - y0));
    let axis = |built: (f64, f64), now: (f64, f64)| -> Option<(f64, f64)> {
        let span = now.1 - now.0;
        if (built.0 - now.0).abs() < 1e-12 && (built.1 - now.1).abs() < 1e-12 || span <= 1e-12 {
            return None;
        }
        // 归一化位置 u（0..1，沿定义域窗口）的缩放与平移。
        Some(((built.1 - built.0) / span, (built.0 - now.0) / span))
    };
    let mut out = [1.0f32, 1.0, 0.0, 0.0];
    if let Some((k, t)) = axis(v.built[0], cur[0]) {
        // x' = x0 + ((x - x0) / w · k + t) · w
        out[0] = k as f32;
        out[2] = (f64::from(x0) + w * t - f64::from(x0) * k) as f32;
    }
    if let Some((k, t)) = axis(v.built[1], cur[1]) {
        // y 向上：y' = y1 - ((y1 - y) / h · k + t) · h
        out[1] = k as f32;
        out[3] = (f64::from(y1) - h * t - f64::from(y1) * k) as f32;
    }
    out
}

/// 当前每个视图的 x / y 窗口（交互状态里有的优先，否则 spec 的初始值，再否则整个定义域）。
pub fn current_windows(meta: &StateMeta, state: &ChartState) -> Vec<[(f64, f64); 2]> {
    meta.views
        .iter()
        .enumerate()
        .map(|(vi, v)| {
            [
                state
                    .viewport_x
                    .get(&vi)
                    .copied()
                    .or(v.initial[0])
                    .unwrap_or((0.0, 1.0)),
                state
                    .viewport_y
                    .get(&vi)
                    .copied()
                    .or(v.initial[1])
                    .unwrap_or((0.0, 1.0)),
            ]
        })
        .collect()
}

fn bind(
    gpu: &ChartGpu,
    inst: &wgpu::Buffer,
    elems: &wgpu::Buffer,
    dyn_buf: &wgpu::Buffer,
    slots: &wgpu::Buffer,
    global: &wgpu::Buffer,
) -> wgpu::BindGroup {
    let layout = gpu.state_layout();
    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("eguichart state"),
        layout: &layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: inst.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: elems.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: dyn_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: slots.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 4,
                resource: global.as_entire_binding(),
            },
        ],
    })
}

/// 图元号 buffer（一种实例；空时一个 0）。
pub fn inst_buffer(gpu: &ChartGpu, words: &[u32]) -> wgpu::Buffer {
    storage(
        &gpu.device,
        "eguichart state inst",
        bytemuck::cast_slice(words),
        false,
    )
}

/// 没有交互状态的场景用的 bind group（全 0：每个实例都不属于图元，按普通状态画）。
pub fn null_bind_group(gpu: &ChartGpu) -> wgpu::BindGroup {
    if let Some(b) = gpu.null_state() {
        return b;
    }
    let device = &gpu.device;
    let zero = storage(device, "eguichart state null", &[0u8; 16], false);
    let elems = storage(device, "eguichart state null elems", &[0u8; 16], false);
    let slots = storage(
        device,
        "eguichart state null slots",
        &[0u8; std::mem::size_of::<SlotStyle>()],
        false,
    );
    let global = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("eguichart state null global"),
        contents: bytemuck::bytes_of(&StateGlobal::default()),
        usage: wgpu::BufferUsages::UNIFORM,
    });
    let b = bind(gpu, &zero, &elems, &zero, &slots, &global);
    gpu.set_null_state(b.clone());
    b
}
