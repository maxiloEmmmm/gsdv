//! The lower reply tabs in the NMK terminal workspace.

use super::*;
use crate::gui::nmk_model::{NmkDecision, NmkRequirement, NmkReview, NmkState};

const SURFACE: (u8, u8, u8) = (11, 16, 22);
const SELECTED: (u8, u8, u8) = (29, 55, 83);
const TEXT: (u8, u8, u8) = (216, 225, 237);
const MUTED: (u8, u8, u8) = (151, 166, 184);
const GOLD: (u8, u8, u8) = (232, 179, 57);

/// An actionable reply in an N's inbox, e.g. a decision or an open review round.
#[derive(Clone, Copy)]
enum ReplyItem<'a> {
    /// A question keyed by decision ID.
    Decision(&'a str, &'a NmkDecision),
    /// The current delivery keyed by change ID.
    Review(&'a str, &'a NmkReview),
    /// Keeps an N with queued amendments visible even without a separate reply.
    Drafts(&'a str),
}

impl<'a> ReplyItem<'a> {
    /// Keep decisions first and sort numeric IDs, e.g. d9 before d10, then c2 before c10.
    fn order(&self) -> (u8, usize, &'a str) {
        match self {
            Self::Decision(id, _) => (0, id.len(), id),
            Self::Review(id, _) => (1, id.len(), id),
            Self::Drafts(id) => (2, id.len(), id),
        }
    }
}

/// One tab per source N, e.g. two open questions and one review produce a count of three.
pub(super) struct ReplyTab<'a> {
    /// Workflow node that owns the reply.
    requirement: &'a NmkRequirement,
    /// The first actionable item in the current ordering.
    first: ReplyItem<'a>,
    /// Total actionable items belonging to this N.
    count: usize,
}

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
}

/// Read the current actionable entries, e.g. accepting or returning a review removes that round.
fn pending_items(state: &NmkState) -> impl Iterator<Item = (&str, ReplyItem<'_>)> {
    state
        .decisions
        .iter()
        .filter(|(_, decision)| state.decision_pending(decision))
        .map(|(id, decision)| {
            (
                decision.source_n.as_str(),
                ReplyItem::Decision(id, decision),
            )
        })
        .chain(state.changes.iter().filter_map(|(id, change)| {
            let review = change.pending_review()?;
            Some((change.source_n.as_str(), ReplyItem::Review(id, review)))
        }))
        .chain(
            state
                .drafts
                .iter()
                .flat_map(|(id, rows)| rows.iter().map(|_| (id.as_str(), ReplyItem::Drafts(id)))),
        )
}

/// Return actionable tabs in workflow order. Example: d9 is shown before d10 for the same N.
pub(super) fn pending_tabs<'a>(
    state: &'a NmkState,
    requirements: &'a [NmkRequirement],
) -> Vec<ReplyTab<'a>> {
    let mut pending = BTreeMap::new();
    for (source, item) in pending_items(state) {
        let (first, count) = pending.entry(source).or_insert((item, 0));
        *count += 1;
        if item.order() < first.order() {
            *first = item;
        }
    }
    if pending.is_empty() {
        return Vec::new();
    }
    requirements
        .iter()
        .filter_map(|requirement| {
            let (first, count) = pending.remove(requirement.id.as_str())?;
            Some(ReplyTab {
                requirement,
                first,
                count,
            })
        })
        .collect()
}

/// Check a selected N before forwarding input, e.g. the final answer removes keyboard ownership.
pub(super) fn has_pending(state: &NmkState, id: &str) -> bool {
    pending_items(state).any(|(source, _)| source == id)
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
        let title = match &tab.first {
            ReplyItem::Drafts(_) => return,
            ReplyItem::Decision(id, decision) => {
                let first_line = decision.question.lines().next().unwrap_or_default();
                format!("{id}  {first_line}")
            }
            ReplyItem::Review(id, review) => {
                let label = match language {
                    AppLanguage::English => "Review",
                    AppLanguage::Chinese => "待验收",
                    AppLanguage::Japanese => "検収待ち",
                };
                let first_line = review.summary.lines().next().unwrap_or_default();
                format!("{label}  {id}/{}  {first_line}", review.round)
            }
        };
        draw_text(frame, area, &title, GOLD, SURFACE);
    }
}

/// Show current draft details above the N terminal and reserve the painted rows.
pub(super) fn draw_drafts(
    frame: &mut [RenderLine],
    area: TuiRect,
    drafts: &[crate::gui::app::app_nmk_draft::Draft],
    discard: &mut Vec<(TuiRect, u64)>,
) -> u16 {
    if drafts.is_empty() || area.height < 3 {
        return 0;
    }
    let width = area.height.saturating_sub(2).min(drafts.len() as u16 + 1);
    draw_text(
        frame,
        TuiRect::new(area.x, area.y, area.width, 1),
        &format!("待发出 · 输入 done 发出 {} 项", drafts.len()),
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
    ) -> TuiRect {
        let width = (area.width / 4).clamp(16, 42).min(area.width / 2);
        self.rect = TuiRect::new(area.x, area.y + 1, width, area.height.saturating_sub(1));
        self.count = tabs.len();
        self.hits.clear();
        let page = usize::from(self.rect.height.saturating_sub(1));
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
            AppLanguage::Chinese => "待回复",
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
            let line = TuiRect::new(self.rect.x, self.rect.y + 1 + row as u16, width, 1);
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
            self.hits.push(tab.requirement.id.clone());
        }
        let split = self.rect.right();
        let body = TuiRect::new(
            split + 1,
            self.rect.y,
            area.width.saturating_sub(width + 1),
            self.rect.height,
        );
        if !body.is_empty() {
            for y in self.rect.y..self.rect.bottom() {
                draw_text(frame, TuiRect::new(split, y, 1, 1), "│", MUTED, SURFACE);
            }
        }
        body
    }

    /// Resolve a visible tab. Example: first row click -> its source N ID.
    pub(super) fn node_at(&self, x: u16, y: u16) -> Option<&str> {
        self.rect.contains(x, y).then_some(())?;
        let index = y.checked_sub(self.rect.y + 1)?;
        self.hits.get(usize::from(index)).map(String::as_str)
    }

    /// Handle wheel scrolling over the tabs. Example: scroll down to the last source N.
    pub(super) fn scroll(&mut self, event: MouseEvent) -> bool {
        if !self.rect.contains(event.column, event.row) {
            return false;
        }
        match event.kind {
            MouseEventKind::ScrollUp => self.offset = self.offset.saturating_sub(1),
            MouseEventKind::ScrollDown => {
                let page = usize::from(self.rect.height.saturating_sub(1));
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
