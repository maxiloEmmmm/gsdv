//! Terminal cells for the shared NMK Workflow rows and manager tabs.

use super::*;
use gsdv_core::{nmk_canvas::Graph, nmk_model::NmkEnvironmentPause, nmk_startup::StartupTask};

/// Workspace-wide lines shown above the workers.
pub(super) struct Notices<'a> {
    /// The workspace is paused.
    pub(super) pause: Option<&'a NmkEnvironmentPause>,
    /// Startup work agents wait for, e.g. checking k8 c70 (3/7).
    pub(super) startup: Option<&'a StartupTask>,
}

/// Paint the manager tabs and workers in the right work area.
pub(super) fn draw(
    ui: &mut NmkGraph,
    frame: &mut [RenderLine],
    body: TuiRect,
    graph: &Graph,
    notices: Notices<'_>,
    active: &str,
    previewing: bool,
    language: AppLanguage,
    activity: &impl Fn(&str) -> Activity,
) -> TuiRect {
    if body.is_empty() {
        return TuiRect::default();
    }
    let pause = notices.pause;
    draw_tabs(ui, frame, body, graph, active, pause, language, activity);
    let body = match notices.startup.filter(|_| body.height > 1) {
        Some(task) => {
            let line = TuiRect::new(body.x, body.y + 1, body.width, 1);
            print(frame, line, &task.text(language), GOLD, SURFACE, false);
            TuiRect::new(body.x, body.y + 1, body.width, body.height - 1)
        }
        None => body,
    };
    let cards = if let Some(pause) = pause.filter(|_| body.height > 1) {
        let notice = TuiRect::new(body.x, body.y + 1, body.width, 1);
        let mut start = notice;
        // The pause is the workspace's: the open M's tab, whichever it is, confirms recovery.
        if let Some(manager) = graph
            .managers
            .clone()
            .find(|&index| graph.nodes[index].id == active)
        {
            let recover = label(language, "[Confirm recovery]", "[确认恢复]", "[復旧を確認]");
            let width = print(frame, notice, recover, GOLD, SURFACE, true);
            ui.hits.push((
                TuiRect::new(notice.x, notice.y, width, 1),
                Hit::Recover(manager),
            ));
            start = after(notice, width.saturating_add(2));
        }
        print(
            frame,
            start,
            &format!(
                "{} · {} · {}",
                label(
                    language,
                    "Workspace paused",
                    "工作区已暂停",
                    "作業領域を一時停止中"
                ),
                pause.reported_by,
                pause.reason.lines().next().unwrap_or_default(),
            ),
            GOLD,
            SURFACE,
            false,
        );
        TuiRect::new(body.x, body.y + 1, body.width, body.height - 1)
    } else {
        body
    };
    if previewing {
        TuiRect::new(
            cards.x,
            cards.y + 1,
            cards.width,
            cards.height.saturating_sub(1),
        )
    } else {
        draw_workers(ui, frame, cards, graph, active, activity);
        TuiRect::default()
    }
}

/// Paint NMK settings and overflow. Example: when the pane is narrow, keep the overflow menu.
pub(super) fn draw_controls(
    ui: &mut NmkGraph,
    frame: &mut [RenderLine],
    body: TuiRect,
    language: AppLanguage,
) -> u16 {
    if body.is_empty() {
        return body.x;
    }
    let settings = label(language, "[NMK Settings]", "[NMK 设置]", "[NMK 設定]");
    let settings_width = display_width(settings) as u16;
    let overflow_width = body.width.min(4);
    let overflow = TuiRect::new(body.right() - overflow_width, body.y, overflow_width, 1);
    print(frame, overflow, "[…]", MUTED, SURFACE, false);
    ui.hits.push((overflow, Hit::Overflow));
    if body.width >= settings_width + 17 {
        let x = overflow.x - settings_width - 1;
        let area = TuiRect::new(x, body.y, settings_width, 1);
        print(frame, area, settings, TEXT, SURFACE, false);
        ui.hits.push((area, Hit::Settings));
        x
    } else {
        overflow.x
    }
}

