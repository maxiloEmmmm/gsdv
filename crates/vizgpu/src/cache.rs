//! 层缓存纹理与它们的显存预算（docs/eguichart-gpu-design.md §3.6、§6.4）。
//!
//! 一层实例很多（或是像素场）时画进一张与画面同大的透明纹理（[`LayerCache`]），静止帧只贴图。所有画家、
//! 所有场景共用一个 [`CacheBudget`]（[`crate::VizGpu::cache_budget`]）：层缓存与画家登记的其他可回收纹理
//! （[`Evictable`]，例如 eguichart 的效果图集）一起计，超出 [`LAYER_CACHE_BUDGET`] 时按最近使用回收
//! （这一帧、上一帧用过的不回收）。

use egui::Vec2;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

/// 层缓存纹理的显存预算（docs/eguichart-gpu-design.md §6.4：每个文档 64 MB）。超出时按最近使用回收
/// 其他图（通常是滚出可见区、不再画的图）的缓存纹理；CPU 侧与实例 buffer 保留。
pub const LAYER_CACHE_BUDGET: u64 = 64 << 20;

/// 预算里除层缓存外的另一种可回收纹理（例如效果图集的 A、B 两张纹理）：由画家实现、登记
/// （[`CacheBudget::admit_atlas`]），预算不够时与层缓存按最近使用一起挑。
pub trait Evictable: Send + Sync {
    /// 现在占用的纹理字节数。例：512 × 256 的两张 RGBA8 → `1 << 20`。
    fn bytes(&self) -> u64;
    /// 可回收的纹理是否在显存里。例：刚被回收 → `false`。
    fn resident(&self) -> bool;
    /// 最近一次用到它的预算时钟（[`CacheBudget::touch_atlas`] 写）。例：从没用过 → 登记时的时钟。
    fn last(&self) -> &AtomicU64;
    /// 最近一次用到它的帧序号（[`CacheBudget::touch_atlas`] 写）。例：这一帧刚画过 → 当前帧序号。
    fn epoch(&self) -> &AtomicU64;
    /// 回收：`recent(帧序号)` 为真时什么也不做；否则丢掉纹理，返回释放的字节数。
    /// 例：滚出视口两帧以上 → 释放的字节数；这一帧画过 → `0`。
    fn evict(&self, recent: &dyn Fn(u64) -> bool) -> u64;
}

/// 层缓存：一层画进图表大小的透明纹理（物理像素），键是（像素尺寸、拉伸、ppp）。
pub struct LayerCache {
    /// 键（[`cache_key`]）：尺寸或拉伸变了就重新分配。
    pub key: ([u32; 2], [u32; 2], u32),
    /// 贴图用的 bind group（纹理 + 采样器，[`crate::VizGpu::texture_layout`]）。
    pub bind: wgpu::BindGroup,
    /// 纹理（只为持有）。
    pub _texture: wgpu::Texture,
    /// 画进去用的视图。
    pub view: wgpu::TextureView,
    /// 纹理里已经画好这一层。
    pub valid: bool,
    /// 画的时候的交互状态版本（画家的状态版本；变了就重画）。
    pub state_ver: u64,
    /// 纹理字节数。
    pub bytes: u64,
}

/// 一层的缓存槽：纹理在场景到达时（后台）分配，被预算回收（或预算不够没分配）时为 `None`。
pub struct CacheSlot {
    /// 缓存纹理（`None` = 回收了或没分配）。
    pub tex: Mutex<Option<LayerCache>>,
    /// 最近一次用到它的预算时钟。
    pub last: AtomicU64,
    /// 最后一次画它的帧序号（[`CacheBudget::note_frame`]）：这一帧、上一帧画过的槽不回收。
    pub epoch: AtomicU64,
}

impl CacheSlot {
    /// 新槽（时钟与帧序号取预算现在的值）。例：`CacheSlot::new(None, &budget)` → 还没分配纹理的槽。
    pub fn new(tex: Option<LayerCache>, budget: &CacheBudget) -> CacheSlot {
        CacheSlot {
            tex: Mutex::new(tex),
            last: AtomicU64::new(budget.tick()),
            epoch: AtomicU64::new(budget.epoch()),
        }
    }
}

