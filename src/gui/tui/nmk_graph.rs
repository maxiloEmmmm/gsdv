//! Terminal relationship tree for the workspace's requirements, schedulers and workers.

use super::{
    KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind, RenderLine, TuiRect,
    WorkspaceActivity, status_marker, styled_overlay_text,
};
use crate::gui::nmk_model::NmkRole;
use crate::gui::{
    data::AppLanguage,
    nmk_canvas::{CanvasCache, NmkCanvasAction, Node},
    nmk_model::{NmkRequirement, NmkState},
};
use std::sync::Arc;
use termframe::text::{clip_text_to, display_width};
#[path = "nmk_graph/columns.rs"]
mod columns;
#[path = "nmk_graph/layout.rs"]
mod layout;

const SURFACE: (u8, u8, u8) = (11, 16, 22);
const ACTIVE: (u8, u8, u8) = (29, 55, 83);
const TEXT: (u8, u8, u8) = (216, 225, 237);
const MUTED: (u8, u8, u8) = (151, 166, 184);
const GOLD: (u8, u8, u8) = (232, 179, 57);
const CYAN: (u8, u8, u8) = (74, 206, 196);

/// Live node activity glyph and its terminal color.
pub(super) type Activity = (&'static str, (u8, u8, u8));

/// Choose a frame of the node's activity. Example: a live idle M displays ○.
pub(super) fn activity(busy: bool, running: bool, stopped: bool, frame: usize) -> Activity {
    let state = if busy {
        WorkspaceActivity::Busy
    } else if running {
        WorkspaceActivity::Idle
    } else {
        WorkspaceActivity::Unknown
    };
    let color = if busy {
        CYAN
    } else if stopped {
        GOLD
    } else {
        MUTED
    };
    (status_marker(state, stopped, frame), color)
}

/// Choose the language of tree controls, e.g. Chinese -> 待验收.
fn label<'a>(language: AppLanguage, en: &'a str, zh: &'a str, ja: &'a str) -> &'a str {
    match language {
        AppLanguage::English => en,
        AppLanguage::Chinese => zh,
        AppLanguage::Japanese => ja,
    }
}

/// Local UI action attached to a painted row, e.g. clicking a chevron expands its requirement.
#[derive(Clone, Copy)]
enum Hit {
    /// Open the conversation at a projection index.
    Open(usize),
    /// Select this requirement and reveal its children.
    Browse(usize),
    /// Activate the manager tab without opening its terminal.
    Activate(usize),
    /// Open the NMK settings.
    Settings,
    /// Open other workspace controls.
    Overflow,
    /// Confirm recovery on the manager's tab.
    Recover(usize),
    /// Add one scheduler.
    New,
    /// Enter the scheduler picker.
    Assign,
    /// Confirm the manager at the given picker index.
    Manager(usize),
    /// Return to the graph without applying the picker.
    Back,
}

/// Transient presentation state for a workspace's terminal graph, e.g. scroll from n1 to k3.
#[derive(Default)]
pub(super) struct NmkGraph {
    /// Nodes from the same cached projection the desktop canvas draws.
    nodes: Arc<[Node]>,
    /// Keyboard selection, independent of the actively running conversation.
    cursor: usize,
    /// Keep a deliberate selection while initial workflow loading inserts its root before the manager.
    navigated: bool,
    /// Selected Workflow path and column scroll positions.
    columns: columns::Columns,
    /// First displayed row of worker cards.
    worker_offset: usize,
    /// Agent slots reachable under the active manager tab.
    visible: Vec<usize>,
    /// Bring the keyboard cursor into view on the next frame.
    follow_cursor: bool,
    /// Manager last used to build the keyboard traversal order.
    active_manager: String,
    /// Cell bounds of the last paint, used to reject pointer events outside the graph.
    rect: TuiRect,
    /// Visible interactive portions, ordered from least to most specific.
    hits: Vec<(TuiRect, Hit)>,
    /// Source N and stable manager choices while assigning.
    picker: Option<Picker>,
}

