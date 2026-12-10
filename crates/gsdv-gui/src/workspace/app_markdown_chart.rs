//! Markdown 预览 ```` ```chart ```` 块的 AppEvent 处理与后台构建派发。
//!
//! 状态与绘制在 `markdown_chart`；这里只做事件处理（合并状态、派发后台任务），
//! 不做解析、IO 或 prepare。

use super::*;
use crate::workspace::chart_image;
use std::sync::Arc;

/// 后台构建一个预览 chart 块的输入。
struct ChartBuildInput {
    source: Arc<str>,
    info: Arc<str>,
    /// 解析 `file=` / fetch 相对路径的起点（文档没有磁盘路径时为 `None`）。
    origin: Option<termchart::source::Origin>,
}

impl GsdvGuiApp {
    /// workspace 路径 -> 当前的文档序号（异步结果按路径路由，不按投递时的序号）。
    pub(super) fn workspace_document_index(&self, workspace: &std::path::Path) -> Option<usize> {
        self.common
            .workspace
            .slots
            .iter()
            .map(|slot| &slot.data)
            .position(|candidate| candidate.path == workspace)
            .filter(|index| *index < self.common.workspace.slots.len())
    }

    /// 按文档最新解析结果同步 chart 块（`MarkdownParsed` / `DocumentLoaded` 之后调用）。
    ///
    /// 只遍历已解析的 blocks；构建由预览绘制按需请求（Editor 模式与 TUI 不构建）。
    pub(super) fn sync_document_charts(&mut self, index: usize) {
        if let Some(slot) = self.common.workspace.slots.get_mut(index)
            && slot
                .document
                .native
                .markdown_charts
                .sync(&slot.document.native.markdown_preview_blocks)
        {
            invalidate_preview_metrics(&mut slot.document);
            let charts = &slot.document.native.markdown_charts;
            self.chart_deps.retain(
                &chart_deps::ChartDepOwner::Markdown {
                    workspace: slot.data.path.clone(),
                },
                |id| charts.contains(id),
            );
        }
        self.watch_document_diagrams(index);
    }

    /// 登记 mermaid 块 `file=` 读过的文件（每次解析结果到达时替换；没有 `file=` 的块撤销登记）。
    ///
    /// 为什么每次都登记：`file=` 块的内容为空，文件改了块标识也不变，`sync` 看不出变化；版本戳只在
    /// 后台解析读文件时记下，重新解析后换成新戳，轮询才不会反复触发。
    fn watch_document_diagrams(&self, index: usize) {
        let (Some(document), Some(workspace)) = (
            self.common
                .workspace
                .slots
                .get(index)
                .map(|slot| &slot.document),
            self.common
                .workspace
                .slots
                .get(index)
                .map(|slot| &slot.data),
        ) else {
            return;
        };
        let mut diagrams = Vec::new();
        crate::workspace::markdown_diagram::collect_diagram_blocks(
            &document.native.markdown_preview_blocks,
            &mut diagrams,
        );
        for block in diagrams {
            self.chart_deps.track(
                chart_deps::ChartDepOwner::Markdown {
                    workspace: workspace.path.clone(),
                },
                block.id,
                block.deps.clone(),
            );
        }
    }

    /// 块引用的外部文件变了：标成待重建（下次绘制派发构建，结果到达时播放 update 动画）。
    /// 文档或块已经不在时取消观察。
    pub(super) fn apply_markdown_chart_files_changed(&mut self, workspace: PathBuf, ids: Vec<u64>) {
        let owner = chart_deps::ChartDepOwner::Markdown {
            workspace: workspace.clone(),
        };
        let Some(index) = self.workspace_document_index(&workspace) else {
            for id in ids {
                self.chart_deps.forget(&owner, id);
            }
            return;
        };
        let Some(document) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
        else {
            return;
        };
        let mut reparse = false;
        for id in ids {
            if document.native.markdown_charts.is_diagram(id) {
                // mermaid 的 `file=` 在后台解析 Markdown 时读：重新解析整篇（只排队，update 里派发）。
                reparse = true;
            } else if !document.native.markdown_charts.files_changed(id) {
                self.chart_deps.forget(&owner, id);
            }
        }
        if reparse {
            self.pending_markdown_reparse
                .insert(self.common.workspace.slots[index].id);
        }
    }

