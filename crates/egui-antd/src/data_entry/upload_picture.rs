use egui::{
    Align, Align2, Color32, CursorIcon, Id, Layout, Pos2, Rect, Response, Role, Sense, Stroke,
    StrokeKind, TextureId, Ui, Vec2, WidgetInfo,
    epaint::{Mesh, Vertex},
    pos2, vec2,
};

use crate::{IconColors, IconStyle, OfficialIcon, Size, Theme, ThemeMetrics};

use super::{
    FilePresentation, Upload, UploadAction, UploadFile, UploadFilePresentation, UploadStatus,
    dashed_border, download_button, download_galley, download_width, paint_download_action,
    paint_upload_action, paint_upload_glyph, upload_progress, upload_tint,
};

/// Geometry of the image-based upload list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UploadPictureLayout {
    /// Rows with a 48-point thumbnail, filename, and visible trailing actions.
    Picture,
    /// Wrapping 102-point tiles with hover actions and an add tile.
    PictureCard,
    /// Wrapping circular tiles with thumbnails and an add tile.
    PictureCircle,
}

impl UploadPictureLayout {
    /// Return the tile corner radius. Example: a 102-point circle uses radius 51.
    fn radius(self, diameter: f32) -> u8 {
        if self == Self::PictureCircle {
            (diameter * 0.5).round().min(255.0) as u8
        } else {
            8
        }
    }
}

/// Native textures used by one uploaded picture. The application owns the texture handles.
#[derive(Clone, Copy, Debug)]
pub struct UploadPicture {
    /// Texture used in the list.
    pub thumbnail: TextureId,
    /// Intrinsic thumbnail size used to preserve its aspect ratio.
    pub size: Vec2,
    /// Optional full-resolution texture for the preview.
    pub preview: Option<TextureId>,
}

/// The picture viewer's origin and the control that opened it.
#[derive(Clone, Copy)]
struct ActivePreview {
    /// ID of the active upload record.
    file: Id,
    /// Origin for the image viewer entrance motion.
    origin: Pos2,
    /// Control that receives focus when preview closes.
    trigger: Id,
    /// Snapshot used to clear the preview if the caller removes its source.
    picture: UploadPicture,
}

