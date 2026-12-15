//! Finder-style Workflow navigation for NMK.

use super::*;

use gsdv_core::nmk_canvas::Graph;
use std::collections::BTreeMap;

/// Maximum width of a workflow column, including its divider.
const MAX_COLUMN_WIDTH: u16 = 26;

/// Cells a row title keeps before marks (交接, 已阻塞, 协同 …) take the rest, e.g. 「task-due」
/// stays whole next to 「交接」 (O-56). Shorter titles keep their own width.
const TITLE_MIN_WIDTH: usize = 10;

/// Sibling rows and the width of the longest entry, e.g. a column of short project names.
#[derive(Default)]
struct Siblings {
    /// Row indices in workflow order.
    rows: Vec<usize>,
    /// Natural width in terminal cells before applying the window budget.
    width: usize,
}

/// The selected path and scroll positions in the Workflow columns.
#[derive(Default)]
pub(super) struct Columns {
    /// One selected requirement per visible hierarchy level.
    path: Vec<usize>,
    /// Independent scroll positions for sibling lists.
    offsets: Vec<usize>,
    /// Children indexed by parent, with None representing repositories.
    children: BTreeMap<Option<usize>, Siblings>,
    /// Open hierarchy selector, e.g. 1 for the Project dropdown.
    pub(super) picker: Option<usize>,
    /// Column hit regions from the last frame, including empty space.
    painted: Vec<(TuiRect, usize)>,
    /// Whether a frame painted an active title's color wave; the graph resets it per frame.
    pub(super) shimmering: bool,
}

impl Columns {
    /// The selected path, one row index per level, e.g. [orbit-web, its project, a task].
    pub(super) fn path(&self) -> &[usize] {
        &self.path
    }

    /// Index the loaded hierarchy and restore the most specific surviving selection.
    /// Example: if a selected step is removed, select its task.
    pub(super) fn sync(&mut self, previous: &[Node], graph: &Graph) {
        let saved = self
            .path
            .iter()
            .rev()
            .filter_map(|&index| previous.get(index));
        let next = saved
            .filter_map(|node| graph.nodes.iter().position(|current| current.id == node.id))
            .next()
            .or_else(|| graph.demands.clone().next());
        self.children.clear();
        for index in graph.demands.clone() {
            let node = &graph.nodes[index];
            let siblings = self.children.entry(node.parent).or_default();
            siblings.rows.push(index);
            let badges = row_badges(node, false).iter().filter(|b| b.0).count();
            let width = 1 + display_width(row_label(node)) + 2;
            // Use the column's existing width budget when a prerequisite, a coordination badge
            // or a handoff needs a visible label.
            if !node.blocked.is_empty()
                || node.is_step && node.rechecking
                || node.coord.is_some()
                || node.handoff
            {
                siblings.width = usize::from(MAX_COLUMN_WIDTH - 1);
            } else {
                siblings.width = siblings.width.max(width + 2 * badges);
            }
        }
        self.path.clear();
        if let Some(index) = next {
            self.select(&graph.nodes, index);
        }
    }

    /// Select one requirement and derive its ancestors from Workflow. Example: Step -> Repo / Project / Task / Step.
    pub(super) fn select(&mut self, nodes: &[Node], index: usize) {
        let mut next = Vec::with_capacity(nodes[index].depth + 1);
        let mut cursor = Some(index);
        while let Some(current) = cursor {
            next.push(current);
            cursor = nodes[current].parent;
        }
        next.reverse();
        let shared = self
            .path
            .iter()
            .zip(&next)
            .take_while(|(a, b)| a == b)
            .count();
        self.offsets.truncate(shared + 1);
        self.path = next;
    }

    /// Return the siblings of a requirement. Example: a task maps to all tasks of its project.
    pub(super) fn rows(&self, parent: Option<usize>) -> &[usize] {
        self.children
            .get(&parent)
            .map(|siblings| siblings.rows.as_slice())
            .unwrap_or_default()
    }

    /// Read the current leaf or branch. Example: selecting App foundation opens its Step column.
    pub(super) fn selected(&self) -> Option<usize> {
        self.path.last().copied()
    }

