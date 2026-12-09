//! 宿主缓存（`docs/g6-design.md` §9.4）：一张图的当前 GPU 场景、后台编译、档位重编译、动画时间线。
//!
//! - 换图（几何的 `Arc` 换了）：交给 [`Animator`]：几何有 `motion` 时后台建过渡（tween + 两份结构稳定的编译 +
//!   目标的静止场景，`gpu::anim::build`），建好之前继续画旧场景（拖动松手的位移保持住），建好后每帧只写时间、
//!   派发插值，结束换成目标的静止场景；没有 `motion` 时立刻在后台按当前缩放编译目标（编好之前这一帧走 CPU）。
//! - 缩放停下 [`SETTLE`] 秒后，若当前缩放与场景档位差超过 1%：后台按当前缩放重编译（文字按新字号光栅化）；
//!   编译期间照常用旧场景（SDF 随视图缩放，只有文字是拉伸的）。平移从不重编译。
//! - 同时最多一个编译在跑；期间又要求的只记最新一个，跑完再开（最新者胜）。过渡的构建同样一次一个、最新者胜。
//! - 第一个场景到达之前、没有设备或设备丢失时这一帧走 CPU（[`Drawn::Cpu`]，CPU 画家按 [`GpuDiagram::animator`]
//!   的帧画，过渡也照样播）。

use super::anim::BuildStats;
use super::compile::compile;
use super::scene::{Clock, GpuScene};
use super::state::{ElemState, slot_styles};
use crate::motion::{Animator, Built, Frame, Hold, Plan, vector_opts};
use crate::style::Style;
use std::sync::Arc;
use std::sync::mpsc;
use std::time::Instant;
use vizcomp::anim_clock;
use vizgpu::VizGpu;
use vizshape::geom::Geometry;
use vizshape::tween::Cause;

/// 缩放停下多久（秒）后按新档位重编译。
pub const SETTLE: f64 = 0.15;

/// 一次编译的键：几何（`Arc` 地址）、宿主的修订号、档位（位模式）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Key {
    /// 几何的 `Arc` 地址。
    geom: usize,
    /// 修订号（样式变了宿主调 [`GpuDiagram::invalidate`]）。
    rev: u64,
    /// 档位。
    scale: u32,
}

/// 一次过渡构建随 tween 一起在后台建好的 GPU 场景。
pub struct GpuBuilt {
    /// 过渡场景（`None`：没有过渡，或结构 / 预算不允许在 GPU 上配对，这次过渡走 CPU）。
    tween: Option<GpuScene>,
    /// 目标几何的静止场景（过渡结束后换上）。
    target: (Key, GpuScene),
    /// 构建统计（tween、编译、上传）。
    pub stats: AnimStats,
}

/// 一次过渡构建的耗时（探针、关卡）。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AnimStats {
    /// tween 构建。
    pub tween: std::time::Duration,
    /// 过渡场景的编译与上传。
    pub scene: BuildStats,
    /// 目标静止场景的编译 + 上传。
    pub target: std::time::Duration,
    /// 过渡没能在 GPU 上配对的原因。
    pub fallback: Option<String>,
}

/// 这一帧的画法（[`GpuDiagram::frame`]）。
pub enum Drawn {
    /// GPU：场景 + 动画时钟；`hold` 是拖动松手后保持的位移（宿主把它写成元素状态里的拖动）。
    Gpu {
        /// 场景（静止或过渡）。
        scene: Arc<GpuScene>,
        /// 动画时钟。
        clock: Clock,
        /// 拖动保持。
        hold: Option<Hold>,
    },
    /// CPU：按 [`GpuDiagram::animator`] 的帧画。
    Cpu,
}

/// 一张图的 GPU 缓存（宿主持有，跨帧保留）。
pub struct GpuDiagram {
    /// 设备。
    gpu: VizGpu,
    /// 当前静止场景。
    current: Option<Arc<GpuScene>>,
    /// 当前静止场景的键。
    current_key: Option<Key>,
    /// 在跑的编译。
    pending: Option<(Key, mpsc::Receiver<GpuScene>)>,
    /// 在跑的编译之后要开的（最新者胜）。
    wanted: Option<(Key, Arc<Geometry>, Style)>,
    /// 修订号。
    rev: u64,
    /// 上一帧的缩放与它开始的时间（判断缩放停下）。
    last_zoom: Option<(f32, f64)>,
    /// 帧号（paint 回调分视图槽）。
    frame: u64,
    /// 动画时间线（附加数据是后台建好的 GPU 场景）。
    pub(crate) anim: Animator<GpuBuilt>,
    /// 当前过渡的 GPU 场景（`None` 时这次过渡走 CPU）。
    tween_scene: Option<Arc<GpuScene>>,
    /// CPU 降级路径的复用缓冲。
    pub(crate) scratch: crate::motion::Scratch,
    /// 循环时间（毫秒；不可见时停在最后的值）。
    loop_ms: f32,
    /// 最近一帧算出的下一帧唤醒时间。
    next: Option<Instant>,
    /// 最近一次过渡构建的统计。
    pub last_stats: Option<AnimStats>,
    /// 测试 / 探针钉住的时刻（`None` = `Instant::now()`）。
    pub now: Option<Instant>,
    /// 元素状态（宿主改，回调读）。
    pub state: Arc<ElemState>,
    /// 后台编译次数（探针、关卡看）。
    pub builds: u64,
    /// unselected 用 inactive 外观（click-select 的 `unselectedState`；改了要 [`GpuDiagram::invalidate`]）。
    pub dim_unselected: bool,
}

