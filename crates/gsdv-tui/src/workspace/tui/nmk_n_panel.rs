//! What an N is waiting on, above its terminal in either NMK pane (the reply pane or the upper
//! one, whatever way it was opened): the handoffs it was given, its holds and its drafts in one
//! panel with a background of its own and a rule below, so it never reads as terminal output.
//! The panel is compact: a draft is its title, the N's words for the user (`给你`) and where it
//! comes from; clicking it opens the drafts Live Panel with the whole text. The panel takes at
//! most half of the pane, but each section's first rows always show; the terminal gets the rest.

use super::*;
use gsdv_core::nmk_model::{NmkRequirement, NmkState};
use gsdv_core::nmk_replies::{AwaitingItem, KindText};
use nmk_replies::{GOLD, MUTED, TEXT, draw_text};

/// Panel background, apart from the terminal's.
const PANEL: (u8, u8, u8) = (24, 31, 42);
/// The rule closing the panel.
const RULE: (u8, u8, u8) = (61, 74, 92);
/// Terminal-side background under the rule.
const SURFACE: (u8, u8, u8) = (11, 16, 22);
/// Rows a section with a heading keeps however small the pane: its heading and its first item.
const SECTION_MIN: u16 = 2;

/// Click targets of the painted panel.
#[derive(Default)]
pub(super) struct PanelHits {
    /// `[×]` buttons: the N owning the draft, and the draft it discards.
    pub(super) discard: Vec<(TuiRect, String, u64)>,
    /// Draft rows: the N owning the draft, and the draft whose detail a click opens.
    pub(super) open: Vec<(TuiRect, String, u64)>,
    /// Painted [Continue] controls of holds: (rect, change, item ID).
    pub(super) resume: Vec<(TuiRect, String, u64)>,
}

/// What a row says: plain text, or a line whose kind word takes its kind's color.
enum RowText {
    /// Text drawn in the row's ink, e.g. "c84 合入被挡：…".
    Plain(String),
    /// The kind word in its color, the rest in the row's ink, e.g. "交接" + " Bravo：…".
    Kind(KindText),
}