/// 全部图共用的纹理缓存预算（[`crate::VizGpu::cache_budget`]，所有画家共用）：层缓存纹理与效果图集（阴影、透明组）一起计。
/// 超出时回收最久没用的层缓存或效果图集的 A、B 纹理（这一帧、上一帧用过的不回收；图集回收后下次要画时
/// 在 `prepare` 里重新分配、重画）。
#[derive(Default)]
pub struct CacheBudget {
    /// 最近使用的时钟（每次使用加一）。
    clock: AtomicU64,
    /// 登记过的层缓存槽。
    slots: Mutex<Vec<Weak<CacheSlot>>>,
    /// 登记过的其他可回收纹理。
    atlases: Mutex<Vec<Weak<dyn Evictable>>>,
    /// 帧序号：回调带来的帧号（egui pass 号）变了就加一（[`CacheBudget::note_frame`]）。
    epoch: AtomicU64,
    /// 上一次 `note_frame` 的帧号。
    last_frame: AtomicU64,
    /// 分配过的层缓存纹理数（测试：可见的图超出预算时不再每帧回收、重新分配）。
    pub allocs: AtomicU64,
}

impl CacheBudget {
    /// 时钟加一并返回新值。例：新预算第一次 → `1`。
    pub fn tick(&self) -> u64 {
        self.clock.fetch_add(1, Ordering::Relaxed) + 1
    }

