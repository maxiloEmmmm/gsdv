use egui::epaint::{RoundedRect, Shape, tessellator::path};
use egui::{
    Align2, Color32, CursorIcon, DroppedFileHandle, Frame, Id, Rect, Role, Sense, Stroke, Ui,
    WidgetInfo, pos2, text::LayoutJob, vec2,
};

use crate::{
    Button, IconColors, IconPlacement, IconStyle, OfficialIcon, ProgressOptions,
    ProgressPresentation, ProgressStop, Size, Theme, ThemeMetrics, progress_with_presentation,
};

use super::{IncomingUpload, UploadAccept, UploadOptions, UploadSelection, paint_text};

#[path = "upload_picture.rs"]
mod picture;
pub use picture::{UploadPicture, UploadPictureLayout};

#[path = "upload_sort.rs"]
mod sort;

#[path = "upload_view.rs"]
mod view;
use view::FilePresentation;
pub use view::{
    UploadFilePresentation, UploadItemActions, UploadItemRender, UploadView, UploadViewOptions,
    UploadViewOutput,
};

/// Lifecycle of a queued file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum UploadStatus {
    /// Awaiting transfer.
    Waiting,
    /// Active transfer, expressed from zero to one.
    Uploading(f32),
    /// Transfer completed.
    Done,
    /// Transfer failed.
    Error,
}

/// File information displayed in the upload list.
#[derive(Clone, Debug)]
pub struct UploadFile {
    /// Unique UI key, including when file names repeat.
    pub id: Id,
    /// User-visible file name.
    pub name: String,
    /// Transfer status and optional progress.
    pub status: UploadStatus,
}

/// Input to the application that owns the file picker and transfer.
#[derive(Clone, Debug)]
pub enum UploadAction {
    /// The browse control was activated.
    Browse,
    /// The operating system released files in the drop area and the options were applied.
    Dropped(UploadSelection<DroppedFileHandle>),
    /// A file was removed from the visible list.
    Remove(Id),
}

/// Upload intake and transfer-status display.
pub struct Upload<'a> {
    /// Stable UI identity for this upload widget.
    pub id: Id,
    /// Current queue and transfer progress.
    pub files: &'a [UploadFile],
    /// Whether the user can pick or drop additional files or remove existing ones.
    pub enabled: bool,
    /// File-selection limits. Native drop events expose the file name and omit MIME metadata.
    pub options: UploadOptions<'a>,
}

/// Display and clipboard options inherited by an upload view.
#[derive(Clone, Copy)]
pub struct UploadPresentation {
    /// Show the file list while preserving the caller's queue.
    pub show_list: bool,
    /// Allow the trigger to request the file-selection dialog.
    pub open_file_dialog_on_click: bool,
    /// Accept a native clipboard image when the upload trigger is focused.
    pub pastable: bool,
    /// Optional visibility rule for the delete action.
    pub show_remove: Option<fn(&UploadFile) -> bool>,
    /// Optional visibility rule for the preview action.
    pub show_preview: Option<fn(&UploadFile) -> bool>,
    /// Optional visibility rule for the download action.
    pub show_download: Option<fn(&UploadFile) -> bool>,
    /// Stroke width of the progress bar. Ant Design defaults to two points.
    pub progress_width: f32,
    /// Override the progress foreground color.
    pub progress_color: Option<Color32>,
    /// Gradient stops spanning the completed part of the upload progress bar.
    pub progress_gradient: &'static [ProgressStop],
    /// Format a visible progress label. Receives the completion fraction from zero to one.
    pub progress_format: Option<fn(f32, f32) -> String>,
    /// Failure details associated with a controlled queue entry.
    pub error_message: Option<fn(Id) -> Option<&'static str>>,
    /// Whether an individual failed upload can be retried by the caller.
    pub show_retry: Option<fn(&UploadFile) -> bool>,
    /// Replace the add tile's caption with a completed image when using a picture-card trigger.
    pub trigger_picture: Option<UploadPicture>,
    /// Display a loading icon on the picture-card trigger while the host uploads an image.
    pub trigger_loading: bool,
    /// Color surrounding the standard browse button.
    pub trigger_background: Option<Color32>,
    /// Insets around a styled browse button.
    pub trigger_padding: i8,
    /// Corner radius of the styled browse button container.
    pub trigger_radius: u8,
    /// Resting background for each text file row.
    pub item_background: Option<Color32>,
    /// Minimum height of each text file row.
    pub item_height: Option<f32>,
    /// How far to round the custom text file row background.
    pub item_radius: u8,
}

