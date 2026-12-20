//! The reply area of the desktop NMK view, under the workflow tree: the user's questions
//! (待确认), the progress board (进度: 在动, the 卡住 forest, 没人管, 等你), or the document change feed
//! (文档变更).
use super::{DesktopView, kind_word, left_elide, right_elide, text_width};
use egui::Ui;
use egui_antd as ant;
use gsdv_core::nmk_canvas::NmkCanvasAction;
use gsdv_core::workspace::controller::ReplyItem;

/// Which tab of the reply area shows; per viewer, kept in egui's memory like a collapsed header.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum ReplyView {
    /// The user's questions.
    #[default]
    Replies,
    /// The progress board: 在动, the 卡住 forest, 没人管, then 等你.
    Progress,
    /// The document change feed.
    Docs,
}

/// The reply area under the tree: tabs 「待确认 N」, 「进度」 and 「文档变更 M」; 待确认 lists the
/// user's questions (one row per N, its oldest question) and then any stall line, 进度 the stall
/// lines, then the board (在动, the 卡住 forest, 没人管) and the questions as 等你, 文档变更 the
/// feed, newest first, unread rows strong (M unread). Nothing shows when every tab is empty. A question or feed row sets `open` to its
/// item: the caller brings its N to the center and shows the item in the right panel. A stall
/// line's [重启] returns the restart of its agent.
/// Example: one question and two feed rows, one unread -> 「待确认 1 · 进度 · 文档变更 1」;
/// clicking [重启] on 「M1 已被熔断停止 …」 -> Some(Restart("m1")).
pub(super) fn reply_area(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    open: &mut Option<ReplyItem>,
) -> Option<NmkCanvasAction> {
    let state = view.state;
    let replies = gsdv_core::nmk_replies::pending_tabs(state, view.requirements);
    let gate = state.lease_gate;
    if replies.is_empty()
        && state.doc_changes.is_empty()
        && state.changes.is_empty()
        && state.stalls.is_empty()
        && !gate.asks()
    {
        return None;
    }
    let mut restart = None;
    let id = egui::Id::unique("nmk-reply-view");
    let mut current: ReplyView = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    let questions: usize =
        replies.iter().map(|tab| tab.count).sum::<usize>() + usize::from(gate.asks());
    ui.horizontal(|ui| {
        // A narrow column keeps all three tabs whole inside it: the feed takes its short name,
        // then every tab its compact one.
        let font = egui::TextStyle::Button.resolve(ui.style());
        let pad = 2.0 * ui.spacing().button_padding.x;
        let gap = ui.spacing().item_spacing.x;
        let room = ui.available_width();
        // Each tab is its text plus padding; item spacing parts neighbours.
        let (_, labels) = gsdv_core::nmk_replies::header_tabs(
            view.language,
            questions,
            state.unread_doc_changes(),
            |_, labels| {
                let gaps = gap * (labels.len() - 1) as f32;
                labels
                    .iter()
                    .map(|text| text_width(ui, text, &font) + pad)
                    .sum::<f32>()
                    + gaps
                    <= room
            },
        );
        let tabs = [ReplyView::Replies, ReplyView::Progress, ReplyView::Docs];
        for (text, tab) in labels.into_iter().zip(tabs) {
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
                // gsdv's own question comes first: M waits for it.
                if let Some(action) = lease_question(ui, view) {
                    restart = Some(action);
                }
                question_rows(ui, view, &replies, open, now);
                // Questions first; a stall takes the place of 「没有要你回答的问题」.
                if let Some(action) = stall_lines(ui, view, now) {
                    restart = Some(action);
                }
                if replies.is_empty() && state.stalls.is_empty() && !gate.asks() {
                    ant::typography(
                        ui,
                        ant::TextKind::Secondary,
                        gsdv_core::i18n::text(view.language, "No questions for you"),
                    );
                }
            }
            ReplyView::Progress => {
                // What is stuck leads the progress, above the board.
                if let Some(action) = stall_lines(ui, view, now) {
                    restart = Some(action);
                }
                let rows = gsdv_core::nmk_board::board(state, view.requirements, view.live);
                if rows.is_empty() && replies.is_empty() && state.stalls.is_empty() {
                    ant::typography(
                        ui,
                        ant::TextKind::Secondary,
                        gsdv_core::i18n::text(view.language, "Nothing in progress"),
                    );
                }
                board_rows(ui, view, &rows);
                if !replies.is_empty() {
                    ui.strong(gsdv_core::i18n::text(view.language, "Waiting for you"));
                    question_rows(ui, view, &replies, open, now);
                }
            }
            ReplyView::Docs => {
                if state.doc_changes.is_empty() {
                    ant::typography(
                        ui,
                        ant::TextKind::Secondary,
                        gsdv_core::i18n::text(view.language, "No document changes"),
                    );
                }
                let rows = gsdv_core::nmk_replies::FEED_ROWS;
                for change in state.doc_changes_newest().take(rows) {
                    let age = gsdv_core::nmk_replies::ago_text(view.language, change.at, now);
                    // What the commit wrote against what the user said (display only).
                    let line = match change.growth_text() {
                        Some(growth) => format!("{} · {growth} · {age}", change.line()),
                        None => format!("{} · {age}", change.line()),
                    };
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
                        *open = Some(ReplyItem::Doc {
                            id: change.id,
                            n: change.n.clone(),
                        });
                    }
                }
            }
        });
    ui.separator();
    restart
}

