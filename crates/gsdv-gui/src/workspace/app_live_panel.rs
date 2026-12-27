//! egui Live Panel 宿主：工作区中心视图的分屏 / modal 摆放、派生状态同步与后台派发。
//!
//! 绘制与缓存在 `live_panel`；这里把它接到 app：
//! - `sync_live_panel_view` 在 `ui` 的事件阶段（绘制前）运行；
//! - `apply_live_panel_view_event` 是 `AppEvent::LivePanelView` 的处理函数（只合并 / 派发）；
//! - `workspace_center_with_live_panel` 取代中心视图绘制入口，按摆放切出面板区域。

use super::*;
use crate::workspace::live_panel::{
    self, LivePanelKeyContext, LivePanelRequest, LivePanelViewEvent, PanelRenderCtx,
    PanelRenderOutput, PlacementKind,
};
use crate::workspace::panel::canvas::{LayoutViewports, PanelViewports};
use crate::workspace::panel::host::{PanelAppEvent, PanelUiCommand};
use egui_antd as ant;
use std::sync::Arc;

impl GsdvGuiApp {
    /// 当前 workspace 的视图作用域（派生状态 key 前缀）。
    fn live_panel_scope(&self) -> Option<String> {
        self.ctl
            .current_workspace()
            .map(|workspace| workspace.path.display().to_string())
    }