impl Default for UploadPresentation {
    /// Preserve the standard upload behavior. Example: a focused trigger opens a file dialog.
    fn default() -> Self {
        Self {
            show_list: true,
            open_file_dialog_on_click: true,
            pastable: false,
            show_remove: None,
            show_preview: None,
            show_download: None,
            progress_width: 2.0,
            progress_color: None,
            progress_gradient: &[],
            progress_format: None,
            error_message: None,
            show_retry: None,
            trigger_picture: None,
            trigger_loading: false,
            trigger_background: None,
            trigger_padding: 0,
            trigger_radius: 0,
            item_background: None,
            item_height: None,
            item_radius: 4,
        }
    }
}

impl Upload<'_> {
    /// Scope visibility, progress and clipboard behavior to one upload. Example: `show_list: false` keeps only the trigger visible.
    pub fn presentation<R>(
        &self,
        ui: &mut Ui,
        config: UploadPresentation,
        content: impl FnOnce(&Self, &mut Ui) -> R,
    ) -> R {
        let id = self.id.with("presentation");
        let previous = ui.data_mut(|data| {
            let previous = data.get_temp::<UploadPresentation>(id);
            data.insert_temp(id, config);
            previous
        });
        ui.data_mut(|data| data.remove::<Id>(self.id.with("clipboard-trigger")));
        let result = content(self, ui);
        ui.data_mut(|data| {
            if let Some(previous) = previous {
                data.insert_temp(id, previous);
            } else {
                data.remove::<UploadPresentation>(id);
            }
        });
        result
    }

    /// Take a pending native clipboard image once. Example: the host wraps the image as an incoming upload.
    pub fn take_pasted_image(&self, ui: &Ui) -> Option<std::sync::Arc<egui::ColorImage>> {
        let trigger = ui.data(|data| data.get_temp::<Id>(self.id.with("clipboard-trigger")))?;
        if !self.enabled || !ui.is_enabled() || !ui.memory(|memory| memory.has_focus(trigger)) {
            return None;
        }
        ui.input_mut(|input| {
            let index = input
                .events
                .iter()
                .position(|event| matches!(event, egui::Event::PasteImage(_)))?;
            if let egui::Event::PasteImage(image) = input.events.remove(index) {
                Some(image)
            } else {
                None
            }
        })
    }

    /// Resolve the scoped display options, defaulting to the original behavior.
    fn settings(&self, ui: &Ui) -> UploadPresentation {
        ui.data(|data| data.get_temp(self.id.with("presentation")))
            .unwrap_or_default()
    }

    /// Remember the focused trigger for paste. Example: another upload cannot consume the same image.
    fn clipboard_trigger(&self, ui: &Ui, response: &egui::Response) {
        let enabled = self.settings(ui).pastable;
        if enabled && response.clicked() && !response.has_focus() {
            response.request_focus();
        }
        ui.data_mut(|data| {
            if enabled {
                data.insert_temp(self.id.with("clipboard-trigger"), response.id);
            } else {
                data.remove::<Id>(self.id.with("clipboard-trigger"));
            }
        });
    }

    /// Draw the drop target and list. Example: handle `UploadAction::Browse` by opening a file picker.
    pub fn show(&self, ui: &mut Ui) -> Option<UploadAction> {
        self.show_dragger(
            ui,
            None,
            &mut |_| UploadFilePresentation::default(),
            self.default_accept(),
        )
    }

    /// Draw the drop target and emit completed-file downloads to the host. Example: save by the file ID.
    pub fn show_with_download(
        &self,
        ui: &mut Ui,
        mut download: impl FnMut(Id),
    ) -> Option<UploadAction> {
        self.show_dragger(
            ui,
            Some(&mut download),
            &mut |_| UploadFilePresentation::default(),
            self.default_accept(),
        )
    }

    /// Lay out the drop target and process native input. Example: dropping files yields an intake action.
    fn show_dragger(
        &self,
        ui: &mut Ui,
        download: Option<&mut dyn FnMut(Id)>,
        presentation: &mut FilePresentation<'_, '_>,
        accept: UploadAccept<'_>,
    ) -> Option<UploadAction> {
        ui.push_id(self.id, |ui| {
            let theme = Theme::current(ui);
            let enabled = self.enabled && ui.is_enabled();
            let settings = self.settings(ui);
            let width = ui.available_width();
            let tint = upload_tint(theme, 0.02, 0.04);
            let target = Frame::new()
                .fill(theme.surface.blend(tint))
                .corner_radius(8)
                .inner_margin(17)
                .show(ui, |ui| {
                    ui.set_min_width((width - 34.0).max(0.0));
                    ui.vertical_centered(|ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        if let Some(icon) = OfficialIcon::find("inbox", IconStyle::Outlined) {
                            icon.show_colored(
                                ui,
                                48.0,
                                IconColors {
                                    primary: if enabled {
                                        theme.primary.normal
                                    } else {
                                        theme.muted
                                    },
                                    secondary: theme.primary.background,
                                },
                            );
                        }
                        ui.add_space(16.0);
                        paint_text(
                            ui,
                            "Click or drag file to this area to upload",
                            if enabled { theme.text } else { theme.muted },
                            ThemeMetrics::current(ui).font(Size::Large),
                        )
                        .accessible_name("Drag files here");
                        ui.add_space(4.0);
                        paint_text(
                            ui,
                            if self.options.multiple {
                                "Support for a single or bulk upload."
                            } else {
                                "Support for a single upload."
                            },
                            if enabled {
                                theme.tertiary_text()
                            } else {
                                theme.muted
                            },
                            ThemeMetrics::current(ui).font(Size::Middle),
                        );
                    });
                });
            let browse = ui
                .interact(
                    target.response.rect,
                    ui.make_persistent_id("browse"),
                    if enabled && settings.open_file_dialog_on_click {
                        Sense::click()
                    } else if enabled && settings.pastable {
                        Sense::focusable_noninteractive()
                    } else {
                        Sense::hover()
                    },
                )
                .on_hover_cursor(if enabled {
                    CursorIcon::PointingHand
                } else {
                    CursorIcon::NotAllowed
                });
            browse.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, "Choose files"));
            self.clipboard_trigger(ui, &browse);
            let over_target = ui.rect_contains_pointer(target.response.rect);
            let dragging = over_target && ui.input(|input| !input.raw.hovered_files.is_empty());
            let border = if enabled && (browse.hovered() || dragging) {
                theme.primary.hover
            } else {
                theme.border
            };
            if enabled && browse.has_focus() && !browse.hovered() {
                ui.painter().rect_stroke(
                    target.response.rect,
                    8,
                    Stroke::new(2.0, theme.primary.background_active),
                    egui::StrokeKind::Outside,
                );
            }
            dashed_border(ui, target.response.rect, 8.0, border);
            let mut action = (settings.open_file_dialog_on_click && browse.clicked())
                .then_some(UploadAction::Browse);
            let dropped = enabled && over_target;
            // Take each OS drop once, so an enclosing upload area cannot process it again.
            if dropped {
                let files = ui.input_mut(|input| std::mem::take(&mut input.raw.dropped_files));
                if !files.is_empty() {
                    let files = files.into_iter().map(|file| IncomingUpload {
                        name: file
                            .path()
                            .file_name()
                            .unwrap_or(file.path().as_os_str())
                            .to_string_lossy()
                            .into_owned(),
                        mime_type: None,
                        value: file,
                    });
                    action = Some(UploadAction::Dropped(self.options.select_with_accept(
                        self.files.len(),
                        files,
                        accept,
                    )));
                }
            }
            self.list(ui, action, download, presentation)
        })
        .inner
    }

    /// Resolve the original extension and MIME rule as an intake policy.
    fn default_accept(&self) -> UploadAccept<'_> {
        UploadAccept {
            format: self.options.accept,
            ..UploadAccept::default()
        }
    }

    /// Draw the standard Upload button and text list. Example: `upload.show_button(ui, "Click to Upload")`.
    pub fn show_button(&self, ui: &mut Ui, label: &str) -> Option<UploadAction> {
        self.show_text_button(ui, label, None, &mut |_| UploadFilePresentation::default())
    }

    /// Draw the standard Upload button with completed-file downloads. Example: call the host's save dialog by ID.
    pub fn show_button_with_download(
        &self,
        ui: &mut Ui,
        label: &str,
        mut download: impl FnMut(Id),
    ) -> Option<UploadAction> {
        self.show_text_button(ui, label, Some(&mut download), &mut |_| {
            UploadFilePresentation::default()
        })
    }

    /// Lay out the browse control followed by the text list. Example: browse emits `UploadAction::Browse`.
    fn show_text_button(
        &self,
        ui: &mut Ui,
        label: &str,
        download: Option<&mut dyn FnMut(Id)>,
        presentation: &mut FilePresentation<'_, '_>,
    ) -> Option<UploadAction> {
        ui.push_id(self.id, |ui| {
            // Ant's first row measures its margin from the button edge.
            ui.spacing_mut().item_spacing.y = 0.0;
            let action = self.browse_button(ui, label);
            self.list(ui, action, download, presentation)
        })
        .inner
    }

    /// Draw the shared upload trigger. Example: picture lists use the standard upload button.
    fn browse_button(&self, ui: &mut Ui, label: &str) -> Option<UploadAction> {
        let mut button = Button::new(label).enabled(self.enabled);
        if let Some(icon) = OfficialIcon::find("upload", IconStyle::Outlined) {
            button = button.icon(icon, IconPlacement::Start);
        }
        let settings = self.settings(ui);
        let response = if settings.trigger_background.is_some() || settings.trigger_padding != 0 {
            Frame::new()
                .fill(settings.trigger_background.unwrap_or(Color32::TRANSPARENT))
                .inner_margin(settings.trigger_padding.max(0))
                .corner_radius(settings.trigger_radius)
                .show(ui, |ui| ui.add(button))
                .inner
        } else {
            ui.add(button)
        };
        self.clipboard_trigger(ui, &response);
        (self.settings(ui).open_file_dialog_on_click && response.clicked())
            .then_some(UploadAction::Browse)
    }

    /// Display file actions in queue order. Example: clicking the first row's delete emits its ID.
    fn list(
        &self,
        ui: &mut Ui,
        mut action: Option<UploadAction>,
        mut download: Option<&mut dyn FnMut(Id)>,
        presentation: &mut FilePresentation<'_, '_>,
    ) -> Option<UploadAction> {
        if !self.settings(ui).show_list {
            return action;
        }
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            for file in self.files {
                let presentation = presentation(file);
                let (removed, downloaded) = if let Some(render) = presentation.render_item {
                    let mut actions = UploadItemActions::default();
                    let mut result = None;
                    ui.push_id(file.id, |ui| {
                        render(
                            ui,
                            file,
                            &mut |ui| {
                                result.get_or_insert_with(|| {
                                    self.row(ui, file, download.is_some(), presentation)
                                });
                            },
                            &mut actions,
                        );
                    });
                    let custom = self.custom_item_actions(ui, file, actions, download.is_some());
                    let (removed, downloaded) = result.unwrap_or_default();
                    (removed || custom.remove, downloaded || custom.download)
                } else {
                    self.row(ui, file, download.is_some(), presentation)
                };
                if downloaded && let Some(handler) = download.as_mut() {
                    handler(file.id);
                }
                if removed && action.is_none() {
                    action = Some(UploadAction::Remove(file.id));
                }
            }
            action
        })
        .inner
    }

    /// Paint one line and anchor its remove action to the trailing edge. Example: a long name elides before the action.
    fn row(
        &self,
        ui: &mut Ui,
        file: &UploadFile,
        downloadable: bool,
        presentation: UploadFilePresentation<'_>,
    ) -> (bool, bool) {
        let theme = Theme::current(ui);
        let metrics = ThemeMetrics::current(ui);
        let font = metrics.font(Size::Middle);
        let enabled = self.enabled && ui.is_enabled();
        let error = file.status == UploadStatus::Error;
        let status_color = if error {
            theme.error.normal
        } else {
            theme.text
        };
        let icon_color = if error {
            theme.error.normal
        } else {
            theme.tertiary_text()
        };
        let settings = self.settings(ui);
        let text_height = (font.size * (22.0 / 14.0)).round();
        let height = settings.item_height.unwrap_or(text_height).max(text_height);
        // The list owns the 8-point item margin from Ant Design.
        ui.add_space(metrics.spacing);
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), height));
        let sortable = self.sort_row(ui, file, rect);
        let remove_rect = Rect::from_min_max(
            pos2((rect.right() - height).max(rect.left()), rect.top()),
            rect.right_bottom(),
        );
        let show_remove = settings.show_remove.is_none_or(|show| show(file));
        let remove = show_remove.then(|| {
            ui.interact(
                remove_rect,
                file.id.with("upload-remove"),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_cursor(CursorIcon::PointingHand)
        });
        if let Some(remove) = &remove {
            remove.widget_info(|| {
                WidgetInfo::labeled(Role::Button, enabled, format!("Remove {}", file.name))
            });
        }
        let actions_start = if show_remove {
            remove_rect.left()
        } else {
            rect.right()
        };
        let download = (downloadable
            && file.status == UploadStatus::Done
            && settings.show_download.is_none_or(|show| show(file)))
        .then(|| {
            let text = download_galley(ui, presentation.download_text, &font);
            let width = download_width(text.as_deref(), height)
                .min((actions_start - (rect.left() + 22.0).min(actions_start)).max(0.0));
            let button_height = if text.is_some() {
                metrics.height(Size::Small)
            } else {
                height
            };
            let bounds = Rect::from_center_size(
                pos2(actions_start - width * 0.5, rect.center().y),
                vec2(width, button_height),
            );
            (download_button(ui, file, bounds), text)
        });
        let hovered = ui.rect_contains_pointer(rect);
        if let Some(fill) = settings.item_background {
            ui.painter().rect_filled(rect, settings.item_radius, fill);
        }
        if hovered {
            let tint = upload_tint(theme, 0.04, 0.08);
            let fill = settings
                .item_background
                .map_or_else(|| theme.surface.blend(tint), |fill| fill.blend(tint));
            ui.painter().rect_filled(rect, settings.item_radius, fill);
        }
        let leading_icon = if matches!(file.status, UploadStatus::Uploading(_)) {
            "loading"
        } else {
            "paper-clip"
        };
        paint_upload_glyph(
            ui,
            presentation.file_icon,
            leading_icon,
            pos2(rect.left() + 7.0, rect.center().y),
            14.0,
            icon_color,
        );
        let name_left = (rect.left() + 22.0).min(remove_rect.left());
        let retry = self.retry_button(
            ui,
            file,
            remove_rect.translate(vec2(if show_remove { -height } else { 0.0 }, 0.0)),
        );
        if let Some(retry) = &retry {
            paint_upload_action(ui, retry, presentation.retry_icon, "redo", icon_color, 14.0);
        }
        let name_right = (download
            .as_ref()
            .map_or(actions_start, |(response, _)| response.rect.left())
            .min(
                retry
                    .as_ref()
                    .map_or(rect.right(), |retry| retry.rect.left()),
            )
            - 8.0)
            .max(name_left);
        let text_rect = rect.with_min_x(name_left).with_max_x(name_right);
        self.file_name(
            ui,
            file,
            text_rect,
            font,
            status_color,
            Align2::LEFT_CENTER,
            presentation.extra,
        );
        if let Some(remove) = &remove
            && ((enabled && (hovered || remove.has_focus())) || error)
        {
            if remove.hovered() && enabled {
                ui.painter().rect_filled(remove_rect, 4, theme.hover_fill);
            }
            if remove.has_focus() && !remove.hovered() && metrics.focus_outline {
                ui.painter().rect_stroke(
                    remove_rect.shrink(1.0),
                    3,
                    Stroke::new(2.0, theme.primary.border_hover),
                    egui::StrokeKind::Outside,
                );
            }
            paint_upload_glyph(
                ui,
                presentation.remove_icon,
                "delete",
                remove_rect.center(),
                14.0,
                if enabled { icon_color } else { theme.muted },
            );
        }
        if let Some((download, text)) = &download
            && (hovered || download.has_focus())
        {
            if download.hovered() {
                ui.painter().rect_filled(download.rect, 4, theme.hover_fill);
            }
            paint_download_action(
                ui,
                download,
                text.as_ref(),
                presentation.download_icon,
                icon_color,
                theme.text,
                14.0,
            );
        }
        if let UploadStatus::Uploading(progress) = file.status {
            let start = pos2(text_rect.left(), rect.bottom() + 3.0);
            let rail = Rect::from_min_size(start, vec2((rect.right() - start.x).max(0.0), 2.0));
            upload_progress(ui, file, rail, progress, enabled, settings);
            if settings.progress_format.is_some() {
                // The formatted line is taller than the thin default rail and can touch the next item.
                ui.add_space(17.0);
            }
        }
        self.finish_sort_row(ui, sortable);
        let sorting = self.sorting(ui);
        (
            !sorting && enabled && remove.is_some_and(|remove| remove.clicked()),
            !sorting && download.is_some_and(|(download, _)| download.clicked()),
        )
    }

    /// Resolve actions from a custom item with the same constraints as the standard item.
    fn custom_item_actions(
        &self,
        ui: &Ui,
        file: &UploadFile,
        mut actions: UploadItemActions,
        downloadable: bool,
    ) -> UploadItemActions {
        if self.sorting(ui) || !ui.is_enabled() {
            return UploadItemActions::default();
        }
        let settings = self.settings(ui);
        actions.remove &= self.enabled && settings.show_remove.is_none_or(|show| show(file));
        actions.download &= downloadable
            && file.status == UploadStatus::Done
            && settings.show_download.is_none_or(|show| show(file));
        actions.preview = actions.preview.filter(|response| {
            response.clicked() && settings.show_preview.is_none_or(|show| show(file))
        });
        if actions.retry
            && self.enabled
            && file.status == UploadStatus::Error
            && settings.show_retry.is_some_and(|show| show(file))
        {
            ui.data_mut(|data| data.insert_temp(self.id.with("retry"), file.id));
        }
        actions
    }

    /// Preserve the full filename in accessibility and on hover. Example: a clipped label still exposes its full name.
    #[allow(clippy::too_many_arguments)]
    fn file_name(
        &self,
        ui: &mut Ui,
        file: &UploadFile,
        rect: Rect,
        font: egui::FontId,
        color: Color32,
        align: Align2,
        extra: Option<&str>,
    ) {
        let extra = extra.filter(|value| !value.trim().is_empty());
        let mut job = LayoutJob::simple(
            file.name.clone(),
            font.clone(),
            color,
            rect.width().max(0.0),
        );
        if let Some(extra) = extra {
            let text_color = Theme::current(ui).secondary_text();
            job.append(extra, 0.0, egui::text::TextFormat::simple(font, text_color));
        }
        job.wrap.max_rows = 1;
        let galley = ui.fonts_mut(|fonts| fonts.layout_job(job));
        let anchor = if align == Align2::CENTER_CENTER {
            rect.center()
        } else {
            rect.left_center()
        };
        let pos = align.anchor_size(anchor, galley.size()).min;
        let elided = galley.elided;
        ui.painter().with_clip_rect(rect).galley(pos, galley, color);
        let response = ui.interact(rect, file.id.with("upload-name"), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, ui.is_enabled(), &file.name));
        let label_id = response.id;
        if file.status == UploadStatus::Error && !self.sorting(ui) {
            let message = self
                .settings(ui)
                .error_message
                .and_then(|message| message(file.id))
                .unwrap_or("Upload error");
            crate::tooltip(response, message);
        } else if elided {
            crate::tooltip(response, &file.name);
        }
        if let Some(extra) = extra {
            // Tooltip registers its own description. Retain the upload error alongside the metadata.
            ui.ctx().accesskit_node_builder(label_id, |node| {
                let description = match (file.status, node.description()) {
                    (UploadStatus::Error, Some(error)) => format!("{error}. {}", extra.trim()),
                    _ => extra.trim().to_owned(),
                };
                node.set_description(description);
            });
        }
    }

    /// Register and paint the optional error-row retry action.
    fn retry_button(&self, ui: &Ui, file: &UploadFile, bounds: Rect) -> Option<egui::Response> {
        if file.status != UploadStatus::Error
            || !self.settings(ui).show_retry.is_some_and(|show| show(file))
        {
            return None;
        }
        let enabled = self.enabled && ui.is_enabled();
        let response = ui
            .interact(
                bounds,
                file.id.with("upload-retry"),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        response.widget_info(|| {
            WidgetInfo::labeled(Role::Button, enabled, format!("Retry {}", file.name))
        });
        if enabled && response.clicked() && !self.sorting(ui) {
            ui.data_mut(|data| data.insert_temp(self.id.with("retry"), file.id));
        }
        Some(response)
    }
}