    /// Scroll only the column under the mouse. Example: scroll Task without shifting Step.
    pub(super) fn scroll(&mut self, x: u16, y: u16, up: bool) -> bool {
        let Some((_, level)) = self.painted.iter().find(|(rect, _)| rect.contains(x, y)) else {
            return false;
        };
        let offset = &mut self.offsets[*level];
        *offset = if up {
            offset.saturating_sub(3)
        } else {
            offset.saturating_add(3)
        };
        true
    }

    /// Paint the selected path and return the right work pane. Example: narrow windows retain the deepest columns.
    /// `not_ready` marks a row whose N never connected or failed to start (O-55).
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        nodes: &[Node],
        language: AppLanguage,
        active_agent: Option<&str>,
        cursor: usize,
        follow_cursor: bool,
        shimmer_frame: usize,
        active_titles: &std::collections::BTreeSet<&str>,
        not_ready: &dyn Fn(&str) -> bool,
        hits: &mut Vec<(TuiRect, Hit)>,
    ) -> TuiRect {
        self.painted.clear();
        if area.is_empty() {
            return area;
        }
        let mut path = self.path.clone();
        while path.len() < 3 {
            let Some(&child) = self.rows(path.last().copied()).first() else {
                break;
            };
            path.push(child);
        }
        let count = path.len().max(4);
        self.offsets.resize(count, 0);
        let mut top = TuiRect::new(area.x, area.y, area.width, 1);
        // Marks of the Repo / Project titles go after the whole bar, so the pickers stay in
        // place on a narrow pane; the picker lists repeat them in full.
        let mut marks = Vec::new();
        for level in 0..2 {
            let Some(&index) = path.get(level) else { break };
            // Level 0 is the repository: a nested one is named after the icon, e.g.
            // "[ ▤ ] orbit-api"; the root repository of a single-repo workspace keeps the icon.
            let text = if level == 0 && nodes[index].label == gsdv_core::nmk_canvas::ROOT_FILE {
                "[ ▤ ]".to_owned()
            } else if level == 0 {
                format!("[ ▤ ] {}", row_label(&nodes[index]))
            } else {
                row_label(&nodes[index]).to_owned()
            };
            let text = text.as_str();
            let title_area = TuiRect::new(top.x, top.y, top.width.saturating_sub(5), 1);
            let width = if active_titles.contains(nodes[index].id.as_str()) {
                self.shimmering = true;
                active_title(frame, title_area, text, ACTIVE, false, shimmer_frame)
            } else {
                print(frame, title_area, text, TEXT, ACTIVE, false)
            };
            hits.push((TuiRect::new(top.x, top.y, width, 1), Hit::Preview(index)));
            top = after(top, width);
            if not_ready(&nodes[index].id) {
                let mark = gsdv_core::i18n::text(language, "Not ready");
                marks.push((format!(" {mark}"), GOLD));
            }
            marks.extend(title_badges(&nodes[index], language));
            if level == 1 || self.rows(None).len() > 1 {
                let w = print(frame, top, "▾", MUTED, ACTIVE, false);
                hits.push((TuiRect::new(top.x, top.y, w, 1), Hit::Picker(level)));
                top = after(top, w);
            }
            top = after(top, 1);
            let w = print(frame, top, ">_", CYAN, ACTIVE, false);
            hits.push((TuiRect::new(top.x, top.y, w, 1), Hit::Open(index)));
            top = after(top, w + 1);
        }
        for (mark, ink) in marks {
            let w = print(frame, top, mark.trim_start(), ink, ACTIVE, true);
            top = after(top, w + 1);
        }
        let page = usize::from(area.height.saturating_sub(2));
        let mut x = area.x;
        for level in 2..count {
            let title = gsdv_core::i18n::text(language, if level == 2 { "Task" } else { "Step" });
            let parent = path.get(level - 1).copied();
            if parent.is_none() {
                break;
            }
            let siblings = self.children.get(&parent);
            let width = siblings
                .map_or(0, |siblings| siblings.width)
                .max(display_width(title))
                .min(usize::from(
                    (area.width / (count - 2) as u16)
                        .saturating_sub(1)
                        .min(MAX_COLUMN_WIDTH),
                )) as u16;
            let column = TuiRect::new(x, area.y, width, area.height);
            print(
                frame,
                TuiRect::new(x, area.y + 1, width, u16::from(area.height > 1)),
                title,
                MUTED,
                SURFACE,
                true,
            );
            self.painted.push((column, level));
            x = column.right() + 1;
            let rows = siblings
                .map(|siblings| siblings.rows.as_slice())
                .unwrap_or_default();
            let selected = path.get(level).copied();
            let offset = &mut self.offsets[level];
            *offset = (*offset).min(rows.len().saturating_sub(page));
            if follow_cursor
                && let Some(index) = rows
                    .iter()
                    .position(|&row| row == cursor || Some(row) == selected)
            {
                *offset = follow(*offset, index, rows.len(), page.max(1));
            }
            for (row, &index) in rows.iter().skip(*offset).take(page).enumerate() {
                let node = &nodes[index];
                let rect = TuiRect::new(column.x, area.y + row as u16 + 2, column.width, 1);
                let chosen = Some(index) == selected;
                let focused = active_agent == Some(node.id.as_str()) || (chosen && index == cursor);
                let title_active = active_titles.contains(node.id.as_str());
                self.shimmering |= title_active;
                let open = draw_row(
                    frame,
                    rect,
                    node,
                    chosen,
                    focused,
                    language,
                    shimmer_frame,
                    title_active,
                    not_ready(&node.id),
                );
                hits.push((rect, Hit::Preview(index)));
                if let Some(button) = open {
                    hits.push((button, Hit::Open(index)));
                }
            }
        }
        if let Some(level) = self.picker {
            let parent = level.checked_sub(1).and_then(|l| path.get(l)).copied();
            let options = self.rows(parent);
            let height = area.height.saturating_sub(1);
            let offset = self.offsets[level].min(options.len().saturating_sub(usize::from(height)));
            let popup = TuiRect::new(
                area.x,
                area.y + 1,
                area.width,
                height.min(options.len() as u16),
            );
            for (row, &idx) in options
                .iter()
                .skip(offset)
                .take(usize::from(height))
                .enumerate()
            {
                let line = TuiRect::new(popup.x, popup.y + row as u16, popup.width, 1);
                termframe::frame::fill(frame, line, termframe::Style::new().bg(ACTIVE));
                let mut next = after(
                    line,
                    print(frame, line, row_label(&nodes[idx]), TEXT, ACTIVE, false),
                );
                for (badge, ink) in title_badges(&nodes[idx], language) {
                    next = after(next, print(frame, next, &badge, ink, ACTIVE, true));
                }
                hits.push((line, Hit::Preview(idx)));
            }
            self.painted.insert(0, (popup, level));
        }
        after(area, x - area.x)
    }
}

