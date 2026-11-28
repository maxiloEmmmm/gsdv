use egui::{Color32, Frame, Id, Stroke, Ui};
use egui_antd::{
    Upload, UploadAction, UploadFile, UploadOptions, UploadPresentation, UploadStatus, UploadView,
    UploadViewOptions,
};

/// Display the base style and conditionally resolved multiple-file style.
/// Example: the second upload has a purple frame and darker trigger background.
pub(super) fn show(ui: &mut Ui, id: Id) {
    for multiple in [false, true] {
        example(ui, id.with(multiple), multiple);
        if !multiple {
            ui.add_space(16.0);
        }
    }
}

/// Apply semantic text-row and trigger styles to an independently controlled list.
/// Example: removing yyy.png from the second list leaves the first list intact.
fn example(ui: &mut Ui, id: Id, multiple: bool) {
    let mut files = ui
        .data(|data| data.get_temp::<Vec<UploadFile>>(id))
        .unwrap_or_else(|| {
            [
                ("xxx.png", UploadStatus::Uploading(0.33)),
                ("yyy.png", UploadStatus::Done),
                ("zzz.png", UploadStatus::Error),
            ]
            .into_iter()
            .map(|(name, status)| UploadFile {
                id: id.with(name),
                name: name.into(),
                status,
            })
            .collect()
        });
    let purple = Color32::from_rgb(84, 89, 172);
    let frame = Frame::new()
        .inner_margin(16)
        .corner_radius(6)
        .stroke(if multiple {
            Stroke::new(1.0, purple)
        } else {
            Stroke::NONE
        });
    let output = frame
        .show(ui, |ui| {
            let upload = Upload {
                id,
                files: &files,
                enabled: true,
                options: UploadOptions {
                    multiple,
                    ..Default::default()
                },
            };
            upload.show_view(
                ui,
                UploadView::Button { label: "Upload" },
                UploadViewOptions {
                    presentation: UploadPresentation {
                        trigger_background: Some(Color32::from_rgba_unmultiplied(
                            84,
                            89,
                            172,
                            if multiple { 51 } else { 26 },
                        )),
                        trigger_padding: 8,
                        trigger_radius: 4,
                        item_background: Some(Color32::from_rgba_unmultiplied(5, 5, 5, 15)),
                        item_height: Some(30.0),
                        item_radius: 2,
                        ..Default::default()
                    },
                    ..Default::default()
                },
            )
        })
        .inner;
    if let Some(UploadAction::Remove(id)) = output.action {
        files.retain(|file| file.id != id);
        ui.ctx().request_repaint();
    }
    ui.data_mut(|data| data.insert_temp(id, files));
}
