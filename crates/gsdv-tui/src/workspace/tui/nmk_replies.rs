//! The lower reply area in the NMK terminal workspace, three tabs under one header:
//! 待确认 (the user's questions, two rows per N: what needs the user; then any stall line),
//! 进度 (stall lines first, then per intent line one row per change) and 文档变更 (the document
//! change feed, newest first, unread rows bold; nothing there needs clearing). Rows are built
//! once per frame from the ledger ([`ReplyTabs::build`]) so the graph can size the area before
//! painting. A question or document change row is a [`ReplyItem`]; a stall line's [重启]
//! restarts its agent.

use super::*;
use gsdv_core::nmk_replies::KindText;
pub(super) use gsdv_core::nmk_replies::{ReplyTab, has_pending, pending_tabs};
use gsdv_core::workspace::controller::ReplyItem;

const SURFACE: (u8, u8, u8) = (11, 16, 22);
const SELECTED: (u8, u8, u8) = (29, 55, 83);
pub(super) const TEXT: (u8, u8, u8) = (216, 225, 237);
pub(super) const MUTED: (u8, u8, u8) = (151, 166, 184);
pub(super) const GOLD: (u8, u8, u8) = (232, 179, 57);
/// Ink of a failed or held change in the progress tab.
const ALARM: (u8, u8, u8) = (251, 113, 133);

/// Which tab of the reply area shows.
#[derive(Default, Clone, Copy, PartialEq, Eq)]
pub(super) enum View {
    /// The user's questions.
    #[default]
    Replies,
    /// One row per change, per intent line.
    Progress,
    /// The document change feed.
    Docs,
}

/// What clicking a row does: bring the item's N to the center and show the item in the right
/// panel, e.g. Item(Questions("n-…-ab12")) or Item(Doc { id: 17, n: "n-…-cd34" }).
#[derive(Clone, PartialEq, Eq)]
pub(super) enum RowHit {
    /// A question or document change row.
    Item(ReplyItem),
    /// A stall line's [重启]: restart the agent work is stuck on, e.g. Restart("m1").
    Restart(String),
}

/// The left text of a row: plain, or a line whose kind word takes its ink.
pub(super) enum Left {
    /// Drawn in the row's ink, e.g. "导出按钮：导出只保留 CSV".
    Plain(String),
    /// 「问题」 in its ink, the rest in the row's ink.
    Kind(KindText),
}

/// One painted row of the area, built before painting.
pub(super) struct Row {
    /// Text from the left edge.
    left: Left,
    /// Ink of the left text.
    ink: (u8, u8, u8),
    /// Drawn bold, e.g. an unread feed row or a heading.
    bold: bool,
    /// Right-aligned text and its ink, e.g. ("3 分钟前", MUTED).
    right: Option<(String, (u8, u8, u8))>,
    /// Text a hover shows, e.g. the question's choices and ID.
    tip: Option<String>,
    /// What a click does.
    hit: Option<RowHit>,
    /// The N this row belongs to, for the selected background.
    owner: Option<String>,
    /// A title the hover shows in full when it was cut.
    full: Option<String>,
}

impl Row {
    /// A heading row, e.g. 「文档变更」 or an intent name.
    fn heading(text: String) -> Self {
        Self {
            left: Left::Plain(text),
            ink: MUTED,
            bold: true,
            right: None,
            tip: None,
            hit: None,
            owner: None,
            full: None,
        }
    }
}

/// The reply area: its tab, rows, scroll position and hit targets.
#[derive(Default)]
pub(super) struct ReplyTabs {
    /// The tab the user picked.
    view: View,
    /// Last painted list bounds (between the header and the divider).
    rect: TuiRect,
    /// First visible row.
    offset: usize,
    /// Rows of the current tab, including those outside the viewport.
    count: usize,
    /// Painted header tabs.
    heads: Vec<(TuiRect, View)>,
    /// Painted rows with their click targets.
    hits: Vec<(TuiRect, RowHit)>,
    /// Painted rows and the text a hover shows.
    tips: Vec<(TuiRect, Option<String>)>,
    /// Index into `tips` of the row under the pointer whose tip is shown.
    hover: Option<usize>,
    /// Questions waiting, for the header count.
    questions: usize,
    /// Unread document changes, for the 文档变更 tab count.
    unread_docs: usize,
}