impl GpuDiagram {
    /// 新缓存。示例：`GpuDiagram::new(gpu)` -> 没有场景，`frame(..)` 第一次调用开始后台编译。
    pub fn new(gpu: VizGpu) -> GpuDiagram {
        GpuDiagram {
            gpu,
            current: None,
            current_key: None,
            pending: None,
            wanted: None,
            rev: 0,
            last_zoom: None,
            frame: 0,
            anim: Animator::default(),
            tween_scene: None,
            scratch: crate::motion::Scratch::default(),
            loop_ms: 0.0,
            next: None,
            last_stats: None,
            now: None,
            state: Arc::new(ElemState::default()),
            builds: 0,
            dim_unselected: false,
        }
    }

    /// 设备。示例：`d.gpu().info.name` -> 显卡名。
    pub fn gpu(&self) -> &VizGpu {
        &self.gpu
    }

    /// 样式等几何以外的输入变了：下一帧重编译。示例：切换深色主题后调用一次。
    pub fn invalidate(&mut self) {
        self.rev += 1;
    }

    /// 下一次换几何的原因（宿主在换几何之前设；默认 `Data`）。示例：`set_cause(Cause::Layout)`。
    pub fn set_cause(&mut self, cause: Cause) {
        self.anim.set_cause(cause);
    }

    /// 拖动松开：被拖的元素保持在落点，直到重排的几何到达并开始过渡。示例：见 [`Animator::hold`]。
    pub fn hold(&mut self, hold: Hold) {
        self.anim.hold(hold);
    }

    /// 时间线（CPU 降级路径按它的帧画）。示例：`d.animator().frame(now)`。
    pub fn animator(&self) -> &Animator<GpuBuilt> {
        &self.anim
    }

    /// 这一帧的时刻（钉住的或现在）。示例：`d.now = Some(t)` -> `clock() == t`。
    pub fn clock(&self) -> Instant {
        self.now.unwrap_or_else(Instant::now)
    }

    /// 循环时间（毫秒，最近一次 [`GpuDiagram::frame`] 的）。示例：可见时随墙钟走，不可见时停住。
    pub fn loop_ms(&self) -> f32 {
        self.loop_ms
    }

    /// 最近一帧算出的下一帧唤醒时间：过渡中 16 ms 后；有循环动效且可见 33 ms 后；否则 `None`（闲时不重绘）。
    ///
    /// 示例：静止、没有流动的图 -> `None`。
    pub fn next_wake(&self) -> Option<Instant> {
        self.next
    }

    /// 下一个帧号（每帧调一次，paint 回调用它分视图槽）。示例：连续两次 -> `1`、`2`。
    pub fn next_frame(&mut self) -> u64 {
        self.frame += 1;
        self.frame
    }

