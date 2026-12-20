//! The tree's rows in their cells: indent, fold marker, ID and title, `>_`, marks, `[改]` on
//! the selected row and the right-aligned status; then the 「改」 input row. Narrow, titles are
//! cut with "…" and a status shows only beside a whole title; widened, both fit.

use super::*;
use gsdv_core::nmk_tree::{Level, StatusKind};

/// Ink of a status. Example: Moving ("K13 开发中") -> cyan; Waiting -> gold.
fn ink(kind: StatusKind) -> (u8, u8, u8) {
    match kind {
        StatusKind::Moving => CYAN,
        StatusKind::Waiting => GOLD,
        StatusKind::Landed => MUTED,
    }
}

/// Cells of indent per level.
const INDENT: u16 = 2;

/// Fewest title cells a widened row keeps before its status, e.g. "Delet…".
const MIN_TITLE: usize = 6;

/// Fewest cells a cut status keeps, e.g. "暂停：sv…".
const MIN_STATUS: usize = 8;

/// Background of the selected row while the tree does not have the keyboard.
const CHOSEN: (u8, u8, u8) = (28, 37, 50);

/// What a paint needs besides the model.
pub(in crate::nmk_graph) struct Ctx<'a> {
    /// Interface language.
    pub language: AppLanguage,
    /// Shimmer clock tick.
    pub tick: usize,
    /// Node IDs whose title shimmers (their N is in a turn), e.g. {"n-i-search"}.
    pub active_titles: &'a std::collections::BTreeSet<&'a str>,
    /// Whether a node's N never connected or failed to start (O-55).
    pub not_ready: &'a dyn Fn(&str) -> bool,
}

/// One row's texts before layout.
struct Texts {
    /// Fold marker or `↗`, e.g. "▾".
    marker: &'static str,
    /// ID, e.g. "t001", "[ ▤ ]" or "svc-b#bbbbbb".
    id: String,
    /// Title, e.g. "fav".
    title: String,
    /// Marks after `>_`, e.g. " 未就绪", " !".
    marks: String,
    /// The right-aligned in-flight count and status, e.g. "(3) K13 开发中".
    right: Option<(String, (u8, u8, u8))>,
}

impl Tree {
    /// Lay out and record the shown rows in `area` (the narrow column, or widened when the tree
    /// has the keyboard) with their hits and tips; [`Tree::paint`] draws them. Example: a
    /// focused tree 160 cells wide -> full titles and statuses, a rule on its last row.
    pub(in crate::nmk_graph) fn draw(&mut self, area: TuiRect, ctx: &Ctx<'_>) {
        self.rect = area;
        self.hits.clear();
        self.tips.clear();
        self.caret = None;
        self.shimmering = false;
        self.paint.begin(ctx.tick);
        if area.is_empty() {
            return;
        }
        self.paint.fill(area, SURFACE);
        let mut rows = area.height;
        // Widened over the center: a rule closes it off from the center below.
        if self.focused && rows > 1 {
            rows -= 1;
            let rule = TuiRect::new(area.x, area.y + rows, area.width, 1);
            let line = "─".repeat(usize::from(area.width));
            self.paint.text(rule, &line, MUTED, SURFACE, false, false);
        }
        let input = self.edit.is_some() && rows > 1;
        if input {
            rows -= 1;
        }
        let page = usize::from(rows).max(1);
        let count = self.visible.len();
        if self.follow
            && let Some(row) = self
                .selected
                .and_then(|item| self.visible.iter().position(|&shown| shown == item))
        {
            self.offset = follow(self.offset, row, count, page);
        }
        self.follow = false;
        self.offset = self.offset.min(count.saturating_sub(page));
        let shown: Vec<usize> = self
            .visible
            .iter()
            .skip(self.offset)
            .take(usize::from(rows))
            .copied()
            .collect();
        let now = gsdv_core::file_sink::now_ms();
        for (at, item) in shown.into_iter().enumerate() {
            let line = TuiRect::new(area.x, area.y + at as u16, area.width, 1);
            self.draw_row(line, item, ctx, now);
        }
        if input {
            self.draw_input(TuiRect::new(area.x, area.y + rows, area.width, 1), ctx);
        }
    }

