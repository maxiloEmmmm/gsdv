//! What an N is waiting on, above its terminal in either NMK pane (the reply pane or the upper
//! one, whatever way it was opened): its holds and its drafts in one panel with a background of
//! its own and a rule below, so it never reads as terminal output. The panel takes at most half
//! of the pane, but its headings and first items always show; the terminal gets the rest.

use super::*;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use nmk_replies::{GOLD, MUTED, TEXT, draw_text};

/// Panel background, apart from the terminal's.
const PANEL: (u8, u8, u8) = (24, 31, 42);
/// The rule closing the panel.
const RULE: (u8, u8, u8) = (61, 74, 92);
/// Terminal-side background under the rule.
const SURFACE: (u8, u8, u8) = (11, 16, 22);
/// Rows each section keeps however small the pane: its heading and its first item.
const SECTION_MIN: u16 = 2;

/// Click targets of the painted panel.
#[derive(Default)]
pub(super) struct PanelHits {
    /// `[×]` buttons: the N owning the draft, and the draft it discards.
    pub(super) discard: Vec<(TuiRect, String, u64)>,
    /// Draft rows and the draft each expands or collapses.
    pub(super) toggle: Vec<(TuiRect, u64)>,
    /// Painted [Continue] controls of holds: (rect, change, item ID).
    pub(super) resume: Vec<(TuiRect, String, u64)>,
}

/// One painted row of a section.
struct Row {
    /// Text after the left edge.
    text: String,
    /// Ink of the text.
    ink: (u8, u8, u8),
    /// The draft this row belongs to, for clicks.
    draft: Option<u64>,
    /// A right-aligned control on this row: its label and what a click does.
    button: Option<(String, Button)>,
}

/// What a row's right-aligned control does.
enum Button {
    /// Discard this draft.
    Discard(u64),
    /// Retry this hold: (change, item ID).
    Resume(String, u64),
}

/// The note for N `id`'s pane title row while it has drafts.
/// Example: two drafts in Chinese -> Some("待发出 2 项 · 输入 done"); none -> None.
pub(super) fn title_hint(state: &NmkState, id: &str, language: AppLanguage) -> Option<String> {
    let count = state.drafts.get(id).map_or(0, Vec::len);
    (count > 0).then(|| gsdv_core::nmk_replies::pending_hint(count, language))
}

/// Paint N `id`'s holds and drafts at the top of its terminal area `body` and return the rows
/// taken, the rule included; 0 when it has neither. `expanded` are the drafts shown in full.
/// Example: one answer draft in a 60-row pane -> heading, "▸ 1. 回答 d6：…", "↳ … 请求：…" and
/// the rule -> 4.
pub(super) fn draw(
    frame: &mut [RenderLine],
    body: TuiRect,
    language: AppLanguage,
    ledger: (&NmkState, &[NmkRequirement]),
    id: &str,
    expanded: &BTreeSet<u64>,
    hits: &mut PanelHits,
) -> u16 {
    let (state, _) = ledger;
    let holds = hold_rows(state, id, language);
    let drafts = draft_rows(ledger, id, expanded, body.width, language);
    if (holds.is_empty() && drafts.is_empty()) || body.height == 0 || body.width == 0 {
        return 0;
    }
    let sections = [holds, drafts];
    let wanted: Vec<u16> = sections.iter().map(|rows| rows.len() as u16).collect();
    let floor: Vec<u16> = wanted.iter().map(|&rows| rows.min(SECTION_MIN)).collect();
    // Half the pane for the panel, never less than each section's heading and first item; the
    // last row goes to the rule.
    let budget = (body.height / 2)
        .max(floor.iter().sum())
        .min(body.height.saturating_sub(1).max(1));
    // Holds first: they are fewer and each one blocks work.
    let holds_rows = wanted[0].min(budget.saturating_sub(floor[1]).max(floor[0]));
    let drafts_rows = wanted[1].min(budget.saturating_sub(holds_rows));
    let mut y = body.y;
    for (rows, height) in sections.iter().zip([holds_rows, drafts_rows]) {
        let area = TuiRect::new(body.x, y, body.width, height);
        paint_section(frame, area, rows, id, language, hits);
        y += height;
    }
    let used = y - body.y;
    if used < body.height {
        let rule = "─".repeat(usize::from(body.width));
        draw_text(
            frame,
            TuiRect::new(body.x, y, body.width, 1),
            &rule,
            RULE,
            SURFACE,
        );
        return used + 1;
    }
    used
}

