//! 场景构建：布局 + 图元 + 细分，可以在后台线程跑（[`SceneJob::build`]），结果 [`ChartScene`] 交回 UI 线程。
//!
//! 流程（设计见 `docs/eguichart-gpu-design.md` §3.1、§5）：
//!
//! ```text
//! UI 线程  Chart::show_scene ── 场景过期 ──> SceneJob（Arc<Prepared>、尺寸、状态、ppp；O(1) 克隆）
//!            ├ 估计耗时 ≤ 同步预算：当场 build（小图同帧重新布局，没有延迟）
//!            └ 否则：ChartResponse::build 交给宿主 → Chart::begin_build → 后台 SceneJob::build
//!                    → 宿主事件（gsdv 的 AppEvent::ChartSceneReady）→ Chart::accept_scene（O(1)）
//! ```
//!
//! UI 线程每帧只画已有场景的形状（`Arc` 克隆；原点变了才平移一次并缓存）。

use crate::animate;
use crate::canvas::{Output, TessSink};
use crate::layout::{LayoutOptions, layout};
use crate::paint::{PaintInput, paint_plan};
use crate::plan::Plan;
use crate::scene::{SceneIr, SceneSink};
use crate::text::Fonts;
use egui::{Pos2, Rect, Vec2};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};
use termchart::image::ImageStore;
use termchart::model::Prepared;
use termchart::state::ChartState;

static NEXT_GENERATION: AtomicU64 = AtomicU64::new(1);

/// 全局递增的构建代数（不同图表之间也不重复，过期结果按它丢弃）。
pub(crate) fn next_generation() -> u64 {
    NEXT_GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// 场景的输入摘要：相同就不必重建。
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SceneKey {
    pub(crate) prepared: usize,
    pub(crate) size: (u32, u32),
    pub(crate) layout: u64,
    pub(crate) metrics: (u32, u32),
    pub(crate) style: u64,
    pub(crate) ppp: u32,
    pub(crate) images: u64,
    /// GPU 场景（换后端时要重建）。
    pub(crate) gpu: bool,
    /// GPU 交互状态（P7）：高亮 / 选中 / 图例高亮不进 `style`（写 GPU 状态 buffer，不重建）。
    pub(crate) gpu_state: bool,
}

impl SceneKey {
    /// 布局相同（只有样式 / 图片变了时可以复用布局；ppp 影响 M4 降采样的列数）。
    pub(crate) fn same_layout(&self, other: &SceneKey) -> bool {
        self.prepared == other.prepared
            && self.size == other.size
            && self.layout == other.layout
            && self.metrics == other.metrics
            // 布局的 M4 降采样按物理像素列（pixel_ratio = ppp）。
            && self.ppp == other.ppp
    }
}

/// 一次构建各阶段的耗时（基准分列、同步 / 后台判断都用它）。
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SceneTimings {
    /// 像素布局（G2 computeLayout、刻度、标签、图例）。复用布局时为 0。
    pub layout: Duration,
    /// 场景构建：图元记录成 [`SceneIr`]（没要求 IR 时为 0）。
    pub record: Duration,
    /// 细分成 egui 形状（CPU 路径）；GPU 路径是把 IR 编译成实例 / 网格。
    pub tessellate: Duration,
    /// GPU 路径：创建 buffer 并写入（不等 GPU 完成）。
    pub upload: Duration,
}

impl SceneTimings {
    /// 总耗时。
    pub fn total(&self) -> Duration {
        self.layout + self.record + self.tessellate + self.upload
    }
}

/// 构建好的场景：布局、CPU 路径的形状、可选的图元 IR（局部坐标，原点为图表左上角）。
pub struct ChartScene {
    /// 输入摘要。
    pub key: SceneKey,
    /// 构建代数（[`SceneJob::generation`]）。
    pub generation: u64,
    /// 布局（交互、tooltip 用）。
    pub plan: Arc<Plan>,
    /// 细分好的形状（已平移到 [`ChartScene::origin`]）。GPU 场景时只有文字、图片等 egui 形状，
    /// 由 [`ChartScene::gpu`] 的层引用。
    pub output: Arc<Output>,
    /// GPU 场景（宿主给了 `ChartGpu` 时；feature `gpu`）。
    #[cfg(feature = "gpu")]
    pub gpu: Option<Arc<crate::gpu::scene::GpuScene>>,
    /// 构建时的图表尺寸（旧场景按统一变量拉伸到新尺寸用）。
    pub size: Vec2,
    /// `output` 所在的原点（构建请求时图表的左上角；之后原点变了由 UI 线程平移一份并缓存）。
    pub origin: Pos2,
    /// 图元 IR（[`SceneJob::with_ir`] 要求时才有；GPU 后端从 P2 起消费）。
    pub ir: Option<SceneIr>,
    /// 绘制时发现还缺的图片地址。
    pub missing_images: Vec<String>,
    /// 有图片还在后台解码（解码完成后需要重建）。
    pub pending_images: bool,
    /// 构建它的任务带着 [`crate::Chart::play_enter`] 要求的 enter 动画。
    pub replays_enter: bool,
    /// 构建开始时的解码完成次数（[`crate::image::decode_epoch`]）：有图片在解码的场景只在这个数变了之后重建。
    pub image_epoch: u64,
    /// 各阶段耗时。
    pub timings: SceneTimings,
    /// 数据行数（耗时模型用）。
    pub rows: usize,
    /// `output` 引用的纹理（CPU 路径的像素场、超大图的光栅；随场景释放）。
    pub textures: Vec<egui::TextureHandle>,
    /// 渐进绘制的粗略版本（[`SceneJob::build_progressive`]：抽样数据；同一代数的完整场景随后到达）。
    pub coarse: bool,
    /// 动画来源（带标签的 IR；下一段动画的起点从这里取）。开了动画的图才有。
    pub anim_src: Option<Arc<animate::AnimSource>>,
    /// 这张场景要播放的动画（[`SceneJob`] 带了 [`animate::AnimInput`] 时）。
    pub anim: Option<AnimScene>,
    /// 给了 GPU 后端、这张场景却走了 CPU 路径的原因（buffer 超过设备上限、构建失败退回；
    /// [`crate::Chart::accept_scene`] 记住，之后这张图走 CPU 路径，直到换数据或换后端）。
    pub gpu_fallback: Option<String>,
}

/// 一段编译好的动画：CPU 路径逐帧插值用的 [`animate::AnimIr`]，GPU 路径另有上传好的动画场景。
pub struct AnimScene {
    /// 动画（时间参数、起点 / 终点图元）。
    pub ir: Arc<animate::AnimIr>,
    /// GPU 动画场景与它的 egui 形状（文字；局部坐标）。
    #[cfg(feature = "gpu")]
    pub gpu: Option<(Arc<crate::gpu::scene::GpuScene>, Arc<Output>)>,
    /// 编译耗时（后台；含 GPU 编译与上传）。
    pub build: Duration,
    /// 其中 [`animate::AnimIr::build`]（配对、起点）的耗时。
    pub ir_build: Duration,
}

impl std::fmt::Debug for ChartScene {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ChartScene")
            .field("generation", &self.generation)
            .field("shapes", &self.output.len())
            .field("timings", &self.timings)
            .finish_non_exhaustive()
    }
}