    /// 处理预览发来的 chart 命令：`Prepare` 派发后台构建，其余只改块状态。
    pub(super) fn apply_markdown_chart_command(
        &mut self,
        index: usize,
        id: u64,
        command: markdown_chart::MarkdownChartCommand,
    ) {
        let Some(slot) = self.common.workspace.slots.get_mut(index) else {
            return;
        };
        let workspace = slot.data.path.clone();
        let document = &mut slot.document;
        if let markdown_chart::MarkdownChartCommand::Prepare { background } = command {
            if let Some(source) = document
                .native
                .markdown_charts
                .begin_prepare(id, &background)
            {
                let info = document
                    .native
                    .markdown_charts
                    .info(id)
                    .unwrap_or_else(|| Arc::from("chart"));
                let absolute = document.absolute_path.clone();
                // 只比较路径（不做 IO）；规范化与越界检查在后台解析时做。
                let origin = crate::workspace::chart_block::chart_origin(
                    absolute.as_deref(),
                    self.common
                        .workspace
                        .slots
                        .iter()
                        .map(|slot| &slot.data)
                        .map(|workspace| workspace.path.as_path()),
                );
                self.spawn_markdown_chart_build(
                    workspace,
                    id,
                    ChartBuildInput {
                        source,
                        info,
                        origin,
                    },
                    background,
                );
            }
            return;
        }
        if let markdown_chart::MarkdownChartCommand::BuildScene(job) = command {
            if document.native.markdown_charts.begin_scene(id, &job) {
                self.spawn_chart_scene_build(
                    markdown_chart::ChartSceneOwner::Markdown { workspace, id },
                    *job,
                );
            }
            return;
        }
        if let markdown_chart::MarkdownChartCommand::DiagramRelayout(mut job) = command {
            if document
                .native
                .markdown_charts
                .begin_relayout(id, &mut job)
                .is_some()
            {
                self.spawn_diagram_relayout(
                    markdown_chart::ChartSceneOwner::Markdown { workspace, id },
                    id,
                    *job,
                );
            }
            return;
        }
        if let markdown_chart::MarkdownChartCommand::LoadImages(srcs) = command {
            let fresh = document.native.markdown_charts.request_images(id, srcs);
            let base = document.absolute_path.clone();
            for src in fresh {
                self.spawn_markdown_chart_image(workspace.clone(), base.as_deref(), src);
            }
            return;
        }
        if document.native.markdown_charts.apply_command(id, command) {
            invalidate_preview_metrics(document);
        }
    }

    /// 合并后台构建结果；块已消失或主题背景过期时丢弃。返回是否装入（装入时调用方登记外部文件）。
    pub(super) fn apply_markdown_chart_prepared(
        &mut self,
        index: usize,
        id: u64,
        background: Arc<str>,
        result: Result<markdown_chart::PreparedChart, String>,
    ) -> bool {
        let Some(document) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
        else {
            return false;
        };
        if document
            .native
            .markdown_charts
            .apply_prepared(id, &background, result)
        {
            invalidate_preview_metrics(document);
            return true;
        }
        false
    }