    /// 这一帧怎么画：推进时间线（收下建好的过渡、过渡结束换成目标、几何换了开后台构建）、按显示的几何取静止场景
    /// （按需编译 / 档位重编译）。`now` 是 egui 时间（秒，判断缩放停下）；`visible = false` 时循环动效不推进。
    ///
    /// 示例：第一次调用 -> `Drawn::Cpu`（后台编译中）；编好之后 -> `Drawn::Gpu { scene, .. }`；过渡中 ->
    /// `Drawn::Gpu { clock: Clock { tween_ms: 250.0, .. }, .. }`。
    pub fn frame(
        &mut self,
        ctx: &egui::Context,
        geom: &Arc<Geometry>,
        style: &Style,
        zoom: f32,
        (now, visible): (f64, bool),
    ) -> Drawn {
        let clock = self.clock();
        if visible {
            self.loop_ms = anim_clock::loop_ms(clock);
        }
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        let (gpu, rev, dim) = (self.gpu.clone(), self.rev, self.dim_unselected);
        let (ctx2, style2) = (ctx.clone(), style.clone());
        let mut spawn = move |plan: Plan| spawn_build(&ctx2, &gpu, plan, &style2, zoom, rev, dim);
        if let Some(built) = self.anim.update(geom, clock, &mut spawn) {
            self.tween_scene = built.tween.map(Arc::new);
            let (key, scene) = built.target;
            // 过渡结束后的静止场景已经编好：直接换入（同一档位、同一修订号才算数）。
            if key.rev == self.rev {
                self.current = Some(Arc::new(scene));
                self.current_key = Some(key);
            }
            self.last_stats = Some(built.stats);
        }
        self.next = self.anim.next_frame(clock, visible);
        if self.gpu.is_lost() {
            return Drawn::Cpu;
        }
        match self.anim.frame(clock) {
            Frame::Empty => Drawn::Cpu,
            Frame::Tween { ms, .. } => match &self.tween_scene {
                Some(s) => Drawn::Gpu {
                    scene: s.clone(),
                    clock: Clock {
                        tween_ms: ms,
                        loop_ms: self.loop_ms,
                    },
                    hold: None,
                },
                None => Drawn::Cpu,
            },
            Frame::Still { geom: g, hold } => {
                let (g, hold) = (g.clone(), hold.cloned());
                match self.scene(ctx, &g, style, zoom, now) {
                    Some(scene) => Drawn::Gpu {
                        scene,
                        clock: Clock {
                            tween_ms: 0.0,
                            loop_ms: self.loop_ms,
                        },
                        hold,
                    },
                    None => Drawn::Cpu,
                }
            }
        }
    }

    /// 几何 `geom` 这一帧可用的静止场景（可能是旧档位的）；按需开始后台编译、收下编译好的场景。没有可用场景时
    /// `None`（宿主这一帧走 CPU 路径）。`now` 是 egui 时间（秒）。
    ///
    /// 示例：第一次调用 -> `None`（后台编译中）；编译好之后 -> `Some(场景)`；缩放停下 0.15s 后 -> 后台按新缩放
    /// 重编译，期间仍返回旧场景。
    pub fn scene(
        &mut self,
        ctx: &egui::Context,
        geom: &Arc<Geometry>,
        style: &Style,
        zoom: f32,
        now: f64,
    ) -> Option<Arc<GpuScene>> {
        if self.gpu.is_lost() {
            return None;
        }
        self.receive(ctx);
        let zoom = if zoom.is_finite() && zoom > 0.0 {
            zoom
        } else {
            1.0
        };
        let settled = match self.last_zoom {
            Some((z, t)) if z == zoom => now - t >= SETTLE,
            _ => {
                self.last_zoom = Some((zoom, now));
                false
            }
        };
        let geom_id = Arc::as_ptr(geom) as usize;
        let want = Key {
            geom: geom_id,
            rev: self.rev,
            scale: zoom.to_bits(),
        };
        let same_input = |k: &Key| k.geom == geom_id && k.rev == self.rev;
        let stale = !self.current_key.as_ref().is_some_and(same_input);
        let off_scale = self.current_key.as_ref().is_some_and(|k| {
            let s = f32::from_bits(k.scale);
            (zoom / s).ln().abs() > 0.01
        });
        let pending_same = |k: &Key| *k == want;
        let pending_input = self.pending.as_ref().is_some_and(|(k, _)| same_input(k));
        if stale && !pending_input {
            // 换图：立刻编译（按当前缩放）。
            self.request(ctx, want, geom.clone(), style.clone());
        } else if !stale
            && off_scale
            && !self.pending.as_ref().is_some_and(|(k, _)| pending_same(k))
        {
            if settled {
                self.request(ctx, want, geom.clone(), style.clone());
            } else {
                // 停下后再来一帧，才能发现"停下了"。
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(SETTLE));
            }
        }
        if stale {
            // 旧图的场景不能用（换图时内容不同）；样式修订（同一几何）也一样。
            return None;
        }
        self.current.clone()
    }

    /// 收下编译好的场景（有新的就换入并请求重画）。示例：后台刚编译完 -> `current` 换成它。
    fn receive(&mut self, ctx: &egui::Context) {
        let Some((key, rx)) = &self.pending else {
            return;
        };
        match rx.try_recv() {
            Ok(scene) => {
                self.current = Some(Arc::new(scene));
                self.current_key = Some(*key);
                self.pending = None;
                ctx.request_repaint();
            }
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => self.pending = None,
        }
        if let Some((k, g, s)) = self.wanted.take() {
            self.request(ctx, k, g, s);
        }
    }

    /// 开一次后台编译；已有在跑的就记成"之后要开的"。示例：连续请求三次 -> 一个在跑、只留最后一个等着。
    fn request(&mut self, ctx: &egui::Context, key: Key, geom: Arc<Geometry>, style: Style) {
        if self.pending.is_some() {
            self.wanted = Some((key, geom, style));
            return;
        }
        let (tx, rx) = mpsc::channel();
        let gpu = self.gpu.clone();
        let dim = self.dim_unselected;
        let ctx = ctx.clone();
        let scale = f32::from_bits(key.scale);
        self.builds += 1;
        // CPU 密集（排版、细分、装箱）：放在线程里，UI 线程不等。
        std::thread::spawn(move || {
            let dark = is_dark(&style, &geom);
            let data = compile(&ctx, &geom, &style, scale);
            let scene = GpuScene::upload(&gpu, data, &slot_styles(dark, scale, dim));
            if tx.send(scene).is_ok() {
                ctx.request_repaint();
            }
        });
        self.pending = Some((key, rx));
    }

    /// 同步编译并换入（测试、探针、关卡：不经后台线程）。示例：`d.build_now(ctx, &geom, &style, 1.0)` -> 场景。
    pub fn build_now(
        &mut self,
        ctx: &egui::Context,
        geom: &Arc<Geometry>,
        style: &Style,
        zoom: f32,
    ) -> Arc<GpuScene> {
        let dark = is_dark(style, geom);
        let data = compile(ctx, geom, style, zoom);
        let scene = Arc::new(GpuScene::upload(
            &self.gpu,
            data,
            &slot_styles(dark, zoom, self.dim_unselected),
        ));
        self.current = Some(scene.clone());
        self.current_key = Some(Key {
            geom: Arc::as_ptr(geom) as usize,
            rev: self.rev,
            scale: zoom.to_bits(),
        });
        self.pending = None;
        self.wanted = None;
        scene
    }

    /// 等在跑的编译与过渡构建完成并换入（探针、关卡、测试）。示例：`frame(..)` 之后 `wait(ctx)` -> 场景已就绪。
    pub fn wait(&mut self, ctx: &egui::Context) {
        while let Some((_, rx)) = &self.pending {
            match rx.recv() {
                Ok(scene) => {
                    let key = self.pending.take().map(|p| p.0);
                    self.current = Some(Arc::new(scene));
                    self.current_key = key;
                    if let Some((k, g, s)) = self.wanted.take() {
                        self.request(ctx, k, g, s);
                    }
                }
                Err(_) => self.pending = None,
            }
        }
        self.anim.wait();
    }
}