/// 一次场景构建的全部输入（`Send`，克隆便宜）。由 [`crate::Chart::show_scene`] /
/// [`crate::Chart::scene_job`] 产生，在任意线程 [`SceneJob::build`]。
#[derive(Clone)]
pub struct SceneJob {
    pub(crate) prepared: Arc<Prepared>,
    pub(crate) size: Vec2,
    pub(crate) origin: Pos2,
    pub(crate) state: ChartState,
    pub(crate) options: LayoutOptions,
    pub(crate) images: ImageStore,
    pub(crate) ppp: f32,
    pub(crate) key: SceneKey,
    pub(crate) generation: u64,
    pub(crate) reuse_plan: Option<Arc<Plan>>,
    pub(crate) record_ir: bool,
    pub(crate) rows: usize,
    pub(crate) estimate: Duration,
    #[cfg(feature = "gpu")]
    pub(crate) gpu: Option<crate::gpu::ChartGpu>,
    /// 记录带动画标签的 IR、留下 [`ChartScene::anim_src`]（开了动画的图）。
    pub(crate) anim_source: bool,
    /// 要播放的动画（起点、打断时此刻的样子）。
    pub(crate) anim: Option<animate::AnimInput>,
    /// GPU 交互状态（P7）：按普通状态记录、编译时记图元号（[`crate::gpu::state`]）。
    #[cfg_attr(not(feature = "gpu"), allow(dead_code))]
    pub(crate) gpu_state: bool,
    /// 这个任务带着 [`crate::Chart::play_enter`] 要求的 enter 动画（宿主接下任务时清掉请求）。
    pub(crate) replays_enter: bool,
}