/// Register a download action for a completed file. Example: screen readers announce `Download landscape.png`.
fn download_button(ui: &Ui, file: &UploadFile, bounds: Rect) -> egui::Response {
    let response = ui
        .interact(bounds, file.id.with("upload-download"), Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    response.widget_info(|| {
        WidgetInfo::labeled(
            Role::Button,
            ui.is_enabled(),
            format!("Download {}", file.name),
        )
    });
    response
}

/// Shape a download label if one was supplied. Example: whitespace alone uses the icon.
fn download_galley(
    ui: &Ui,
    text: Option<&str>,
    font: &egui::FontId,
) -> Option<std::sync::Arc<egui::Galley>> {
    let text = text.map(str::trim).filter(|text| !text.is_empty())?;
    Some(ui.fonts_mut(|fonts| {
        fonts.layout_job(LayoutJob::simple_singleline(
            text.to_owned(),
            font.clone(),
            Color32::PLACEHOLDER,
        ))
    }))
}

/// Measure the Ant text button including its small horizontal padding. Example: 50 points of text use 66.
fn download_width(text: Option<&egui::Galley>, icon_width: f32) -> f32 {
    text.map_or(icon_width, |galley| galley.size().x + 16.0)
}

/// Paint the download label or icon inside the registered button bounds.
fn paint_download_action(
    ui: &Ui,
    response: &egui::Response,
    text: Option<&std::sync::Arc<egui::Galley>>,
    icon: Option<OfficialIcon>,
    color: Color32,
    text_color: Color32,
    size: f32,
) {
    if let Some(text) = text {
        paint_action_focus(ui, response);
        let pos = Align2::CENTER_CENTER
            .anchor_size(response.rect.center(), text.size())
            .min;
        ui.painter()
            .with_clip_rect(response.rect)
            .galley(pos, text.clone(), text_color);
    } else {
        paint_upload_action(ui, response, icon, "download", color, size);
    }
}

/// Paint an action glyph and focus outline. Example: a download action uses its resolved icon.
fn paint_upload_action(
    ui: &Ui,
    response: &egui::Response,
    icon: Option<OfficialIcon>,
    fallback: &str,
    color: Color32,
    size: f32,
) {
    paint_action_focus(ui, response);
    paint_upload_glyph(ui, icon, fallback, response.rect.center(), size, color);
}

/// Draw the keyboard focus ring. Example: Tab onto Download to outline its hit region.
fn paint_action_focus(ui: &Ui, response: &egui::Response) {
    let theme = Theme::current(ui);
    if response.has_focus() && ThemeMetrics::current(ui).focus_outline {
        ui.painter().rect_stroke(
            response.rect.shrink(1.0),
            3,
            Stroke::new(2.0, theme.primary.border_hover),
            egui::StrokeKind::Outside,
        );
    }
}

/// Paint a glyph in existing bounds. Example: use `delete` if a file has no custom remove icon.
fn paint_upload_glyph(
    ui: &Ui,
    icon: Option<OfficialIcon>,
    fallback: &str,
    center: egui::Pos2,
    size: f32,
    color: Color32,
) {
    if let Some(icon) = icon.or_else(|| OfficialIcon::find(fallback, IconStyle::Outlined)) {
        icon.paint(
            ui,
            Rect::from_center_size(center, egui::Vec2::splat(size)),
            IconColors {
                primary: color,
                secondary: color.gamma_multiply(0.32),
            },
        );
    }
}

/// Draw a transfer rail. Example: 0.5 fills half of its width.
fn upload_progress(
    ui: &mut Ui,
    file: &UploadFile,
    rail: Rect,
    fraction: f32,
    enabled: bool,
    settings: UploadPresentation,
) {
    let theme = Theme::current(ui);
    let fraction = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let width = if settings.progress_width.is_finite() {
        settings.progress_width.clamp(0.0, 24.0)
    } else {
        2.0
    };
    if settings.progress_format.is_some() || !settings.progress_gradient.is_empty() {
        let show_info = settings.progress_format.is_some();
        let height = if show_info {
            22.0_f32.max(width)
        } else {
            width
        };
        let rect = Rect::from_min_size(rail.min, vec2(rail.width(), height));
        let mut child = ui.new_child(egui::UiBuilder::new().id_salt(file.id).max_rect(rect));
        let response = progress_with_presentation(
            &mut child,
            fraction,
            ProgressOptions {
                width: rail.width(),
                stroke_width: width,
                stroke_color: settings.progress_color,
                show_info,
                ..Default::default()
            },
            ProgressPresentation {
                gradient: settings.progress_gradient,
                format: settings.progress_format,
                ..Default::default()
            },
        );
        response.widget_info(|| upload_progress_info(file, fraction, enabled));
        return;
    }
    let rail = Rect::from_min_size(rail.min, vec2(rail.width(), width));
    let active = Rect::from_min_size(rail.min, vec2(rail.width() * fraction, rail.height()));
    ui.painter()
        .rect_filled(rail, 1, theme.surface.blend(upload_tint(theme, 0.06, 0.08)));
    ui.painter().rect_filled(
        active,
        1,
        settings.progress_color.unwrap_or(theme.primary.normal),
    );
    let response = ui.interact(rail, file.id.with("upload-progress"), Sense::hover());
    response.widget_info(|| upload_progress_info(file, fraction, enabled));
}

/// Announce transfer progress alongside the filename. Example: log.zip, 50 percent.
fn upload_progress_info(file: &UploadFile, fraction: f32, enabled: bool) -> WidgetInfo {
    let mut info = WidgetInfo::labeled(Role::ProgressIndicator, enabled, &file.name);
    info.value = Some(f64::from(fraction) * 100.0);
    info
}

/// Outline a drop or browse target. Example: an 8-point corner rounds a picture card.
fn dashed_border(ui: &Ui, rect: Rect, radius: f32, color: Color32) {
    let mut outline = Vec::new();
    path::rounded_rectangle(&mut outline, RoundedRect::new(rect.shrink(0.5), radius));
    if let Some(first) = outline.first().copied() {
        outline.push(first);
        ui.painter().extend(Shape::dashed_line(
            &outline,
            Stroke::new(1.0, color),
            4.0,
            3.0,
        ));
    }
}

/// Apply Ant's neutral overlay for the current color mode. Example: a white Dragger resolves to #fafafa.
fn upload_tint(theme: Theme, light: f32, dark: f32) -> Color32 {
    if theme.is_dark() {
        Color32::WHITE.gamma_multiply(dark)
    } else {
        Color32::BLACK.gamma_multiply(light)
    }
}
