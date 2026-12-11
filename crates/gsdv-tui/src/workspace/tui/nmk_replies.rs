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

/// Show this N's block items above its terminal, each with a [Continue] control, and reserve
/// the painted rows. Example: "c84 合入被挡：…  [Continue]".
pub(super) fn draw_blocks(
    language: AppLanguage,
    frame: &mut [RenderLine],
    area: TuiRect,
    blocks: &[(&str, &gsdv_core::nmk_block::NmkBlock)],
    resume: &mut Vec<(TuiRect, String, u64)>,
) -> u16 {
    if blocks.is_empty() || area.height < 3 {
        return 0;
    }
    let rows = area.height.saturating_sub(2).min(blocks.len() as u16 + 1);
    draw_text(
        frame,
        TuiRect::new(area.x, area.y, area.width, 1),
        &gsdv_core::i18n::text_with_arg(
            language,
            "Blocked · Continue or type done to retry {count} items",
            "{count}",
            blocks.len().to_string(),
        ),
        GOLD,
        SURFACE,
    );
    let button = format!("[{}]", gsdv_core::i18n::text(language, "Continue"));
    let width = termframe::text::display_width(&button) as u16;
    for (offset, (change, block)) in blocks.iter().take(usize::from(rows - 1)).enumerate() {
        let y = area.y + 1 + offset as u16;
        let label = block.label(change);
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

/// Show pending items above the N terminal and reserve the painted rows. A collapsed item
/// shows its first line with `▸`; clicking it shows the whole text wrapped (`▾`), so the user
/// reads everything before typing `done`; an amend a delivery overtook starts with
/// 「已过时（起草于 plan N）」 (O-48). Example: a return with three feedback lines.
pub(super) fn draw_drafts(
    language: AppLanguage,
    frame: &mut [RenderLine],
    area: TuiRect,
    state: &gsdv_core::nmk_model::NmkState,
    drafts: &[gsdv_core::nmk_draft::Draft],
    expanded: &std::collections::BTreeSet<u64>,
    hits: &mut DraftHits,
) -> u16 {
    if drafts.is_empty() || area.height < 3 {
        return 0;
    }
    // Leave at least two rows for the terminal below.
    let budget = area.height.saturating_sub(2);
    let text_width = area.width.saturating_sub(5).max(1);
    let mut rows = Vec::new();
    for draft in drafts {
        let label = draft.shown_label(state);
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
        &gsdv_core::i18n::text_with_arg(
            language,
            "Pending · type done to send {count} items",
            "{count}",
            drafts.len().to_string(),
        ),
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
    /// Paint the full-width split and its tabs; startup progress replaces the title while it
    /// runs. Example: four pending Ns fit in four list rows.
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
        self.rect = TuiRect::new(area.x, area.y + 1, width, area.height.saturating_sub(1));
        self.count = tabs.len();
        self.hits.clear();
        self.resume.clear();
        let page = usize::from(self.rect.height.saturating_sub(1)) / 2;
        self.offset = self.offset.min(self.count.saturating_sub(page));
        termframe::frame::fill(frame, area, termframe::Style::new().bg(SURFACE));
        draw_text(
            frame,
            area,
            &"─".repeat(usize::from(area.width)),
            MUTED,
            SURFACE,
        );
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
        for (row, tab) in tabs.iter().skip(self.offset).take(page).enumerate() {
            let mut path = tab.requirement.path.rsplitn(3, " / ");
            let node = path.next().unwrap_or(&tab.requirement.label);
            let name = match path.next() {
                Some(parent) => format!("{parent} / {node}"),
                None => node.to_owned(),
            };
            let bg = if selected == Some(tab.requirement.id.as_str()) {
                SELECTED
            } else {
                SURFACE
            };
            let line = TuiRect::new(self.rect.x, self.rect.y + 1 + row as u16 * 2, width, 1);
            let count = tab.count.to_string();
            let count_width = count.len() as u16;
            termframe::frame::fill(frame, line, termframe::Style::new().bg(bg));
            draw_text(
                frame,
                TuiRect::new(line.x, line.y, width.saturating_sub(count_width + 1), 1),
                &name,
                TEXT,
                bg,
            );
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
            draw_text(
                frame,
                TuiRect::new(detail.x, detail.y, width.saturating_sub(reserved), 1),
                &tab.description(language),
                MUTED,
                bg,
            );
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