/// 去掉只影响样式的交互状态（高亮、选中、图例高亮、区域高亮）：GPU 状态模式按普通状态记录场景。
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub(crate) fn strip_style(state: &ChartState) -> ChartState {
    let mut s = state.clone();
    s.active.clear();
    s.selected.clear();
    s.legend_active.clear();
    s.active_region = None;
    s
}

/// 有只影响样式的交互状态。
#[cfg_attr(not(feature = "gpu"), allow(dead_code))]
pub(crate) fn has_style_state(state: &ChartState) -> bool {
    !state.active.is_empty()
        || !state.selected.is_empty()
        || !state.legend_active.is_empty()
        || state.active_region.is_some()
}

/// 每个视图的定义域窗口（GPU 状态的缩放仿射；[`crate::gpu::state::ViewWindow`]）。
#[cfg(feature = "gpu")]
pub(crate) fn view_windows(
    prepared: &Prepared,
    plan: &Plan,
    state: &ChartState,
) -> Vec<crate::gpu::state::ViewWindow> {
    let none = ChartState::default();
    plan.views
        .iter()
        .enumerate()
        .map(|(vi, v)| {
            let prep = prepared
                .views
                .get(vi)
                .filter(|_| prepared.views.len() == plan.views.len());
            let w = |st: &ChartState, ch: &str| {
                prep.and_then(|p| termchart::layout::viewport(p, st, vi, ch))
            };
            crate::gpu::state::ViewWindow {
                built: [
                    w(state, "x").unwrap_or((0.0, 1.0)),
                    w(state, "y").unwrap_or((0.0, 1.0)),
                ],
                initial: [w(&none, "x"), w(&none, "y")],
                plot: [v.plot.min.x, v.plot.min.y, v.plot.max.x, v.plot.max.y],
                affine: prep.is_some() && !v.kind.polar && !v.kind.transposed,
            }
        })
        .collect()
}

impl std::fmt::Debug for SceneJob {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneJob")
            .field("generation", &self.generation)
            .field("size", &self.size)
            .field("rows", &self.rows)
            .field("estimate", &self.estimate)
            .finish_non_exhaustive()
    }
}

impl PartialEq for SceneJob {
    fn eq(&self, other: &Self) -> bool {
        self.generation == other.generation && self.key == other.key
    }
}

impl SceneJob {
    /// 构建代数（结果 [`ChartScene::generation`] 相同）。
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// 数据行数。
    pub fn rows(&self) -> usize {
        self.rows
    }

    /// 估计耗时（按这张图上次构建的每行耗时；没有历史时用保守的默认值）。
    pub fn estimate(&self) -> Duration {
        self.estimate
    }

    /// 同时记录图元 IR（GPU 后端、基准用）。
    pub fn with_ir(mut self, on: bool) -> SceneJob {
        self.record_ir = on;
        self
    }

    /// 渐进构建：数据行数 ≥ [`PROGRESSIVE_ROWS`] 且布局不能复用时，先用等距抽样的约 [`PROGRESSIVE_SAMPLE`] 行
    /// 建一个粗略场景交给 `coarse`（1000 万点约 0.1 s；[`ChartScene::coarse`]，同一代数，[`crate::Chart::accept_scene`]
    /// 接受它但仍等完整场景），再建完整场景返回。其余情况等于 [`SceneJob::build`]。后台线程调用。
    pub fn build_progressive(
        self,
        fonts: &dyn Fonts,
        coarse: impl FnOnce(ChartScene),
    ) -> ChartScene {
        self.build_progressive_with(fonts, PROGRESSIVE_ROWS, PROGRESSIVE_SAMPLE, coarse)
    }

    /// [`SceneJob::build_progressive`]，门槛与抽样行数由调用方给（测试）。
    pub fn build_progressive_with(
        self,
        fonts: &dyn Fonts,
        min_rows: usize,
        sample: usize,
        coarse: impl FnOnce(ChartScene),
    ) -> ChartScene {
        if self.rows >= min_rows
            && self.reuse_plan.is_none()
            && let Some(sampled) = sample_prepared(&self.prepared, sample)
        {
            let mut job = self.clone();
            job.prepared = Arc::new(sampled);
            let mut scene = job.build(fonts);
            scene.coarse = true;
            coarse(scene);
        }
        self.build(fonts)
    }

    /// [`SceneJob::build_progressive`]，捕获构建里的 panic：失败时返回信息，并记下它，宿主随后
    /// [`crate::Chart::abandon_build`] 时取回（计入失败次数、退避、退回 CPU；§2.20）。
    pub fn try_build_progressive(
        self,
        fonts: &dyn Fonts,
        coarse: impl FnOnce(ChartScene),
    ) -> Result<ChartScene, String> {
        let generation = self.generation;
        catch_build(generation, move || self.build_progressive(fonts, coarse))
    }