/// Draw the current question above the N's terminal in the reply pane, its kind word in its
/// color, e.g. answering the last question leaves the line empty.
pub(super) fn current_item(
    frame: &mut [RenderLine],
    area: TuiRect,
    tabs: &[ReplyTab<'_>],
    selected: &str,
    language: AppLanguage,
) {
    if let Some(tab) = tabs.iter().find(|tab| tab.requirement.id == selected) {
        nmk_kind::draw_line(frame, area, &tab.line(language), GOLD, SURFACE, false);
    }
}

/// A stall in alarm ink, as rows pushed onto `rows`: what is stuck, with [重启] on the right when
/// an agent can be restarted, then (the column is narrow, so it is never cut) what waits on it
/// in gold; the cause is in the tip and either row restarts. Example: m1 stopped by the breaker
/// -> " M1 已被熔断停止" · "[重启]", "   挡住 6 封信、5 项变更".
fn push_stall(
    rows: &mut Vec<Row>,
    stall: &gsdv_core::nmk_stall::NmkStall,
    language: AppLanguage,
    now: u64,
) {
    let restart = stall.restartable().map(str::to_owned);
    let tip = stall.tip(language, now);
    rows.push(Row {
        left: Left::Plain(format!(" {}", stall.head(language, now))),
        ink: ALARM,
        bold: false,
        right: restart.as_ref().map(|_| {
            (
                gsdv_core::i18n::text(language, "[Restart]").to_owned(),
                GOLD,
            )
        }),
        tip: Some(tip.clone()),
        hit: restart.clone().map(RowHit::Restart),
        owner: None,
        full: None,
    });
    if let Some(blocked) = stall.blocked(language) {
        rows.push(Row {
            left: Left::Plain(format!("   {blocked}")),
            ink: GOLD,
            bold: false,
            right: None,
            tip: Some(tip),
            hit: restart.map(RowHit::Restart),
            owner: None,
            full: None,
        });
    }
}

/// A document change: 「<节点>：<why>」 (bold while unread) with its age, then a muted row with
/// what it wrote against what the user said (display only; rows from before it was recorded
/// have none); a tip with the N and commit, and a click on either that opens its N and its
/// diff. Example: unread row 17 -> bold "导出按钮：导出只保留 CSV" · "3 分钟前", then
/// "  原话 38 字 → +346 字（9×）· 新 step 0".
fn doc_rows(
    change: &gsdv_core::nmk_doc_change::NmkDocChange,
    language: AppLanguage,
    now: u64,
) -> Vec<Row> {
    let ago = gsdv_core::nmk_replies::ago_text(language, change.at, now);
    let growth = change.growth_text();
    let tip = format!(
        "{}{} · {} · {}",
        change.line(),
        growth
            .as_deref()
            .map(|growth| format!(" · {growth}"))
            .unwrap_or_default(),
        change.n,
        &change.commit[..change.commit.len().min(8)]
    );
    let hit = || {
        Some(RowHit::Item(ReplyItem::Doc {
            id: change.id,
            n: change.n.clone(),
        }))
    };
    let mut rows = vec![Row {
        left: Left::Plain(change.line()),
        ink: if change.read { MUTED } else { TEXT },
        bold: !change.read,
        right: Some((ago, MUTED)),
        tip: Some(tip.clone()),
        hit: hit(),
        owner: None,
        full: None,
    }];
    if let Some(growth) = growth {
        rows.push(Row {
            left: Left::Plain(format!("  {growth}")),
            ink: MUTED,
            bold: false,
            right: None,
            tip: Some(tip),
            hit: hit(),
            owner: None,
            full: None,
        });
    }
    rows
}

impl ReplyTabs {
    /// Build the current tab's rows from the ledger. Example: two Ns with questions and three
    /// feed rows -> 待确认: 4 question rows; 文档变更: 3 feed rows, the unread ones bold.
    pub(super) fn build(
        &mut self,
        state: &gsdv_core::nmk_model::NmkState,
        requirements: &[gsdv_core::nmk_model::NmkRequirement],
        language: AppLanguage,
    ) -> Vec<Row> {
        let now = gsdv_core::file_sink::now_ms();
        let tabs = pending_tabs(state, requirements);
        self.questions = tabs.iter().map(|tab| tab.count).sum();
        self.unread_docs = state.unread_doc_changes();
        let mut rows = Vec::new();
        match self.view {
            View::Replies => {
                let shorts = gsdv_core::nmk_replies::short_titles(&tabs, language);
                for (tab, short) in tabs.iter().zip(shorts) {
                    let id = tab.requirement.id.clone();
                    let mut right = tab.waited(language, now).unwrap_or_default();
                    right.push_str(&format!("  {}", tab.count));
                    rows.push(Row {
                        left: Left::Plain(short.text.clone()),
                        ink: TEXT,
                        bold: false,
                        right: Some((right, GOLD)),
                        tip: short.abbreviated.then(|| short.full.clone()),
                        hit: Some(RowHit::Item(ReplyItem::Questions(id.clone()))),
                        owner: Some(id.clone()),
                        full: Some(short.full.clone()),
                    });
                    rows.push(Row {
                        left: Left::Kind(tab.line(language)),
                        ink: MUTED,
                        bold: false,
                        right: tab.blocks(language, 1).map(|blocks| (blocks, GOLD)),
                        tip: Some(tab.tip(language, now).join("\n")),
                        hit: Some(RowHit::Item(ReplyItem::Questions(id.clone()))),
                        owner: Some(id),
                        full: None,
                    });
                }
                // Questions first; a stall takes the place of 「没有要你回答的问题」.
                for stall in &state.stalls {
                    push_stall(&mut rows, stall, language, now);
                }
                if tabs.is_empty() && state.stalls.is_empty() {
                    let none = gsdv_core::i18n::text(language, "No questions for you");
                    rows.push(Row {
                        ink: MUTED,
                        bold: false,
                        ..Row::heading(none.to_owned())
                    });
                }
            }
            View::Progress => {
                // Test machines first: who prepares what, who uses it, how long Ks wait.
                let machines = gsdv_core::nmk_env::machine_lines(state, now);
                if !machines.is_empty() {
                    let title = gsdv_core::i18n::text(language, "Test environment");
                    rows.push(Row::heading(title.to_owned()));
                }
                for machine in &machines {
                    let tip = machine.text(language);
                    rows.push(Row {
                        left: Left::Plain(format!(" {}", machine.head())),
                        ink: TEXT,
                        bold: false,
                        right: None,
                        tip: Some(tip.clone()),
                        hit: None,
                        owner: None,
                        full: None,
                    });
                    // The status gets its own row so the narrow column never cuts it.
                    rows.push(Row {
                        left: Left::Plain(format!("   {}", machine.status(language))),
                        ink: if machine.waiting() { GOLD } else { MUTED },
                        bold: false,
                        right: None,
                        tip: Some(tip),
                        hit: None,
                        owner: None,
                        full: None,
                    });
                }
                let groups = gsdv_core::nmk_progress::lines(state, requirements, now);
                // What is stuck leads the progress, above every line.
                for stall in &state.stalls {
                    push_stall(&mut rows, stall, language, now);
                }
                if groups.is_empty() && state.stalls.is_empty() {
                    let none = gsdv_core::i18n::text(language, "Nothing in progress");
                    rows.push(Row {
                        bold: false,
                        ..Row::heading(none.to_owned())
                    });
                }
                for group in groups {
                    rows.push(Row::heading(group.title(language)));
                    for line in &group.changes {
                        use gsdv_core::nmk_progress::ChangeState;
                        let ink = if line.state.alarming() {
                            ALARM
                        } else if matches!(line.state, ChangeState::Landed | ChangeState::Cancelled)
                        {
                            MUTED
                        } else {
                            TEXT
                        };
                        // The column is narrow: an open change shows its time in state compact
                        // on the right; a change others wait on gets a gold second row
                        // 「已 20 小时 · 挡住 2 个」 instead, so it is never cut.
                        let right = (!line.finished() && line.blocking == 0).then(|| {
                            let span =
                                gsdv_core::nmk_replies::span_text(language, line.in_state_minutes);
                            (span, MUTED)
                        });
                        let tip = line.full_text(language);
                        rows.push(Row {
                            left: Left::Plain(format!(" {}", line.text(language))),
                            ink,
                            bold: false,
                            right,
                            tip: Some(tip.clone()),
                            hit: None,
                            owner: None,
                            full: None,
                        });
                        if line.blocking > 0
                            && let Some(stuck) = line.stuck(language)
                        {
                            rows.push(Row {
                                left: Left::Plain(format!("   {stuck}")),
                                ink: GOLD,
                                bold: false,
                                right: None,
                                tip: Some(tip),
                                hit: None,
                                owner: None,
                                full: None,
                            });
                        }
                    }
                }
            }
            View::Docs => {
                if state.doc_changes.is_empty() {
                    let none = gsdv_core::i18n::text(language, "No document changes");
                    rows.push(Row {
                        bold: false,
                        ..Row::heading(none.to_owned())
                    });
                }
                for change in state
                    .doc_changes_newest()
                    .take(gsdv_core::nmk_replies::FEED_ROWS)
                {
                    rows.extend(doc_rows(change, language, now));
                }
            }
        }
        rows
    }

    /// Rows the area wants: the top rule, the header, its rows and the divider; none when
    /// there is nothing to show in either tab. Example: 5 rows -> 8.
    pub(super) fn wanted(&self, rows: &[Row], state: &gsdv_core::nmk_model::NmkState) -> usize {
        if self.questions == 0
            && state.doc_changes.is_empty()
            && state.changes.is_empty()
            && state.stalls.is_empty()
        {
            0
        } else {
            rows.len() + 3
        }
    }

    /// Paint the rule, the header (tabs, or startup progress while it runs), the visible rows
    /// and the divider above the manager tabs. Example: a 12-row area on 待确认 -> rule,
    /// 「待确认 2 │ 进度 │ 文档变更 1」, nine rows, divider.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        rows: &[Row],
        selected: Option<&str>,
        startup: Option<&gsdv_core::nmk_startup::StartupTask>,
        language: AppLanguage,
    ) {
        let width = area.width;
        self.rect = TuiRect::new(area.x, area.y + 2, width, area.height.saturating_sub(3));
        self.count = rows.len();
        self.heads.clear();
        self.hits.clear();
        self.tips.clear();
        let page = usize::from(self.rect.height);
        self.offset = self.offset.min(self.count.saturating_sub(page));
        termframe::frame::fill(frame, area, termframe::Style::new().bg(SURFACE));
        let rule = "─".repeat(usize::from(area.width));
        draw_text(frame, area, &rule, MUTED, SURFACE);
        if area.height > 1 {
            let divider = TuiRect::new(area.x, area.bottom() - 1, width, 1);
            draw_text(frame, divider, &rule, MUTED, SURFACE);
        }
        if area.height < 2 {
            return;
        }
        let header = TuiRect::new(area.x, area.y + 1, width, 1);
        // Startup work agents wait for is named here while it runs.
        if let Some(task) = startup {
            draw_text(frame, header, &task.text(language), GOLD, SURFACE);
        } else {
            let mut replies = gsdv_core::i18n::text(language, "Awaiting reply").to_owned();
            if self.questions > 0 {
                replies.push_str(&format!(" {}", self.questions));
            }
            let progress = gsdv_core::i18n::text(language, "Progress").to_owned();
            let docs = |name| {
                let mut docs = gsdv_core::i18n::text(language, name).to_owned();
                if self.unread_docs > 0 {
                    docs.push_str(&format!(" {}", self.unread_docs));
                }
                docs
            };
            // A narrow column (panels open beside it) keeps every tab reachable: short separators
            // and the short name of the feed.
            let full = docs("Document changes");
            let wide = [&replies, &progress, &full]
                .iter()
                .map(|text| termframe::text::display_width(text))
                .sum::<usize>()
                + 6;
            let (separator, docs) = if wide <= usize::from(width) {
                (" │ ", full)
            } else {
                ("│", docs("Docs"))
            };
            let mut x = header.x;
            let tabs = [
                (replies, View::Replies),
                (progress, View::Progress),
                (docs, View::Docs),
            ];
            for (at, (text, view)) in tabs.into_iter().enumerate() {
                if at > 0 {
                    x += draw_cell(frame, x, header, separator, MUTED, false);
                }
                let active = view == self.view;
                let ink = if active { TEXT } else { MUTED };
                let size = draw_cell(frame, x, header, &text, ink, active);
                self.heads.push((TuiRect::new(x, header.y, size, 1), view));
                x += size;
            }
        }
        for (at, row) in rows.iter().skip(self.offset).take(page).enumerate() {
            let line = TuiRect::new(self.rect.x, self.rect.y + at as u16, width, 1);
            let bg = if row.owner.is_some() && row.owner.as_deref() == selected {
                SELECTED
            } else {
                SURFACE
            };
            termframe::frame::fill(frame, line, termframe::Style::new().bg(bg));
            // The right text keeps its place when the row leaves room for it.
            let right = row.right.as_ref().filter(|(text, _)| {
                termframe::text::display_width(text) + 12 <= usize::from(width)
            });
            let right_width =
                right.map_or(0, |(text, _)| termframe::text::display_width(text) as u16);
            let left = TuiRect::new(
                line.x,
                line.y,
                width.saturating_sub(right_width + u16::from(right_width > 0)),
                1,
            );
            let mut cut = false;
            match &row.left {
                // A title keeps its end (the node name); other rows keep their start.
                Left::Plain(text) if row.full.is_some() => {
                    let (shown, was_cut) = tail_fit(text, usize::from(left.width));
                    cut = was_cut;
                    styled_overlay_text(frame, line.y, line.x, &shown, row.ink, bg, row.bold);
                }
                Left::Plain(text) => {
                    let shown = termframe::text::clip_text_to(text, usize::from(left.width));
                    styled_overlay_text(frame, line.y, line.x, shown, row.ink, bg, row.bold);
                }
                Left::Kind(text) => nmk_kind::draw_line(frame, left, text, row.ink, bg, row.bold),
            }
            if let Some((text, ink)) = right {
                let at = line.right().saturating_sub(right_width);
                draw_text(
                    frame,
                    TuiRect::new(at, line.y, right_width, 1),
                    text,
                    *ink,
                    bg,
                );
            }
            let tip = match (&row.tip, cut.then_some(row.full.as_ref()).flatten()) {
                (Some(tip), _) => Some(tip.clone()),
                (None, Some(full)) => Some(full.clone()),
                (None, None) => None,
            };
            self.tips.push((line, tip));
            if let Some(hit) = &row.hit {
                self.hits.push((line, hit.clone()));
            }
        }
    }

    /// What a click at (x, y) does: switch the tab (handled here, true) or a row's action.
    /// Example: a click on 「进度」 -> (true, None); on a feed row -> (true, Some(Item(Doc 17))).
    pub(super) fn click(&mut self, x: u16, y: u16) -> (bool, Option<RowHit>) {
        if let Some((_, view)) = self.heads.iter().find(|(rect, _)| rect.contains(x, y)) {
            if self.view != *view {
                self.view = *view;
                self.offset = 0;
            }
            return (true, None);
        }
        match self.hits.iter().find(|(rect, _)| rect.contains(x, y)) {
            Some((_, hit)) => (true, Some(hit.clone())),
            None => (false, None),
        }
    }

    /// The N of the question row at (x, y), for its context menu. Example: a question's title
    /// row -> Some("n-…-ab12"); a feed row -> None.
    pub(super) fn node_at(&self, x: u16, y: u16) -> Option<&str> {
        self.hits
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .and_then(|(_, hit)| match hit {
                RowHit::Item(ReplyItem::Questions(id)) => Some(id.as_str()),
                RowHit::Item(ReplyItem::Doc { .. }) | RowHit::Restart(_) => None,
            })
    }

    /// Track the row under the pointer whose tip is shown; None means the pointer left the
    /// NMK view. Returns true when the tip changes and needs a repaint.
    pub(super) fn hover_at(&mut self, pointer: Option<(u16, u16)>) -> bool {
        let hover = pointer.and_then(|(x, y)| {
            self.tips
                .iter()
                .position(|(rect, tip)| tip.is_some() && rect.contains(x, y))
        });
        let changed = hover != self.hover;
        self.hover = hover;
        changed
    }

    /// Paint the hovered row's tip in a bordered box below its row (above when there is no
    /// room), over everything in `bounds`, each of its lines wrapped to fit its width.
    /// Example: hovering "a / … / s" -> "┌──…┐ / │ a / p / t / s │ / └──…┘".
    pub(super) fn draw_tip(&self, frame: &mut [RenderLine], bounds: TuiRect) {
        let Some((row, Some(full))) = self.hover.and_then(|index| self.tips.get(index)) else {
            return;
        };
        if bounds.width < 5 || bounds.height < 3 {
            return;
        }
        // Border and one blank column on each side.
        let widest = full
            .lines()
            .map(termframe::text::display_width)
            .max()
            .unwrap_or_default();
        let width = (widest as u16 + 4).min(bounds.width);
        let lines: Vec<String> = full
            .lines()
            .flat_map(|line| termframe::markdown::wrap_display_text(line, width - 4))
            .collect();
        let height = (lines.len() as u16 + 2).min(bounds.height);
        let y = if row.bottom() + height <= bounds.bottom() {
            row.bottom()
        } else if row.y >= bounds.y + height {
            row.y - height
        } else {
            bounds.bottom() - height
        };
        let x = row.x.max(bounds.x).min(bounds.right() - width);
        let rect = TuiRect::new(x, y, width, height);
        termframe::frame::fill(frame, rect, termframe::Style::new().bg(SURFACE));
        let rule = "─".repeat(usize::from(width - 2));
        draw_text(
            frame,
            TuiRect::new(x, y, width, 1),
            &format!("┌{rule}┐"),
            MUTED,
            SURFACE,
        );
        for (offset, line) in lines.iter().take(usize::from(height - 2)).enumerate() {
            let y = y + 1 + offset as u16;
            draw_text(frame, TuiRect::new(x, y, 1, 1), "│", MUTED, SURFACE);
            draw_text(
                frame,
                TuiRect::new(x + 2, y, width - 4, 1),
                line,
                TEXT,
                SURFACE,
            );
            draw_text(
                frame,
                TuiRect::new(x + width - 1, y, 1, 1),
                "│",
                MUTED,
                SURFACE,
            );
        }
        draw_text(
            frame,
            TuiRect::new(x, y + height - 1, width, 1),
            &format!("└{rule}┘"),
            MUTED,
            SURFACE,
        );
    }

    /// Handle wheel scrolling over the rows. Example: scroll down to the oldest feed row.
    pub(super) fn scroll(&mut self, event: MouseEvent) -> bool {
        if !self.rect.contains(event.column, event.row) {
            return false;
        }
        match event.kind {
            MouseEventKind::ScrollUp => self.offset = self.offset.saturating_sub(1),
            MouseEventKind::ScrollDown => {
                let page = usize::from(self.rect.height);
                self.offset = (self.offset + 1).min(self.count.saturating_sub(page));
            }
            _ => return false,
        }
        true
    }
}