/// The board's rows under their section headings (「在动」, 「卡住」, 「没人管」), one line each,
/// cut to the column with the whole row (every K, the N, waits and what waits on it) on hover;
/// a moving row in the primary color, a stuck root strong, its waiters plain.
/// Example: 「卡住」, ".69 环境准备 c24 · k14 闲着 · 挡住 2 个", "  ├ 任务中心去掉下载 c14 · k13 等它".
fn board_rows(ui: &mut Ui, view: &DesktopView<'_>, rows: &[gsdv_core::nmk_board::BoardRow]) {
    use gsdv_core::nmk_board::Section;
    let mut section = None;
    for row in rows {
        if section != Some(row.section) {
            section = Some(row.section);
            ui.strong(row.section.title(view.language));
        }
        let text = egui::RichText::new(format!("  {}", row.line(view.language)));
        let text = match row.section {
            Section::Moving => text.color(ant::Theme::current(ui).primary.normal),
            Section::Stuck if row.depth == 0 => text.strong(),
            Section::Stuck | Section::Unattended => text,
        };
        ui.add(egui::Label::new(text).truncate())
            .on_hover_text(row.tip(view.language));
    }
}

/// The user's questions, one row per N: its title (with the oldest question's age and the
/// count), then the question line with what waits on it; a click sets `open` to its questions.
/// Shown in 待确认 and as 进度's 「等你」. Example: "导入 · 已等 3 分钟 (1)" over "问题 导入要跳过表头吗？".
fn question_rows(
    ui: &mut Ui,
    view: &DesktopView<'_>,
    replies: &[gsdv_core::nmk_replies::ReplyTab<'_>],
    open: &mut Option<ReplyItem>,
    now: u64,
) {
    let shorts = gsdv_core::nmk_replies::short_titles(replies, view.language);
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
        // The question line stays one row. The word and its marker (「[详情]」) get
        // their width first; then the blocks segment, cut if it must (the question
        // keeps at least its "…"), and the question takes what is left (the hover
        // has it all).
        let mut line = reply.line(view.language);
        let inner = ui.available_width() - 2.0 * ui.spacing().button_padding.x;
        let head = text_width(ui, &line.head(), &font);
        let least = text_width(ui, "…", &font);
        let blocks = right_elide(ui, &blocks, &font, (inner - head - least).max(0.0));
        let room = inner - head - text_width(ui, &blocks, &font);
        line.after = right_elide(ui, &line.after, &font, room);
        // The question word leads the second line in its color.
        let text = kind_word::job(
            ui,
            egui::TextStyle::Button,
            &format!("{title}{count}\n"),
            &line,
            &blocks,
        );
        let row = ui.selectable_label(view.selected == Some(reply.answerer), text);
        // The hover lists every question with its ID, choices, age and what waits
        // on it, under the full path when the title is abbreviated or cut.
        let mut tip = reply.tip(view.language, now).join("\n");
        if short.abbreviated || cut {
            tip = format!("{}\n{tip}", short.full);
        }
        if row.on_hover_text(tip).clicked() {
            *open = Some(ReplyItem::Questions(reply.answerer.to_owned()));
        }
    }
}

/// gsdv's test-machine lease question while it asks: the question line, then one button per
/// choice (disabled while a choice is being written); returns the choice the user clicked.
/// Example: click 「只在本机测试」 -> Some(LeaseChoice("只在本机测试")).
fn lease_question(ui: &mut Ui, view: &DesktopView<'_>) -> Option<NmkCanvasAction> {
    let gate = view.state.lease_gate;
    if !gate.asks() {
        return None;
    }
    let line = gsdv_core::nmk_replies::lease_line(view.language);
    ui.add(egui::Label::new(kind_word::job(
        ui,
        egui::TextStyle::Body,
        "",
        &line,
        "",
    )));
    let asking = gate == gsdv_core::workspace_env::Gate::Asking;
    let mut clicked = None;
    ui.horizontal_wrapped(|ui| {
        for choice in gsdv_core::workspace_env::CHOICES {
            if ui
                .add_enabled(asking, egui::Button::new(choice).small())
                .clicked()
            {
                clicked = Some(NmkCanvasAction::LeaseChoice(choice.to_owned()));
            }
        }
    });
    clicked
}

/// Draw each stall line in the error color, with a [重启] button when an agent can be restarted
/// and the cause in the hover; returns the restart the user clicked. Example: m1 stopped by the
/// breaker -> 「M1 已被熔断停止 · 挡住 6 封信、5 项变更 [重启]」, click -> Some(Restart("m1")).
fn stall_lines(ui: &mut Ui, view: &DesktopView<'_>, now: u64) -> Option<NmkCanvasAction> {
    let mut clicked = None;
    for stall in &view.state.stalls {
        ui.horizontal_wrapped(|ui| {
            let text = egui::RichText::new(stall.text(view.language, now))
                .color(ui.visuals().error_fg_color);
            ui.label(text).on_hover_text(stall.tip(view.language, now));
            if let Some(agent) = stall.restartable()
                && ui
                    .small_button(gsdv_core::i18n::text(view.language, "[Restart]"))
                    .clicked()
            {
                clicked = Some(NmkCanvasAction::Restart(agent.to_owned()));
            }
        });
    }
    clicked
}