    /// [`SceneJob::build`]，捕获构建里的 panic（同 [`SceneJob::try_build_progressive`]）。
    pub fn try_build(self, fonts: &dyn Fonts) -> Result<ChartScene, String> {
        let generation = self.generation;
        catch_build(generation, move || self.build(fonts))
    }

    /// 构建（布局 + 图元 + 细分）。可在后台线程调用；`fonts` 一般是 `egui::Context`（`Send + Sync`）。
    pub fn build(self, fonts: &dyn Fonts) -> ChartScene {
        let image_epoch = crate::image::decode_epoch();
        let t = Instant::now();
        let reused = self.reuse_plan.is_some();
        let plan = match self.reuse_plan {
            Some(plan) => plan,
            None => Arc::new(layout(
                &self.prepared,
                self.size,
                &self.state,
                fonts,
                &LayoutOptions {
                    pixel_ratio: self.ppp,
                    ..self.options
                },
            )),
        };
        let layout_time = if reused { Duration::ZERO } else { t.elapsed() };
        let mut timings = SceneTimings {
            layout: layout_time,
            ..SceneTimings::default()
        };
        #[cfg_attr(not(feature = "gpu"), allow(unused_mut))]
        let mut key = self.key;
        #[cfg(feature = "gpu")]
        let mut gpu_scene = None;
        #[cfg_attr(not(feature = "gpu"), allow(unused_mut))]
        let mut gpu_fallback = None;
        #[cfg(feature = "gpu")]
        let gpu_built = if let Some(gpu) = &self.gpu {
            'gpu: {
                let t = Instant::now();
                // GPU 交互状态（P7）：按普通状态记录、记下图元号，状态样式在 shader 里叠加。
                let stripped;
                let rec_state = if self.gpu_state {
                    stripped = strip_style(&self.state);
                    &stripped
                } else {
                    &self.state
                };
                let (mut ir, mut pending, mut missing) = record(
                    &plan,
                    self.size,
                    rec_state,
                    &self.options,
                    Some(&self.images),
                    fonts,
                    self.ppp,
                    self.anim_source,
                    self.gpu_state,
                );
                timings.record = t.elapsed();
                let t = Instant::now();
                let meta = self.gpu_state.then(|| {
                    Arc::new(crate::gpu::state::StateMeta::build(
                        &plan,
                        view_windows(&self.prepared, &plan, &self.state),
                        &ir.aliases,
                    ))
                });
                let mut data = crate::gpu::scene::compile_with(
                    &ir,
                    fonts,
                    self.options.metrics,
                    self.ppp,
                    Some(&self.images),
                    meta.as_ref().filter(|m| m.ok),
                );
                let state_ok = meta.as_ref().is_some_and(|m| m.ok) && !data.bakes_state();
                if self.gpu_state && !state_ok {
                    // 像素场、效果组、渐变的状态样式：GPU 状态表达不了，这张图退回烘焙状态（宿主记住，之后按旧规则重建）。
                    key.gpu_state = false;
                    key.style = crate::chart::style_key(&self.state);
                    if has_style_state(&self.state) {
                        let t = Instant::now();
                        (ir, pending, missing) = record(
                            &plan,
                            self.size,
                            &self.state,
                            &self.options,
                            Some(&self.images),
                            fonts,
                            self.ppp,
                            self.anim_source,
                            false,
                        );
                        timings.record += t.elapsed();
                        data = crate::gpu::scene::compile(
                            &ir,
                            fonts,
                            self.options.metrics,
                            self.ppp,
                            Some(&self.images),
                        );
                    }
                }
                if gpu.merge_layers {
                    data.merge_layers(self.ppp);
                }
                if let Err(e) = data.check_limits(&gpu.device.limits()) {
                    // 超过设备上限的 buffer（例如 600 万格的 heatmap、上亿个点）：这张图退回 CPU 路径（超大网格在那里光栅化）。
                    key.gpu = false;
                    key.gpu_state = false;
                    key.style = crate::chart::style_key(&self.state);
                    gpu_fallback = Some(e);
                    break 'gpu None;
                }
                timings.tessellate = t.elapsed();
                let t = Instant::now();
                let state = meta
                    .filter(|_| state_ok)
                    .map(|m| Arc::new(crate::gpu::state::GpuState::upload(gpu, m)));
                let (scene, shapes) = crate::gpu::scene::GpuScene::upload_with_state(
                    gpu, data, self.size, self.ppp, state,
                );
                timings.upload = t.elapsed();
                gpu_scene = Some(Arc::new(scene));
                Some((
                    shapes,
                    (self.record_ir || self.anim_source).then_some(ir),
                    pending,
                    missing,
                ))
            }
        } else {
            None
        };
        #[cfg(not(feature = "gpu"))]
        let gpu_built: Option<(Output, Option<SceneIr>, bool, Vec<String>)> = None;
        let gpu_built_flag = gpu_built.is_some();
        let mut textures = Vec::new();
        let (mut output, ir, pending_images, missing_images) = if let Some(built) = gpu_built {
            built
        } else if self.record_ir || self.anim_source {
            let t = Instant::now();
            let (ir, pending, missing) = record(
                &plan,
                self.size,
                &self.state,
                &self.options,
                Some(&self.images),
                fonts,
                self.ppp,
                self.anim_source,
                false,
            );
            timings.record = t.elapsed();
            let t = Instant::now();
            let mut sink = TessSink::new(fonts, self.options.metrics, self.ppp, ir.base_clip);
            sink.images = Some(&self.images);
            sink.enable_raster(Rect::from_min_size(Pos2::ZERO, self.size));
            ir.replay(&mut sink);
            sink.end_raster();
            textures = std::mem::take(&mut sink.textures);
            let output = sink.finish();
            timings.tessellate = t.elapsed();
            (output, Some(ir), pending, missing)
        } else {
            let t = Instant::now();
            let (output, pending, missing, tex) = render(
                &plan,
                self.size,
                &self.state,
                &self.options,
                Some(&self.images),
                fonts,
                self.ppp,
            );
            timings.tessellate = t.elapsed();
            textures = tex;
            (output, None, pending, missing)
        };
        if !gpu_built_flag {
            limit_cpu_output(&mut output, self.size, fonts, &self.options, self.ppp);
        }
        translate_in_place(&mut output, self.origin);
        // 动画：带标签的 IR 作为下一段动画的来源；带了动画输入时编译这一段（GPU 路径再上传）。
        let mut ir = ir;
        let anim_src = if self.anim_source {
            ir.take().map(|ir| {
                Arc::new(animate::AnimSource::new(
                    plan.clone(),
                    Some(self.prepared.clone()),
                    Arc::new(ir),
                ))
            })
        } else {
            None
        };
        if self.record_ir && ir.is_none() {
            ir = anim_src.as_ref().map(|s| (*s.ir).clone());
        }
        let anim = match (&self.anim, &anim_src) {
            (Some(input), Some(src)) => {
                let t = Instant::now();
                animate::AnimIr::build(input, src, Some(fonts)).map(|a| {
                    let a = Arc::new(a);
                    let ir_build = t.elapsed();
                    #[cfg(feature = "gpu")]
                    let gpu = self.gpu.as_ref().filter(|_| gpu_built_flag).and_then(|g| {
                        // 超过 storage 绑定上限或动画字节预算：不播 GPU 动画（直接换成终点）。
                        crate::gpu::anim::build(
                            g,
                            &a,
                            fonts,
                            self.options.metrics,
                            self.ppp,
                            Some(&self.images),
                            self.size,
                            gpu_scene.as_ref().and_then(|s| s.state.clone()),
                        )
                        .map(|(scene, shapes)| (scene, Arc::new(shapes)))
                        .ok()
                    });
                    AnimScene {
                        ir: a,
                        #[cfg(feature = "gpu")]
                        gpu,
                        build: t.elapsed(),
                        ir_build,
                    }
                })
            }
            _ => None,
        };
        ChartScene {
            key,
            generation: self.generation,
            plan,
            output: Arc::new(output),
            #[cfg(feature = "gpu")]
            gpu: gpu_scene,
            size: self.size,
            origin: self.origin,
            ir,
            missing_images,
            pending_images,
            image_epoch,
            replays_enter: self.replays_enter,
            timings,
            rows: self.rows,
            textures,
            coarse: false,
            anim_src,
            anim,
            gpu_fallback,
        }
    }
}