    /// 创建图表 GPU 后端（与 egui-wgpu 共用 device / queue，O(1)），在后台预编译 pipeline，完成后投递
    /// `ChartGpuReady`；在那之前图表走 CPU 路径。软件 adapter、没有 wgpu 渲染状态、或
    /// `GSDV_CHART_GPU=0` 时不启用（CPU 路径）。
    pub(super) fn start_chart_gpu(
        &self,
        render_state: Option<&eguichart::gpu::egui_wgpu::RenderState>,
        samples: u32,
    ) {
        if std::env::var_os("GSDV_CHART_GPU").is_some_and(|v| v == "0") {
            eprintln!("gsdv: chart GPU backend disabled by GSDV_CHART_GPU=0");
            return;
        }
        let Some(render_state) = render_state else {
            return;
        };
        if let Err(reason) = eguichart::gpu::ChartGpu::check_capabilities(
            &render_state.adapter,
            &render_state.device,
        ) {
            eprintln!("gsdv: chart GPU backend unavailable ({reason}), charts use the CPU path");
            return;
        }
        let gpu = eguichart::gpu::ChartGpu::from_render_state(render_state, samples);
        if gpu.is_software() {
            eprintln!(
                "gsdv: software adapter ({}), charts use the CPU path",
                gpu.info.name
            );
            return;
        }
        let tx = self.app_event_tx.clone();
        let ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        {
            // device 丢失：回调在 wgpu 的线程上，只投递事件（持有这个后端的图表已自动改走 CPU 路径）。
            let (tx, ctx, repaint_controller) =
                (tx.clone(), ctx.clone(), repaint_controller.clone());
            gpu.on_device_lost(move |reason| {
                let _ = tx.send(AppEvent::ChartGpuLost(reason));
                if let Some(ctx) = &ctx {
                    repaint_controller.request_repaint(ctx);
                }
            });
        }
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let gpu = gsdv_core::task::spawn_blocking(move || {
                let started = std::time::Instant::now();
                gpu.warm_up();
                eprintln!(
                    "gsdv: chart pipelines compiled on {} in {:?}",
                    gpu.info.name,
                    started.elapsed()
                );
                gpu
            })
            .await;
            if let Ok(gpu) = gpu {
                let _ = tx.send(AppEvent::ChartGpuReady(Box::new(gpu)));
                if let Some(ctx) = &ctx {
                    repaint_controller.request_repaint(ctx);
                }
            }
        });
    }

    /// `ChartGpuReady` 处理：记下 GPU 后端（渲染时交给图表；图表在下一帧按 GPU 重建场景）。
    pub(super) fn apply_chart_gpu_ready(&mut self, gpu: eguichart::gpu::ChartGpu) {
        self.live_panel_view.chart_gpu = Some(gpu.clone());
        self.chart_gpu = Some(gpu);
    }

    /// `ChartGpuLost` 处理：丢掉 GPU 后端。图表在下一次绘制时 `set_gpu(None)`（渲染路径按 `uses_gpu` 与后端是否存在
    /// 同步）并按 CPU 路径重建；还没显示的图在显示时同样处理（eguichart 已把丢失 device 的后端当成不可用）。
    pub(super) fn apply_chart_gpu_lost(&mut self, reason: &str) {
        eprintln!("gsdv: chart GPU device lost ({reason}), charts use the CPU path");
        self.live_panel_view.chart_gpu = None;
        self.chart_gpu = None;
        self.common.render_dirty = true;
    }

    /// 后台构建 eguichart 场景（布局 + 细分），完成后投递 `ChartSceneReady`。
    ///
    /// 文字排版用 egui 上下文（`Send + Sync`）；还没有上下文（测试、TUI）时直接报告失败，
    /// 图表清掉进行中的标记。
    pub(super) fn spawn_chart_scene_build(
        &self,
        owner: markdown_chart::ChartSceneOwner,
        job: eguichart::SceneJob,
    ) {
        let tx = self.app_event_tx.clone();
        let generation = job.generation();
        let Some(fonts) = self.common.app_repaint_ctx.clone() else {
            let _ = tx.send(AppEvent::ChartSceneReady {
                owner,
                generation,
                scene: None,
            });
            return;
        };
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let build_fonts = fonts.clone();
            // 超大图先交一个抽样的粗略场景（同一代数），完整场景随后到达（渐进绘制）。
            let coarse_tx = tx.clone();
            let coarse_owner = owner.clone();
            let coarse_repaint = (repaint_controller.clone(), fonts.clone());
            // 构建里的 panic 由 eguichart 捕获并记下原因；失败时图表按次数退避，反复失败后退回 CPU / 显示错误。
            let scene = gsdv_core::task::spawn_blocking(move || {
                job.try_build_progressive(&build_fonts, |coarse| {
                    let _ = coarse_tx.send(AppEvent::ChartSceneReady {
                        owner: coarse_owner,
                        generation,
                        scene: Some(Box::new(coarse)),
                    });
                    coarse_repaint.0.request_repaint(&coarse_repaint.1);
                })
                .map(Box::new)
            })
            .await
            .ok()
            .and_then(Result::ok);
            let _ = tx.send(AppEvent::ChartSceneReady {
                owner,
                generation,
                scene,
            });
            repaint_controller.request_repaint(&fonts);
        });
    }

    /// g6 块的后台重排（拖动结束、折叠 / 展开）：重新解析 / 布局是 CPU 活（egui 字形测量），结果经
    /// `AppEvent::DiagramRelaid` 回来。
    pub(super) fn spawn_diagram_relayout(
        &self,
        owner: markdown_chart::ChartSceneOwner,
        id: u64,
        job: crate::workspace::diagram::RelayoutJob,
    ) {
        let tx = self.app_event_tx.clone();
        let fonts = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let run = job.clone();
            let ctx = fonts.clone();
            let result = gsdv_core::task::spawn_blocking(move || run.run(ctx.as_ref()))
                .await
                .unwrap_or_else(|error| {
                    Err(crate::workspace::diagram::DiagramError {
                        line: 0,
                        col: 0,
                        message: error.to_string(),
                        hint: None,
                    })
                });
            let _ = tx.send(AppEvent::DiagramRelaid {
                owner,
                id,
                job: Box::new(job),
                result,
            });
            if let Some(ctx) = fonts {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// `DiagramRelaid` 处理：按归属换入重排出的布局（只收最新代数），块高度可能变了时让预览重新测量。
    pub(super) fn apply_diagram_relaid(
        &mut self,
        owner: markdown_chart::ChartSceneOwner,
        id: u64,
        job: &crate::workspace::diagram::RelayoutJob,
        result: crate::workspace::diagram::DiagramResult,
    ) {
        use markdown_chart::ChartSceneOwner;
        let accepted = match owner {
            ChartSceneOwner::Markdown { workspace, .. } => {
                let Some(document) = self.workspace_document_index(&workspace).and_then(|index| {
                    self.common
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.document)
                }) else {
                    return;
                };
                let accepted = document
                    .native
                    .markdown_charts
                    .accept_relayout(id, job, result);
                if accepted {
                    invalidate_preview_metrics(document);
                }
                accepted
            }
            ChartSceneOwner::LivePanelMarkdown { key, .. } => self
                .live_panel_view
                .accept_diagram_relayout(&key, id, job, result),
            ChartSceneOwner::LivePanelChart { .. } => false,
        };
        if accepted {
            self.common.render_dirty = true;
        }
    }

    /// `ChartSceneReady` 处理：按归属换入场景（O(1)），失败时让图表重新请求。
    pub(super) fn apply_chart_scene_ready(
        &mut self,
        owner: markdown_chart::ChartSceneOwner,
        generation: u64,
        scene: Option<Box<eguichart::ChartScene>>,
    ) {
        use markdown_chart::ChartSceneOwner;
        let accepted = match owner {
            ChartSceneOwner::Markdown { workspace, id } => {
                let Some(document) = self.workspace_document_index(&workspace).and_then(|index| {
                    self.common
                        .workspace
                        .slots
                        .get_mut(index)
                        .map(|slot| &mut slot.document)
                }) else {
                    return;
                };
                match scene {
                    Some(scene) => {
                        log_chart_scene(&scene);
                        document.native.markdown_charts.accept_scene(id, *scene)
                    }
                    None => {
                        document
                            .native
                            .markdown_charts
                            .abandon_scene(id, generation);
                        true
                    }
                }
            }
            ChartSceneOwner::LivePanelMarkdown { key, id } => self
                .live_panel_view
                .apply_markdown_scene(&key, id, generation, scene),
            ChartSceneOwner::LivePanelChart { key } => self
                .live_panel_view
                .apply_chart_scene(&key, generation, scene),
        };
        if accepted {
            self.common.render_dirty = true;
        }
    }

    /// 合并 chart 块图片的后台结果，交给缺它的图表。
    pub(super) fn apply_markdown_chart_image(
        &mut self,
        index: usize,
        src: &str,
        result: Result<termchart::image::LoadedImage, String>,
    ) {
        if let Some(document) = self
            .common
            .workspace
            .slots
            .get_mut(index)
            .map(|slot| &mut slot.document)
        {
            document.native.markdown_charts.finish_image(src, result);
        }
    }

    /// 后台读取 chart 块引用的本地图片（相对文档文件），完成后投递 `MarkdownChartImageLoaded`。
    /// 远程地址没有后台获取，直接投递失败结果（不再重复请求）。
    fn spawn_markdown_chart_image(
        &self,
        workspace: PathBuf,
        base: Option<&std::path::Path>,
        src: String,
    ) {
        let path = chart_image::resolve(base, &src);
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let result = match path {
                Some(path) => gsdv_core::task::spawn_blocking(move || chart_image::load(&path))
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result),
                None => Err(format!("unsupported image source: {src}")),
            };
            let _ = tx.send(AppEvent::MarkdownChartImageLoaded {
                workspace,
                src,
                result,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 后台解析 spec、注入主题背景并 prepare，完成后投递 `MarkdownChartPrepared`。
    fn spawn_markdown_chart_build(
        &self,
        workspace: PathBuf,
        id: u64,
        input: ChartBuildInput,
        background: Arc<str>,
    ) {
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.common.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        gsdv_core::task::spawn_on(&self.common.workspace.background_runtime, async move {
            let build_background = background.clone();
            let (result, deps) = gsdv_core::task::spawn_blocking(move || {
                markdown_chart::PreparedChart::build_resolved(
                    &input.source,
                    &input.info,
                    input.origin.as_ref(),
                    &build_background,
                )
            })
            .await
            .unwrap_or_else(|error| (Err(error.to_string()), Vec::new()));
            let _ = tx.send(AppEvent::MarkdownChartPrepared {
                workspace,
                id,
                background,
                result,
                deps,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 把一次预览绘制收集的命令投递成 AppEvent。
    ///
    /// egui 会丢弃的 pass 不投递（multipass 会重跑同一帧，避免同一次点击被应用两次）。
    pub(super) fn queue_markdown_chart_commands(
        &self,
        ctx: &egui::Context,
        index: usize,
        commands: Vec<(u64, markdown_chart::MarkdownChartCommand)>,
        next_frame: Option<std::time::Instant>,
    ) {
        if ctx.will_discard() {
            return;
        }
        let Some(ws) = self.common.workspace.slots.get(index).map(|slot| slot.id) else {
            return;
        };
        for (id, command) in commands {
            self.queue_app_event(AppEvent::MarkdownChartCommand { ws, id, command });
        }
        if let Some(at) = next_frame {
            // 动画唤醒：只请求重绘，不带业务状态。
            ctx.request_repaint_after(at.saturating_duration_since(std::time::Instant::now()));
        }
    }
}

/// chart 块高度可能变化：下一帧重新测量预览。
fn invalidate_preview_metrics(document: &mut DocumentState) {
    document.native.markdown_preview_metrics = None;
    document.markdown_preview_metrics_width = 0.0;
}

/// 场景构建耗时诊断（`GSDV_CHART_TIMINGS=1` 时打到 stderr，测"打开文档到看见图"用）。
fn log_chart_scene(scene: &eguichart::ChartScene) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var_os("GSDV_CHART_TIMINGS").is_some_and(|v| v != "0")) {
        return;
    }
    let t = &scene.timings;
    eprintln!(
        "gsdv: chart scene ready: items {} gpu {} layout {:?} record {:?} compile {:?} upload {:?}",
        scene.plan.item_count(),
        scene.gpu.is_some(),
        t.layout,
        t.record,
        t.tessellate,
        t.upload
    );
}
