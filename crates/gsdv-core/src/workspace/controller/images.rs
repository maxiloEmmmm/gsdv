use super::*;
/// Shared local image operations for a workspace event loop.
pub trait LocalImageActions: WorkspaceHost {
    /// 请求本地图片；命中缓存时只处理画廊，不重复读取文件。
    ///
    /// 适用场景：Markdown 或 `image.show`。示例：同一路径第二次请求 -> 复用缓存。
    fn request_local_image(&mut self, path: PathBuf, gallery: bool) {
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
        let tx = self.events.clone();
        let repaint_ctx = self.app_repaint_ctx.as_ref().map(|ctx| self.wake(ctx));

        let event_path = path.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || local_image::decode(path))
                .await
                .map_err(|error| error.to_string())
                .and_then(|result| result);
            let _ = tx.send(AppEvent::LocalImageLoaded {
                path: event_path,
                result,
            });
            if let Some(ctx) = repaint_ctx {
                ctx.request_repaint();
            }
        });
    }
    /// 显式刷新一张图片：未缓存时加载；已缓存时后台对比 mtime + 长度，变了才重新解码。
    ///
    /// 适用场景：Live Panel 重新设置同一路径（被覆盖的 screenshot.png）。
    fn refresh_local_image(&mut self, path: PathBuf) {
        let known = match self.local_images.begin_refresh(&path) {
            local_image::ImageRefresh::Pending => return,
            local_image::ImageRefresh::Load => None,
            local_image::ImageRefresh::Revalidate(stamp) => Some(stamp),
        };
        let tx = self.events.clone();
        let repaint_ctx = self.app_repaint_ctx.as_ref().map(|ctx| self.wake(ctx));

        let event_path = path.clone();
        crate::task::spawn_on(&self.workspace.background_runtime, async move {
            let result = crate::task::spawn_blocking(move || match known {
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
                ctx.request_repaint();
            }
        });
    }
    /// Share the gallery state with native and terminal renderers. Example: closed -> None.
    fn image_gallery(&self) -> Option<(uiloop::OverlayId, &local_image::ImageGalleryState)> {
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
    fn move_image_gallery(&mut self, id: uiloop::OverlayId, delta: isize) {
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
    fn close_image_gallery(&mut self, id: uiloop::OverlayId) {
        self.local_images.cancel_gallery_waiters();
        self.overlays.remove(id);
    }
}
impl<H: WorkspaceHost> LocalImageActions for H {}