    /// The texts of one row. Example: a folded task with three steps in flight ->
    /// ("▸", "t001", "fav", "", "(3) K13 开发中").
    fn texts(&self, at: usize, ctx: &Ctx<'_>, now: u64) -> Texts {
        let row = &self.rows[at];
        let open = self.open(at);
        let folded = row.reference || (row.branch && !open);
        let id = if row.reference {
            row.id.clone()
        } else if row.level == Level::Repo {
            // A repository: the icon, then its name as the title.
            "[ ▤ ]".to_owned()
        } else {
            row.short.clone()
        };
        let mut marks = String::new();
        if !row.reference && (ctx.not_ready)(&row.node) {
            marks.push(' ');
            marks.push_str(gsdv_core::i18n::text(ctx.language, "Not ready"));
        }
        if row.questions > 0 || folded && row.questions_below > 0 {
            marks.push_str(" !");
        }
        let status = if folded {
            row.folded_status()
        } else if row.level == Level::Step || row.in_flight_own {
            row.status.as_ref()
        } else {
            None
        };
        let count = (folded && row.level != Level::Step && row.in_flight > 0)
            .then(|| format!("({})", row.in_flight));
        let line = status.map(|status| (status.line(ctx.language, now), ink(status.kind)));
        let right = match (count, line) {
            (Some(count), Some((text, ink))) => Some((format!("{count} {text}"), ink)),
            (Some(count), None) => Some((count, MUTED)),
            (None, line) => line,
        };
        Texts {
            marker: if row.reference {
                "↗"
            } else if row.branch && open {
                "▾"
            } else if row.branch {
                "▸"
            } else {
                " "
            },
            id,
            title: row.title.clone(),
            marks,
            right,
        }
    }

