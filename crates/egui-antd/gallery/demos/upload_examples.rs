use egui::{Color32, Id, Ui};
use egui_antd::{
    Button, Feedback, IncomingUpload, ProgressStop, Status, Upload, UploadAction, UploadFile,
    UploadOptions, UploadPictureLayout, UploadPresentation, UploadStatus, UploadView,
    UploadViewOptions, segmented,
};

#[path = "upload_avatar.rs"]
mod upload_avatar;
#[path = "upload_styles.rs"]
mod upload_styles;
#[path = "upload_workflows.rs"]
mod upload_workflows;

/// Official upload example colors from the start and end of the completion gradient.
const PROGRESS_COLORS: [ProgressStop; 2] = [
    ProgressStop {
        offset: 0.0,
        color: Color32::from_rgb(16, 142, 233),
    },
    ProgressStop {
        offset: 1.0,
        color: Color32::from_rgb(135, 208, 104),
    },
];

/// The queue for a single example.
#[derive(Clone, Default)]
struct Queue {
    /// The current files in insertion order.
    files: Vec<UploadFile>,
    /// Whether the host's example picker is open.
    choosing: bool,
    /// A unique serial for each accepted file.
    next_id: usize,
    /// Whether the manual request is awaiting a completion result.
    complete_at: Option<f64>,
    /// Ant's transient completion message.
    feedback: Feedback,
}

/// Show the standard Upload gallery or one of its official scenarios.
/// Example: selecting Limit files opens the single- and multi-file queues.
pub(super) fn show(ui: &mut Ui, id: Id) -> bool {
    let mut example = ui
        .data(|data| data.get_temp::<usize>(id))
        .unwrap_or_default();
    let groups: &[&[&str]] = &[
        &[
            "Gallery",
            "Limit files",
            "Manual upload",
            "Directory",
            "Custom progress",
            "Avatar",
            "Styles",
        ],
        &["Transform file", "Crop image", "OSS upload"],
    ];
    let mut offset = 0;
    for choices in groups {
        let mut selected = example
            .checked_sub(offset)
            .filter(|index| *index < choices.len())
            .unwrap_or(usize::MAX);
        if ui
            .push_id(offset, |ui| segmented(ui, choices, &mut selected))
            .inner
            .changed()
        {
            example = offset + selected;
        }
        offset += choices.len();
    }
    ui.data_mut(|data| data.insert_temp(id, example));
    match example {
        1 => {
            max_count(ui, id.with("one"), 1);
            ui.add_space(16.0);
            max_count(ui, id.with("three"), 3);
        }
        2 => manual_upload(ui, id.with("manual")),
        3 => directory_upload(ui, id.with("directory")),
        4 => custom_progress(ui, id.with("progress")),
        5 => upload_avatar::show(ui, id.with("avatar")),
        6 => upload_styles::show(ui, id.with("styles")),
        7 => upload_workflows::transform(ui, id.with("transform")),
        8 => upload_workflows::crop(ui, id.with("crop")),
        9 => upload_workflows::oss(ui, id.with("oss")),
        _ => return false,
    }
    true
}