/// 后台构建一次过渡：tween（矢量选项）→ 过渡场景（结构对不上时交叉淡化，仍不行就不建）→ 目标的静止场景。
/// 好了请求重画。
///
/// 示例：节点平移的两张图 -> `Built { tween: Some, extra: GpuBuilt { tween: Some(场景), .. } }`。
fn spawn_build(
    ctx: &egui::Context,
    gpu: &VizGpu,
    plan: Plan,
    style: &Style,
    scale: f32,
    rev: u64,
    dim: bool,
) -> mpsc::Receiver<Built<GpuBuilt>> {
    let (tx, rx) = mpsc::channel();
    let (ctx, gpu, style) = (ctx.clone(), gpu.clone(), style.clone());
    std::thread::spawn(move || {
        let mut stats = AnimStats::default();
        let t0 = Instant::now();
        let tween = plan.tween(vector_opts()).map(Arc::new);
        stats.tween = t0.elapsed();
        let dark = is_dark(&style, &plan.to);
        let styles = slot_styles(dark, scale, dim);
        let anim = tween.as_ref().and_then(|tw| {
            match super::anim::build(&ctx, &gpu, tw, &style, scale, &styles) {
                Ok((scene, s)) => {
                    stats.scene = s;
                    Some(scene)
                }
                Err(e) => {
                    stats.fallback = Some(e);
                    None
                }
            }
        });
        let t1 = Instant::now();
        let target = GpuScene::upload(&gpu, compile(&ctx, &plan.to, &style, scale), &styles);
        stats.target = t1.elapsed();
        let key = Key {
            geom: Arc::as_ptr(&plan.to) as usize,
            rev,
            scale: scale.to_bits(),
        };
        let built = Built {
            target: plan.to,
            tween,
            extra: GpuBuilt {
                tween: anim,
                target: (key, target),
                stats,
            },
        };
        if tx.send(built).is_ok() {
            ctx.request_repaint();
        }
    });
    rx
}

/// 底色偏暗（G6 暗色主题、深色画家配色）：状态样式的描边用白色。
///
/// 示例：mermaid 默认配色 -> `false`；`theme: dark` 的 G6 图 -> `true`。
fn is_dark(style: &Style, geom: &Geometry) -> bool {
    let bg = style.palette_for(geom).bg;
    let l = 0.299 * f32::from(bg.r()) + 0.587 * f32::from(bg.g()) + 0.114 * f32::from(bg.b());
    l < 128.0
}