/// Marks on a Repo / Project title in the top bar and its picker: 「交接」 and, for a
/// repository, 「未定默认分支」. Example: orbit-cli with a handoff -> [" 交接"].
fn title_badges(node: &Node, language: AppLanguage) -> Vec<(String, (u8, u8, u8))> {
    let mut badges = Vec::new();
    if node.handoff {
        badges.push((
            format!(" {}", gsdv_core::i18n::text(language, "Handoff")),
            CYAN,
        ));
    }
    if node.branch_unknown {
        badges.push((
            format!(" {}", gsdv_core::i18n::text(language, "No default branch")),
            GOLD,
        ));
    }
    badges
}

/// Resolve the visible row title, e.g. root.md -> Root.
fn row_label(node: &Node) -> &str {
    if node.label == gsdv_core::nmk_canvas::ROOT_FILE {
        gsdv_core::nmk_model::ROOT_LABEL
    } else {
        &node.label
    }
}

/// Choose visible badges, e.g. a collapsed task shows a descendant's pending review.
fn row_badges(node: &Node, chosen: bool) -> [(bool, &'static str, (u8, u8, u8)); 3] {
    [
        (
            node.questions > 0 || !chosen && node.descendant_questions > 0,
            " !",
            GOLD,
        ),
        (
            node.reviews > 0 || !chosen && node.descendant_reviews > 0,
            " ↺",
            CYAN,
        ),
        (node.completed, " ✓", GOLD),
    ]
}

/// Paint the row and return its Agent hit target, e.g. `Review >_`; a row whose N is not ready
/// reads `routes >_ 未就绪` in gold, or `routes >_ ⚠` when narrow (O-55).
fn draw_row(
    frame: &mut [RenderLine],
    rect: TuiRect,
    node: &Node,
    chosen: bool,
    focused: bool,
    language: AppLanguage,
    shimmer_frame: usize,
    title_active: bool,
    not_ready: bool,
) -> Option<TuiRect> {
    let bg = if focused {
        ACTIVE
    } else if chosen {
        (28, 37, 50)
    } else {
        SURFACE
    };
    termframe::frame::fill(frame, rect, termframe::Style::new().bg(bg));
    let content = rect;
    let action = ">_";
    let action_width = display_width(action) as u16;
    let badges = row_badges(node, chosen);
    // Leave room for the action and at least the first wide title character before assigning badges.
    let mut title_area = content;
    title_area.width = title_area.width.saturating_sub(action_width + 1);
    let title_width = display_width(row_label(node));
    // Columns left for the title once a label is placed, before any badge is reserved.
    let spare = usize::from(title_area.width).saturating_sub(title_width);
    // First claim on the row: the N cannot work until the user looks at it. The word only when
    // the whole title still fits, else ⚠ as long as 4 title cells stay: a title cut to 「删除」
    // could be any of its siblings.
    let unready = not_ready
        .then(|| format!(" {}", gsdv_core::i18n::text(language, "Not ready")))
        .and_then(|full| {
            let (mark, keep) = if display_width(&full) <= spare {
                (full, title_width)
            } else {
                (" ⚠".to_owned(), title_width.min(4))
            };
            let width = display_width(&mark);
            (usize::from(title_area.width) >= width + keep).then(|| {
                title_area.width -= width as u16;
                mark
            })
        });
    // The other marks leave the title at least TITLE_MIN_WIDTH cells (O-56: 「task-」「versi」
    // next to 交接 / 已阻塞 could not tell task-due from tasks): each falls back to its short
    // form, then gives way.
    let mut suffix_budget = title_area
        .width
        .saturating_sub(title_width.min(TITLE_MIN_WIDTH) as u16);
    let mut reserve = |text: &str| {
        let width = display_width(text);
        if width > usize::from(suffix_budget) {
            return false;
        }
        suffix_budget -= width as u16;
        title_area.width -= width as u16;
        true
    };
    let recheck = (node.is_step && node.rechecking)
        .then(|| {
            let text = format!(" {}", gsdv_core::i18n::text(language, "Merge recheck"));
            if reserve(&text) {
                Some(text)
            } else {
                reserve(" ⟳").then(|| " ⟳".to_owned())
            }
        })
        .flatten();
    // 「已授权 · 待提交」: the step waits for its N to use the user's submit permission (O-46).
    let granted = node
        .granted
        .then(|| format!(" {}", gsdv_core::i18n::text(language, "Submit granted")))
        .and_then(|full| {
            if reserve(&full) {
                Some(full)
            } else {
                reserve(" ⇡").then(|| " ⇡".to_owned())
            }
        });
    let blocked = if node.blocked.is_empty() {
        None
    } else {
        let full = format!(
            " {} {}",
            gsdv_core::i18n::text(language, "Blocked"),
            node.blocked
        );
        if reserve(&full) {
            Some(full)
        } else {
            let short = format!(" ×{}", node.blocked);
            if reserve(&short) {
                Some(short)
            } else {
                reserve(" ×").then(|| " ×".to_owned())
            }
        }
    };
    // 「交接」 first: it asks the user to open this N.
    let handoff = node
        .handoff
        .then(|| format!(" {}", gsdv_core::i18n::text(language, "Handoff")))
        .and_then(|full| {
            if reserve(&full) {
                Some(full)
            } else {
                reserve(" ⇢").then(|| " ⇢".to_owned())
            }
        });
    // Full "协同 1/2 · 阻塞 1", then without the blocked count (the color still tells), then ⋈1/2.
    let coord = node.coord.and_then(|coord| {
        let full = format!(" {}", gsdv_core::nmk_canvas::coord_label(coord, language));
        let medium = format!(
            " {}",
            gsdv_core::nmk_canvas::coord_label(
                gsdv_core::workspace::nmk::coord::Coord {
                    blocked: 0,
                    ..coord
                },
                language
            )
        );
        let short = format!(" ⋈{}/{}", coord.done, coord.total);
        [full, medium, short].into_iter().find(|text| reserve(text))
    });
    let badges = badges.map(|(show, text, ink)| (show && reserve(text), text, ink));
    let width = if title_active {
        active_title(
            frame,
            title_area,
            row_label(node),
            bg,
            focused,
            shimmer_frame,
        )
    } else {
        print(frame, title_area, row_label(node), TEXT, bg, focused)
    };
    let action_area = after(content, width + u16::from(width > 0));
    let width = print(frame, action_area, action, CYAN, bg, node.is_step);
    let button = (width > 0).then(|| TuiRect::new(action_area.x, action_area.y, width, 1));
    let mut next = after(action_area, width);
    if let Some(unready) = unready {
        let width = print(frame, next, &unready, GOLD, bg, true);
        next = after(next, width);
    }
    if let Some(recheck) = recheck {
        let width = print(frame, next, &recheck, CYAN, bg, true);
        next = after(next, width);
    }
    if let Some(granted) = granted {
        let width = print(frame, next, &granted, CYAN, bg, false);
        next = after(next, width);
    }
    if let Some(blocked) = blocked {
        let width = print(frame, next, &blocked, GOLD, bg, true);
        next = after(next, width);
    }
    if let Some(handoff) = handoff {
        let width = print(frame, next, &handoff, CYAN, bg, true);
        next = after(next, width);
    }
    if let Some(coord) = coord {
        let ink = if node.coord.is_some_and(|coord| coord.blocked > 0) {
            GOLD
        } else {
            MUTED
        };
        let width = print(frame, next, &coord, ink, bg, false);
        next = after(next, width);
    }
    for (show, text, ink) in badges {
        if show {
            let width = print(frame, next, text, ink, bg, false);
            next = after(next, width);
        }
    }
    button
}

/// Paint a moving color wave across visible title cells, e.g. a folded Task during its Step's recheck.
/// `tick` is the shimmer clock (one cell per tick, 24 ticks a cycle), e.g. tick 1 -> the wave moves one cell.
fn active_title(
    frame: &mut [RenderLine],
    area: TuiRect,
    title: &str,
    bg: (u8, u8, u8),
    bold: bool,
    tick: usize,
) -> u16 {
    let title = clip_text_to(title, usize::from(area.width));
    let mut start = 0;
    let mut offset = 0;
    // Keep zero-width marks attached to the preceding character when applying color.
    for end in title
        .char_indices()
        .skip(1)
        .filter_map(|(i, ch)| {
            (unicode_width::UnicodeWidthChar::width(ch).unwrap_or(0) > 0).then_some(i)
        })
        .chain(std::iter::once(title.len()))
    {
        let phase = (usize::from(offset) + 24 - tick % 24) % 24;
        let palette = [CYAN, (160, 148, 255), (255, 155, 192), GOLD];
        let a = palette[phase / 6];
        let b = palette[(phase / 6 + 1) % palette.len()];
        let blend =
            |x, y| ((usize::from(x) * (6 - phase % 6) + usize::from(y) * (phase % 6)) / 6) as u8;
        offset += print(
            frame,
            after(area, offset),
            &title[start..end],
            (blend(a.0, b.0), blend(a.1, b.1), blend(a.2, b.2)),
            bg,
            bold,
        );
        start = end;
    }
    offset
}