impl Upload<'_> {
    /// Render a picture list. Example: resolve thumbnails from a map keyed by each `UploadFile::id`.
    pub fn show_pictures(
        &self,
        ui: &mut Ui,
        label: &str,
        layout: UploadPictureLayout,
        picture: impl Fn(Id) -> Option<UploadPicture>,
    ) -> Option<UploadAction> {
        self.show_picture_list(ui, label, layout, picture, None, &mut |_| {
            UploadFilePresentation::default()
        })
    }

    /// Render pictures and enable completed-file downloads. Example: use the file ID to select a save path.
    pub fn show_pictures_with_download(
        &self,
        ui: &mut Ui,
        label: &str,
        layout: UploadPictureLayout,
        picture: impl Fn(Id) -> Option<UploadPicture>,
        mut download: impl FnMut(Id),
    ) -> Option<UploadAction> {
        self.show_picture_list(ui, label, layout, picture, Some(&mut download), &mut |_| {
            UploadFilePresentation::default()
        })
    }

    /// Draw the selected picture geometry and dispatch its actions.
    pub(super) fn show_picture_list(
        &self,
        ui: &mut Ui,
        label: &str,
        layout: UploadPictureLayout,
        picture: impl Fn(Id) -> Option<UploadPicture>,
        mut download: Option<&mut dyn FnMut(Id)>,
        presentation: &mut FilePresentation<'_, '_>,
    ) -> Option<UploadAction> {
        ui.push_id(self.id, |ui| {
            let state = self.id.with("picture-preview");
            let pending_focus = state.with("restore-focus");
            let settings = self.settings(ui);
            let mut active = ui.data(|data| data.get_temp::<ActivePreview>(state));
            let mut action = None;
            let mut preview_source = None;
            let mut render = |ui: &mut Ui| {
                for file in self.files.iter().filter(|_| settings.show_list) {
                    let image = picture(file.id);
                    if active.is_some_and(|active| active.file == file.id) {
                        preview_source = image.map(|image| (file, image));
                    }
                    let presentation = presentation(file);
                    let draw = |ui: &mut Ui| {
                        self.picture_item(ui, file, image, layout, download.is_some(), presentation)
                    };
                    let (preview, remove, downloaded) =
                        if let Some(render) = presentation.render_item {
                            let mut actions = super::UploadItemActions::default();
                            let mut result = None;
                            ui.push_id(file.id, |ui| {
                                render(
                                    ui,
                                    file,
                                    &mut |ui| {
                                        result.get_or_insert_with(|| draw(ui));
                                    },
                                    &mut actions,
                                );
                            });
                            let custom =
                                self.custom_item_actions(ui, file, actions, download.is_some());
                            let (preview, remove, downloaded) = result.unwrap_or_default();
                            (
                                custom.preview.or(preview),
                                custom.remove || remove,
                                custom.download || downloaded,
                            )
                        } else {
                            draw(ui)
                        };
                    if let (Some(preview), Some(image)) = (preview, image)
                        && preview.clicked()
                        && !self.sorting(ui)
                    {
                        active = Some(ActivePreview {
                            file: file.id,
                            origin: preview
                                .interact_pointer_pos()
                                .unwrap_or_else(|| preview.rect.center()),
                            trigger: preview.id,
                            picture: image,
                        });
                        preview_source = Some((file, image));
                    }
                    if remove && action.is_none() {
                        action = Some(UploadAction::Remove(file.id));
                    }
                    if downloaded && let Some(handler) = download.as_mut() {
                        handler(file.id);
                    }
                }
                if layout != UploadPictureLayout::Picture
                    && self
                        .options
                        .max_count
                        .is_none_or(|max| max == 1 || self.files.len() < max)
                    && self.add_picture_tile(ui, label, layout).clicked()
                    && settings.open_file_dialog_on_click
                    && action.is_none()
                {
                    action = Some(UploadAction::Browse);
                }
            };
            match layout {
                UploadPictureLayout::Picture => {
                    // This variant uses a conventional button above its bordered rows.
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let browse = self.browse_button(ui, label);
                    ui.scope(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        render(ui);
                    });
                    if browse.is_some() {
                        action = browse;
                    }
                }
                UploadPictureLayout::PictureCard | UploadPictureLayout::PictureCircle => {
                    let spacing = ThemeMetrics::current(ui).spacing;
                    ui.spacing_mut().item_spacing = Vec2::splat(spacing);
                    ui.with_layout(
                        Layout::left_to_right(Align::Min).with_main_wrap(true),
                        render,
                    );
                }
            }
            if let Some(active) = active {
                let id = state.with(active.file);
                let mut open = preview_source.is_some();
                let (label, picture) = preview_source
                    .map(|(file, picture)| (file.name.as_str(), picture))
                    .unwrap_or(("", active.picture));
                crate::media::loaded_image_preview(
                    ui,
                    id,
                    picture.preview.unwrap_or(picture.thumbnail),
                    picture.size,
                    label,
                    active.origin,
                    &mut open,
                );
                if open {
                    ui.data_mut(|data| data.insert_temp(state, active));
                } else {
                    ui.data_mut(|data| data.remove::<ActivePreview>(state));
                    if preview_source.is_some() {
                        // The modal retains its interaction layer for the closing pass.
                        // Wait for the host layer to accept focus before restoring it once.
                        ui.data_mut(|data| {
                            data.insert_temp(pending_focus, (active.file, active.trigger));
                        });
                        ui.ctx().request_repaint();
                    }
                }
            } else if let Some((file, trigger)) =
                ui.data(|data| data.get_temp::<(Id, Id)>(pending_focus))
            {
                if ui.memory(|memory| memory.allows_interaction(ui.layer_id())) {
                    ui.data_mut(|data| data.remove::<(Id, Id)>(pending_focus));
                    if self.files.iter().any(|candidate| candidate.id == file) {
                        ui.memory_mut(|memory| memory.request_focus(trigger));
                    }
                } else {
                    ui.ctx().request_repaint();
                }
            }
            action
        })
        .inner
    }

    /// Paint one upload item, returning its preview button and removal action.
    fn picture_item(
        &self,
        ui: &mut Ui,
        file: &UploadFile,
        picture: Option<UploadPicture>,
        layout: UploadPictureLayout,
        downloadable: bool,
        presentation: UploadFilePresentation<'_>,
    ) -> (Option<Response>, bool, bool) {
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let settings = self.settings(ui);
        let tile = layout != UploadPictureLayout::Picture;
        let circle = layout == UploadPictureLayout::PictureCircle;
        let enabled = self.enabled && ui.is_enabled();
        let size = if tile {
            Vec2::splat(card_size(ui))
        } else {
            ui.add_space(metrics.spacing);
            vec2(ui.available_width().max(0.0), 66.0)
        };
        let (_, rect) = ui.allocate_space(size);
        let sortable = self.sort_row(ui, file, rect);
        let radius = layout.radius(rect.width());
        let content = rect.shrink(9.0);
        let failed = file.status == UploadStatus::Error;
        let uploading = matches!(file.status, UploadStatus::Uploading(_));
        let border = if failed {
            theme.error.normal
        } else {
            theme.border
        };
        if uploading {
            if tile {
                ui.painter().rect_filled(
                    rect,
                    radius,
                    theme.surface.blend(upload_tint(theme, 0.02, 0.04)),
                );
            }
            dashed_border(ui, rect, f32::from(radius), border);
        } else {
            ui.painter()
                .rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
        }
        let picture = picture.filter(|_| !uploading);
        let thumbnail = if tile {
            content
        } else {
            Rect::from_min_size(content.min, Vec2::splat(48.0))
        };
        if let Some(picture) = picture {
            paint_thumbnail(ui, picture, thumbnail, circle);
        } else if !uploading || !tile {
            let glyph = if uploading {
                "loading"
            } else if matches!(
                file.name
                    .rsplit_once('.')
                    .map(|(_, extension)| extension.to_ascii_lowercase())
                    .as_deref(),
                Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "bmp" | "svg" | "ico")
            ) {
                "picture"
            } else {
                "file"
            };
            let center = if tile {
                thumbnail.center() - vec2(0.0, 16.0)
            } else {
                thumbnail.center()
            };
            paint_upload_glyph(
                ui,
                presentation.file_icon,
                glyph,
                center,
                if tile { 30.0 } else { 24.0 },
                if failed {
                    theme.error.normal
                } else {
                    theme.primary.normal
                },
            );
        }
        let show_remove = settings.show_remove.is_none_or(|show| show(file));
        let show_retry = failed && settings.show_retry.is_some_and(|show| show(file));
        let downloadable = downloadable
            && file.status == UploadStatus::Done
            && settings.show_download.is_none_or(|show| show(file));
        let preview_visible =
            picture.is_some() && settings.show_preview.is_none_or(|show| show(file));
        let download_text = if downloadable {
            download_galley(ui, presentation.download_text, &metrics.font(Size::Small))
        } else {
            None
        };
        let fixed_action_count = u8::from(show_remove) + u8::from(show_retry);
        let filename_left = (thumbnail.right() + 8.0).min(content.right());
        let available_download = if tile {
            // Ant Design centers the action band over the whole tile, including its padding.
            rect.width() - 24.0 * f32::from(fixed_action_count + u8::from(preview_visible))
        } else {
            content.right() - filename_left - 22.0 * f32::from(fixed_action_count)
        };
        let download_width = if downloadable {
            download_width(download_text.as_deref(), 22.0).min(available_download.max(22.0))
        } else {
            0.0
        };
        let name_rect = if tile {
            content
                .with_min_y(content.bottom() - if uploading { 68.0 } else { 26.0 })
                .with_max_y(content.bottom() - if uploading { 46.0 } else { 4.0 })
        } else {
            Rect::from_min_max(
                pos2(filename_left, content.top()),
                pos2(
                    (content.right() - 6.0 - download_width - 22.0 * f32::from(fixed_action_count))
                        .max(filename_left),
                    content.bottom(),
                ),
            )
        };
        if tile && uploading {
            ui.painter().text(
                name_rect.center(),
                Align2::CENTER_CENTER,
                "Uploading...",
                metrics.font(Size::Middle),
                theme.text,
            );
        } else if !tile || picture.is_none() {
            let color = if failed {
                theme.error.normal
            } else if picture.is_some() {
                theme.primary.normal
            } else {
                theme.text
            };
            self.file_name(
                ui,
                file,
                name_rect,
                metrics.font(Size::Middle),
                color,
                if tile {
                    Align2::CENTER_CENTER
                } else {
                    Align2::LEFT_CENTER
                },
                presentation.extra,
            );
        }
        if let UploadStatus::Uploading(progress) = file.status {
            let progress_top = if tile {
                rect.bottom() - 32.0
            } else {
                rect.bottom() - 14.0
            };
            let left = if tile {
                content.left()
            } else {
                name_rect.left()
            };
            let rail = Rect::from_min_size(
                pos2(left, progress_top),
                vec2((content.right() - left).max(0.0), 2.0),
            );
            upload_progress(ui, file, rail, progress, enabled, settings);
            if tile {
                self.finish_sort_row(ui, sortable);
                return (None, false, false);
            }
        }
        let action_y = rect.center().y;
        let count = f32::from(
            u8::from(preview_visible)
                + u8::from(downloadable)
                + u8::from(show_remove)
                + u8::from(show_retry),
        );
        let download_extra_width = if downloadable {
            download_width - 22.0
        } else {
            0.0
        };
        let first = rect.center().x - 12.0 * (count - 1.0) - download_extra_width * 0.5;
        let eye_bounds = if tile {
            Rect::from_center_size(pos2(first, action_y), Vec2::splat(22.0))
        } else {
            thumbnail.union(name_rect)
        };
        let preview = preview_visible.then(|| {
            let response = ui
                .interact(
                    eye_bounds,
                    file.id.with("image-preview-trigger"),
                    Sense::click(),
                )
                .on_hover_cursor(CursorIcon::PointingHand);
            response.widget_info(|| {
                WidgetInfo::labeled(Role::Button, true, format!("Preview {}", file.name))
            });
            response
        });
        let remove_x = if tile {
            first
                + download_extra_width
                + 24.0
                    * f32::from(
                        u8::from(preview_visible) + u8::from(downloadable) + u8::from(show_retry),
                    )
        } else {
            content.right() - 11.0
        };
        let remove_bounds = Rect::from_center_size(pos2(remove_x, action_y), Vec2::splat(22.0));
        let remove = show_remove.then(|| {
            ui.interact(
                remove_bounds,
                file.id.with("upload-remove"),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
        });
        if let Some(remove) = &remove {
            remove.widget_info(|| {
                WidgetInfo::labeled(Role::Button, enabled, format!("Remove {}", file.name))
            });
        }
        let download = downloadable.then(|| {
            let right = if show_remove {
                remove_bounds.left() - if tile { 2.0 } else { 0.0 }
            } else {
                remove_bounds.right()
            };
            let button_height = if download_text.is_some() {
                metrics.height(Size::Small)
            } else {
                22.0
            };
            download_button(
                ui,
                file,
                Rect::from_center_size(
                    pos2(right - download_width * 0.5, action_y),
                    vec2(download_width, button_height),
                ),
            )
        });
        let shift = if !show_remove {
            0.0
        } else if tile {
            -24.0
        } else {
            -22.0
        };
        let retry = self.retry_button(ui, file, remove_bounds.translate(vec2(shift, 0.0)));
        let hovered = ui.rect_contains_pointer(rect)
            && (!circle
                || ui.ctx().pointer_hover_pos().is_some_and(|position| {
                    position.distance_sq(rect.center()) <= (rect.width() * 0.5).powi(2)
                }));
        let preview_focused = preview.as_ref().is_some_and(Response::has_focus);
        let remove_focused = remove.as_ref().is_some_and(Response::has_focus);
        let overlay = hovered
            || preview_focused
            || remove_focused
            || download.as_ref().is_some_and(Response::has_focus)
            || retry.as_ref().is_some_and(Response::has_focus);
        if tile && count > 0.0 && overlay {
            ui.painter().rect_filled(
                content,
                if circle {
                    (content.width() * 0.5).round() as u8
                } else {
                    0
                },
                Color32::from_black_alpha(115),
            );
            if preview.is_some() {
                paint_upload_glyph(
                    ui,
                    presentation.preview_icon,
                    "eye",
                    eye_bounds.center(),
                    16.0,
                    Color32::WHITE,
                );
            }
            if show_remove {
                paint_upload_glyph(
                    ui,
                    presentation.remove_icon,
                    "delete",
                    remove_bounds.center(),
                    16.0,
                    if enabled { Color32::WHITE } else { theme.muted },
                );
            }
        } else if !tile && show_remove {
            paint_upload_glyph(
                ui,
                presentation.remove_icon,
                "delete",
                remove_bounds.center(),
                14.0,
                if failed {
                    theme.error.normal
                } else {
                    theme.secondary_text()
                },
            );
        }
        if metrics.focus_outline {
            if preview_focused {
                ui.painter().rect_stroke(
                    eye_bounds,
                    3,
                    Stroke::new(2.0, theme.primary.border_hover),
                    StrokeKind::Outside,
                );
            }
            if remove_focused {
                ui.painter().rect_stroke(
                    remove_bounds,
                    3,
                    Stroke::new(2.0, theme.primary.border_hover),
                    StrokeKind::Outside,
                );
            }
        }
        if remove.as_ref().is_some_and(Response::hovered) && enabled {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        }
        if let Some(download) = &download
            && (!tile || overlay)
        {
            if download.hovered() {
                if tile && download_text.is_some() {
                    ui.painter()
                        .rect_filled(download.rect, 4, upload_tint(theme, 0.06, 0.12));
                } else if !tile {
                    ui.painter().rect_filled(download.rect, 4, theme.hover_fill);
                }
            }
            paint_download_action(
                ui,
                download,
                download_text.as_ref(),
                presentation.download_icon,
                if tile {
                    Color32::WHITE
                } else {
                    theme.secondary_text()
                },
                theme.text,
                if tile { 16.0 } else { 14.0 },
            );
        }
        if let Some(retry) = &retry
            && (!tile || overlay)
        {
            paint_upload_action(
                ui,
                retry,
                presentation.retry_icon,
                "redo",
                if tile {
                    Color32::WHITE
                } else {
                    theme.error.normal
                },
                if tile { 16.0 } else { 14.0 },
            );
        }
        self.finish_sort_row(ui, sortable);
        let sorting = self.sorting(ui);
        (
            preview,
            !sorting && enabled && remove.is_some_and(|remove| remove.clicked()),
            !sorting && download.is_some_and(|download| download.clicked()),
        )
    }

    /// Draw the plus tile for picture cards. Example: activating Upload emits Browse.
    fn add_picture_tile(&self, ui: &mut Ui, label: &str, layout: UploadPictureLayout) -> Response {
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let enabled = self.enabled && ui.is_enabled();
        let settings = self.settings(ui);
        let size = Vec2::splat(card_size(ui));
        let (rect, response) = ui.allocate_exact_size(
            size,
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        let response = response.on_hover_cursor(if enabled {
            CursorIcon::PointingHand
        } else {
            CursorIcon::NotAllowed
        });
        response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
        self.clipboard_trigger(ui, &response);
        let radius = layout.radius(rect.width());
        ui.painter().rect_filled(
            rect,
            radius,
            theme.surface.blend(upload_tint(theme, 0.02, 0.04)),
        );
        let focused = response.has_focus() && metrics.focus_outline;
        let border = if enabled && (response.hovered() || focused) {
            theme.primary.normal
        } else {
            theme.border
        };
        dashed_border(ui, rect, f32::from(radius), border);
        if let Some(picture) = settings.trigger_picture {
            paint_thumbnail(
                ui,
                picture,
                rect.shrink(5.0),
                layout == UploadPictureLayout::PictureCircle,
            );
            return response;
        }
        let ink = if enabled { theme.text } else { theme.muted };
        let icon_center = rect.center() - vec2(0.0, 14.0);
        if settings.trigger_loading {
            if let Some(icon) = OfficialIcon::find("loading", IconStyle::Outlined) {
                let angle = if metrics.motion {
                    ui.ctx().request_repaint();
                    ui.input(|input| input.time.fract()) as f32 * std::f32::consts::TAU
                } else {
                    0.0
                };
                let bounds = Rect::from_center_size(icon_center, Vec2::splat(14.0));
                icon.paint_rotated(
                    ui,
                    bounds,
                    IconColors {
                        primary: ink,
                        secondary: ink,
                    },
                    angle,
                );
            }
        } else {
            paint_icon(ui, "plus", icon_center, 14.0, ink);
        }
        ui.painter().text(
            rect.center() + vec2(0.0, 13.0),
            Align2::CENTER_CENTER,
            label,
            metrics.font(Size::Middle),
            ink,
        );
        response
    }
}