/// The hold section of N `id`: heading and one row per hold with [Continue]; empty without holds.
/// Example: c84's land hold -> ["已阻塞 · 点继续或输入 done 重试 1 项", "c84 合入被挡：… [继续]"].
fn hold_rows(state: &NmkState, id: &str, language: AppLanguage) -> Vec<Row> {
    let blocks = gsdv_core::nmk_replies::holds_of(state, id);
    if blocks.is_empty() {
        return Vec::new();
    }
    let button = format!("[{}]", gsdv_core::i18n::text(language, "Continue"));
    let mut rows = vec![heading(gsdv_core::nmk_replies::holds_heading(
        blocks.len(),
        language,
    ))];
    rows.extend(blocks.iter().map(|(change, block)| {
        Row {
            text: block
                .label(change, state)
                .lines()
                .next()
                .unwrap_or_default()
                .to_owned(),
            ink: TEXT,
            draft: None,
            button: Some((
                button.clone(),
                Button::Resume((*change).to_owned(), block.id),
            )),
        }
    }));
    rows
}

/// The draft section of N `id`, numbered in the order its `done` runs them: per draft its
/// summary (action and content first) with `[×]`, then what it answers on a muted `↳` row;
/// an expanded draft adds the whole text behind it, wrapped to `width`. Empty without drafts.
/// Example: an answer to a request -> heading, "▸ 1. 回答 d6：测试机…", "     ↳ 种子 请求：…".
fn draft_rows(
    (state, nodes): (&NmkState, &[NmkRequirement]),
    id: &str,
    expanded: &BTreeSet<u64>,
    width: u16,
    language: AppLanguage,
) -> Vec<Row> {
    let drafts = gsdv_core::nmk_replies::drafts_of(state, id);
    if drafts.is_empty() {
        return Vec::new();
    }
    let text_width = width.saturating_sub(5).max(1);
    let mut rows = vec![heading(gsdv_core::nmk_replies::pending_heading(
        drafts.len(),
        language,
    ))];
    for (number, draft) in drafts.iter().enumerate() {
        let context = draft.action.context(state, nodes);
        let details = draft.action.details(state);
        let open = expanded.contains(&draft.id);
        let marker = match (open, details.is_empty()) {
            (true, _) => "▾",
            (false, false) => "▸",
            (false, true) => " ",
        };
        rows.push(Row {
            text: format!("{marker} {}. {}", number + 1, draft.summary(state, nodes)),
            ink: TEXT,
            draft: Some(draft.id),
            button: Some(("[×]".to_owned(), Button::Discard(draft.id))),
        });
        if let Some(context) = context {
            rows.push(Row {
                text: format!("     ↳ {context}"),
                ink: MUTED,
                draft: Some(draft.id),
                button: None,
            });
        }
        if open {
            rows.extend(
                details
                    .lines()
                    .flat_map(|line| termframe::markdown::wrap_display_text(line, text_width))
                    .map(|line| Row {
                        text: format!("     {line}"),
                        ink: TEXT,
                        draft: Some(draft.id),
                        button: None,
                    }),
            );
        }
    }
    rows
}

/// A gold section heading row. Example: heading("待发出 · 输入 done 执行 1 项").
fn heading(text: String) -> Row {
    Row {
        text,
        ink: GOLD,
        draft: None,
        button: None,
    }
}

/// Paint one section's rows into `area` on the panel background; when they do not fit, the
/// last row says how many are left. Rows of the draft section are recorded for clicks.
/// Example: 5 rows into 3 -> heading, first row, "… 还有 3 行".
fn paint_section(
    frame: &mut [RenderLine],
    area: TuiRect,
    rows: &[Row],
    owner: &str,
    language: AppLanguage,
    hits: &mut PanelHits,
) {
    if area.is_empty() {
        return;
    }
    termframe::frame::fill(frame, area, termframe::Style::new().bg(PANEL));
    let shown = usize::from(area.height);
    let cut = rows.len() > shown;
    for (offset, row) in rows.iter().take(shown).enumerate() {
        let y = area.y + offset as u16;
        if cut && offset + 1 == shown && offset > 1 {
            let more = gsdv_core::i18n::text_with_arg(
                language,
                "… {count} more rows",
                "{count}",
                (rows.len() - offset).to_string(),
            );
            draw_text(
                frame,
                TuiRect::new(area.x, y, area.width, 1),
                &more,
                MUTED,
                PANEL,
            );
            break;
        }
        let button_width = row
            .button
            .as_ref()
            .map_or(0, |(label, _)| termframe::text::display_width(label) as u16);
        let text_width = area
            .width
            .saturating_sub(button_width + u16::from(button_width > 0));
        let text = TuiRect::new(area.x, y, text_width, 1);
        draw_text(frame, text, &row.text, row.ink, PANEL);
        if let Some(draft) = row.draft {
            hits.toggle.push((text, draft));
        }
        if let Some((label, action)) = &row.button
            && area.width > button_width
        {
            let hit = TuiRect::new(area.right() - button_width, y, button_width, 1);
            draw_text(frame, hit, label, GOLD, PANEL);
            match action {
                Button::Discard(draft) => hits.discard.push((hit, owner.to_owned(), *draft)),
                Button::Resume(change, item) => hits.resume.push((hit, change.clone(), *item)),
            }
        }
    }
}
