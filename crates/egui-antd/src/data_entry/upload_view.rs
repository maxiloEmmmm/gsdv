use std::sync::Arc;

use egui::{ColorImage, Id, Response, Ui};

use crate::OfficialIcon;

use super::{
    IncomingUpload, Upload, UploadAccept, UploadAction, UploadFile, UploadPicture,
    UploadPictureLayout, UploadPresentation,
};
use crate::UploadRejection;

/// Resolve inline metadata and action glyphs for a visible file.
pub(super) type FilePresentation<'a, 'b> =
    dyn FnMut(&UploadFile) -> UploadFilePresentation<'a> + 'b;

/// Per-file Upload list styling. An omitted icon uses the standard Ant Design glyph.
#[derive(Clone, Copy, Default)]
pub struct UploadFilePresentation<'a> {
    /// Optional text after the filename, such as ` (1.2 MB)`.
    pub extra: Option<&'a str>,
    /// Glyph for removing the file.
    pub remove_icon: Option<OfficialIcon>,
    /// Glyph for downloading a completed file.
    pub download_icon: Option<OfficialIcon>,
    /// Visible label for downloading a completed file. A nonempty label replaces the glyph.
    pub download_text: Option<&'a str>,
    /// Glyph over a picture card or circle to open its preview.
    pub preview_icon: Option<OfficialIcon>,
    /// Glyph for retrying a failed transfer.
    pub retry_icon: Option<OfficialIcon>,
    /// Replace the file glyph. An available picture thumbnail takes precedence.
    pub file_icon: Option<OfficialIcon>,
    /// Wrap or replace the item. Call the supplied renderer once to keep the standard row.
    pub render_item: Option<&'a UploadItemRender<'a>>,
}

impl std::fmt::Debug for UploadFilePresentation<'_> {
    /// Describe each supplied decoration without inspecting the renderer closure.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("UploadFilePresentation")
            .field("extra", &self.extra)
            .field("remove_icon", &self.remove_icon)
            .field("download_icon", &self.download_icon)
            .field("download_text", &self.download_text)
            .field("preview_icon", &self.preview_icon)
            .field("retry_icon", &self.retry_icon)
            .field("file_icon", &self.file_icon)
            .field("custom_item", &self.render_item.is_some())
            .finish()
    }
}

/// Custom rendering around one upload item. Example: draw a caption, then call `draw_default(ui)`.
pub type UploadItemRender<'a> =
    dyn Fn(&mut Ui, &UploadFile, &mut dyn FnMut(&mut Ui), &mut UploadItemActions) + 'a;

/// Actions requested by custom item controls, subject to the upload's action settings.
#[derive(Default)]
pub struct UploadItemActions {
    /// Click response for previewing the item's image.
    pub preview: Option<Response>,
    /// Remove this file from the queue.
    pub remove: bool,
    /// Download this completed file.
    pub download: bool,
    /// Retry this failed file.
    pub retry: bool,
}

/// Upload layout and the data it needs to render.
#[derive(Clone, Copy)]
pub enum UploadView<'a> {
    /// Native file drop area with the standard text list.
    Dragger,
    /// Browse button with the standard text list.
    Button {
        /// Visible and accessible trigger text.
        label: &'a str,
    },
    /// Browse control with a list of native image textures.
    Pictures {
        /// Visible and accessible trigger text.
        label: &'a str,
        /// Thumbnail arrangement.
        layout: UploadPictureLayout,
        /// Resolve native image data from a file ID.
        image: &'a dyn Fn(Id) -> Option<UploadPicture>,
    },
}

/// Options shared by all upload views.
#[derive(Clone, Copy, Default)]
pub struct UploadViewOptions {
    /// Visual and clipboard settings.
    pub presentation: UploadPresentation,
    /// Allow reordering the files by dragging.
    pub sortable: bool,
    /// Show download actions for eligible files.
    pub downloadable: bool,
}

/// Interactions emitted while drawing an upload view.
#[derive(Default)]
pub struct UploadViewOutput {
    /// Browse, native file drop, or remove request.
    pub action: Option<UploadAction>,
    /// File whose download action was clicked.
    pub download: Option<Id>,
    /// Failed file selected for another transfer attempt.
    pub retry: Option<Id>,
    /// Source file and destination file ID for a reorder.
    pub reorder: Option<(Id, Id)>,
    /// Native clipboard image accepted by the focused upload.
    pub pasted_image: Option<Arc<ColorImage>>,
    /// Whether the accepted clipboard image replaces the existing queue entry.
    pub paste_replaces_existing: bool,
    /// File type or count rejection for a clipboard image.
    pub paste_rejection: Option<UploadRejection>,
}

