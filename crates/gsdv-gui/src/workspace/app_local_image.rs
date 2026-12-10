//! 本地图片 AppEvent 派发、Markdown 装饰与 GUI 画廊。

use super::*;
use egui_antd as ant;

impl GsdvGuiApp {
    /// 为 Workflow 片段准备带本地图片引用的 Markdown blocks。
    ///
    /// 适用场景：GUI task/step Preview。示例：`task.md + ./a.png` -> 共享纹理引用。
    pub(super) fn workflow_preview_blocks(
        &self,
        markdown: &str,
        task_path: &Path,
    ) -> Vec<markdown_preview::MarkdownBlock> {
        let mut blocks = markdown_preview::parse(markdown);
        let Some(workspace) = self.current_workspace() else {
            return blocks;
        };
        let markdown_file = workspace.path.join(task_path);
        let paths = markdown_preview::image_sources(&blocks)
            .into_iter()
            .filter_map(|source| local_image::resolve_markdown_image(&markdown_file, source))
            .collect::<BTreeSet<_>>();
        for path in paths {
            if !self.common.local_images.contains(&path) {
                self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::RequestLocalImage {
                    path,
                    gallery: false,
                }));
            }
        }
        markdown_preview::decorate_images(
            &mut blocks,
            &markdown_file,
            local_image::LocalImages {
                store: &self.common.local_images,
                textures: &self.local_image_textures,
            },
        );
        blocks
    }

    /// 扫描指定文档的图片 block，并派发尚未缓存的图片。
    ///
    /// 适用场景：文档加载或 Markdown 重解析完成。示例：两张相对图片 -> 两个去重请求。
    pub(super) fn request_document_local_images(&mut self, index: usize) {
        let Some(slot) = self.common.workspace.slots.get(index) else {
            return;
        };
        let Some(path) = slot.document.absolute_path.as_ref() else {
            return;
        };
        let Some(view) = self.docs.get(&slot.id) else {
            return;
        };
        let sources = markdown_preview::image_sources(&view.markdown_preview_blocks);
        let paths = sources
            .into_iter()
            .filter_map(|source| local_image::resolve_markdown_image(path, source))
            .collect::<BTreeSet<_>>();
        for path in paths {
            self.request_local_image(path, false);
        }
        self.decorate_document_images(index);
    }

    /// 把缓存纹理引用合并进文档 Markdown blocks。
    ///
    /// 适用场景：图片加载完成或文档重解析。示例：source -> TextureId。
    pub(super) fn decorate_document_images(&mut self, index: usize) {
        let Some(slot) = self.common.workspace.slots.get(index) else {
            return;
        };
        let Some(markdown_path) = slot.document.absolute_path.as_ref() else {
            return;
        };
        let Some(view) = self.docs.get_mut(&slot.id) else {
            return;
        };
        markdown_preview::decorate_images(
            &mut view.markdown_preview_blocks,
            markdown_path,
            local_image::LocalImages {
                store: &self.common.local_images,
                textures: &self.local_image_textures,
            },
        );
        view.markdown_preview_metrics = None;
        view.markdown_preview_metrics_width = 0.0;
    }

    /// 合并图片后台结果，并同步 Markdown 与画廊可见状态。
    ///
    /// 适用场景：`AppEvent::Workspace(WorkspaceEvent::LocalImageLoaded)`。示例：画廊 waiter -> 自动打开。
    pub(super) fn apply_local_image_loaded(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        result: Result<local_image::DecodedLocalImage, String>,
    ) {
        let gallery = self.local_image_textures.finish(
            ctx,
            &mut self.common.local_images,
            path.clone(),
            result,
        );
        for index in 0..self.common.workspace.slots.len() {
            self.decorate_document_images(index);
        }
        self.live_panel_view
            .decorate_markdown_images(local_image::LocalImages {
                store: &self.common.local_images,
                textures: &self.local_image_textures,
            });
        if gallery && self.common.local_images.ready(&path).is_some() {
            self.show_gallery_image(path);
        }
        self.request_app_repaint();
    }

    /// 绘制 GUI 顶层图片画廊。
    ///
    /// 适用场景：socket 连续展示图片。示例：3 张 -> 左右翻页并提示新图。
    pub(super) fn image_gallery_overlay(&mut self, ctx: &egui::Context) {
        let Some((id, gallery)) = self.image_gallery() else {
            return;
        };
        let mut move_by = 0_isize;
        let mut close = false;
        let mut resize = None;
        let current = gallery.paths.get(gallery.current);
        let viewport = (ctx.content_rect().size() - Vec2::splat(16.0)).max(Vec2::splat(1.0));
        let size = gallery
            .window_size
            .map(Vec2::from)
            .unwrap_or(Vec2::new(920.0, 680.0))
            .min(viewport);
        let options = ant::DialogOptions {
            mask_closable: false,
            draggable_title: true,
            ..Default::default()
        };
        let open = self
            .ant_modal(id)
            .show(ctx, "Image Gallery", size, options, |ui| {
                let bounds = ui.available_rect_before_wrap();
                ui.horizontal(|ui| {
                    if ui
                        .add(ant::Button::icon_only(
                            "Previous image",
                            ant::OfficialIcon::find("left", ant::IconStyle::Outlined)
                                .expect("official left icon"),
                        ))
                        .clicked()
                    {
                        move_by = -1;
                    }
                    ant::typography(
                        ui,
                        ant::TextKind::Body,
                        format!(
                            "{}/{}",
                            gallery.current.saturating_add(1),
                            gallery.paths.len()
                        ),
                    );
                    if ui
                        .add(ant::Button::icon_only(
                            "Next image",
                            ant::OfficialIcon::find("right", ant::IconStyle::Outlined)
                                .expect("official right icon"),
                        ))
                        .clicked()
                    {
                        move_by = 1;
                    }
                    if gallery.unseen > 0 {
                        ant::typography(
                            ui,
                            ant::TextKind::Warning,
                            format!("{} new", gallery.unseen),
                        );
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(ant::Button::new("Close")).clicked() {
                            close = true;
                        }
                    });
                });
                ant::divider(ui, None);
                if let Some(path) = current {
                    ant::typography(ui, ant::TextKind::Secondary, path.display().to_string());
                    let images = local_image::LocalImages {
                        store: &self.common.local_images,
                        textures: &self.local_image_textures,
                    };
                    if let Some(image) = images.image_ref(path) {
                        let available = ui.available_size();
                        let original = Vec2::new(image.width as f32, image.height as f32);
                        let scale = (available.x / original.x)
                            .min(available.y / original.y)
                            .clamp(0.01, 1.0);
                        ui.centered_and_justified(|ui| {
                            ui.add(egui::Image::new((image.texture_id, original * scale)));
                        });
                    } else if let Some(error) = images.error(path) {
                        ant::typography(ui, ant::TextKind::Danger, error);
                    } else {
                        ant::spin(ui, "");
                    }
                }
                // A centered panel moves both edges when resized. Double the pointer delta
                // to keep its bottom-right grip under the pointer.
                let grip = Rect::from_min_max(bounds.max - Vec2::splat(16.0), bounds.max);
                let response = ui
                    .interact(
                        grip,
                        egui::Id::unique(("gallery resize", id)),
                        Sense::drag(),
                    )
                    .on_hover_cursor(egui::CursorIcon::ResizeNwSe);
                let icon = ant::OfficialIcon::find("column-height", ant::IconStyle::Outlined)
                    .expect("Ant column-height icon");
                icon.paint_with(
                    ui,
                    grip,
                    ant::IconOptions {
                        rotate: -45.0,
                        ..Default::default()
                    },
                    response.id,
                );
                if response.dragged() {
                    resize = Some(
                        (size + response.drag_delta() * 2.0)
                            .clamp(Vec2::new(320.0, 240.0).min(viewport), viewport),
                    );
                }
            });
        if let Some(size) = resize {
            self.queue_app_event(AppEvent::ResizeImageGallery(id, size));
        }
        if move_by != 0 {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::MoveImageGallery(
                id, move_by,
            )));
        }
        if close || !open {
            self.queue_app_event(AppEvent::Workspace(WorkspaceEvent::CloseOverlay(id)));
        }
    }
}

pub(super) use shared::images::*;
