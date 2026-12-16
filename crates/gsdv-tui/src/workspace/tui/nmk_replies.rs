//! The lower reply tabs in the NMK terminal workspace.

use super::*;
pub(super) use gsdv_core::nmk_replies::{ReplyTab, has_pending, pending_tabs};

const SURFACE: (u8, u8, u8) = (11, 16, 22);
const SELECTED: (u8, u8, u8) = (29, 55, 83);
const TEXT: (u8, u8, u8) = (216, 225, 237);
const MUTED: (u8, u8, u8) = (151, 166, 184);
const GOLD: (u8, u8, u8) = (232, 179, 57);

/// Visible reply tabs and their scroll position, e.g. wheel over the list to reveal another N.
#[derive(Default)]
pub(super) struct ReplyTabs {
    /// Last painted reply list bounds.
    rect: TuiRect,
    /// First visible item.
    offset: usize,
    /// Number of current tabs, including items outside the viewport.
    count: usize,
    /// Last painted item IDs for pointer input.
    hits: Vec<String>,
    /// Painted [Continue] controls of tabs led by a block item: (rect, change, item ID).
    pub(super) resume: Vec<(TuiRect, String, u64)>,
    /// Painted rows of the visible tabs and the text a hover shows: a title row's full path,
    /// present only when the title is abbreviated or cut, e.g. (row, Some("a / p / t / s")); a
    /// detail row's items, each with how long it has waited and the whole list of what waits on
    /// it, e.g. (row, Some("d42  … · 已等 3 分钟 · d42 → 挡住 c2、c11、c13")).
    tips: Vec<(TuiRect, Option<String>)>,
    /// Index into `tips` of the row under the pointer whose tip is shown.
    hover: Option<usize>,
}

