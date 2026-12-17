//! The reply area of the desktop NMK view, under the workflow tree: the user's questions and
//! the document change feed (待确认), or per intent line the progress of each change (进度).
use super::{DesktopView, ReplyOpen, kind_word, left_elide, right_elide, text_width};
use egui::Ui;
use egui_antd as ant;
use gsdv_core::nmk_canvas::NmkCanvasAction;

/// Which tab of the reply area shows; per viewer, kept in egui's memory like a collapsed header.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ReplyView {
    /// The user's questions and the document change feed.
    #[default]
    Replies,
    /// One row per change, per intent line.
    Progress,
}

/// The reply area under the tree: tabs 「待确认 N」 and 「进度」; 待确认 lists the user's questions
/// (one row per N, its oldest question) and below them the document change feed, newest first,
/// unread rows strong; 进度 lists each intent line's changes. Nothing shows when there is
/// nothing in either tab. A question row selects its N and sets `open` to its questions; a
/// feed row sets `open` to its diff.
/// Example: one question and two feed rows -> 「待确认 1 · 进度」, one question row, 「文档变更 1」,
/// two feed rows.
pub(super) fn reply_area(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    open: &mut Option<ReplyOpen>,
) -> Option<NmkCanvasAction> {
    let state = view.state;
    let replies = gsdv_core::nmk_replies::pending_tabs(state, view.requirements);
    if replies.is_empty() && state.doc_changes.is_empty() && state.changes.is_empty() {
        return None;
    }
    let id = egui::Id::unique("nmk-reply-view");
    let mut current: ReplyView = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let questions: usize = replies.iter().map(|tab| tab.count).sum();
    let mut action = None;
    ui.horizontal(|ui| {
        let mut title = gsdv_core::i18n::text(view.language, "Awaiting reply").to_owned();
        if questions > 0 {
            title.push_str(&format!(" {questions}"));
        }
        for (text, tab) in [
            (title, ReplyView::Replies),
            (
                gsdv_core::i18n::text(view.language, "Progress").to_owned(),
                ReplyView::Progress,
            ),
        ] {
            if ui
                .selectable_label(current == tab, egui::RichText::new(text).strong())
                .clicked()
            {
                current = tab;
            }
        }
    });
    ui.data_mut(|data| data.insert_temp(id, current));
    let most = (ui.available_height() * 0.5).floor();
    let now = gsdv_core::file_sink::now_ms();
    ant::AntScrollArea::vertical()
        .id_salt("nmk-replies")
        .max_height(most)
        .auto_shrink([false, true])
        .show(ui, |ui| match current {
            ReplyView::Replies => {
                let shorts = gsdv_core::nmk_replies::short_titles(&replies, view.language);
                for (reply, short) in replies.iter().zip(shorts) {
                    // What waits on its questions, one short segment; the hover has all.
                    let blocks = reply
                        .blocks(view.language, 2)
                        .map(|blocks| format!("  {blocks}"))
                        .unwrap_or_default();
                    // The oldest question's age, then the count, after the title.
                    let count = match reply.waited(view.language, now) {
                        Some(waited) => format!("  · {waited}  ({})", reply.count),
                        None => format!("  ({})", reply.count),
                    };
                    let font = egui::TextStyle::Button.resolve(ui.style());
                    let room = ui.available_width()
                        - 2.0 * ui.spacing().button_padding.x
                        - text_width(ui, &count, &font);
                    let (title, cut) = left_elide(ui, &short.text, &font, room);
                    // The question line stays one row: what does not fit after the word and
                    // before the blocks segment is cut (the hover has it all).
                    let mut line = reply.line(view.language);
                    let room = ui.available_width()
                        - 2.0 * ui.spacing().button_padding.x
                        - text_width(ui, &line.word, &font)
                        - text_width(ui, &blocks, &font);
                    line.after = right_elide(ui, &line.after, &font, room);
                    // The question word leads the second line in its color.
                    let text = kind_word::job(
                        ui,
                        egui::TextStyle::Button,
                        &format!("{title}{count}\n"),
                        &line,
                        &blocks,
                    );
                    let row =
                        ui.selectable_label(view.selected == Some(&reply.requirement.id), text);
                    // The hover lists every question with its ID, choices, age and what waits
                    // on it, under the full path when the title is abbreviated or cut.
                    let mut tip = reply.tip(view.language, now).join("\n");
                    if short.abbreviated || cut {
                        tip = format!("{}\n{tip}", short.full);
                    }
                    if row.on_hover_text(tip).clicked() {
                        action = Some(NmkCanvasAction::Select(reply.requirement.id.clone()));
                        *open = Some(ReplyOpen::Questions(reply.requirement.id.clone()));
                    }
                }
                if replies.is_empty() {
                    ant::typography(
                        ui,
                        ant::TextKind::Secondary,
                        gsdv_core::i18n::text(view.language, "No questions for you"),
                    );
                }
                if !state.doc_changes.is_empty() {
                    ui.add_space(4.0);
                    let mut heading =
                        gsdv_core::i18n::text(view.language, "Document changes").to_owned();
                    let unread = state.unread_doc_changes();
                    if unread > 0 {
                        heading.push_str(&format!(" {unread}"));
                    }
                    ui.strong(heading);
                }
                for change in state.doc_changes_newest().take(30) {
                    let age = gsdv_core::nmk_replies::ago_text(view.language, change.at, now);
                    let line = format!("{} · {age}", change.line());
                    let text = if change.read {
                        egui::RichText::new(line).weak()
                    } else {
                        egui::RichText::new(line).strong()
                    };
                    let tip = format!(
                        "{} · {}",
                        change.n,
                        &change.commit[..change.commit.len().min(8)]
                    );
                    if ui
                        .selectable_label(false, text)
                        .on_hover_text(tip)
                        .clicked()
                    {
                        *open = Some(ReplyOpen::Doc(change.id));
                    }
                }
            }
            ReplyView::Progress => {
                let groups = gsdv_core::nmk_progress::lines(state, view.requirements);
                if groups.is_empty() {
                    ant::typography(
                        ui,
                        ant::TextKind::Secondary,
                        gsdv_core::i18n::text(view.language, "Nothing in progress"),
                    );
                }
                for group in groups {
                    ui.strong(group.title(view.language));
                    for line in &group.changes {
                        use gsdv_core::nmk_progress::ChangeState;
                        let text = egui::RichText::new(format!("  {}", line.text(view.language)));
                        let text = if line.state.alarming() {
                            text.color(ui.visuals().error_fg_color)
                        } else if matches!(line.state, ChangeState::Landed | ChangeState::Cancelled)
                        {
                            text.weak()
                        } else {
                            text
                        };
                        ui.label(text).on_hover_text(line.change.as_str());
                    }
                }
            }
        });
    ui.separator();
    action
}