/// 最近的构建失败信息（代数 → 信息；[`crate::Chart::abandon_build`] 取回）。只留最近几条。
static FAILURES: std::sync::Mutex<Vec<(u64, String)>> = std::sync::Mutex::new(Vec::new());

fn catch_build(generation: u64, f: impl FnOnce() -> ChartScene) -> Result<ChartScene, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).map_err(|payload| {
        let msg = payload
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".to_owned());
        let msg = format!("chart build panicked: {msg}");
        let mut list = FAILURES.lock().unwrap_or_else(|e| e.into_inner());
        if list.len() >= 32 {
            list.remove(0);
        }
        list.push((generation, msg.clone()));
        msg
    })
}

/// 取回代数 `generation` 的构建失败信息。
pub(crate) fn take_failure(generation: u64) -> Option<String> {
    let mut list = FAILURES.lock().unwrap_or_else(|e| e.into_inner());
    let i = list.iter().position(|(g, _)| *g == generation)?;
    Some(list.remove(i).1)
}

/// CPU 路径一张图细分出的网格上限（顶点 + 索引字节）。egui-wgpu 把一帧的全部网格放进一个顶点 buffer 和一个
/// 索引 buffer，单个 buffer 超过设备上限（默认 256 MB）时 wgpu 校验失败、应用直接退出；几张 30 万行的大图同在视口
/// 里就会超（实测：面积 + 柱各 30 万行，索引 buffer 355 MB）。超出时 CPU 路径把几何光栅化成一张图片
/// （[`TessSink::enable_raster`]，后台线程），文字仍是矢量；没有纹理系统时只保留文字，在图中央写一行说明。
pub const CPU_MESH_BUDGET_BYTES: usize = 64 << 20;