/// The active manager picker, e.g. n1 can select m2 using a keyboard or mouse.
struct Picker {
    /// Stable source requirement ID.
    requirement: String,
    /// Indices into the current graph projection.
    managers: Vec<usize>,
    /// Focused manager choice.
    cursor: usize,
    /// Top visible item of this picker.
    offset: usize,
}

/// Print only complete display cells and return the occupied width, e.g. two columns for 中.
fn print(
    frame: &mut [RenderLine],
    area: TuiRect,
    text: &str,
    color: (u8, u8, u8),
    bg: (u8, u8, u8),
    bold: bool,
) -> u16 {
    let text = clip_text_to(text, usize::from(area.width));
    if !text.is_empty() && area.height > 0 {
        styled_overlay_text(frame, area.y, area.x, text, color, bg, bold);
    }
    display_width(text) as u16
}

/// Slice the remaining row after an occupied segment, e.g. a two-cell marker advances x by two.
fn after(rect: TuiRect, cells: u16) -> TuiRect {
    TuiRect::new(
        rect.x.saturating_add(cells),
        rect.y,
        rect.width.saturating_sub(cells),
        rect.height,
    )
}

/// Keep a selected row within its viewport, e.g. cursor 12 and four rows -> first visible row 9.
fn follow(offset: usize, cursor: usize, count: usize, page: usize) -> usize {
    offset
        .min(cursor)
        .max((cursor + 1).saturating_sub(page))
        .min(count.saturating_sub(page))
}

/// Move within a list, e.g. PageDown advances one window and End selects the final row.
fn move_cursor(key: KeyCode, cursor: &mut usize, count: usize, page: usize) -> bool {
    let last = count.saturating_sub(1);
    *cursor = match key {
        KeyCode::Up => cursor.saturating_sub(1),
        KeyCode::Down => (*cursor + 1).min(last),
        KeyCode::PageUp => cursor.saturating_sub(page),
        KeyCode::PageDown => (*cursor + page).min(last),
        KeyCode::Home => 0,
        KeyCode::End => last,
        _ => return false,
    };
    true
}

impl NmkGraph {
    /// Update navigation before the next input, e.g. Right followed immediately by Down.
    pub(super) fn sync(&mut self, graph: &crate::gui::nmk_canvas::Graph, active: &str) {
        let nodes = &graph.nodes;
        let changed = !Arc::ptr_eq(nodes, &self.nodes);
        if changed {
            self.columns.sync(&self.nodes, graph);
            // Keep stable identities across async submissions, expansion, deletion and manager creation.
            let next = self
                .nodes
                .get(self.cursor)
                .filter(|_| self.navigated)
                .and_then(|previous| nodes.iter().position(|node| node.id == previous.id));
            self.cursor = next.unwrap_or(self.cursor.min(nodes.len().saturating_sub(1)));
            let previous = std::mem::replace(&mut self.nodes, Arc::clone(nodes));
            if let Some(picker) = self.picker.take()
                && self.nodes.iter().any(|node| node.id == picker.requirement)
            {
                self.begin_assign();
                if let Some(new) = self.picker.as_mut()
                    && let Some(manager) = picker.managers.get(picker.cursor)
                {
                    // An incoming worker report can repaint an open picker just before confirmation.
                    new.cursor = new
                        .managers
                        .iter()
                        .position(|&slot| self.nodes[slot].id == previous[*manager].id)
                        .unwrap_or(0);
                    new.offset = picker.offset;
                }
            }
        }
        if !changed && self.active_manager == active {
            return;
        }
        if self.active_manager != active {
            active.clone_into(&mut self.active_manager);
            self.worker_offset = 0;
        }
        self.visible.clear();
        self.visible.extend(
            graph
                .demands
                .clone()
                .chain(graph.managers.clone())
                .chain(graph.workers(active)),
        );
        if !self.visible.contains(&self.cursor) {
            self.cursor = graph
                .managers
                .clone()
                .find(|&index| self.nodes[index].id == active)
                .or_else(|| self.visible.first().copied())
                .unwrap_or_default();
        }
    }