/// One painted row of a section.
struct Row {
    /// Text after the left edge.
    text: RowText,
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
/// Example: two drafts in Chinese -> Some("待发出 2 项 · 输入 done"), word "待发出"; none -> None.
pub(super) fn title_hint(state: &NmkState, id: &str, language: AppLanguage) -> Option<KindText> {
    let count = state.drafts.get(id).map_or(0, Vec::len);
    (count > 0).then(|| gsdv_core::nmk_replies::pending_hint(count, language))
}

/// Paint N `id`'s handoffs, holds and drafts at the top of its terminal area `body` and return
/// the rows taken, the rule included; 0 when it has none of them.
/// Example: one answer draft in a 60-row pane -> heading, "1. 回答 d6 → 种子", "给你：…",
/// "↳ 来自：种子 请求：…" and the rule -> 5.
pub(super) fn draw(
    frame: &mut [RenderLine],
    body: TuiRect,
    language: AppLanguage,
    ledger: (&NmkState, &[NmkRequirement]),
    id: &str,
    hits: &mut PanelHits,
) -> u16 {
    let (state, nodes) = ledger;
    let sections = [
        handoff_rows(state, nodes, id, language),
        hold_rows(state, id, language),
        draft_rows(ledger, id, language),
    ];
    if sections.iter().all(Vec::is_empty) || body.height == 0 || body.width == 0 {
        return 0;
    }
    // Handoffs have no heading: one row keeps them visible.
    let floors = [1, SECTION_MIN, SECTION_MIN];
    let wanted: Vec<u16> = sections.iter().map(|rows| rows.len() as u16).collect();
    let floor: Vec<u16> = wanted.iter().zip(floors).map(|(&w, f)| w.min(f)).collect();
    // Half the pane for the panel, never less than each section's floor; the last row goes to
    // the rule.
    let budget = (body.height / 2)
        .max(floor.iter().sum())
        .min(body.height.saturating_sub(1).max(1));
    // Every section gets its floor, then what is left goes in order.
    let mut heights = floor.clone();
    let mut left = budget.saturating_sub(floor.iter().sum());
    for (height, want) in heights.iter_mut().zip(&wanted) {
        let more = want.saturating_sub(*height).min(left);
        *height += more;
        left -= more;
    }
    let mut y = body.y;
    for (rows, height) in sections.iter().zip(heights) {
        let height = height.min(body.bottom().saturating_sub(y));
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

/// The handoffs to N `id` awaiting the user's `done`, one row each, no heading: 「交接」 in its
/// color, the rest in TEXT. Example: a handoff from n-ws -> ["交接 导出按钮：背景：…"].
fn handoff_rows(
    state: &NmkState,
    nodes: &[NmkRequirement],
    id: &str,
    language: AppLanguage,
) -> Vec<Row> {
    gsdv_core::nmk_replies::awaiting_user_of(state, id)
        .into_iter()
        .filter(|item| matches!(item, AwaitingItem::Handoff(..)))
        .map(|item| Row {
            text: RowText::Kind(item.reply_line(language, state, nodes)),
            ink: TEXT,
            draft: None,
            button: None,
        })
        .collect()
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
            text: RowText::Plain(
                block
                    .label(change, state)
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .to_owned(),
            ),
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

/// The draft section of N `id`, numbered in the order its `done` runs them: per draft its title
/// (action and receiver) with `[×]`, the N's words for the user, and where it comes from on a
/// muted `↳` row. Empty without drafts.
/// Example: an answer to a request -> heading, "1. 回答 d6 → 种子", "   给你：…", "   ↳ 来自：…".
fn draft_rows(
    (state, nodes): (&NmkState, &[NmkRequirement]),
    id: &str,
    language: AppLanguage,
) -> Vec<Row> {
    let drafts = gsdv_core::nmk_replies::drafts_of(state, id);
    if drafts.is_empty() {
        return Vec::new();
    }
    let mut rows = vec![heading(gsdv_core::nmk_replies::pending_heading(
        drafts.len(),
        language,
    ))];
    for (number, draft) in drafts.iter().enumerate() {
        rows.push(Row {
            text: RowText::Plain(format!("{}. {}", number + 1, draft.title(state, nodes))),
            ink: TEXT,
            draft: Some(draft.id),
            button: Some(("[×]".to_owned(), Button::Discard(draft.id))),
        });
        rows.push(Row {
            text: RowText::Plain(format!("   给你：{}", draft.for_user_text())),
            ink: if draft.for_user.is_some() {
                TEXT
            } else {
                MUTED
            },
            draft: Some(draft.id),
            button: None,
        });
        if let Some(origin) = draft.action.origin(state, nodes) {
            rows.push(Row {
                text: RowText::Plain(format!("   ↳ {origin}")),
                ink: MUTED,
                draft: Some(draft.id),
                button: None,
            });
        }
    }
    rows
}

/// A gold section heading row, its kind word in its color.
/// Example: heading("待发出 · 输入 done 执行 1 项") -> "待发出" violet, the rest gold.
fn heading(text: KindText) -> Row {
    Row {
        text: RowText::Kind(text),
        ink: GOLD,
        draft: None,
        button: None,
    }
}

/// Paint one section's rows into `area` on the panel background; when they do not fit, the
/// last row says how many are left and opens the first draft it hides. Draft rows are recorded
/// for clicks under N `owner`.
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
            let line = TuiRect::new(area.x, y, area.width, 1);
            draw_text(frame, line, &more, MUTED, PANEL);
            if let Some(draft) = rows[offset..].iter().find_map(|row| row.draft) {
                hits.open.push((line, owner.to_owned(), draft));
            }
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
        match &row.text {
            RowText::Plain(line) => draw_text(frame, text, line, row.ink, PANEL),
            RowText::Kind(line) => nmk_kind::draw_line(frame, text, line, row.ink, PANEL, false),
        }
        if let Some(draft) = row.draft {
            hits.open.push((text, owner.to_owned(), draft));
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