/// 网格的（顶点数，索引数）。
fn mesh_counts(shape: &egui::Shape) -> (usize, usize) {
    match shape {
        egui::Shape::Mesh(m) => (m.vertices.len(), m.indices.len()),
        egui::Shape::Vec(list) => list.iter().fold((0, 0), |a, s| {
            let b = mesh_counts(s);
            (a.0 + b.0, a.1 + b.1)
        }),
        _ => (0, 0),
    }
}

/// CPU 路径的网格超过 [`CPU_MESH_BUDGET_BYTES`] 时只保留文字，加一行说明（GPU 路径不受影响）。
fn limit_cpu_output(
    output: &mut Output,
    size: Vec2,
    fonts: &dyn Fonts,
    options: &LayoutOptions,
    ppp: f32,
) {
    let (vertices, indices) = output
        .iter()
        .map(|(_, s)| mesh_counts(s))
        .fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let bytes = vertices * std::mem::size_of::<egui::epaint::Vertex>() + indices * 4;
    if bytes <= CPU_MESH_BUDGET_BYTES {
        return;
    }
    output.retain(|(_, s)| matches!(s, egui::Shape::Text(_)));
    let rect = Rect::from_min_size(Pos2::ZERO, size);
    let mut sink = TessSink::new(fonts, options.metrics, ppp, rect);
    sink.text(
        &format!(
            "Too large for the CPU renderer ({} MB of mesh); needs the GPU renderer",
            bytes >> 20
        ),
        rect.center(),
        13.0,
        egui::Color32::from_gray(128),
        Vec2::splat(0.5),
        0.0,
        false,
    );
    output.extend(sink.finish());
}

/// 渐进构建的门槛（全部 mark 的数据行数）。
pub const PROGRESSIVE_ROWS: usize = 2_000_000;

/// 渐进构建的粗略场景大约取这么多行（每个大 mark 等距抽样）。
pub const PROGRESSIVE_SAMPLE: usize = 500_000;

/// 等距抽样的 prepare 结果：每个行数超过 `target` 的点 / 柱 / 格 mark 只保留每 k 行中的一行（比例尺沿用完整数据的）。
/// 没有要抽样的 mark 时 `None`。
fn sample_prepared(prepared: &Prepared, target: usize) -> Option<Prepared> {
    let mut sampled = prepared.clone();
    let mut any = false;
    for mark in sampled.views.iter_mut().flat_map(|v| v.marks.iter_mut()) {
        let n = mark.state.index.len();
        // 折线、面积等按像素列 M4 降采样，完整构建本来就快；只抽样逐项绘制的 mark。
        if n > target && matches!(&*mark.kind, "point" | "interval" | "cell" | "rect") {
            let k = n.div_ceil(target);
            mark.state.index = mark.state.index.iter().step_by(k).copied().collect();
            any = true;
        }
    }
    any.then_some(sampled)
}