/// Draw the current reply above the native PTY, e.g. answering the final question can reveal a review.
pub(super) fn current_item(
    frame: &mut [RenderLine],
    area: TuiRect,
    tabs: &[ReplyTab<'_>],
    selected: &str,
    language: AppLanguage,
) {
    if let Some(tab) = tabs.iter().find(|tab| tab.requirement.id == selected) {
        let title = tab.description(language);
        draw_text(frame, area, &title, GOLD, SURFACE);
    }
}

/// Show this N's holds above its terminal (the hold items awaiting the user,
/// `nmk_replies::holds_of`), each with a [Continue] control, and reserve the painted rows.
/// Example: "c84 合入被挡：…  [Continue]".
pub(super) fn draw_blocks(
    language: AppLanguage,
    frame: &mut [RenderLine],
    area: TuiRect,
    blocks: &[(&str, &gsdv_core::nmk_block::NmkBlock)],
    state: &gsdv_core::nmk_model::NmkState,
    resume: &mut Vec<(TuiRect, String, u64)>,
) -> u16 {
    if blocks.is_empty() || area.height < 3 {
        return 0;
    }
    let rows = area.height.saturating_sub(2).min(blocks.len() as u16 + 1);
    draw_text(
        frame,
        TuiRect::new(area.x, area.y, area.width, 1),
        &gsdv_core::nmk_replies::holds_heading(blocks.len(), language),
        GOLD,
        SURFACE,
    );
    let button = format!("[{}]", gsdv_core::i18n::text(language, "Continue"));
    let width = termframe::text::display_width(&button) as u16;
    for (offset, (change, block)) in blocks.iter().take(usize::from(rows - 1)).enumerate() {
        let y = area.y + 1 + offset as u16;
        let label = block.label(change, state);
        let body = TuiRect::new(area.x, y, area.width.saturating_sub(width + 1), 1);
        draw_text(
            frame,
            body,
            label.lines().next().unwrap_or_default(),
            TEXT,
            SURFACE,
        );
        if area.width > width {
            let hit = TuiRect::new(area.right() - width, y, width, 1);
            draw_text(frame, hit, &button, GOLD, SURFACE);
            resume.push((hit, (*change).to_owned(), block.id));
        }
    }
    rows
}

/// Click targets of the painted pending items.
#[derive(Default)]
pub(super) struct DraftHits {
    /// `[×]` buttons and the draft each discards.
    pub(super) discard: Vec<(TuiRect, u64)>,
    /// Item text rows and the draft each expands or collapses.
    pub(super) toggle: Vec<(TuiRect, u64)>,
}

/// Show pending items above the N terminal, numbered in the order the next `done` runs them,
/// and reserve the painted rows. A collapsed item shows its headline (gsdv's one line for it)
/// with `▸`; clicking it shows the headline and the whole text behind it wrapped (`▾`), so the
/// user reads everything before typing `done`; an amend a delivery overtook starts with
/// 「已过时（起草于 plan N）」 (O-48). `ledger` is the state and the workflow's nodes the
/// headlines name. Example: a spec edit and an answer -> "1. 改规格 …", "2. 回答 d3（m1 问：…）：…".
pub(super) fn draw_drafts(
    language: AppLanguage,
    frame: &mut [RenderLine],
    area: TuiRect,
    ledger: (
        &gsdv_core::nmk_model::NmkState,
        &[gsdv_core::nmk_model::NmkRequirement],
    ),
    drafts: &[&gsdv_core::nmk_draft::Draft],
    expanded: &std::collections::BTreeSet<u64>,
    hits: &mut DraftHits,
) -> u16 {
    if drafts.is_empty() || area.height < 3 {
        return 0;
    }
    let (state, nodes) = ledger;
    // Leave at least two rows for the terminal below.
    let budget = area.height.saturating_sub(2);
    let text_width = area.width.saturating_sub(5).max(1);
    let mut rows = Vec::new();
    for (number, draft) in drafts.iter().enumerate() {
        let headline = format!("{}. {}", number + 1, draft.headline(state, nodes));
        let details = draft.action.details(state);
        let label = if details.is_empty() {
            headline
        } else {
            format!("{headline}\n{details}")
        };
        let open = expanded.contains(&draft.id);
        let lines: Vec<String> = if open {
            label
                .lines()
                .flat_map(|line| termframe::markdown::wrap_display_text(line, text_width))
                .collect()
        } else {
            vec![label.lines().next().unwrap_or_default().to_owned()]
        };
        let more = label.lines().count() > 1
            || termframe::text::display_width(&label) > usize::from(text_width);
        let marker = match (open, more) {
            (true, _) => "▾ ",
            (false, true) => "▸ ",
            (false, false) => "  ",
        };
        for (line_no, line) in lines.into_iter().enumerate() {
            let prefix = if line_no == 0 { marker } else { "  " };
            rows.push((draft.id, line_no == 0, format!("{prefix}{line}")));
        }
    }
    let height = budget.min(rows.len() as u16 + 1);
    draw_text(
        frame,
        TuiRect::new(area.x, area.y, area.width, 1),
        &gsdv_core::nmk_replies::pending_heading(drafts.len(), language),
        GOLD,
        SURFACE,
    );
    for (offset, (id, first, text)) in rows.iter().take(usize::from(height - 1)).enumerate() {
        let y = area.y + 1 + offset as u16;
        let body = TuiRect::new(area.x, y, area.width.saturating_sub(3), 1);
        draw_text(frame, body, text, TEXT, SURFACE);
        hits.toggle.push((body, *id));
        if *first && area.width >= 4 {
            let button = TuiRect::new(area.right() - 3, y, 3, 1);
            draw_text(frame, button, "[×]", GOLD, SURFACE);
            hits.discard.push((button, *id));
        }
    }
    height
}

impl ReplyTabs {
    /// Paint the full-width split, its tabs and the full-width divider on the last row that
    /// parts them from the manager tabs below; startup progress replaces the title while it
    /// runs. A tab's title row ends with how long its oldest item has waited and its count; its
    /// detail row ends with what waits on its items. Example: a 12-row area -> rule, title, four
    /// Ns (two rows each: "Alpha … 已等 10 小时  2", "d42  … d42 → 挡住 c2、c11"), divider.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        tabs: &[ReplyTab<'_>],
        selected: Option<&str>,
        startup: Option<&gsdv_core::nmk_startup::StartupTask>,
        language: AppLanguage,
    ) {
        let width = area.width;
        // The list sits between the top rule and the bottom divider, so neither takes a click.
        self.rect = TuiRect::new(area.x, area.y + 1, width, area.height.saturating_sub(2));
        self.count = tabs.len();
        self.hits.clear();
        self.resume.clear();
        self.tips.clear();
        let now = gsdv_core::file_sink::now_ms();
        let shorts = gsdv_core::nmk_replies::short_titles(tabs, language);
        let page = usize::from(self.rect.height.saturating_sub(1)) / 2;
        self.offset = self.offset.min(self.count.saturating_sub(page));
        termframe::frame::fill(frame, area, termframe::Style::new().bg(SURFACE));
        let rule = "─".repeat(usize::from(area.width));
        draw_text(frame, area, &rule, MUTED, SURFACE);
        if area.height > 1 {
            let divider = TuiRect::new(area.x, area.bottom() - 1, width, 1);
            draw_text(frame, divider, &rule, MUTED, SURFACE);
        }
        // The reply list covers the manager tabs, so startup work agents wait for is named
        // here instead, e.g. "NMK startup · Checking git · agents wait".
        match startup {
            Some(task) => draw_text(frame, self.rect, &task.text(language), GOLD, SURFACE),
            None => draw_text(
                frame,
                self.rect,
                gsdv_core::i18n::text(language, "Awaiting reply"),
                MUTED,
                SURFACE,
            ),
        }
        for (row, (tab, short)) in tabs
            .iter()
            .zip(&shorts)
            .skip(self.offset)
            .take(page)
            .enumerate()
        {
            let bg = if selected == Some(tab.requirement.id.as_str()) {
                SELECTED
            } else {
                SURFACE
            };
            let line = TuiRect::new(self.rect.x, self.rect.y + 1 + row as u16 * 2, width, 1);
            let count = tab.count.to_string();
            let count_width = count.len() as u16;
            termframe::frame::fill(frame, line, termframe::Style::new().bg(bg));
            // The oldest item's age sits left of the count when the title leaves room for it.
            let waited = tab.waited(language, now).unwrap_or_default();
            let waited_width = termframe::text::display_width(&waited) as u16;
            let waited_width = if waited_width > 0 && width >= count_width + waited_width + 12 {
                waited_width + 2
            } else {
                0
            };
            let title = TuiRect::new(
                line.x,
                line.y,
                width.saturating_sub(count_width + 1 + waited_width),
                1,
            );
            let (name, cut) = tail_fit(&short.text, usize::from(title.width));
            draw_text(frame, title, &name, TEXT, bg);
            // An abbreviated or cut title shows its full path on hover.
            let tip = (short.abbreviated || cut).then(|| short.full.clone());
            self.tips.push((title, tip));
            if waited_width > 0 {
                let at = line.right().saturating_sub(count_width + waited_width);
                draw_text(
                    frame,
                    TuiRect::new(at, line.y, waited_width - 1, 1),
                    &waited,
                    MUTED,
                    bg,
                );
            }
            draw_text(
                frame,
                TuiRect::new(
                    line.right().saturating_sub(count_width),
                    line.y,
                    count_width,
                    1,
                ),
                &count,
                GOLD,
                bg,
            );
            let detail = TuiRect::new(line.x, line.y + 1, width, 1);
            // A block item shown first is continued from its row.
            let button = tab.block().map(|(change, id)| {
                let text = format!("[{}]", gsdv_core::i18n::text(language, "Continue"));
                let size = termframe::text::display_width(&text) as u16;
                (text, size, change.to_owned(), id)
            });
            let reserved = button.as_ref().map_or(0, |(_, size, _, _)| size + 1);
            // What waits on the items: one short segment at the end of the row with as many
            // IDs (two, one, none) as fit in three fifths of it, so the description stays
            // readable; the hover lists everything.
            let room = width.saturating_sub(reserved);
            let blocks = [2, 1, 0]
                .into_iter()
                .filter_map(|shown| tab.blocks(language, shown))
                .find(|text| termframe::text::display_width(text) <= usize::from(room) * 3 / 5)
                .unwrap_or_default();
            let blocks_width = termframe::text::display_width(&blocks) as u16;
            if blocks_width > 0 {
                let at = detail.x + room - blocks_width;
                draw_text(
                    frame,
                    TuiRect::new(at, detail.y, blocks_width, 1),
                    &blocks,
                    GOLD,
                    bg,
                );
            }
            let text = TuiRect::new(
                detail.x,
                detail.y,
                room.saturating_sub(blocks_width + u16::from(blocks_width > 0) * 2),
                1,
            );
            draw_text(frame, text, &tab.description(language), MUTED, bg);
            self.tips
                .push((text, Some(tab.tip(language, now).join("\n"))));
            if let Some((text, size, change, id)) = button
                && width > size
            {
                let hit = TuiRect::new(detail.right() - size, detail.y, size, 1);
                draw_text(frame, hit, &text, GOLD, bg);
                self.resume.push((hit, change, id));
            }
            self.hits.push(tab.requirement.id.clone());
        }
    }

    /// Resolve a visible tab. Example: first row click -> its source N ID.
    pub(super) fn node_at(&self, x: u16, y: u16) -> Option<&str> {
        self.rect.contains(x, y).then_some(())?;
        let index = y.checked_sub(self.rect.y + 1)?;
        self.hits.get(usize::from(index) / 2).map(String::as_str)
    }

    /// Track the row under the pointer whose tip is shown (a cut title's full path, a detail
    /// row's items); None means the pointer left the NMK view. Returns true when the tip
    /// changes and needs a repaint. Example: moving onto "a / … / s" -> true, moving along the
    /// same row -> false.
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

    /// Handle wheel scrolling over the tabs. Example: scroll down to the last source N.
    pub(super) fn scroll(&mut self, event: MouseEvent) -> bool {
        if !self.rect.contains(event.column, event.row) {
            return false;
        }
        match event.kind {
            MouseEventKind::ScrollUp => self.offset = self.offset.saturating_sub(1),
            MouseEventKind::ScrollDown => {
                let page = usize::from(self.rect.height.saturating_sub(1)) / 2;
                self.offset = (self.offset + 1).min(self.count.saturating_sub(page));
            }
            _ => return false,
        }
        true
    }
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
fn draw_text(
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