    /// 绘制前同步派生状态：面板版本不变时立即返回；慢工作派发到后台。
    pub(super) fn sync_live_panel_view(&mut self) {
        self.ctl.sync_live_panel_overlay();
        let Some(scope) = self.live_panel_scope() else {
            return;
        };
        let rev = self.ctl.panels.rev();
        let mut requests = Vec::new();
        let panel = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.data)
            .and_then(|workspace| self.ctl.panels.workspace(&workspace.path))
            .and_then(|panels| panels.visible());
        let changed = self.live_panel_view.sync(rev, &scope, panel, &mut requests);
        if changed {
            self.ctl.render_dirty = true;
        }
        for request in requests {
            self.spawn_live_panel_request(request);
        }
        self.submit_live_panel_math();
    }

    /// 把面板公式文档、图文档与 Typst 块的工作交给排版服务：关掉 / 切走的面板在三个服务里 forget，
    /// 新任务各自提交。
    /// 示例：md 块里 `$x$` 解析完 -> 提交 `LivePanel { 面板 }` 的 `[x]`；有 ```` ```tikz ```` / ```` ```typst ````
    /// -> 也提交图 / Typst 任务。
    pub(super) fn submit_live_panel_math(&mut self) {
        let work = self.live_panel_view.take_math_work();
        for target in work.forget {
            self.tikz.forget(target.clone());
            self.typst.forget(target.clone());
            self.math.forget(target);
        }
        if let Some(job) = work.job {
            self.math.submit(job);
        }
        if let Some(job) = work.tikz_job {
            self.tikz.submit(job);
        }
        if let Some(job) = work.typst_job {
            self.typst.submit(job);
        }
    }

    fn spawn_live_panel_request(&self, request: LivePanelRequest) {
        let tx = self.app_event_tx.clone();
        let fonts = self.egui_ctx.clone();
        let background = Arc::<str>::from(markdown_chart::background_hex(theme::bg()));
        gsdv_core::task::spawn_on(&self.ctl.workspace.background_runtime, async move {
            let event = gsdv_core::task::spawn_blocking(move || {
                request.run_with_fonts(&background, fonts.as_ref())
            })
            .await;
            if let Ok(event) = event {
                let _ = tx.send(AppEvent::LivePanelView(event));
            }
        });
    }

    /// `AppEvent::LivePanelView` 处理：md 图表 Prepare 派发后台，其余只合并状态。
    pub(super) fn apply_live_panel_view_event(&mut self, event: LivePanelViewEvent) {
        if let LivePanelViewEvent::MarkdownChart {
            key,
            id,
            command: markdown_chart::MarkdownChartCommand::Prepare { background },
        } = &event
        {
            if let Some((source, info)) = self
                .live_panel_view
                .begin_markdown_chart_prepare(key, *id, background)
            {
                let tx = self.app_event_tx.clone();
                let (key, id, background) = (key.clone(), *id, background.clone());
                gsdv_core::task::spawn_on(&self.ctl.workspace.background_runtime, async move {
                    let build_background = background.clone();
                    let result = gsdv_core::task::spawn_blocking(move || {
                        markdown_chart::PreparedChart::build_resolved(
                            &source,
                            &info,
                            None,
                            &build_background,
                        )
                        .0
                        .map(|mut chart| {
                            chart.set_animate_enter(true);
                            chart
                        })
                    })
                    .await
                    .map_err(|error| error.to_string())
                    .and_then(|result| result);
                    let _ = tx.send(AppEvent::LivePanelView(
                        LivePanelViewEvent::MarkdownChartPrepared {
                            key,
                            id,
                            background,
                            result,
                        },
                    ));
                });
            }
            return;
        }
        // 场景构建（大图）：图表接受后派发后台，结果经 `AppEvent::ChartSceneReady` 回来。
        let event = match event {
            LivePanelViewEvent::ChartBuildScene { key, job } => {
                if self.live_panel_view.begin_chart_scene(&key, &job) {
                    self.spawn_chart_scene_build(
                        markdown_chart::ChartSceneOwner::LivePanelChart { key },
                        *job,
                    );
                }
                return;
            }
            LivePanelViewEvent::MarkdownChart {
                key,
                id,
                command: markdown_chart::MarkdownChartCommand::DiagramRelayout(mut job),
            } => {
                if self
                    .live_panel_view
                    .begin_diagram_relayout(&key, id, &mut job)
                {
                    self.spawn_diagram_relayout(
                        markdown_chart::ChartSceneOwner::LivePanelMarkdown { key, id },
                        id,
                        *job,
                    );
                }
                return;
            }
            LivePanelViewEvent::MarkdownChart {
                key,
                id,
                command: markdown_chart::MarkdownChartCommand::BuildScene(job),
            } => {
                if self.live_panel_view.begin_markdown_scene(&key, id, &job) {
                    self.spawn_chart_scene_build(
                        markdown_chart::ChartSceneOwner::LivePanelMarkdown { key, id },
                        *job,
                    );
                }
                return;
            }
            event => event,
        };
        let images = match &event {
            LivePanelViewEvent::ChartLoadImages { key, srcs } => Some((key, None, srcs)),
            LivePanelViewEvent::MarkdownChart {
                key,
                id,
                command: markdown_chart::MarkdownChartCommand::LoadImages(srcs),
            } => Some((key, Some(*id), srcs)),
            _ => None,
        };
        if let Some((key, markdown_id, srcs)) = images {
            let (fresh, base) =
                self.live_panel_view
                    .request_chart_images(key, markdown_id, srcs.clone());
            for src in fresh {
                self.spawn_live_panel_chart_image(
                    key.clone(),
                    markdown_id.is_some(),
                    base.clone(),
                    src,
                );
            }
            return;
        }
        let parsed = matches!(event, LivePanelViewEvent::MarkdownParsed { .. });
        let changed = self.live_panel_view.apply(event);
        if parsed {
            self.submit_live_panel_math();
        }
        if changed {
            self.ctl.render_dirty = true;
            if parsed {
                // md 块里的图片走与文档预览相同的后台加载（已缓存的直接合并）。
                for path in self.live_panel_view.markdown_image_paths() {
                    self.ctl.request_local_image(path, false);
                }
                self.live_panel_view
                    .decorate_markdown_images(local_image::LocalImages {
                        store: &self.ctl.local_images,
                        textures: &self.local_image_textures,
                    });
            }
        }
    }

    /// 后台读取面板图表引用的本地图片，完成后投递 `LivePanelViewEvent::ChartImageLoaded`。
    fn spawn_live_panel_chart_image(
        &self,
        key: String,
        markdown: bool,
        base: Option<std::path::PathBuf>,
        src: String,
    ) {
        let path = crate::workspace::chart_image::resolve(base.as_deref(), &src);
        let tx = self.app_event_tx.clone();
        gsdv_core::task::spawn_on(&self.ctl.workspace.background_runtime, async move {
            let result = match path {
                Some(path) => gsdv_core::task::spawn_blocking(move || {
                    crate::workspace::chart_image::load(&path)
                })
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result),
                None => Err(format!("unsupported image source: {src}")),
            };
            let _ = tx.send(AppEvent::LivePanelView(
                LivePanelViewEvent::ChartImageLoaded {
                    key,
                    markdown,
                    src,
                    result,
                },
            ));
        });
    }

    /// 键盘路由用的面板快照（没有面板时为 `None`）。`wants_keyboard_input`：egui 里有控件持有焦点。
    ///
    /// 示例：面板图持有焦点（app 状态）且 egui 有焦点控件 -> `diagram_focused = true`；
    /// 图已被收起（egui 丢了焦点、app 状态还没清）-> `false`，modal 的 Esc / 方向键照常。
    pub(super) fn live_panel_key_context(
        &self,
        wants_keyboard_input: bool,
    ) -> Option<LivePanelKeyContext> {
        let panel = self.ctl.active_workspace_panels()?.active()?;
        let kind = if self.ctl.layer(LayerKind::LivePanel).is_some() {
            PlacementKind::Modal
        } else {
            self.live_panel_view
                .drawn
                .as_ref()
                .filter(|(id, _)| *id == panel.id)
                .map(|(_, kind)| *kind)
                .unwrap_or_else(|| match panel.layout() {
                    crate::workspace::panel::protocol::PanelLayout::Modal => PlacementKind::Modal,
                    crate::workspace::panel::protocol::PanelLayout::Bottom => PlacementKind::Bottom,
                    _ => PlacementKind::Right,
                })
        };
        Some(LivePanelKeyContext {
            id: panel.id.clone(),
            hidden: panel.hidden,
            kind,
            diagram_focused: wants_keyboard_input && self.live_panel_view.diagram_focused(),
        })
    }

    /// Agent 终端是否让出键盘给面板里的图（chart / mermaid / g6，经 `keys` 徽标进入键盘模式）。
    ///
    /// 为什么：终端每帧 `keep_focus`，图经 `keys` 徽标取得的焦点下一帧就被抢回，键盘与"有焦点时滚轮"都不可用。
    /// app 记下图持有焦点（`DiagramFocus` 事件）且 egui 里确有控件持有焦点时让出；egui 已没有焦点控件
    /// （图被收起、滚出视口、面板关闭，egui 自动丢焦点）时不让，并投递事件清掉过期状态，终端随即取回焦点。
    /// Esc / 点别处由图自己让出焦点并上报，下一帧终端取回。
    ///
    /// 示例：单击面板图后 -> `true`；Esc 后的下一帧 -> `false`。
    pub(super) fn agent_terminal_yields_to_panel_diagram(&self, ctx: &egui::Context) -> bool {
        if !self.live_panel_view.diagram_focused() {
            return false;
        }
        if ctx.memory(|memory| memory.focused().is_some()) {
            return true;
        }
        if !ctx.will_discard() {
            self.queue_frontend_event(AppEvent::LivePanelView(
                LivePanelViewEvent::ReleaseDiagramFocus,
            ));
        }
        false
    }

    /// 当前 workspace 有面板（Agent 终端让出 F3 / F4 / F6）。
    pub(super) fn active_workspace_has_live_panels(&self) -> bool {
        self.ctl.active_workspace_panels().is_some()
    }

    /// Agent 终端的快捷键范围：有面板时让出 F3 / F4 / F6。
    pub(super) fn agent_terminal_shortcut_scope(&self) -> TerminalInputShortcutScope {
        if self.active_workspace_has_live_panels() {
            TerminalInputShortcutScope::AgentSurfaceWithPanel
        } else {
            TerminalInputShortcutScope::AgentSurface
        }
    }

    /// What a docked panel leaves to the view: one agent; in the N:M:K view beside the list too, at
    /// its present width as far as the smallest panel allows.
    fn live_panel_rest_min(&self, area: Rect) -> egui::Vec2 {
        if !self.ctl.nmk_view_visible() {
            return live_panel::REST_MIN;
        }
        let workspace = self.ctl.current_workspace();
        let dragged = workspace.and_then(|one| one.nmk_settings.place.side_width);
        super::app_nmk::view_min(area.width() - live_panel::PANEL_SPACE, dragged)
    }

    /// 中心视图 + 面板：分屏时切出面板区域，modal 时叠加在上层。
    pub(super) fn workspace_center_with_live_panel(&mut self, ui: &mut Ui, mode: CenterMode) {
        let Some(scope) = self.live_panel_scope() else {
            self.workspace_center_surface(ui, mode);
            return;
        };
        let area = ui.available_rect_before_wrap();
        let screen = ui.ctx().content_rect();
        use crate::workspace::panel::protocol::PanelLayout;
        let rest = self.live_panel_rest_min(area);
        let modal = |layout| live_panel::placement_kind(layout, area, rest) == PlacementKind::Modal;
        let fit = shared::panel_actions::PanelModalFit {
            auto: modal(PanelLayout::Auto),
            right: modal(PanelLayout::Right),
            bottom: modal(PanelLayout::Bottom),
        };
        if self.ctl.panel_modal_fit != fit && !ui.ctx().will_discard() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::LivePanelFit(fit)));
        }
        let viewports = self.live_panel_viewports(&scope, area, screen);
        if *self.ctl.panels.viewports() != viewports && !ui.ctx().will_discard() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                PanelAppEvent::Viewports(viewports),
            )));
        }
        let visible = self
            .ctl
            .active_workspace_panels()
            .and_then(|panels| panels.visible())
            .map(|panel| {
                (
                    panel.id.clone(),
                    live_panel::placement(panel.layout(), panel.user_split, area, screen, rest),
                )
            });
        let Some((panel_id, placement)) = visible else {
            self.live_panel_view.drawn = None;
            self.workspace_center_surface(ui, mode);
            self.live_panel_hidden_chip(ui, area);
            return;
        };
        self.live_panel_view.drawn = Some((panel_id.clone(), placement.kind));

        let mut rest_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(placement.rest)
                .layout(Layout::top_down(Align::Min)),
        );
        rest_ui.set_clip_rect(placement.rest.intersect(ui.clip_rect()));
        self.workspace_center_surface(&mut rest_ui, mode);
        ui.allocate_rect(area, Sense::hover());

        if placement.kind == PlacementKind::Modal || self.ctl.layer(LayerKind::LivePanel).is_some()
        {
            return;
        }
        let mut out = PanelRenderOutput::default();
        if let Some(splitter) = placement.splitter {
            self.live_panel_splitter(ui, &panel_id, &placement, splitter, &mut out);
        }
        let ctx = ui.ctx().clone();
        let render_ctx = PanelRenderCtx {
            scope: &scope,
            kind: placement.kind,
            images: local_image::LocalImages {
                store: &self.ctl.local_images,
                textures: &self.local_image_textures,
            },
            now: Instant::now(),
            mode: theme::current_mode(),
            language: self.ctl.app_language,
            math_rasters: &self.math_rasters,
            typst_notice: self.typst_notice.as_deref(),
            full: false,
        };
        let Some(panels) = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.data)
            .and_then(|workspace| self.ctl.panels.workspace(&workspace.path))
        else {
            return;
        };
        let Some(panel) = panels.visible() else {
            return;
        };
        let view = &mut self.live_panel_view;

        live_panel::render_panel(
            ui,
            placement.rect,
            view,
            panels,
            panel,
            &render_ctx,
            &mut out,
        );
        self.queue_live_panel_output(&ctx, None, out);
    }

    /// 面板正文视口（spec px）：新面板按 layout 估计，可见面板用上一帧实测。
    ///
    /// 适用场景：每帧与已报告的视口比较，变化时投递给回执。示例：右侧停靠 600pt 宽 -> `right.width ≈ 580`。
    fn live_panel_viewports(&self, scope: &str, area: Rect, screen: Rect) -> PanelViewports {
        use crate::workspace::panel::protocol::PanelLayout;
        let rest = self.live_panel_rest_min(area);
        let body = |layout, split| {
            let placement = live_panel::placement(layout, split, area, screen, rest);
            live_panel::estimated_body(placement.kind, placement.rect)
        };
        let layout = |layout| Some(live_panel::viewport_px(body(layout, None)));
        let panels = self.ctl.active_workspace_panels();
        let visible = panels
            .and_then(|panels| panels.visible())
            .map(|panel| panel.id.as_str());
        let measured = self
            .live_panel_view
            .measured
            .as_ref()
            .filter(|(measured_scope, id, _)| {
                measured_scope == scope && Some(id.as_str()) == visible
            });
        PanelViewports {
            workspace: self
                .ctl
                .current_workspace()
                .map(|workspace| workspace.path.clone()),
            layouts: LayoutViewports {
                auto: layout(PanelLayout::Auto),
                right: layout(PanelLayout::Right),
                bottom: layout(PanelLayout::Bottom),
                modal: layout(PanelLayout::Modal),
            },
            panels: panels
                .map(|panels| panels.panels())
                .unwrap_or_default()
                .iter()
                .map(|panel| {
                    let size = measured
                        .filter(|(_, id, _)| *id == panel.id)
                        .map_or_else(|| body(panel.layout(), panel.user_split), |m| m.2);
                    (panel.id.clone(), live_panel::viewport_px(size))
                })
                .collect(),
        }
    }

    /// Show the figure clicked in this pass over the whole screen. Example: a click on a chart of
    /// a.md -> ShowFigure, its files looked up from a.md.
    pub(super) fn open_clicked_figure(&self, ctx: &egui::Context) {
        let Some(mut command) = figure_click::take(ctx) else {
            return;
        };
        if let PanelUiCommand::ShowFigure(figure) = &mut command {
            let panels = self.ctl.active_workspace_panels();
            let panel = panels.and_then(|panels| panels.visible());
            let shown = panel.and_then(|panel| panel.document.as_ref());
            figure.document = shown.map(|one| one.path.clone()).or_else(|| {
                let document = self.ctl.active_document();
                document.and_then(|document| document.absolute_path.clone())
            });
        }
        self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
            PanelAppEvent::Ui(command),
        )));
    }

    /// Paint the modal stack instance. A newer confirmation receives keyboard and pointer input.
    pub(super) fn paint_live_panel_modal(&mut self, ctx: &egui::Context) {
        let Some((id, _)) = self.ctl.visible_layer(LayerKind::LivePanel) else {
            return;
        };
        let top = self.ctl.top_input_layer() == Some((id, LayerKind::LivePanel));
        let Some(workspace) = self
            .ctl
            .workspace
            .slots
            .get(self.ctl.active_workspace())
            .map(|slot| &slot.data)
        else {
            return;
        };
        let Some(panels) = self.ctl.panels.workspace(&workspace.path) else {
            return;
        };
        let Some(panel) = panels.visible() else {
            return;
        };
        let screen = ctx.content_rect();
        let rect = live_panel::placement(
            crate::workspace::panel::protocol::PanelLayout::Modal,
            None,
            screen,
            screen,
            live_panel::REST_MIN,
        )
        .rect;
        // All but the status line, which is painted over everything.
        let rect = match panel.full {
            true => screen.with_max_y(screen.bottom() - 2.0 * BOTTOM_BAR_HEIGHT),
            false => rect,
        };
        let scope = workspace.path.display().to_string();
        let modal = self.ant_modal(id);
        let mut out = PanelRenderOutput::default();
        let render_ctx = PanelRenderCtx {
            scope: &scope,
            kind: PlacementKind::Modal,
            images: local_image::LocalImages {
                store: &self.ctl.local_images,
                textures: &self.local_image_textures,
            },
            now: Instant::now(),
            mode: theme::current_mode(),
            language: self.ctl.app_language,
            math_rasters: &self.math_rasters,
            typst_notice: self.typst_notice.as_deref(),
            full: panel.full,
        };
        let open = modal.show(
            ctx,
            "",
            rect.size(),
            ant::DialogOptions {
                close_label: None,
                ..Default::default()
            },
            |ui| {
                let bounds = ui.available_rect_before_wrap();
                live_panel::render_panel(
                    ui,
                    bounds,
                    &mut self.live_panel_view,
                    panels,
                    panel,
                    &render_ctx,
                    &mut out,
                );
            },
        );
        if !open && top {
            out.commands.push(PanelUiCommand::Hide(panel.id.clone()));
        }
        self.queue_live_panel_output(ctx, Some(id), out);
    }

    /// 分隔条：拖动产生 `SetSplit`。
    fn live_panel_splitter(
        &self,
        ui: &mut Ui,
        panel_id: &str,
        placement: &live_panel::PanelPlacement,
        splitter: Rect,
        out: &mut PanelRenderOutput,
    ) {
        let response = ui.interact(
            splitter,
            egui::Id::unique(("live-panel-splitter", panel_id)),
            Sense::drag(),
        );
        let vertical = placement.kind == PlacementKind::Right;
        let active = response.hovered() || response.dragged();
        if active {
            ui.ctx().set_cursor_icon(if vertical {
                egui::CursorIcon::ResizeHorizontal
            } else {
                egui::CursorIcon::ResizeVertical
            });
        }
        let color = if active {
            theme::primary()
        } else {
            theme::border()
        };
        let painter = ui.painter();
        if vertical {
            painter.vline(
                splitter.center().x,
                splitter.y_range(),
                Stroke::new(1.0, color),
            );
        } else {
            painter.hline(
                splitter.x_range(),
                splitter.center().y,
                Stroke::new(1.0, color),
            );
        }
        if response.dragged()
            && let Some(pointer) = response.interact_pointer_pos()
            && let Some(fraction) =
                live_panel::split_fraction(placement.kind, placement.area, pointer)
        {
            out.commands.push(PanelUiCommand::SetSplit {
                id: panel_id.to_string(),
                fraction,
            });
        }
    }

    /// 面板被收起时右下角的小标签：点击重新显示。
    fn live_panel_hidden_chip(&self, ui: &mut Ui, area: Rect) {
        let Some(panels) = self.ctl.active_workspace_panels() else {
            return;
        };
        let Some(panel) = panels.active() else {
            return;
        };
        let text = if panels.tabs().len() > 1 {
            format!("{}  +{}", panel.title, panels.tabs().len() - 1)
        } else {
            panel.title.clone()
        };
        let clicked = egui::Area::new(egui::Id::unique("live-panel-hidden-chip"))
            .order(egui::Order::Foreground)
            .pivot(Align2::RIGHT_BOTTOM)
            .fixed_pos(area.right_bottom() - Vec2::splat(12.0))
            .show(ui.ctx(), |ui| {
                let response = ui.add(
                    ant::Button::new(text)
                        .icon(
                            ant::OfficialIcon::find("layout", ant::IconStyle::Outlined)
                                .expect("official layout icon"),
                            ant::IconPlacement::Start,
                        )
                        .size(ant::Size::Small),
                );
                ant::badge_on(
                    ui,
                    &response,
                    ant::BadgeContent::Dot,
                    ant::BadgeOptions {
                        color: Some(live_panel::state_color(panel)),
                        offset: egui::vec2(-3.0, 4.0),
                        ..Default::default()
                    },
                );
                let help = i18n::text(self.ctl.app_language, "Show live panel (F3)");
                ant::tooltip(response, help).clicked()
            })
            .inner;
        if clicked && !ui.ctx().will_discard() {
            self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                PanelAppEvent::Ui(PanelUiCommand::Show),
            )));
        }
    }

    /// 投递一次面板绘制收集的命令 / 交互（egui 会丢弃的 pass 不投递）。
    fn queue_live_panel_output(
        &self,
        ctx: &egui::Context,
        id: Option<uiloop::OverlayId>,
        out: PanelRenderOutput,
    ) {
        if let Some(at) = out.next_frame {
            ctx.request_repaint_after(at.saturating_duration_since(Instant::now()));
        }
        if ctx.will_discard() {
            return;
        }
        for command in out.commands {
            self.queue_frontend_event(AppEvent::Workspace(
                shared::WorkspaceController::live_panel_command_event(id, command),
            ));
        }
        for event in out.events {
            self.queue_frontend_event(AppEvent::LivePanelView(event));
        }
        self.queue_math_raster(ctx, out.math_requests);
    }
}

#[cfg(test)]
#[path = "app_live_panel_test.rs"]
mod tests;