/// 场景构建参数（除 prepare 结果之外的全部输入）：数据还在后台 prepare 时先在 UI 线程取下
/// （[`crate::Chart::scene_params`]，按上一次显示的位置、尺寸与 ppp），prepare 完成后在同一个后台任务里
/// [`SceneParams::job`] + [`SceneJob::build`]（Live Panel 的流式追加）。
#[derive(Clone)]
pub struct SceneParams {
    pub(crate) rect: Rect,
    pub(crate) ppp: f32,
    pub(crate) state: ChartState,
    pub(crate) options: LayoutOptions,
    pub(crate) images: ImageStore,
    pub(crate) images_version: u64,
    #[cfg(feature = "gpu")]
    pub(crate) gpu: Option<crate::gpu::ChartGpu>,
    pub(crate) anim_source: bool,
    pub(crate) anim: Option<animate::AnimInput>,
    /// GPU 交互状态（P7）。
    pub(crate) gpu_state: bool,
}

impl std::fmt::Debug for SceneParams {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SceneParams")
            .field("rect", &self.rect)
            .field("ppp", &self.ppp)
            .finish_non_exhaustive()
    }
}

impl SceneParams {
    /// 配上 prepare 结果得到构建任务（新的代数；布局不复用）。
    pub fn job(self, prepared: Arc<Prepared>) -> SceneJob {
        let size = self.rect.size();
        let key = scene_key(
            &prepared,
            size,
            &self.state,
            self.options,
            self.ppp,
            self.images_version,
            gpu_enabled(&self),
            self.gpu_state && gpu_enabled(&self),
        );
        let rows = rows(&prepared);
        SceneJob {
            prepared,
            size,
            origin: self.rect.min,
            state: self.state,
            options: self.options,
            images: self.images,
            ppp: self.ppp,
            key,
            generation: next_generation(),
            reuse_plan: None,
            record_ir: false,
            rows,
            estimate: Duration::ZERO,
            #[cfg(feature = "gpu")]
            gpu: self.gpu,
            anim_source: self.anim_source,
            anim: self.anim,
            gpu_state: key.gpu_state,
            replays_enter: false,
        }
    }
}

#[cfg(feature = "gpu")]
fn gpu_enabled(p: &SceneParams) -> bool {
    p.gpu.is_some()
}

#[cfg(not(feature = "gpu"))]
fn gpu_enabled(_: &SceneParams) -> bool {
    false
}

/// 场景摘要。
pub(crate) fn scene_key(
    prepared: &Arc<Prepared>,
    size: Vec2,
    state: &ChartState,
    options: LayoutOptions,
    ppp: f32,
    images_version: u64,
    gpu: bool,
    gpu_state: bool,
) -> SceneKey {
    SceneKey {
        prepared: Arc::as_ptr(prepared) as usize,
        size: (size.x.to_bits(), size.y.to_bits()),
        layout: state.layout_key(),
        metrics: (
            options.metrics.line_ratio.to_bits(),
            options.metrics.line_offset.to_bits(),
        ),
        style: if gpu_state {
            crate::chart::hover_key(state)
        } else {
            crate::chart::style_key(state)
        },
        ppp: ppp.to_bits(),
        images: images_version,
        gpu,
        gpu_state,
    }
}

/// 后台释放队列的容量（项数）。满了（释放线程跟不上）时就地释放，不让垃圾无限堆积（§2.20）。
pub const DROP_QUEUE_CAPACITY: usize = 64;

type Garbage = Box<dyn Send>;
type DropSender = std::sync::Mutex<std::sync::mpsc::SyncSender<Garbage>>;

fn dropper() -> Option<&'static DropSender> {
    static DROPPER: std::sync::OnceLock<Option<DropSender>> = std::sync::OnceLock::new();
    DROPPER
        .get_or_init(|| {
            let (tx, rx) = std::sync::mpsc::sync_channel::<Garbage>(DROP_QUEUE_CAPACITY);
            std::thread::Builder::new()
                .name("eguichart-drop".into())
                .spawn(move || {
                    for garbage in rx {
                        drop(garbage)
                    }
                })
                .ok()
                .map(|_| std::sync::Mutex::new(tx))
        })
        .as_ref()
}

/// 在后台线程释放 `value`（旧场景、旧布局：大图的网格和图元有几十 MB，在 UI 线程释放要几毫秒）。
/// 一个常驻线程按顺序释放；队列满（[`DROP_QUEUE_CAPACITY`]）或线程起不来时就地释放。
pub fn drop_in_background<T: Send + 'static>(value: T) {
    let garbage: Garbage = Box::new(value);
    let rejected = match dropper().map(|tx| tx.lock()) {
        Some(Ok(tx)) => match tx.try_send(garbage) {
            Ok(()) => None,
            Err(std::sync::mpsc::TrySendError::Full(g))
            | Err(std::sync::mpsc::TrySendError::Disconnected(g)) => Some(g),
        },
        _ => Some(garbage),
    };
    // 锁已放开：就地释放（可能要几毫秒，但不会无限积压）。
    drop(rejected);
}

