use egui::{Color32, FontId, Frame, Stroke, Ui};
use egui_antd::{
    Button, IconColors, IconStyle, OfficialIcon, ResultAppearance, ResultOptions, ResultStatus,
    Status, TextKind, Theme, paint_text, result_with, typography, typography_link,
};

/// Present the documented results and report which action was pressed.
pub fn show(ui: &mut Ui, name: &str) -> Option<usize> {
    let theme = Theme::current(ui);
    let mut options = ResultOptions::default();
    let (status, title, subtitle, actions) = match name {
        "warning" => (
            Status::Warning,
            "There are some problems with your operation.",
            None,
            &["Go Console"][..],
        ),
        "error" => (
            Status::Error,
            "Submission Failed",
            Some("Please check and modify the following information before resubmitting."),
            &["Go Console", "Buy Again"][..],
        ),
        "success" => (
            Status::Success,
            "Successfully Purchased Cloud Server ECS!",
            Some(
                "Order number: 2017182818828182881 Cloud server configuration takes 1-5 minutes, please wait.",
            ),
            &["Go Console", "Buy Again"][..],
        ),
        "customIcon" => {
            options.icon = OfficialIcon::find("smile", IconStyle::Outlined);
            (
                Status::Info,
                "Great, we have done all the operations!",
                None,
                &["Next"][..],
            )
        }
        "style-class" => return styles(ui),
        _ => (
            Status::Info,
            "Your operation has been executed",
            None,
            &["Go Console"][..],
        ),
    };
    options.status = ResultStatus::Feedback(status);
    let details = (name == "error").then(|| {
        |ui: &mut Ui| {
            typography(
                ui,
                TextKind::Strong,
                "The content you submitted has the following error:",
            );
            ui.add_space(8.0);
            for (line, action) in [
                ("Your account has been frozen.", "Thaw immediately >"),
                (
                    "Your account is not yet eligible to apply.",
                    "Apply Unlock >",
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    if let Some(icon) = OfficialIcon::find("close-circle", IconStyle::Outlined) {
                        icon.show_colored(
                            ui,
                            14.0,
                            IconColors {
                                primary: theme.error.normal,
                                secondary: theme.surface,
                            },
                        );
                    }
                    paint_text(ui, line, FontId::proportional(14.0), theme.text);
                    typography_link(ui, action, "https://ant.design", true);
                });
            }
        }
    });
    result_with(
        ui,
        title,
        subtitle,
        options,
        Some(|ui: &mut Ui| action_row(ui, actions, name != "style-class")),
        details,
    )
    .flatten()
}

/// Draw a centered row of independent actions. Example: pressing the second action returns one.
fn action_row(ui: &mut Ui, actions: &[&str], primary: bool) -> Option<usize> {
    ui.horizontal(|ui| {
        let mut selected = None;
        for (index, action) in actions.iter().enumerate() {
            let button = if index == 0 && primary {
                Button::primary(*action)
            } else {
                Button::new(*action)
            };
            if ui.add(button).clicked() {
                selected = Some(index);
            }
        }
        selected
    })
    .inner
}

/// Render the object and status-based semantic styles with independent actions.
fn styles(ui: &mut Ui) -> Option<usize> {
    let theme = Theme::current(ui);
    let info = result_with(
        ui,
        "classNames Object",
        Some("This is a subtitle"),
        ResultOptions {
            style: ResultAppearance {
                root: Some(
                    Frame::new()
                        .inner_margin(16)
                        .stroke(Stroke::new(2.0, theme.border)),
                ),
                dashed: true,
                title_color: Some(Color32::from_rgb(24, 144, 255)),
                title_italic: true,
                icon_color: Some(theme.info.normal.gamma_multiply(0.8)),
                extra: Frame::new().fill(Color32::from_gray(240)).inner_margin(8),
                body: Some(Frame::new().fill(Color32::from_gray(250)).inner_margin(12)),
                ..Default::default()
            },
            ..Default::default()
        },
        Some(|ui: &mut Ui| action_row(ui, &["Action"], true)),
        Some(|ui: &mut Ui| {
            ui.set_min_width(ui.available_width());
            typography(ui, TextKind::Body, "Content area");
        }),
    )
    .flatten();
    let success = result_with(
        ui,
        "classNames Function",
        Some("Dynamic class names"),
        ResultOptions {
            status: ResultStatus::Feedback(Status::Success),
            style: ResultAppearance {
                root: Some(
                    Frame::new()
                        .inner_margin(egui::Margin::symmetric(32, 48))
                        .fill(theme.success.background),
                ),
                title_color: Some(theme.success.normal),
                ..Default::default()
            },
            ..Default::default()
        },
        Some(|ui: &mut Ui| action_row(ui, &["Action"], false)),
        None::<fn(&mut Ui)>,
    )
    .flatten();
    info.or(success)
}
