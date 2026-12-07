use egui::{ColorImage, Id, TextureHandle, TextureOptions, Ui};
use egui_antd::{
    Button, Feedback, IncomingUpload, Status, Upload, UploadAction, UploadOptions, UploadPicture,
    UploadPictureLayout, UploadPresentation, UploadView, UploadViewOptions,
};

/// State shared by the rectangular and circular avatar triggers.
#[derive(Clone, Default)]
struct Avatar {
    /// A trigger asked the host to open the picker.
    choosing: bool,
    /// Deadline of the demonstration upload.
    complete_at: Option<f64>,
    /// Last image successfully uploaded.
    picture: Option<TextureHandle>,
    /// Validation messages displayed by the host.
    feedback: Feedback,
}

/// Pick a file through one trigger and update both avatars when its upload completes.
/// Example: a valid PNG replaces the caption with the same image on both tiles.
pub(super) fn show(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<Avatar>(id))
        .unwrap_or_default();
    let now = ui.input(|input| input.time);
    if state.complete_at.is_some_and(|end| now >= end) {
        state.picture = Some(ui.ctx().load_texture(
            "upload-avatar",
            profile_image(),
            TextureOptions::LINEAR,
        ));
        state.complete_at = None;
    }
    let picture = state.picture.as_ref().map(|texture| UploadPicture {
        thumbnail: texture.id(),
        size: texture.resolution_vec2(),
        preview: None,
    });
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        for (layout, name) in [
            (UploadPictureLayout::PictureCard, "card"),
            (UploadPictureLayout::PictureCircle, "circle"),
        ] {
            let upload = Upload {
                id: id.with(name),
                files: &[],
                enabled: true,
                options: UploadOptions::default(),
            };
            let response = upload.show_view(
                ui,
                UploadView::Pictures {
                    label: "Upload",
                    layout,
                    image: &|_| None,
                },
                UploadViewOptions {
                    presentation: UploadPresentation {
                        show_list: false,
                        trigger_picture: picture,
                        trigger_loading: state.complete_at.is_some(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            );
            state.choosing |= matches!(response.action, Some(UploadAction::Browse));
        }
    });
    if state.choosing {
        ui.horizontal(|ui| {
            for (name, mime, size) in [
                ("avatar.png", "image/png", 1_024),
                ("notes.txt", "text/plain", 1_024),
                ("large.jpg", "image/jpeg", 2_097_152),
            ] {
                if ui.add(Button::new(format!("Select {name}"))).clicked() {
                    state.choosing = false;
                    match validation(name, mime, size) {
                        Some(error) => state.feedback.message(ui.ctx(), Status::Error, error),
                        None => state.complete_at = Some(now + 0.8),
                    }
                }
            }
        });
    }
    if let Some(end) = state.complete_at {
        ui.ctx()
            .request_repaint_after_secs((end - now).max(0.0) as f32);
    }
    state.feedback.show(ui.ctx(), id.with("feedback"));
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Apply the examples's accepted media types and strict size requirement.
/// Example: a JPEG of exactly 2 MiB is rejected.
fn validation(name: &str, mime: &str, size: usize) -> Option<&'static str> {
    let options = UploadOptions {
        accept: "image/jpeg,image/png",
        ..Default::default()
    };
    let selection = options.select(
        0,
        [IncomingUpload {
            name: name.to_owned(),
            mime_type: Some(mime.to_owned()),
            value: (),
        }],
    );
    if selection.accepted.is_empty() {
        Some("You can only upload JPG/PNG file!")
    } else if size >= 2 * 1024 * 1024 {
        Some("Image must smaller than 2MB!")
    } else {
        None
    }
}

/// Draw a deterministic sample avatar. Example: the head is centered above the shoulders.
fn profile_image() -> ColorImage {
    ColorImage::from_rgb(
        [100, 100],
        &(0_i32..100)
            .flat_map(|y| {
                (0_i32..100).flat_map(move |x| {
                    if (x - 50).pow(2) + (y - 34).pow(2) < 15_i32.pow(2)
                        || y > 51 && (x - 50).pow(2) + (y - 88).pow(2) < 34_i32.pow(2)
                    {
                        [74, 117, 184]
                    } else {
                        [219, 232, 255]
                    }
                })
            })
            .collect::<Vec<_>>(),
    )
}