/// Compute the Ant Design picture card token. Example: a 40-point large control yields 102 points.
fn card_size(ui: &Ui) -> f32 {
    (ThemeMetrics::current(ui).height(Size::Large) * 2.55).round()
}

/// Draw a texture centered without distortion. Example: a 2:1 photo is letterboxed above and below.
fn paint_thumbnail(ui: &Ui, picture: UploadPicture, bounds: Rect, circle: bool) {
    let size = if picture.size.x.is_finite()
        && picture.size.y.is_finite()
        && picture.size.x > 0.0
        && picture.size.y > 0.0
    {
        let scale = (bounds.width() / picture.size.x).min(bounds.height() / picture.size.y);
        picture.size * scale
    } else {
        bounds.size()
    };
    let image = Rect::from_center_size(bounds.center(), size);
    if circle && image.is_positive() {
        paint_circle_thumbnail(ui, picture.thumbnail, image, bounds.width() * 0.5);
    } else {
        ui.painter().image(
            picture.thumbnail,
            image,
            Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)),
            Color32::WHITE,
        );
    }
}

/// Paint an aspect-fit image with a circular clip. Example: a wide photo retains its letterbox.
fn paint_circle_thumbnail(ui: &Ui, texture: TextureId, image: Rect, radius: f32) {
    let center = image.center();
    let half = image.size() * 0.5;
    let mut angles: Vec<_> = (0..64)
        .map(|i| f32::from(i as u16) * std::f32::consts::TAU / 64.0)
        .collect();
    for point in [
        image.left_top(),
        image.right_top(),
        image.right_bottom(),
        image.left_bottom(),
    ] {
        let vector = point - center;
        angles.push(vector.y.atan2(vector.x).rem_euclid(std::f32::consts::TAU));
    }
    // Include the image edge intersections so the arc meets each straight side cleanly.
    let edge_x = (half.x / radius).clamp(0.0, 1.0).acos();
    let edge_y = (half.y / radius).clamp(0.0, 1.0).asin();
    for angle in [edge_x, edge_y] {
        angles.extend([
            angle,
            std::f32::consts::PI - angle,
            std::f32::consts::PI + angle,
            std::f32::consts::TAU - angle,
        ]);
    }
    angles.sort_unstable_by(f32::total_cmp);
    let mut mesh = Mesh::with_texture(texture);
    mesh.vertices.push(Vertex {
        pos: center,
        uv: pos2(0.5, 0.5),
        color: Color32::WHITE,
    });
    for &angle in &angles {
        let (sin, cos) = angle.sin_cos();
        let length = radius.min(half.x / cos.abs()).min(half.y / sin.abs());
        let point = center + vec2(cos, sin) * length;
        let uv = (point - image.min) / image.size();
        mesh.vertices.push(Vertex {
            pos: point,
            uv: pos2(uv.x, uv.y),
            color: Color32::WHITE,
        });
    }
    for index in 0..angles.len() as u32 {
        mesh.add_triangle(0, index + 1, (index + 1) % angles.len() as u32 + 1);
    }
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Paint an official icon centered at an explicit point.
fn paint_icon(ui: &Ui, name: &str, center: Pos2, size: f32, color: Color32) {
    if let Some(icon) = OfficialIcon::find(name, IconStyle::Outlined) {
        icon.paint(
            ui,
            Rect::from_center_size(center, Vec2::splat(size)),
            IconColors {
                primary: color,
                secondary: Color32::TRANSPARENT,
            },
        );
    }
}