/// Run one file count scenario. Example: a subsequent single selection replaces the queued item.
fn max_count(ui: &mut Ui, id: Id, maximum: usize) {
    let label = format!("Upload (Max: {maximum})");
    let mut state = ui
        .data(|data| data.get_temp::<Queue>(id))
        .unwrap_or_default();
    let options = UploadOptions {
        max_count: Some(maximum),
        multiple: maximum > 1,
        ..Default::default()
    };
    let upload = Upload {
        id,
        files: &state.files,
        enabled: true,
        options,
    };
    let action = upload
        .show_with(
            ui,
            UploadView::Pictures {
                label: &label,
                layout: UploadPictureLayout::Picture,
                image: &|_| None,
            },
            UploadViewOptions::default(),
        )
        .action;
    state.apply(action);
    if state.choosing {
        ui.horizontal(|ui| {
            for (label, files) in [
                ("Select first file", &["first.txt"][..]),
                ("Select second file", &["second.txt"][..]),
                (
                    "Select four files",
                    &["first.txt", "second.txt", "third.txt", "fourth.txt"][..],
                ),
            ] {
                if (maximum > 1 || files.len() == 1) && ui.add(Button::new(label)).clicked() {
                    state.receive(id, options, files, UploadStatus::Done);
                }
            }
        });
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Hold selected files until the caller starts a transfer.
/// Example: a successful host result clears the manual queue and disables Start Upload.
fn manual_upload(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<Queue>(id))
        .unwrap_or_default();
    let now = ui.input(|input| input.time);
    if state.complete_at.is_some_and(|end| now >= end) {
        state.files.clear();
        state.complete_at = None;
        state
            .feedback
            .message(ui.ctx(), Status::Success, "upload successfully.");
    }
    let options = UploadOptions::default();
    let upload = Upload {
        id,
        files: &state.files,
        enabled: true,
        options,
    };
    state.apply(
        upload
            .show_with(
                ui,
                UploadView::Button {
                    label: "Select File",
                },
                UploadViewOptions::default(),
            )
            .action,
    );
    if state.choosing && ui.add(Button::new("Select notes.txt")).clicked() {
        state.receive(id, options, &["notes.txt"], UploadStatus::Waiting);
    }
    ui.add_space(16.0);
    let uploading = state.complete_at.is_some();
    let label = if uploading {
        "Uploading"
    } else {
        "Start Upload"
    };
    if ui
        .add(
            Button::primary(label)
                .loading(uploading)
                .enabled(!state.files.is_empty()),
        )
        .clicked()
    {
        state.complete_at = Some(now + 0.8);
    }
    if let Some(end) = state.complete_at {
        ui.ctx()
            .request_repaint_after_secs((end - now).max(0.0) as f32);
    }
    state.feedback.show(ui.ctx(), id.with("feedback"));
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Queue all files returned by the host's directory chooser.
/// Example: choosing reports includes its summary and a file from its nested directory.
fn directory_upload(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<Queue>(id))
        .unwrap_or_default();
    let options = UploadOptions {
        multiple: true,
        ..Default::default()
    };
    let upload = Upload {
        id,
        files: &state.files,
        enabled: true,
        options,
    };
    state.apply(
        upload
            .show_with(
                ui,
                UploadView::Button {
                    label: "Upload Directory",
                },
                UploadViewOptions::default(),
            )
            .action,
    );
    if state.choosing && ui.add(Button::new("Select reports folder")).clicked() {
        state.receive(
            id,
            options,
            &["summary.txt", "notes.txt"],
            UploadStatus::Done,
        );
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Configure the Upload progress line. Example: a progress event of 0.42125 displays 42.13%.
fn custom_progress(ui: &mut Ui, id: Id) {
    let mut state = ui
        .data(|data| data.get_temp::<Queue>(id))
        .unwrap_or_default();
    let options = UploadOptions::default();
    let upload = Upload {
        id,
        files: &state.files,
        enabled: true,
        options,
    };
    let output = upload.show_with(
        ui,
        UploadView::Button {
            label: "Click to Upload",
        },
        UploadViewOptions {
            presentation: UploadPresentation {
                progress_width: 3.0,
                progress_gradient: &PROGRESS_COLORS,
                progress_format: Some(progress_percent),
                ..Default::default()
            },
            ..Default::default()
        },
    );
    state.apply(output.action);
    if state.choosing && ui.add(Button::new("Select transfer.txt")).clicked() {
        state.receive(
            id,
            options,
            &["transfer.txt"],
            UploadStatus::Uploading(0.42125),
        );
    }
    ui.data_mut(|data| data.insert_temp(id, state));
}

/// Display up to two decimal places. Example: 0.5 becomes `50%`.
fn progress_percent(value: f32, _: f32) -> String {
    let rounded = (f64::from(value) * 10_000.0).round() / 100.0;
    format!("{rounded}%")
}

impl Queue {
    /// Handle browse or remove. Example: a remove request deletes only the matching ID.
    fn apply(&mut self, action: Option<UploadAction>) {
        match action {
            Some(UploadAction::Browse) => self.choosing = true,
            Some(UploadAction::Remove(id)) => self.files.retain(|file| file.id != id),
            _ => {}
        }
    }

    /// Feed the host's selection into Upload. Example: maxCount=1 replaces first.txt with second.txt.
    fn receive(
        &mut self,
        id: Id,
        options: UploadOptions<'_>,
        names: &[&str],
        status: UploadStatus,
    ) {
        let selection = options.select(
            self.files.len(),
            names.iter().map(|name| IncomingUpload {
                name: (*name).to_owned(),
                mime_type: Some("text/plain".to_owned()),
                value: (),
            }),
        );
        if selection.replace_existing {
            self.files.clear();
        }
        for file in selection.accepted {
            self.next_id += 1;
            self.files.push(UploadFile {
                id: id.with(self.next_id),
                name: file.name,
                status,
            });
        }
        self.choosing = false;
    }
}
