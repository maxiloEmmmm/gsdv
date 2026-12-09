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

/// Show current draft details above the N terminal and reserve the painted rows.
pub(super) fn draw_drafts(
    language: AppLanguage,
    frame: &mut [RenderLine],
    area: TuiRect,
    drafts: &[gsdv_core::nmk_draft::Draft],
    discard: &mut Vec<(TuiRect, u64)>,
) -> u16 {
    if drafts.is_empty() || area.height < 3 {
        return 0;
    }
    let width = area.height.saturating_sub(2).min(drafts.len() as u16 + 1);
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
    for (offset, draft) in drafts.iter().take(usize::from(width - 1)).enumerate() {
        let label = draft.label();
        let y = area.y + 1 + offset as u16;
        let body = TuiRect::new(area.x, y, area.width.saturating_sub(3), 1);
        draw_text(
            frame,
            body,
            label.lines().next().unwrap_or_default(),
            TEXT,
            SURFACE,
        );
        if area.width >= 4 {
            let button = TuiRect::new(area.right() - 3, y, 3, 1);
            draw_text(frame, button, "[×]", GOLD, SURFACE);
            discard.push((button, draft.id()));
        }
    }
    width
}

impl ReplyTabs {
    /// Paint the full-width split and its tabs. Example: four pending Ns fit in four list rows.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        tabs: &[ReplyTab<'_>],
        selected: Option<&str>,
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
        let title = match language {
            AppLanguage::English => "Awaiting reply",
            AppLanguage::Chinese => "待确认",
            AppLanguage::Japanese => "返信待ち",
        };
        draw_text(frame, self.rect, title, MUTED, SURFACE);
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