/// Draw `text` at column `x` of `row` (clipped to the row) and return its width.
/// Example: ("进度", x 10) -> 4.
fn draw_cell(
    frame: &mut [RenderLine],
    x: u16,
    row: TuiRect,
    text: &str,
    ink: (u8, u8, u8),
    bold: bool,
) -> u16 {
    let room = usize::from(row.right().saturating_sub(x));
    let shown = termframe::text::clip_text_to(text, room);
    if !shown.is_empty() {
        styled_overlay_text(frame, row.y, x, shown, ink, SURFACE, bold);
    }
    termframe::text::display_width(shown) as u16
}

/// Fit a title into `width` columns keeping its end, since the node name is last; returns the
/// text and whether it was cut. Example: ("webapp / … / 读取设置", 10) -> ("… 读取设置", true).
fn tail_fit(text: &str, width: usize) -> (String, bool) {
    if termframe::text::display_width(text) <= width {
        return (text.to_owned(), false);
    }
    if width == 0 {
        return (String::new(), true);
    }
    // One column goes to "…"; a wide character that would cross the edge is dropped whole.
    let mut used = 0;
    let mut start = text.len();
    for (index, ch) in text.char_indices().rev() {
        let next = unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0);
        if used + next > width - 1 {
            break;
        }
        used += next;
        start = index;
    }
    (format!("…{}", &text[start..]), true)
}

/// Fit one terminal text row, e.g. a clipped wide character never crosses the divider.
pub(super) fn draw_text(
    frame: &mut [RenderLine],
    area: TuiRect,
    text: &str,
    ink: (u8, u8, u8),
    bg: (u8, u8, u8),
) {
    if !area.is_empty() {
        let text = termframe::text::clip_text_to(text, usize::from(area.width));
        styled_overlay_text(frame, area.y, area.x, text, ink, bg, false);
    }
}