/// Paint manager tabs and their independent Agent hit targets in a single row.
fn draw_tabs(
    ui: &mut NmkGraph,
    frame: &mut [RenderLine],
    body: TuiRect,
    graph: &Graph,
    active: &str,
    pause: Option<&NmkEnvironmentPause>,
    language: AppLanguage,
    activity: &impl Fn(&str) -> Activity,
) {
    let full = TuiRect::new(body.x, body.y, body.width, 1);
    let tab_end = draw_controls(ui, frame, body, language);
    let mut x = full.x;
    let mut first = graph.managers.start;
    let available = usize::from(tab_end.saturating_sub(full.x));
    // Names ("M2 · dark-mode") show whole while the row has room; only when it has not are
    // the longest cut, all to the same width, and their tips name them.
    let names: Vec<usize> = graph.nodes[graph.managers.clone()]
        .iter()
        .map(|node| display_width(&node.label))
        .collect();
    let cap = tab_name_cap(&names, available);
    // Keep the active tab visible even when a workspace contains more managers than fit this row.
    if let Some(focus) = graph
        .managers
        .clone()
        .find(|&index| graph.nodes[index].id == active || (ui.follow_cursor && index == ui.cursor))
    {
        let tab_width =
            |index: usize| display_width(&graph.nodes[index].label).min(cap) + TAB_CHROME;
        let mut width = tab_width(focus);
        first = focus;
        while first > graph.managers.start && width + tab_width(first - 1) <= available {
            first -= 1;
            width += tab_width(first);
        }
    }
    for i in first..graph.managers.end {
        let node = &graph.nodes[i];
        let available = tab_end.saturating_sub(x);
        if available < TAB_CHROME as u16 {
            break;
        }
        let (marker, color, _) = activity(&node.id);
        // The pause asks this M to confirm, or it asked the user: the same mark.
        let attention = pause.is_some_and(|pause| pause.manager == node.id) || node.questions > 0;
        let room = usize::from(available).saturating_sub(TAB_CHROME).min(cap);
        let (name, cut) = fit_name(&node.label, room);
        let bg = if node.id == active { ACTIVE } else { SURFACE };
        let start = TuiRect::new(x, full.y, available, 1);
        let painted = print(
            frame,
            start,
            &format!("[  {name}{} ", if attention { "!" } else { "" }),
            TEXT,
            bg,
            i == ui.cursor,
        );
        print(frame, after(start, 1), marker, color, bg, true);
        let tab = TuiRect::new(x, full.y, painted, 1);
        let open = TuiRect::new(tab.right(), full.y, 2, 1);
        print(frame, open, "›]", CYAN, bg, false);
        ui.hits.push((tab, Hit::Activate(i)));
        ui.hits.push((open, Hit::Open(i)));
        if cut {
            ui.tips.push((tab, node.label.clone()));
        }
        x = open.right() + 1;
    }
}

/// Columns of a manager tab besides its name: "[  ", " ", "›]" and the gap after it.
const TAB_CHROME: usize = 7;

/// Fewest name columns a cut tab keeps, e.g. "M2 · da…".
const MIN_TAB_NAME: usize = 8;

/// The widest a tab name may be so that every tab fits `available` columns: unlimited when all
/// fit whole, else the largest cap (at least [`MIN_TAB_NAME`]) that makes them fit, only the
/// longer names being cut. Example: names [2, 22, 24] in 50 columns -> 13 (2 + 13 + 13 + 21);
/// in 80 -> usize::MAX.
fn tab_name_cap(names: &[usize], available: usize) -> usize {
    let width =
        |cap: usize| -> usize { names.iter().map(|&name| name.min(cap) + TAB_CHROME).sum() };
    let longest = names.iter().copied().max().unwrap_or_default();
    if width(longest) <= available {
        return usize::MAX;
    }
    (MIN_TAB_NAME..longest)
        .rev()
        .find(|&cap| width(cap) <= available)
        .unwrap_or(MIN_TAB_NAME)
}

/// A tab name in at most `room` columns, cut with "…" at its end; returns it and whether it was
/// cut. Example: ("M2 · dark-mode-settings", 10) -> ("M2 · dark…", true); ("M1", 10) -> ("M1", false).
fn fit_name(name: &str, room: usize) -> (String, bool) {
    if display_width(name) <= room {
        return (name.to_owned(), false);
    }
    let head = clip_text_to(name, room.saturating_sub(1));
    (format!("{head}…"), true)
}

/// Paint the visible worker cells. Example: five workers at 100 columns wrap into two groups.
fn draw_workers(
    ui: &mut NmkGraph,
    frame: &mut [RenderLine],
    body: TuiRect,
    graph: &Graph,
    active: &str,
    activity: &impl Fn(&str) -> Activity,
) {
    let workers = graph.workers(active);
    let columns = usize::from((body.width / 27).max(1)).min(workers.len().max(1));
    let width = (body.width / columns as u16).max(1);
    let rows = workers.len().div_ceil(columns);
    let page = usize::from(body.height.saturating_sub(1)).div_ceil(3);
    if ui.follow_cursor && workers.contains(&ui.cursor) {
        ui.worker_offset = follow(
            ui.worker_offset,
            (ui.cursor - workers.start) / columns,
            rows,
            page,
        );
    }
    ui.worker_offset = ui.worker_offset.min(rows.saturating_sub(page));
    for (slot, index) in workers
        .skip(ui.worker_offset * columns)
        .take(page * columns)
        .enumerate()
    {
        let x = body.x + (slot % columns) as u16 * width;
        let y = body.y + 1 + (slot / columns) as u16 * 3;
        let node = &graph.nodes[index];
        let (marker, color, status) = activity(&node.id);
        // The wait status (O-47, O-53) or the undelivered status (O-29) takes the second line
        // over the dispatch text.
        let detail = status
            .as_deref()
            .map_or((node.description.as_str(), MUTED), |status| (status, GOLD));
        let height = 1 + u16::from(!detail.0.is_empty());
        let card = TuiRect::new(
            x,
            y,
            width.saturating_sub(1).max(1),
            (body.bottom() - y).min(height),
        );
        let focused = ui.cursor == index;
        let bg = if focused { ACTIVE } else { SURFACE };
        termframe::frame::fill(frame, card, termframe::Style::new().bg(bg));
        print(frame, card, marker, color, bg, false);
        let title = print(frame, after(card, 2), &node.label, TEXT, bg, focused);
        // A K that asked the user carries the tree's question badge.
        if node.questions > 0 {
            print(frame, after(after(card, 2), title), " !", GOLD, bg, false);
        }
        if card.height > 1 {
            print(
                frame,
                TuiRect::new(x + 2, y + 1, card.width.saturating_sub(2), 1),
                detail.0,
                detail.1,
                bg,
                false,
            );
        }
        ui.hits.push((card, Hit::Open(index)));
    }
}