/// 等后台释放队列里已有的东西都释放完（基准、性能关卡在测量前调用：上一个测试的垃圾不在测量期间释放）。
pub fn flush_background_drops() {
    struct Signal(std::sync::mpsc::SyncSender<()>);
    impl Drop for Signal {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    let (tx, rx) = std::sync::mpsc::sync_channel(1);
    let sent = match dropper().map(|d| d.lock()) {
        Some(Ok(d)) => d.send(Box::new(Signal(tx))).is_ok(),
        _ => false,
    };
    if sent {
        let _ = rx.recv();
    }
}

/// 数据行数（全部视图的全部 mark）。
pub(crate) fn rows(prepared: &Prepared) -> usize {
    prepared
        .views
        .iter()
        .flat_map(|v| v.marks.iter())
        .map(|m| m.state.index.len())
        .sum()
}

/// 画布范围：图表局部坐标，四周放宽（越界的标签、tooltip 由宿主裁剪）。
pub(crate) fn local_clip(size: Vec2) -> Rect {
    Rect::from_min_size(Pos2::ZERO, size).expand(4096.0)
}

/// 用 CPU 路径画一张布局（局部坐标）：返回形状、是否有图片在解码、还缺的图片。
pub(crate) fn render(
    plan: &Plan,
    size: Vec2,
    state: &ChartState,
    options: &LayoutOptions,
    images: Option<&ImageStore>,
    fonts: &dyn Fonts,
    ppp: f32,
) -> (Output, bool, Vec<String>, Vec<egui::TextureHandle>) {
    let mut canvas = TessSink::new(fonts, options.metrics, ppp, local_clip(size));
    canvas.images = images;
    canvas.enable_raster(Rect::from_min_size(Pos2::ZERO, size));
    let input = PaintInput {
        plan,
        styles: &plan.styles,
        state,
        animated: None,
        alpha: None,
    };
    paint_plan(&input, &mut canvas);
    let pending = canvas.pending_images;
    let missing = std::mem::take(&mut canvas.missing_images);
    canvas.end_raster();
    let textures = std::mem::take(&mut canvas.textures);
    (canvas.finish(), pending, missing, textures)
}

/// 把一张布局记录成图元 IR（局部坐标）；`tags` 时记录动画标签（[`animate::tag`]）。
#[allow(clippy::too_many_arguments)]
pub(crate) fn record(
    plan: &Plan,
    size: Vec2,
    state: &ChartState,
    options: &LayoutOptions,
    images: Option<&ImageStore>,
    fonts: &dyn Fonts,
    ppp: f32,
    tags: bool,
    ids: bool,
) -> (SceneIr, bool, Vec<String>) {
    let mut sink = SceneSink::new(fonts, options.metrics, ppp, local_clip(size), images);
    if tags {
        sink = sink.with_tags();
    }
    if ids {
        sink = sink.with_ids();
    }
    let input = PaintInput {
        plan,
        styles: &plan.styles,
        state,
        animated: None,
        alpha: None,
    };
    paint_plan(&input, &mut sink);
    let pending = sink.pending_images;
    let missing = std::mem::take(&mut sink.missing_images);
    (sink.finish(), pending, missing)
}

/// 把局部坐标的形状平移到 `origin`（复制一份）。
#[cfg(feature = "gpu")]
pub(crate) fn translate(out: &Output, origin: Pos2) -> Output {
    let mut out = out.clone();
    translate_in_place(&mut out, origin);
    out
}

/// 原地把局部坐标的形状平移到 `origin`（原点为零时不动）。
pub(crate) fn translate_in_place(out: &mut Output, origin: Pos2) {
    let delta = origin.to_vec2();
    if delta == Vec2::ZERO {
        return;
    }
    for (clip, shape) in out {
        *clip = clip.translate(delta);
        shape.translate(delta);
    }
}

/// CPU 路径的一帧动画：[`animate::AnimIr::frame`] 插值后重放到细分器（局部坐标）。
pub(crate) fn replay_frame(
    ir: &animate::AnimIr,
    ms: f32,
    fonts: &dyn Fonts,
    options: &LayoutOptions,
    images: &ImageStore,
    ppp: f32,
    size: Vec2,
) -> Output {
    let frame = ir.frame(ms);
    let mut sink = TessSink::new(fonts, options.metrics, ppp, local_clip(size));
    sink.images = Some(images);
    frame.replay(&mut sink);
    sink.finish()
}
