//! Finder-style Workflow navigation for NMK.

use super::super::column_browser::draw_column_chrome;
use super::*;
use crate::gui::nmk_canvas::Graph;
use std::collections::BTreeMap;

/// The selected path and scroll positions in the Workflow columns.
#[derive(Default)]
pub(super) struct Columns {
    /// One selected requirement per visible hierarchy level.
    path: Vec<usize>,
    /// Independent scroll positions for sibling lists.
    offsets: Vec<usize>,
    /// Children indexed by parent, with None representing repositories.
    children: BTreeMap<Option<usize>, Vec<usize>>,
    /// Column hit regions from the last frame, including empty space.
    painted: Vec<(TuiRect, usize)>,
}

impl Columns {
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
            self.children
                .entry(graph.nodes[index].parent)
                .or_default()
                .push(index);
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
            .map(Vec::as_slice)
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
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        nodes: &[Node],
        active_manager: &str,
        active_agent: Option<&str>,
        cursor: usize,
        follow_cursor: bool,
        activity: &impl Fn(&str) -> Activity,
        hits: &mut Vec<(TuiRect, Hit)>,
    ) -> TuiRect {
        self.painted.clear();
        let count = self.path.len()
            + usize::from(
                self.path
                    .last()
                    .is_none_or(|&index| !self.rows(Some(index)).is_empty()),
            );
        let budget = (area.width / 2).min(area.width.saturating_sub(if active_agent.is_some() {
            60
        } else {
            30
        }));
        let shown = count.min(usize::from(budget / 12)).min(4);
        if shown == 0 {
            return area;
        }
        let first_level = count - shown;
        let column_width = (budget / shown as u16).clamp(12, 26) - 1;
        let page = usize::from(area.height.saturating_sub(1));
        self.offsets.resize(count, 0);
        for (slot, level) in (first_level..count).enumerate() {
            let x = area.x + slot as u16 * (column_width + 1);
            let column = TuiRect::new(x, area.y, column_width, area.height);
            let title = ["Repo", "Project", "Task"]
                .get(level)
                .copied()
                .unwrap_or("Step");
            draw_column_chrome(frame, x, column.width, column.bottom(), title);
            self.painted.push((column, level));
            let parent = level
                .checked_sub(1)
                .and_then(|level| self.path.get(level))
                .copied();
            let rows = self
                .children
                .get(&parent)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let selected = self.path.get(level).copied();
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
                let rect = TuiRect::new(x, area.y + row as u16 + 1, column.width, 1);
                let chosen = Some(index) == selected;
                let focused = active_agent == Some(node.id.as_str()) || (chosen && index == cursor);
                draw_row(
                    frame,
                    rect,
                    node,
                    chosen,
                    focused,
                    active_manager,
                    activity(&node.id),
                );
                hits.push((rect, Hit::Browse(index)));
                if chosen && rect.width > 2 {
                    hits.push((
                        TuiRect::new(rect.right() - 1, rect.y, 1, 1),
                        Hit::Open(index),
                    ));
                }
            }
        }
        after(area, shown as u16 * (column_width + 1))
    }
}

/// Paint an N with its live state, completion, review and manager marker in separate cells.
fn draw_row(
    frame: &mut [RenderLine],
    rect: TuiRect,
    node: &Node,
    chosen: bool,
    focused: bool,
    active: &str,
    activity: Activity,
) {
    let bg = if focused {
        ACTIVE
    } else if chosen {
        (28, 37, 50)
    } else {
        SURFACE
    };
    termframe::frame::fill(frame, rect, termframe::Style::new().bg(bg));
    let (marker, color) = activity;
    print(frame, rect, marker, color, bg, false);
    let manager = (node.manager != active).then(|| node.manager.to_ascii_uppercase());
    let badges = [
        (
            node.questions > 0 || !chosen && node.descendant_questions > 0,
            "!",
            GOLD,
        ),
        (
            node.reviews > 0 || !chosen && node.descendant_reviews > 0,
            "↺",
            CYAN,
        ),
        (node.completed, "✓", GOLD),
    ];
    let mut right = rect.right();
    let mut trailing = |text: &str, ink| {
        let width = display_width(text) as u16;
        if right.saturating_sub(rect.x) >= width + 6 {
            right -= width;
            print(
                frame,
                TuiRect::new(right, rect.y, width, 1),
                text,
                ink,
                bg,
                false,
            );
        }
    };
    if chosen {
        trailing("↵", CYAN);
    } else if node.branch {
        trailing("›", MUTED);
    }
    if let Some(manager) = manager {
        trailing(&format!(" [{manager}] "), MUTED);
    }
    for (visible, badge, ink) in badges {
        if visible {
            trailing(&format!(" {badge}"), ink);
        }
    }
    let label = if node.label == crate::gui::nmk_canvas::ROOT_FILE {
        crate::gui::nmk_model::ROOT_LABEL
    } else {
        &node.label
    };
    print(
        frame,
        TuiRect::new(rect.x + 2, rect.y, right.saturating_sub(rect.x + 2), 1),
        label,
        TEXT,
        bg,
        focused,
    );
}