    /// Record one row: the whole row opens its document, ▸ / ▾ folds, `>_` opens the owner N,
    /// `[改]` (selected row only) opens the input. Example: "  ▾ t001 fav >_ [改]   (1) 等 c40".
    fn draw_row(&mut self, line: TuiRect, item: usize, ctx: &Ctx<'_>, now: u64) {
        let texts = self.texts(item, ctx, now);
        let (depth, reference, branch, repo) = {
            let row = &self.rows[item];
            (
                row.depth,
                row.reference,
                row.branch,
                row.level == Level::Repo,
            )
        };
        let selected = self.selected == Some(item);
        let bg = match (selected, self.focused) {
            (true, true) => ACTIVE,
            (true, false) => CHOSEN,
            _ => SURFACE,
        };
        self.paint.fill(line, bg);
        self.hits.push((line, TreeHit::Row(item)));
        let change = if selected {
            format!(" {}", gsdv_core::i18n::text(ctx.language, "[Change]"))
        } else {
            String::new()
        };
        let indent = (depth as u16).saturating_mul(INDENT).min(line.width);
        let room = usize::from(line.width - indent);
        let gap = usize::from(!texts.id.is_empty() && !texts.title.is_empty());
        let fixed = 2
            + display_width(&texts.id)
            + gap
            + 3
            + display_width(&texts.marks)
            + display_width(&change);
        let title_width = display_width(&texts.title);
        // A status shows beside a whole title; widened, it may cut the title down to MIN_TITLE.
        // A long status (a held reason) is cut with "…" to what is left, at least MIN_STATUS.
        let keep = if self.focused {
            title_width.min(MIN_TITLE)
        } else {
            title_width
        };
        let spare = room.saturating_sub(fixed + keep + 1);
        let right = texts.right.as_ref().and_then(|(text, ink)| {
            if display_width(text) <= spare {
                Some((text.clone(), *ink))
            } else if spare >= MIN_STATUS {
                Some((format!("{}…", clip_text_to(text, spare - 1)), *ink))
            } else {
                None
            }
        });
        let right_width = right.as_ref().map_or(0, |(text, _)| display_width(text));
        let title_room = room
            .saturating_sub(fixed)
            .saturating_sub(if right.is_some() { right_width + 1 } else { 0 });
        let title = if title_width <= title_room {
            texts.title.clone()
        } else if title_room == 0 {
            String::new()
        } else {
            format!("{}…", clip_text_to(&texts.title, title_room - 1))
        };
        let cut = title_width > title_room
            || texts.right.as_ref().map(|(text, _)| text) != right.as_ref().map(|(text, _)| text);
        let mut next = after(line, indent);
        let marker_ink = if reference { CYAN } else { MUTED };
        let w = self
            .paint
            .text(next, texts.marker, marker_ink, bg, false, false);
        if branch && !reference && w > 0 {
            self.hits.push((
                TuiRect::new(next.x, next.y, 2.min(next.width), 1),
                TreeHit::Toggle(item),
            ));
        }
        next = after(next, 2);
        let id_ink = if repo && !reference { TEXT } else { MUTED };
        let w = self.paint.text(next, &texts.id, id_ink, bg, false, false);
        next = after(next, w + gap as u16);
        let shimmer = ctx.active_titles.contains(self.rows[item].node.as_str());
        self.shimmering |= shimmer;
        let w = self
            .paint
            .text(next, &title, TEXT, bg, selected && self.focused, shimmer);
        next = after(next, w);
        let w = self.paint.text(next, " >_", CYAN, bg, false, false);
        if w == 3 {
            self.hits
                .push((TuiRect::new(next.x + 1, next.y, 2, 1), TreeHit::Owner(item)));
        }
        next = after(next, w);
        let w = self.paint.text(next, &texts.marks, GOLD, bg, true, false);
        next = after(next, w);
        if selected {
            let w = self.paint.text(next, &change, CYAN, bg, false, false);
            if w > 1 {
                self.hits.push((
                    TuiRect::new(next.x + 1, next.y, w - 1, 1),
                    TreeHit::Change(item),
                ));
            }
        }
        if let Some((text, ink)) = &right {
            let width = right_width as u16;
            let at = TuiRect::new(line.right() - width, line.y, width, 1);
            self.paint.text(at, text, *ink, bg, false, false);
        }
        if cut {
            let mut tip = format!("{} {}", texts.id, texts.title).trim().to_owned();
            if let Some((text, _)) = &texts.right {
                tip.push_str("  ");
                tip.push_str(text);
            }
            self.tips.push((line, tip));
        }
    }

    /// Record the 「改」 input: "对 <ID 标题> 说：" and the typed text (its end kept when long),
    /// with the text cursor after it. Example: "对 t001 fav 说：先做后端▏".
    fn draw_input(&mut self, line: TuiRect, ctx: &Ctx<'_>) {
        let Some(at) = self.selected else {
            return;
        };
        let row = &self.rows[at];
        let name = format!("{} {}", row.id, row.title);
        let prompt =
            gsdv_core::i18n::text_with_arg(ctx.language, "Tell {node}: ", "{node}", name.trim());
        self.paint.fill(line, ACTIVE);
        let w = self.paint.text(line, &prompt, MUTED, ACTIVE, true, false);
        let rest = after(line, w);
        let text = self.edit.clone().unwrap_or_default();
        let room = usize::from(rest.width.saturating_sub(1));
        // Keep the end of a long text: the cursor is there.
        let mut start = 0;
        while display_width(&text[start..]) > room {
            start += text[start..].chars().next().map_or(1, char::len_utf8);
        }
        let w = self
            .paint
            .text(rest, &text[start..], TEXT, ACTIVE, false, false);
        self.caret = Some((rest.x + w, line.y));
    }
}