    /// Paint the shared projection and record cell targets. Example: a collapsed project shows its hidden review count.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        rect: TuiRect,
        cache: &CanvasCache,
        state: &NmkState,
        startup: Option<&crate::gui::nmk_startup::StartupTask>,
        requirements: &[NmkRequirement],
        active_manager: &str,
        selected: Option<&str>,
        language: AppLanguage,
        activity: impl Fn(&str) -> Activity,
    ) -> TuiRect {
        let graph = cache.columns(state, requirements);
        self.sync(graph, active_manager);
        self.rect = rect;
        self.hits.clear();
        if rect.is_empty() {
            return rect;
        }
        termframe::frame::fill(frame, rect, termframe::Style::new().bg(SURFACE));
        let top = TuiRect::new(rect.x, rect.y, rect.width, 1);
        let page = usize::from(rect.height.saturating_sub(2)).max(1);
        if let Some(picker) = self.picker.as_mut() {
            let back = label(language, "← Back", "← 返回", "← 戻る");
            let width = print(frame, top, back, CYAN, SURFACE, true);
            self.hits
                .push((TuiRect::new(top.x, top.y, width, 1), Hit::Back));
            print(frame, after(top, width), "  ", MUTED, SURFACE, false);
            print(
                frame,
                after(top, width + 2),
                label(language, "Assign scheduler", "指派调度", "調整役を割当"),
                TEXT,
                SURFACE,
                true,
            );
            picker.offset = follow(picker.offset, picker.cursor, picker.managers.len(), page);
            for (screen, (index, &slot)) in picker
                .managers
                .iter()
                .enumerate()
                .skip(picker.offset)
                .take(page.min(usize::from(rect.height.saturating_sub(1))))
                .enumerate()
            {
                let row = TuiRect::new(rect.x, rect.y + 1 + screen as u16, rect.width, 1);
                let selected = picker.cursor == index;
                let name = &self.nodes[slot].label;
                let text = format!("{} {name}", if selected { "›" } else { " " });
                print(
                    frame,
                    row,
                    &text,
                    CYAN,
                    if selected { ACTIVE } else { SURFACE },
                    selected,
                );
                self.hits.push((row, Hit::Manager(index)));
            }
            return TuiRect::default();
        }
        let body = TuiRect::new(
            rect.x,
            rect.y,
            rect.width,
            rect.height.saturating_sub(u16::from(selected.is_none())),
        );
        let work = self.columns.draw(
            frame,
            body,
            &self.nodes,
            active_manager,
            selected,
            self.cursor,
            self.follow_cursor,
            &activity,
            &mut self.hits,
        );
        if selected.is_none() {
            layout::draw(
                self,
                frame,
                work,
                graph,
                layout::Notices {
                    pause: state.environment_pause.as_ref(),
                    startup,
                },
                active_manager,
                language,
                &activity,
            );
            if rect.height > 2 {
                let bottom = TuiRect::new(rect.x, rect.bottom() - 1, rect.width, 1);
                print(
                    frame,
                    bottom,
                    label(
                        language,
                        "↑↓ Select  ←→ Columns  Enter Open  Tab Switch pane  S Settings",
                        "↑↓ 选择  ←→ 切列  Enter 打开  Tab 切区  S 设置",
                        "↑↓ 選択  ←→ 列移動  Enter 開く  Tab 切替  S 設定",
                    ),
                    MUTED,
                    SURFACE,
                    false,
                );
            }
        } else {
            let controls = layout::draw_controls(self, frame, work, language);
            // The row left of the controls is free while a terminal is open.
            if let Some(task) = startup
                && controls > work.x + 1
            {
                let free = TuiRect::new(work.x, work.y, controls - work.x - 1, 1);
                print(frame, free, &task.text(language), GOLD, SURFACE, false);
            }
        }
        self.follow_cursor = false;
        work
    }

    /// Find a node caption without looking at filesystem or terminal output.
    pub(super) fn node_label(&self, id: &str) -> Option<&str> {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.label.as_str())
    }

    /// Resolve a secondary click on this graph without opening the agent. Example: a node's name opens its menu.
    pub(super) fn menu_at(&self, x: u16, y: u16) -> Option<super::nmk::ContextTarget<'_>> {
        if self.picker.is_some()
            || !self.rect.contains(x, y)
            || y == self.rect.bottom().saturating_sub(1)
        {
            return None;
        }
        let found = self.hits.iter().rev().find(|(rect, _)| rect.contains(x, y));
        match found.map(|(_, hit)| hit) {
            Some(Hit::Open(i) | Hit::Browse(i) | Hit::Activate(i)) => self
                .nodes
                .get(*i)
                .map(|n| super::nmk::ContextTarget::Node(&n.id)),
            _ => Some(super::nmk::ContextTarget::Canvas),
        }
    }

    /// Identify a left click on a toolbar target. Example: the ellipsis opens the existing menu.
    pub(super) fn toolbar_at(&self, x: u16, y: u16) -> Option<super::nmk::ContextTarget<'_>> {
        match self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))?
            .1
        {
            Hit::Settings => Some(super::nmk::ContextTarget::Settings),
            Hit::Overflow => Some(super::nmk::ContextTarget::Canvas),
            _ => None,
        }
    }

    /// Show the manager picker for the focused requirement, e.g. a on n2 lists m1 and m2.
    fn begin_assign(&mut self) {
        let Some(node) = self
            .nodes
            .get(self.cursor)
            .filter(|node| NmkRole::of(&node.id) == Some(NmkRole::N))
        else {
            return;
        };
        let managers: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, node)| NmkRole::of(&node.id) == Some(NmkRole::M))
            .map(|(i, _)| i)
            .collect();
        if !managers.is_empty() {
            self.picker = Some(Picker {
                requirement: node.id.clone(),
                managers,
                cursor: 0,
                offset: 0,
            });
        }
    }

    /// Activate a painted control, e.g. picking m2 emits an assignment for the original N.
    fn activate(&mut self, hit: Hit) -> Option<NmkCanvasAction> {
        match hit {
            Hit::Open(i) | Hit::Browse(i) | Hit::Activate(i) | Hit::Recover(i) => {
                self.navigated = true;
                self.cursor = i;
                let id = self.nodes.get(i)?.id.clone();
                if matches!(hit, Hit::Browse(_)) {
                    self.columns.select(&self.nodes, i);
                    self.follow_cursor = true;
                    return None;
                }
                Some(if matches!(hit, Hit::Activate(_)) {
                    NmkCanvasAction::ActivateManager(id)
                } else if matches!(hit, Hit::Recover(_)) {
                    NmkCanvasAction::ResumeEnvironment(id)
                } else {
                    NmkCanvasAction::Select(id)
                })
            }
            Hit::Settings | Hit::Overflow => None,
            Hit::New => Some(NmkCanvasAction::CreateManager),
            Hit::Assign => {
                self.begin_assign();
                None
            }
            Hit::Back => {
                self.picker = None;
                None
            }
            Hit::Manager(i) => {
                let picker = self.picker.take()?;
                let manager = self.nodes.get(*picker.managers.get(i)?)?.id.clone();
                Some(NmkCanvasAction::AssignManager {
                    requirement: picker.requirement,
                    manager,
                })
            }
        }
    }

    /// Handle a terminal key, e.g. Right expands the branch and Enter opens its owner's conversation.
    pub(super) fn key(&mut self, key: KeyEvent) -> Option<NmkCanvasAction> {
        if key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::CONTROL | KeyModifiers::SUPER)
        {
            return None;
        }
        let page = usize::from(self.rect.height.saturating_sub(2)).max(1);
        if let Some(picker) = self.picker.as_mut() {
            if move_cursor(key.code, &mut picker.cursor, picker.managers.len(), page) {
                return None;
            }
            let hit = match key.code {
                KeyCode::Enter => Hit::Manager(picker.cursor),
                KeyCode::Esc => Hit::Back,
                _ => return None,
            };
            return self.activate(hit);
        }
        let i = self.cursor;
        let node = self.nodes.get(i);
        let requirement = node.is_some_and(|node| NmkRole::of(&node.id) == Some(NmkRole::N));
        if matches!(key.code, KeyCode::Tab | KeyCode::BackTab) {
            let next = if requirement {
                self.visible
                    .iter()
                    .copied()
                    .find(|&index| self.nodes[index].id == self.active_manager)
            } else {
                self.columns.selected()
            };
            if let Some(next) = next {
                self.cursor = next;
                self.navigated = true;
                self.follow_cursor = true;
            }
            return None;
        }
        if requirement {
            let parent = node.and_then(|node| node.parent);
            if matches!(key.code, KeyCode::Left | KeyCode::Right) {
                let next = if key.code == KeyCode::Left {
                    parent
                } else {
                    self.columns.rows(Some(i)).first().copied()
                };
                return next.and_then(|index| self.activate(Hit::Browse(index)));
            }
            let siblings = self.columns.rows(parent);
            let mut row = siblings
                .iter()
                .position(|&index| index == i)
                .unwrap_or_default();
            if move_cursor(key.code, &mut row, siblings.len(), page) {
                return siblings
                    .get(row)
                    .copied()
                    .and_then(|index| self.activate(Hit::Browse(index)));
            }
        } else {
            let agents = self
                .visible
                .partition_point(|&index| NmkRole::of(&self.nodes[index].id) == Some(NmkRole::N));
            let items = &self.visible[agents..];
            let mut slot = items
                .iter()
                .position(|&index| index == i)
                .unwrap_or_default();
            let direction = match key.code {
                KeyCode::Left => KeyCode::Up,
                KeyCode::Right => KeyCode::Down,
                other => other,
            };
            if move_cursor(direction, &mut slot, items.len(), page) {
                if let Some(&next) = items.get(slot) {
                    self.cursor = next;
                    self.navigated = true;
                    self.follow_cursor = true;
                }
                return None;
            }
        }
        let hit = match key.code {
            KeyCode::Char('s' | 'S') => return Some(NmkCanvasAction::Models),
            KeyCode::Char('r' | 'R') => self.hits.iter().find_map(|(_, hit)| {
                if matches!(hit, Hit::Recover(_)) {
                    Some(*hit)
                } else {
                    None
                }
            })?,
            KeyCode::Char('m') => Hit::New,
            KeyCode::Char('a') => Hit::Assign,
            KeyCode::Enter => Hit::Open(i),
            KeyCode::Char(' ') if node.is_some_and(|n| NmkRole::of(&n.id) == Some(NmkRole::M)) => {
                Hit::Activate(i)
            }
            _ => return None,
        };
        self.activate(hit)
    }

    /// Use the last painted hit map for clicks; a wheel notch moves the focused visible row.
    /// Example: clicking a hidden-work count expands its collapsed parent.
    pub(super) fn mouse(&mut self, event: MouseEvent) -> Option<NmkCanvasAction> {
        if !self.rect.contains(event.column, event.row) {
            return None;
        }
        match event.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                let (_, hit) = self
                    .hits
                    .iter()
                    .rev()
                    .find(|(r, _)| r.contains(event.column, event.row))?;
                self.activate(*hit)
            }
            MouseEventKind::ScrollUp
            | MouseEventKind::ScrollDown
            | MouseEventKind::ScrollLeft
            | MouseEventKind::ScrollRight => {
                let up = matches!(
                    event.kind,
                    MouseEventKind::ScrollUp | MouseEventKind::ScrollLeft
                );
                if self.picker.is_some() {
                    return self.key(KeyEvent::new(
                        if up { KeyCode::Up } else { KeyCode::Down },
                        KeyModifiers::NONE,
                    ));
                }
                if !self.columns.scroll(event.column, event.row, up) {
                    self.worker_offset = if up {
                        self.worker_offset.saturating_sub(3)
                    } else {
                        self.worker_offset.saturating_add(3)
                    };
                }
                None
            }
            _ => None,
        }
    }
}
