//! The detail panel of a clicked 待确认 item (docs/nmk-v2.md §6): its question, options,
//! recommendation, the asker's detail, who asked, and the related change and document. It
//! stays open after the item is answered and then shows the answer.
use super::app_nmk_side::Hit;
use super::*;
use gsdv_core::nmk_ledger::QState;
use gsdv_core::nmk_view::QuestionView;

/// Paint the panel of `question` and report its 「Close」 into `hit`. Example: d1 of m1:k13 ->
/// "Awaiting reply d1 [Close]", "Asked by: m1:k13", "Change: c3", the question, "Options",
/// "1. 只要 CSV", ….
pub(super) fn detail(
    ui: &mut Ui,
    question: &QuestionView,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    Frame::new()
        .fill(theme::surface())
        .inner_margin(Margin::same(8))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            ui.horizontal(|ui| {
                egui_antd::typography(
                    ui,
                    egui_antd::TextKind::Strong,
                    format!("{} {}", i18n::text(language, "Awaiting reply"), question.id),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let close = egui_antd::Button::new(i18n::text(language, "Close"))
                        .size(egui_antd::Size::Small);
                    if ui.add(close).clicked() {
                        *hit = Some(Hit::CloseDetail);
                    }
                });
            });
            egui_antd::AntScrollArea::vertical()
                .id_salt("nmk-detail")
                .auto_shrink([false, false])
                .show(ui, |ui| body(ui, question, language));
        });
}

/// The panel's fields and sections. Example: d1 answered -> …, "Closed", "Answered: 只要 CSV".
fn body(ui: &mut Ui, question: &QuestionView, language: AppLanguage) {
    let field = |ui: &mut Ui, label: &'static str, value: &str| {
        egui_antd::typography(
            ui,
            egui_antd::TextKind::Secondary,
            format!("{}: {value}", i18n::text(language, label)),
        );
    };
    field(ui, "Asked by", &question.asker);
    if let Some(change) = &question.change {
        field(ui, "Change", change);
    }
    if let Some(node) = question.node_path.as_ref().or(question.node.as_ref()) {
        field(ui, "Document", node);
    }
    if question.focus {
        egui_antd::typography(
            ui,
            egui_antd::TextKind::Body,
            i18n::text(language, "Clicked last: its main dialogue answers it"),
        );
    }
    ui.add_space(8.0);
    egui_antd::typography(ui, egui_antd::TextKind::Strong, &question.text);
    let section = |ui: &mut Ui, label: &'static str, body: &str| {
        ui.add_space(8.0);
        egui_antd::typography(ui, egui_antd::TextKind::Strong, i18n::text(language, label));
        if !body.is_empty() {
            egui_antd::typography(ui, egui_antd::TextKind::Body, body);
        }
    };
    if !question.options.is_empty() {
        let options: Vec<String> = question
            .options
            .iter()
            .enumerate()
            .map(|(at, option)| format!("{}. {option}", at + 1))
            .collect();
        section(ui, "Options", &options.join("\n"));
    }
    if let Some(recommend) = &question.recommend {
        section(ui, "Recommended", recommend);
    }
    if let Some(detail) = &question.detail {
        section(ui, "Details", detail);
    }
    match &question.state {
        QState::Pending => {}
        QState::Answered { answer, .. } => section(
            ui,
            "Closed",
            &i18n::text_with_arg(language, "Answered: {detail}", "{detail}", answer),
        ),
        QState::Confirmed { .. } | QState::Rejected { .. } | QState::Withdrawn { .. } => {
            section(ui, "Closed", "")
        }
    }
}
