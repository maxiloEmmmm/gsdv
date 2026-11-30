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
            if !self.local_images.contains(&path) {
                self.queue_app_event(AppEvent::RequestLocalImage {
                    path,
                    gallery: false,
                });
            }
        }
        markdown_preview::decorate_images(&mut blocks, &markdown_file, &self.local_images);
        blocks
    }

    /// 请求本地图片；命中缓存时只处理画廊，不重复读取文件。
    ///
    /// 适用场景：Markdown 或 `image.show`。示例：同一路径第二次请求 -> 复用缓存。
    pub(super) fn request_local_image(&mut self, path: PathBuf, gallery: bool) {
        if self.local_images.ready(&path).is_some() {
            if gallery {
                self.show_gallery_image(path);
                self.request_app_repaint();
            }
            return;
        }
        if !self.local_images.begin_request(&path, gallery) {
            return;
        }
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let event_path = path.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || local_image::decode(path))
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = tx.send(AppEvent::LocalImageLoaded {
                path: event_path,
                result,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 显式刷新一张图片：未缓存时加载；已缓存时后台对比 mtime + 长度，变了才重新解码。
    ///
    /// 适用场景：Live Panel 重新设置同一路径（被覆盖的 screenshot.png）。
    pub(super) fn refresh_local_image(&mut self, path: PathBuf) {
        let known = match self.local_images.begin_refresh(&path) {
            local_image::ImageRefresh::Pending => return,
            local_image::ImageRefresh::Load => None,
            local_image::ImageRefresh::Revalidate(stamp) => Some(stamp),
        };
        let tx = self.app_event_tx.clone();
        let repaint_ctx = self.app_repaint_ctx.clone();
        let repaint_controller = self.repaint_controller.clone();
        let event_path = path.clone();
        self.background_runtime.spawn(async move {
            let result = tokio::task::spawn_blocking(move || match known {
                Some(stamp) => local_image::decode_if_changed(path, stamp),
                None => Some(local_image::decode(path)),
            })
            .await
            .map_err(|error| error.to_string());
            let result = match result {
                Ok(None) => return,
                Ok(Some(result)) => result,
                Err(error) => Err(error),
            };
            let _ = tx.send(AppEvent::LocalImageLoaded {
                path: event_path,
                result,
            });
            if let Some(ctx) = repaint_ctx {
                repaint_controller.request_repaint(&ctx);
            }
        });
    }

    /// 扫描指定文档的图片 block，并派发尚未缓存的图片。
    ///
    /// 适用场景：文档加载或 Markdown 重解析完成。示例：两张相对图片 -> 两个去重请求。
    pub(super) fn request_document_local_images(&mut self, index: usize) {
        let Some(document) = self.documents.get(index) else {
            return;
        };
        let Some(path) = document.absolute_path.as_ref() else {
            return;
        };
        let sources = markdown_preview::image_sources(&document.markdown_preview_blocks);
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
        let Some(document) = self.documents.get_mut(index) else {
            return;
        };
        let Some(markdown_path) = document.absolute_path.as_ref() else {
            return;
        };
        markdown_preview::decorate_images(
            &mut document.markdown_preview_blocks,
            markdown_path,
            &self.local_images,
        );
        document.markdown_preview_metrics = None;
        document.markdown_preview_metrics_width = 0.0;
    }

    /// 合并图片后台结果，并同步 Markdown 与画廊可见状态。
    ///
    /// 适用场景：`AppEvent::LocalImageLoaded`。示例：画廊 waiter -> 自动打开。
    pub(super) fn apply_local_image_loaded(
        &mut self,
        ctx: &egui::Context,
        path: PathBuf,
        result: Result<local_image::DecodedLocalImage, String>,
    ) {
        let gallery = self.local_images.finish_request(ctx, path.clone(), result);
        for index in 0..self.documents.len() {
            self.decorate_document_images(index);
        }
        self.live_panel_view
            .decorate_markdown_images(&self.local_images);
        if gallery && self.local_images.ready(&path).is_some() {
            self.show_gallery_image(path);
        }
        self.request_app_repaint();
    }

    /// Share the gallery state with native and terminal renderers. Example: closed -> None.
    pub(super) fn image_gallery(
        &self,
    ) -> Option<(uiloop::OverlayId, &local_image::ImageGalleryState)> {
        let (id, entry) = self.visible_layer(LayerKind::ImageGallery)?;
        match &entry.layer {
            AppLayer::ImageGallery(gallery) => Some((id, gallery)),
            _ => None,
        }
    }

    /// Append without interrupting the current image or a newer modal. Example: first image -> open.
    fn show_gallery_image(&mut self, path: PathBuf) {
        if let Some(id) = self.layer_id(LayerKind::ImageGallery)
            && let Some(ScopedLayer {
                layer: AppLayer::ImageGallery(gallery),
                ..
            }) = self.overlays.get_mut(id)
        {
            gallery.push(path);
        } else {
            let mut gallery = local_image::ImageGalleryState::default();
            gallery.push(path);
            self.push_global_layer(AppLayer::ImageGallery(gallery));
        }
    }

    /// Apply a queued navigation to its originating instance. Example: Right -> next cached image.
    pub(super) fn move_image_gallery(&mut self, id: uiloop::OverlayId, delta: isize) {
        if let Some(ScopedLayer {
            layer: AppLayer::ImageGallery(gallery),
            ..
        }) = self.overlays.get_mut(id)
        {
            gallery.move_by(delta);
            self.request_app_repaint();
        }
    }

    /// Clear the gallery's deferred display requests and release its instance. Example: close after Next.
    pub(super) fn close_image_gallery(&mut self, id: uiloop::OverlayId) {
        self.local_images.cancel_gallery_waiters();
        self.overlays.remove(id);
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
                    if let Some(image) = self.local_images.ready(path) {
                        let available = ui.available_size();
                        let original =
                            Vec2::new(image.decoded.width as f32, image.decoded.height as f32);
                        let scale = (available.x / original.x)
                            .min(available.y / original.y)
                            .clamp(0.01, 1.0);
                        ui.centered_and_justified(|ui| {
                            ui.add(egui::Image::new((image.texture.id(), original * scale)));
                        });
                    } else if let Some(error) = self.local_images.error(path) {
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
            self.queue_app_event(AppEvent::MoveImageGallery(id, move_by));
        }
        if close || !open {
            self.queue_app_event(AppEvent::CloseOverlay(id));
        }
    }
}
