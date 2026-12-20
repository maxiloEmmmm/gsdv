//! Terminal relationship tree for the workspace's requirements, schedulers and workers.

use crate::render::{status_marker, styled_overlay_text};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers, MouseButton, MouseEvent, MouseEventKind};
use gsdv_core::data::WorkspaceActivity;
use gsdv_core::nmk_model::NmkRole;
use gsdv_core::{
    data::AppLanguage,
    nmk_canvas::{CanvasCache, NmkCanvasAction, Node},
    nmk_model::{NmkRequirement, NmkState},
    workspace::nmk::SpecFacts,
};
use std::sync::Arc;
use termframe::text::{clip_text_to, display_width};
use termframe::{Line as RenderLine, Rect as TuiRect};
mod columns;
mod layout;
mod workspace;

/// Target for contextual actions, e.g. a worker card opens that Agent's actions.
pub enum ContextTarget<'a> {
    /// Workspace actions available from the canvas background and its overflow control.
    Canvas,
    /// Open the workspace NMK settings directly.
    Settings,
    /// Logical node in the graph.
    Node(&'a str),
    /// Node's interactive terminal.
    Terminal(&'a str),
}

const SURFACE: (u8, u8, u8) = (11, 16, 22);
const ACTIVE: (u8, u8, u8) = (29, 55, 83);
const TEXT: (u8, u8, u8) = (216, 225, 237);
const MUTED: (u8, u8, u8) = (151, 166, 184);
const GOLD: (u8, u8, u8) = (232, 179, 57);
const CYAN: (u8, u8, u8) = (74, 206, 196);

/// Live node activity glyph, its terminal color and a status for the K card's second line
/// (O-29: 「空闲 · 未交付」, O-47: 「等 worktree：前面 1 个」), e.g. ("○", MUTED, None).
pub type Activity = (
    &'static str,
    (u8, u8, u8),
    Option<std::borrow::Cow<'static, str>>,
);

/// What the runtime knows about a node, for its marker.
#[derive(Clone, Default)]
pub struct NodeState {
    /// A turn is running.
    pub busy: bool,
    /// Its process is alive.
    pub running: bool,
    /// The user stopped it.
    pub stopped: bool,
    /// It never connected, or its process exited before connecting (O-30).
    pub not_ready: bool,
    /// An idle K left its assignment undelivered after a quiet turn (O-29).
    pub undelivered: bool,
    /// What the K waits for: its place in the queue for a worktree slot, that it gave its tree
    /// up while held (O-47), or what its hold names (O-53), e.g. "等 worktree：前面 1 个",
    /// "已让出 worktree · 等 c20", "等 d24".
    pub waiting: Option<String>,
}

/// Choose a frame of the node's activity: a not-ready node is a gold `!`; a waiting K (worktree
/// queue, yielded tree, a hold naming a change or decision), or an idle K that left its
/// assignment undelivered after a quiet turn, is gold with the shared status (the wait wins).
/// Example: a live idle M displays ○; k2 after a turn without `result` -> ("○", GOLD,
/// Some("空闲 · 未交付")); k3 queued first -> ("·", GOLD, Some("等 worktree：前面 0 个")); held k1
/// without a tree -> ("·", GOLD, Some("已让出 worktree · 等 c20")); k2 after `depend d24` ->
/// ("○", GOLD, Some("等 d24")).
pub fn activity(node: NodeState, frame: usize) -> Activity {
    let state = if node.busy {
        WorkspaceActivity::Busy
    } else if node.not_ready {
        WorkspaceActivity::Error
    } else if node.running {
        WorkspaceActivity::Idle
    } else {
        WorkspaceActivity::Unknown
    };
    let undelivered = node.undelivered && !node.busy;
    let waiting = node.waiting.filter(|_| !node.busy);
    let color = if node.busy {
        CYAN
    } else if node.stopped || node.not_ready || undelivered || waiting.is_some() {
        GOLD
    } else {
        MUTED
    };
    let status = match waiting {
        Some(status) => Some(status.into()),
        None => undelivered.then_some(gsdv_core::workspace::nmk::UNDELIVERED.into()),
    };
    (status_marker(state, node.stopped, frame), color, status)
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
/// Ledger writes (new scheduler, assignment) are menu items, never painted rows or letter keys.
#[derive(Clone, Copy)]
enum Hit {
    /// Open the conversation at a projection index.
    Open(usize),
    /// Select this requirement and reveal its children.
    Browse(usize),
    /// Read the Step without opening its terminal.
    Preview(usize),
    /// Activate the manager tab without opening its terminal.
    Activate(usize),
    /// Open a scope selector, e.g. Project -> available projects.
    Picker(usize),
    /// Open the NMK settings.
    Settings,
    /// Open other workspace controls.
    Overflow,
    /// Confirm recovery on the manager's tab; a click only, never a letter key.
    Recover(usize),
}

/// Transient presentation state for a workspace's terminal graph, e.g. scroll from n1 to k3.
#[derive(Default)]
pub struct NmkGraph {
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
    /// Right-hand Markdown viewport, empty when the manager group or a PTY is visible.
    pub preview_area: TuiRect,
    /// Left lower area for the reply area (only the rows it wants, at most half); the M / K
    /// tabs and cards keep the rest, e.g. one question -> 5 rows, M1 and its Ks below (O-27).
    pub lower_area: TuiRect,
    /// Visible interactive portions, ordered from least to most specific.
    hits: Vec<(TuiRect, Hit)>,
    /// Painted manager tabs whose name was cut, with the whole name a hover shows, e.g.
    /// (tab cells, "M2 · dark-mode-settings-page").
    tips: Vec<(TuiRect, String)>,
    /// Index of the workspace node (`n-ws`), drawn as one row above the Repo level.
    workspace: Option<usize>,
    /// Indices of the intents' Ns, drawn as tabs after the workspace node on its row.
    intents: std::ops::Range<usize>,
}

/// Rows the reply area gets at least when it shows: the top rule, the header, two rows and the
/// divider above the manager tabs.
const MIN_REPLY_ROWS: u16 = 5;

/// Rows the manager tabs and at least one worker card need to be drawn under pending items.
const MIN_MANAGER_ROWS: u16 = 2;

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
    /// The selected Workflow path as node IDs, e.g. ["orbit-web", "n-…-cmyr"] after picking
    /// orbit-web in the top bar; a different path is a view switch (O-71).
    pub fn selection(&self) -> Vec<&str> {
        self.columns
            .path()
            .iter()
            .filter_map(|&index| self.nodes.get(index))
            .map(|node| node.id.as_str())
            .collect()
    }

    /// Update navigation before the next input, e.g. Right followed immediately by Down.
    pub fn sync(&mut self, graph: &gsdv_core::nmk_canvas::Graph, active: &str) {
        let nodes = &graph.nodes;
        let changed = !Arc::ptr_eq(nodes, &self.nodes);
        if !changed && self.active_manager == active {
            return;
        }
        self.columns.sync(&self.nodes, graph);
        if changed {
            // Keep stable identities across async submissions, expansion, deletion and manager creation.
            let next = self
                .nodes
                .get(self.cursor)
                .filter(|_| self.navigated)
                .and_then(|previous| nodes.iter().position(|node| node.id == previous.id));
            self.cursor = next.unwrap_or(self.cursor.min(nodes.len().saturating_sub(1)));
            self.nodes = Arc::clone(nodes);
        }
        self.workspace = graph.workspace;
        self.intents = graph.intents.clone();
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
    /// `preview` is the node shown in the work pane: a Markdown node, or the workspace node,
    /// whose aggregate is drawn here instead of a document. `not_ready` tells which document
    /// N never connected or failed to start (O-30), marked on its row (O-55).
    pub fn draw(
        &mut self,
        frame: &mut [RenderLine],
        rect: TuiRect,
        cache: &CanvasCache,
        state: &NmkState,
        startup: Option<&gsdv_core::nmk_startup::StartupTask>,
        requirements: &[NmkRequirement],
        facts: &SpecFacts,
        active_manager: &str,
        selected: Option<&str>,
        preview: Option<&str>,
        replies_wanted: usize,
        language: AppLanguage,
        shimmer_frame: usize,
        active_titles: &std::collections::BTreeSet<&str>,
        not_ready: &dyn Fn(&str) -> bool,
        activity: impl Fn(&str) -> Activity,
    ) -> TuiRect {
        let graph = cache.columns(state, requirements, facts);
        let workspace_preview = preview.is_some()
            && self
                .workspace
                .or(graph.workspace)
                .is_some_and(|index| Some(graph.nodes[index].id.as_str()) == preview);
        let previewing = preview.is_some() && !workspace_preview;
        self.sync(graph, active_manager);
        self.rect = rect;
        self.hits.clear();
        self.tips.clear();
        self.preview_area = TuiRect::default();
        if rect.is_empty() {
            return rect;
        }
        termframe::frame::fill(frame, rect, termframe::Style::new().bg(SURFACE));
        let width = (rect.width * 3 / 10).clamp(28, 45).min(rect.width / 2);
        let mut top = TuiRect::new(rect.x, rect.y, width, rect.height / 2);
        let lower = TuiRect::new(rect.x, top.bottom(), width, rect.height - top.height);
        // The reply area (top rule, header, its rows, divider row) never takes the whole
        // lower area: the manager tabs, worker cards and their terminals stay reachable (O-27).
        let replies = if replies_wanted == 0 {
            0
        } else {
            let wanted = replies_wanted.min(200) as u16;
            wanted
                .min(lower.height / 2)
                .max(lower.height.min(MIN_REPLY_ROWS))
        };
        self.lower_area = TuiRect::new(lower.x, lower.y, lower.width, replies);
        let managers = TuiRect::new(
            lower.x,
            lower.y + replies,
            lower.width,
            lower.height - replies,
        );
        // The workspace node: one row above the Repo level, not a column of its own.
        if let Some(index) = graph.workspace.filter(|_| top.height > 1) {
            let active = workspace::Active {
                titles: active_titles,
                frame: shimmer_frame,
            };
            let shimmered = workspace::draw_row(
                frame,
                TuiRect::new(top.x, top.y, top.width, 1),
                graph,
                index,
                selected,
                workspace_preview,
                language,
                active,
                &mut self.hits,
            );
            // The shimmer clock keeps ticking while the row's busy N shimmers.
            self.columns.shimmering |= shimmered;
            top = TuiRect::new(top.x, top.y + 1, top.width, top.height - 1);
        }
        let work = after(rect, width + 1);
        for y in rect.y..rect.bottom() {
            print(
                frame,
                TuiRect::new(rect.x + width, y, 1, 1),
                "│",
                MUTED,
                SURFACE,
                false,
            );
        }
        self.columns.draw(
            frame,
            top,
            &self.nodes,
            language,
            selected,
            self.cursor,
            self.follow_cursor,
            shimmer_frame,
            active_titles,
            not_ready,
            &mut self.hits,
        );
        if managers.height >= MIN_MANAGER_ROWS {
            layout::draw(
                self,
                frame,
                managers,
                graph,
                layout::Notices {
                    pause: state.environment_pause.as_ref(),
                    startup,
                },
                active_manager,
                false,
                language,
                &activity,
            );
        } else {
            layout::draw_controls(self, frame, work, language);
        }
        let tab_node = self
            .columns
            .selected()
            .or_else(|| graph.demands.clone().next());
        if let Some(index) = selected
            .and_then(|id| graph.nodes.iter().position(|n| n.id == id))
            .filter(|&i| graph.demands.contains(&i))
            .or(tab_node)
        {
            let header = TuiRect::new(work.x, work.y, work.width, 1);
            let w = print(
                frame,
                header,
                " MD ",
                if previewing { CYAN } else { MUTED },
                SURFACE,
                previewing,
            );
            self.hits
                .push((TuiRect::new(header.x, header.y, w, 1), Hit::Preview(index)));
            let slot = after(header, w);
            let w = print(
                frame,
                slot,
                " Agent ",
                if selected.is_some() { CYAN } else { MUTED },
                SURFACE,
                selected.is_some(),
            );
            self.hits
                .push((TuiRect::new(slot.x, slot.y, w, 1), Hit::Open(index)));
        }
        let body = TuiRect::new(
            work.x,
            work.y + 1,
            work.width,
            work.height.saturating_sub(1),
        );
        if previewing {
            self.preview_area = body;
        } else if workspace_preview && selected.is_none() {
            workspace::draw_summary(frame, body, graph, language);
        }
        self.follow_cursor = false;
        work
    }

    /// Forget the last frame's shimmering titles, e.g. before a frame that may not paint the graph.
    pub fn begin_frame(&mut self) {
        self.columns.shimmering = false;
    }

    /// Whether the last frame painted a shimmering title, e.g. a busy Step's Task -> true.
    pub fn shimmering(&self) -> bool {
        self.columns.shimmering
    }

    /// The cut manager tab at (x, y) and its whole name, from the last paint. Example: over
    /// "[  M2 · dark-mo… ›]" -> Some((tab cells, "M2 · dark-mode-settings-page")).
    pub fn tip_at(&self, x: u16, y: u16) -> Option<(TuiRect, &str)> {
        self.tips
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(rect, text)| (*rect, text.as_str()))
    }

    /// Find a node caption without looking at filesystem or terminal output.
    pub fn node_label(&self, id: &str) -> Option<&str> {
        self.nodes
            .iter()
            .find(|node| node.id == id)
            .map(|node| node.label.as_str())
    }

    /// Resolve the canvas or node context, e.g. a blank canvas cell offers workspace actions.
    pub fn menu_at(&self, x: u16, y: u16) -> Option<ContextTarget<'_>> {
        if !self.rect.contains(x, y) || y == self.rect.bottom().saturating_sub(1) {
            return None;
        }
        let found = self.hits.iter().rev().find(|(rect, _)| rect.contains(x, y));
        match found.map(|(_, hit)| hit) {
            Some(Hit::Open(i) | Hit::Browse(i) | Hit::Preview(i) | Hit::Activate(i)) => {
                self.nodes.get(*i).map(|n| ContextTarget::Node(&n.id))
            }
            _ => Some(ContextTarget::Canvas),
        }
    }

    /// Identify a left click on a toolbar target. Example: the ellipsis opens the existing menu.
    pub fn toolbar_at(&self, x: u16, y: u16) -> Option<ContextTarget<'_>> {
        match self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))?
            .1
        {
            Hit::Settings => Some(ContextTarget::Settings),
            Hit::Overflow => Some(ContextTarget::Canvas),
            _ => None,
        }
    }

    /// Activate a painted control, e.g. clicking a requirement row browses its children.
    fn activate(&mut self, hit: Hit) -> Option<NmkCanvasAction> {
        match hit {
            Hit::Picker(level) => {
                self.columns.picker = (self.columns.picker != Some(level)).then_some(level);
                None
            }
            // The workspace row is outside the columns: it previews or opens without moving
            // the column path; an intent's N tab on it opens that N.
            Hit::Open(i) if self.intents.contains(&i) => {
                self.columns.picker = None;
                Some(NmkCanvasAction::Select(self.nodes.get(i)?.id.clone()))
            }
            Hit::Open(i) | Hit::Browse(i) | Hit::Preview(i) if Some(i) == self.workspace => {
                self.columns.picker = None;
                let id = self.nodes.get(i)?.id.clone();
                Some(if matches!(hit, Hit::Open(_)) {
                    NmkCanvasAction::Select(id)
                } else {
                    NmkCanvasAction::PreviewStep(Some(id))
                })
            }
            Hit::Open(i)
            | Hit::Browse(i)
            | Hit::Preview(i)
            | Hit::Activate(i)
            | Hit::Recover(i) => {
                self.columns.picker = None;
                self.navigated = true;
                self.cursor = i;
                let id = self.nodes.get(i)?.id.clone();
                if matches!(hit, Hit::Browse(_) | Hit::Preview(_)) {
                    self.columns.select(&self.nodes, i);
                    self.follow_cursor = true;
                    if matches!(hit, Hit::Preview(_)) || !self.preview_area.is_empty() {
                        return Some(NmkCanvasAction::PreviewStep(Some(id)));
                    }
                    return None;
                }
                if matches!(hit, Hit::Open(_)) && NmkRole::of(&id) == Some(NmkRole::N) {
                    self.columns.select(&self.nodes, i);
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
        }
    }

    /// Handle a terminal key, e.g. Right expands the branch and Enter opens its owner's conversation.
    /// Keys only navigate and open, never on a bare letter: text typed here by mistake (say
    /// after a reply pane closed) writes nothing, so new schedulers, assignments, recovery and
    /// settings live in menus and clickable controls.
    pub fn key(&mut self, key: KeyEvent) -> Option<NmkCanvasAction> {
        if key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::CONTROL | KeyModifiers::SUPER)
        {
            return None;
        }
        let page = usize::from(self.rect.height.saturating_sub(2)).max(1);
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
    pub fn mouse(&mut self, event: MouseEvent) -> Option<NmkCanvasAction> {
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
