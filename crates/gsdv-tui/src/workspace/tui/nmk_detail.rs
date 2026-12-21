//! The detail panel of a clicked 待确认 item (docs/nmk-v2.md §6): its question, options,
//! recommendation, the asker's detail, who asked, and the related change and document. It
//! stays open after the item is answered and then shows the answer.
use super::nmk_side::{BG, DIM, FG, HEAD, Hit, SELECTED, put};
use super::*;
use gsdv_core::nmk_ledger::QState;
use gsdv_core::nmk_view::QuestionView;

/// Paint the panel of `question` into `rect` and return its close button. Example: d1 of
/// m1:k13 -> "待确认 d1 [Close]", "Asked by: m1:k13", "Change: c3", …, the question wrapped.
pub(super) fn draw(
    frame: &mut [RenderLine],
    rect: TuiRect,
    question: &QuestionView,
    language: AppLanguage,
) -> Vec<(TuiRect, Hit)> {
    if rect.is_empty() {
        return Vec::new();
    }
    let width = rect.width.saturating_sub(2);
    let close = format!("[{}]", i18n::text(language, "Close"));
    let close_width = termframe::text::display_width(&close) as u16;
    let mut lines: Vec<(String, (u8, u8, u8), bool)> = Vec::new();
    let mut field = |label: &'static str, value: &str| {
        let text = format!("{}: {value}", i18n::text(language, label));
        for line in termframe::text::wrap_display_text(&text, width) {
            lines.push((line, DIM, false));
        }
    };
    field("Asked by", &question.asker);
    if let Some(change) = &question.change {
        field("Change", change);
    }
    if let Some(node) = question.node_path.as_ref().or(question.node.as_ref()) {
        field("Document", node);
    }
    if question.focus {
        lines.push((
            i18n::text(language, "Clicked last: its main dialogue answers it").to_owned(),
            HEAD,
            false,
        ));
    }
    lines.push((String::new(), FG, false));
    for paragraph in question.text.lines() {
        for line in termframe::text::wrap_display_text(paragraph, width) {
            lines.push((line, FG, true));
        }
    }
    let mut section = |label: &'static str, body: &str| {
        lines.push((String::new(), FG, false));
        lines.push((i18n::text(language, label).to_owned(), HEAD, true));
        for paragraph in body.lines() {
            for line in termframe::text::wrap_display_text(paragraph, width) {
                lines.push((line, FG, false));
            }
        }
    };
    if !question.options.is_empty() {
        let options: Vec<String> = question
            .options
            .iter()
            .enumerate()
            .map(|(at, option)| format!("{}. {option}", at + 1))
            .collect();
        section("Options", &options.join("\n"));
    }
    if let Some(recommend) = &question.recommend {
        section("Recommended", recommend);
    }
    if let Some(detail) = &question.detail {
        section("Details", detail);
    }
    match &question.state {
        QState::Pending => {}
        QState::Answered { answer, .. } => section(
            "Closed",
            &i18n::text_with_arg(language, "Answered: {detail}", "{detail}", answer),
        ),
        QState::Confirmed { .. } | QState::Rejected { .. } | QState::Withdrawn { .. } => {
            section("Closed", "")
        }
    }
    // A left rule separates the panel from the center.
    for y in rect.y..rect.bottom() {
        put(frame, TuiRect::new(rect.x, y, 1, 1), "│", DIM, BG, false);
    }
    let x = rect.x + 2;
    let title = format!("{} {}", i18n::text(language, "Awaiting reply"), question.id);
    put(
        frame,
        TuiRect::new(x, rect.y, width, 1),
        &title,
        HEAD,
        BG,
        true,
    );
    let close_x = rect.right().saturating_sub(close_width);
    put(
        frame,
        TuiRect::new(close_x, rect.y, close_width, 1),
        &close,
        FG,
        SELECTED,
        true,
    );
    for row in 1..rect.height {
        let y = rect.y + row;
        match lines.get(usize::from(row) - 1) {
            Some((text, fg, bold)) => {
                put(frame, TuiRect::new(x, y, width, 1), text, *fg, BG, *bold)
            }
            None => put(frame, TuiRect::new(x, y, width, 1), "", FG, BG, false),
        }
    }
    vec![(
        TuiRect::new(close_x, rect.y, close_width, 1),
        Hit::CloseDetail,
    )]
}