impl Upload<'_> {
    /// Draw one upload and collect its interactions. Example: a button can emit Browse or a file ID to download.
    pub fn show_view(
        &self,
        ui: &mut Ui,
        view: UploadView<'_>,
        options: UploadViewOptions,
    ) -> UploadViewOutput {
        self.show_view_with_accept(ui, view, options, self.default_accept())
    }

    /// Apply an intake policy to dropped files and clipboard images.
    pub fn show_view_with_accept(
        &self,
        ui: &mut Ui,
        view: UploadView<'_>,
        options: UploadViewOptions,
        accept: UploadAccept<'_>,
    ) -> UploadViewOutput {
        self.show_view_with_accept_and_file_presentation(ui, view, options, accept, |_| {
            UploadFilePresentation::default()
        })
    }

    /// Draw file metadata inline with each name. Example: return " (1.2 MB)" for a completed transfer.
    ///
    /// The extra text is included in the filename's accessible description.
    pub fn show_view_with_extra<'a>(
        &self,
        ui: &mut Ui,
        view: UploadView<'_>,
        options: UploadViewOptions,
        mut extra: impl FnMut(&UploadFile) -> Option<&'a str>,
    ) -> UploadViewOutput {
        self.show_view_with_file_presentation(ui, view, options, |file| UploadFilePresentation {
            extra: extra(file),
            ..Default::default()
        })
    }

    /// Pick metadata and icons by file. Example: use `star` as the remove icon for one file.
    pub fn show_view_with_file_presentation<'a>(
        &self,
        ui: &mut Ui,
        view: UploadView<'_>,
        options: UploadViewOptions,
        presentation: impl FnMut(&UploadFile) -> UploadFilePresentation<'a>,
    ) -> UploadViewOutput {
        self.show_view_with_accept_and_file_presentation(
            ui,
            view,
            options,
            self.default_accept(),
            presentation,
        )
    }

    /// Render individually styled files with a custom intake policy.
    pub fn show_view_with_accept_and_file_presentation<'a>(
        &self,
        ui: &mut Ui,
        view: UploadView<'_>,
        options: UploadViewOptions,
        accept: UploadAccept<'_>,
        mut presentation: impl FnMut(&UploadFile) -> UploadFilePresentation<'a>,
    ) -> UploadViewOutput {
        let mut output = UploadViewOutput::default();
        let retry_id = self.id.with("retry");
        ui.data_mut(|data| data.remove::<Id>(retry_id));
        output.action = self.presentation(ui, options.presentation, |upload, ui| {
            let mut draw = |upload: &Self, ui: &mut Ui| {
                let mut download = |id| output.download = Some(id);
                let handler = options
                    .downloadable
                    .then_some(&mut download as &mut dyn FnMut(Id));
                match view {
                    UploadView::Dragger => {
                        upload.show_dragger(ui, handler, &mut presentation, accept)
                    }
                    UploadView::Button { label } => {
                        upload.show_text_button(ui, label, handler, &mut presentation)
                    }
                    UploadView::Pictures {
                        label,
                        layout,
                        image,
                    } => upload.show_picture_list(
                        ui,
                        label,
                        layout,
                        image,
                        handler,
                        &mut presentation,
                    ),
                }
            };
            if options.sortable {
                upload.sortable(ui, draw, |source, destination| {
                    output.reorder = Some((source, destination));
                })
            } else {
                upload.clear_sort(ui);
                draw(upload, ui)
            }
        });
        if let Some(image) = self.take_pasted_image(ui) {
            // Clipboard pixels arrive without metadata. Give the host stable names for PNG encoding.
            let selection = self.options.select_with_accept(
                self.files.len(),
                [IncomingUpload {
                    name: "clipboard.png".into(),
                    mime_type: Some("image/png".into()),
                    value: image,
                }],
                accept,
            );
            output.pasted_image = selection.accepted.into_iter().next().map(|file| file.value);
            output.paste_replaces_existing = selection.replace_existing;
            output.paste_rejection = selection.rejected.into_iter().next();
        }
        output.retry = ui.data_mut(|data| {
            let retry = data.get_temp::<Id>(retry_id);
            data.remove::<Id>(retry_id);
            retry
        });
        output
    }
}