    /// 当前帧序号。例：经过 3 个不同的帧号 → `3`。
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Relaxed)
    }

    /// `prepare` 里记下回调的帧号：和上一个不同就进入新的一帧。
    pub fn note_frame(&self, frame: u64) {
        if self.last_frame.swap(frame, Ordering::Relaxed) != frame {
            self.epoch.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 槽在这一帧或上一帧画过（不回收：可见的图互相回收会每帧重新分配、重画整层）。
    pub fn recent(&self, slot: &CacheSlot) -> bool {
        slot.epoch.load(Ordering::Relaxed) + 1 >= self.epoch()
    }

    /// 要再分配 `bytes` 字节的缓存纹理：先回收不是最近画过的槽，返回之后放不放得下。
    pub fn reserve(&self, bytes: u64) -> bool {
        self.evict(None, bytes) + bytes <= LAYER_CACHE_BUDGET
    }

    /// 现有效果图集的总字节数。
    pub fn atlas_bytes(&self) -> u64 {
        let mut atlases = self.atlases.lock().unwrap_or_else(|e| e.into_inner());
        atlases.retain(|w| w.strong_count() > 0);
        atlases
            .iter()
            .filter_map(Weak::upgrade)
            .map(|a| a.bytes())
            .sum()
    }

    /// 登记一个刚分配的效果图集（计入预算；超出时回收最久没用的层缓存或别的图集）。新图集算作这一帧
    /// 用过（它马上就要画），不会被自己的登记挤掉。
    pub fn admit_atlas(&self, atlas: &Arc<dyn Evictable>) {
        self.touch_atlas(&**atlas);
        self.atlases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(Arc::downgrade(atlas));
        self.evict(None, 0);
    }

    /// 记下效果图集这一帧用到了（最近使用的时钟与帧序号）。
    ///
    /// 例：`prepare` 里 `ensure_fx` → `touch_atlas` → 这一帧、下一帧都不回收它。
    pub fn touch_atlas(&self, atlas: &dyn Evictable) {
        atlas.last().store(self.tick(), Ordering::Relaxed);
        atlas.epoch().store(self.epoch(), Ordering::Relaxed);
    }

    /// 帧序号 `epoch` 是这一帧或上一帧（这时用过的层缓存 / 图集不回收）。
    ///
    /// 例：现在是第 10 帧 → `recent_epoch(9)`、`recent_epoch(10)` 为真，`recent_epoch(8)` 为假。
    pub fn recent_epoch(&self, epoch: u64) -> bool {
        epoch + 1 >= self.epoch()
    }

    /// 登记一个槽（纹理可能还没分配）；总量超出预算时回收不是最近画过的其他槽的纹理。
    pub fn admit(&self, slot: &Arc<CacheSlot>) {
        {
            let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
            slots.retain(|w| w.strong_count() > 0);
            if !slots
                .iter()
                .any(|w| std::ptr::eq(w.as_ptr(), Arc::as_ptr(slot)))
            {
                slots.push(Arc::downgrade(slot));
            }
        }
        self.evict(Some(slot), 0);
    }

    /// 总量（层缓存 + 图集 + 将要分配的 `extra`）超出预算时，按最近使用回收层缓存（`keep` 和这一帧、上一帧画过的
    /// 除外）。返回回收后的总量（不含 `extra`）。
    pub fn evict(&self, keep: Option<&Arc<CacheSlot>>, extra: u64) -> u64 {
        let atlas = self.atlas_bytes();
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        let live: Vec<Arc<CacheSlot>> = slots.iter().filter_map(Weak::upgrade).collect();
        drop(slots);
        let bytes = |s: &CacheSlot| {
            s.tex
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .as_ref()
                .map_or(0, |c| c.bytes)
        };
        let atlases: Vec<Arc<dyn Evictable>> = self
            .atlases
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .filter_map(Weak::upgrade)
            .collect();
        let mut used: u64 = live.iter().map(|s| bytes(s)).sum::<u64>() + atlas;
        while used + extra > LAYER_CACHE_BUDGET {
            // 最久没用的层缓存与最久没用的效果图集里取更久的那个（这一帧、上一帧用过的都不动）。
            let slot = live
                .iter()
                .filter(|s| {
                    keep.is_none_or(|k| !Arc::ptr_eq(s, k)) && bytes(s) > 0 && !self.recent(s)
                })
                .min_by_key(|s| s.last.load(Ordering::Relaxed));
            let fx = atlases
                .iter()
                .filter(|a| a.resident() && !self.recent_epoch(a.epoch().load(Ordering::Relaxed)))
                .min_by_key(|a| a.last().load(Ordering::Relaxed));
            let freed = match (slot, fx) {
                (Some(s), Some(a))
                    if a.last().load(Ordering::Relaxed) < s.last.load(Ordering::Relaxed) =>
                {
                    a.evict(&|e| self.recent_epoch(e))
                }
                (Some(s), _) => s
                    .tex
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .take()
                    .map_or(0, |c| c.bytes),
                (None, Some(a)) => a.evict(&|e| self.recent_epoch(e)),
                (None, None) => break,
            };
            // 图集在挑中之后被用到（另一线程的 `prepare`）时 `evict` 什么也不放；下一轮它已是"最近用过"，
            // 不会再被挑中，循环照样往前走。
            used = used.saturating_sub(freed);
        }
        used
    }

    /// 现有缓存纹理（层缓存 + 效果图集）的总字节数（测试、诊断）。
    pub fn used(&self) -> u64 {
        let atlas = self.atlas_bytes();
        let slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        atlas
            + slots
                .iter()
                .filter_map(Weak::upgrade)
                .map(|s| {
                    s.tex
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .as_ref()
                        .map_or(0, |c| c.bytes)
                })
                .sum::<u64>()
    }
}

impl crate::VizGpu {
    /// 层缓存纹理与登记的其他可回收纹理现在占用的显存（字节；所有画家合计，上限 [`LAYER_CACHE_BUDGET`]）。
    ///
    /// 例：一张 960×540 pt、ppp 2 的缓存层 → `1920 × 1080 × 4`。
    pub fn layer_cache_bytes(&self) -> u64 {
        self.cache_budget.used()
    }

    /// 其中登记的其他可回收纹理（[`Evictable`]，例如 eguichart 的效果图集）的字节数。例：没有效果 → `0`。
    pub fn fx_atlas_bytes(&self) -> u64 {
        self.cache_budget.atlas_bytes()
    }

    /// 分配过的层缓存纹理总数（诊断、测试）。例：一张缓存层画了 100 帧 → `1`。
    pub fn layer_cache_allocs(&self) -> u64 {
        self.cache_budget.allocs.load(Ordering::Relaxed)
    }
}

/// 层缓存纹理的字节数（RGBA8）。例：键的尺寸 `[100, 50]` → `20000`。
pub fn cache_bytes(key: ([u32; 2], [u32; 2], u32)) -> u64 {
    u64::from(key.0[0]) * u64::from(key.0[1]) * 4
}

/// 层缓存的键：（物理像素尺寸、拉伸、ppp）。例：`cache_key(vec2(100, 50), vec2(1, 1), 2.0).0` → `[200, 100]`。
pub fn cache_key(size: Vec2, scale: Vec2, ppp: f32) -> ([u32; 2], [u32; 2], u32) {
    let px = [
        (size.x * ppp).round().max(1.0) as u32,
        (size.y * ppp).round().max(1.0) as u32,
    ];
    (px, [scale.x.to_bits(), scale.y.to_bits()], ppp.to_bits())
}

/// 分配一张层缓存纹理（还没有内容）；超过设备的最大纹理边长时 `None`。
///
/// 例：`new_cache(device, &layout, &sampler, Bgra8Unorm, cache_key(..))` → `valid == false` 的缓存。
pub fn new_cache(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    sampler: &wgpu::Sampler,
    format: wgpu::TextureFormat,
    key: ([u32; 2], [u32; 2], u32),
) -> Option<LayerCache> {
    let px = key.0;
    let max = device.limits().max_texture_dimension_2d;
    if px[0] > max || px[1] > max {
        return None;
    }
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("vizgpu layer cache"),
        size: wgpu::Extent3d {
            width: px[0],
            height: px[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let view = texture.create_view(&Default::default());
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("vizgpu layer cache"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: wgpu::BindingResource::Sampler(sampler),
            },
        ],
    });
    Some(LayerCache {
        key,
        bind,
        _texture: texture,
        view,
        valid: false,
        state_ver: 0,
        bytes: cache_bytes(key),
    })
}
