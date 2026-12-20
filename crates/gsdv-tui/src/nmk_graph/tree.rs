//! The NMK view's cross-repository tree in the terminal. Its rows come from
//! [`gsdv_core::nmk_tree::rows`], rebuilt only when the cached projection or the ledger revision
//! changes, never per frame; this module owns what is the terminal's: folds, selection,
//! scroll, focus (focused = widened over the center) and the one-line 「改」 input.

use super::*;
use gsdv_core::nmk_tree::Row;
use std::collections::BTreeMap;

mod draw;
mod paint;

pub(super) use draw::Ctx;

/// What a painted cell of the tree does.
#[derive(Clone, Copy)]
enum TreeHit {
    /// Fold or unfold the row (its ▸ / ▾).
    Toggle(usize),
    /// Select the row and open its document; a `↗` row jumps to its node first.
    Row(usize),
    /// Open the N that owns the row's node (`>_`).
    Owner(usize),
    /// Open the 「改」 input for the row (`[改]`).
    Change(usize),
}

/// The tree: rows, folds, selection, scroll, focus, the 「改」 input and the last paint.
#[derive(Default)]
pub(super) struct Tree {
    /// Projection the rows were built from; a new one rebuilds them.
    nodes: Arc<[Node]>,
    /// Ledger revision and language the rows were built at, e.g. Some((42, Chinese)).
    built: Option<(u64, AppLanguage)>,
    /// Rows in preorder.
    rows: Vec<Row>,
    /// The user's folds this session by node ID, e.g. {"n-root-r001-p001": false}.
    folds: BTreeMap<String, bool>,
    /// Rows shown, in order.
    visible: Vec<usize>,
    /// Selected row.
    selected: Option<usize>,
    /// First shown entry of `visible`.
    offset: usize,
    /// Bring the selection into view on the next paint.
    follow: bool,
    /// The tree has the keyboard and is widened over the center.
    focused: bool,
    /// Text of the open 「改」 input; None when it is closed.
    edit: Option<String>,
    /// Bounds of the last paint (the narrow column, or widened).
    rect: TuiRect,
    /// Painted targets of the last paint, least specific first.
    hits: Vec<(TuiRect, TreeHit)>,
    /// Painted rows that were cut, with the whole row a hover shows.
    tips: Vec<(TuiRect, String)>,
    /// Cells of the last paint.
    paint: paint::Paint,
    /// Text cursor of the open 「改」 input, for the input method, e.g. Some((40, 20)).
    caret: Option<(u16, u16)>,
    /// The last paint has a shimmering title.
    pub(super) shimmering: bool,
}

impl Tree {
    /// Rebuild the rows after a new projection, a ledger change (`rev`) or a language switch;
    /// a frame with none of them rebuilds nothing. The selection keeps its row by identity.
    /// Example: c4 lands (rev 41 -> 42) -> rows rebuilt, bbbbbb stays selected.
    pub(super) fn sync(
        &mut self,
        graph: &gsdv_core::nmk_canvas::Graph,
        state: &NmkState,
        requirements: &[NmkRequirement],
        facts: &SpecFacts,
        rev: u64,
        language: AppLanguage,
    ) {
        if Arc::ptr_eq(&graph.nodes, &self.nodes) && self.built == Some((rev, language)) {
            return;
        }
        let kept = self.selected.map(|at| self.row_key(at));
        let now = gsdv_core::file_sink::now_ms();
        self.rows = gsdv_core::nmk_tree::rows(graph, state, requirements, facts, language, now);
        self.nodes = Arc::clone(&graph.nodes);
        self.built = Some((rev, language));
        self.selected =
            kept.and_then(|key| (0..self.rows.len()).find(|&at| self.row_key(at) == key));
        self.relist();
    }

    /// The selection's identity across rebuilds: the node ID, and for a `↗` row its parent's.
    /// Example: a `↗` row -> "n-…-t001↗n-…-bbbbbb".
    fn row_key(&self, at: usize) -> String {
        let row = &self.rows[at];
        match row.parent.filter(|_| row.reference) {
            Some(parent) => format!("{}↗{}", self.rows[parent].node, row.node),
            None => row.node.clone(),
        }
    }

    /// Whether the row shows the rows under it: the user's fold, else open for a repository and
    /// for a node with in-flight work under it. Example: a task with a developing step -> true.
    fn open(&self, at: usize) -> bool {
        let row = &self.rows[at];
        if !row.branch || row.reference {
            return false;
        }
        self.folds
            .get(&row.node)
            .copied()
            .unwrap_or(row.depth == 0 || row.in_flight > 0)
    }

    /// Recompute the shown rows after a fold or rebuild. Example: folding a task hides its
    /// steps and its `↗` rows.
    fn relist(&mut self) {
        self.visible.clear();
        let mut hidden_below: Option<usize> = None;
        for at in 0..self.rows.len() {
            let depth = self.rows[at].depth;
            if let Some(limit) = hidden_below {
                if depth > limit {
                    continue;
                }
                hidden_below = None;
            }
            self.visible.push(at);
            if self.rows[at].branch && !self.open(at) {
                hidden_below = Some(depth);
            }
        }
    }

    /// Fold or unfold a row, remembered for the session. Example: ▸ on a project opens it.
    fn toggle(&mut self, at: usize) {
        let open = self.open(at);
        self.folds.insert(self.rows[at].node.clone(), !open);
        self.relist();
    }

    /// Select a row and bring it into view. Example: Down -> the next row.
    fn select(&mut self, at: usize) {
        self.selected = Some(at);
        self.follow = true;
    }

    /// Select the target row of a `↗` row, unfolding every row above it. Example: `↗
    /// svc-b#bbbbbb` -> svc-b, its project and task open, bbbbbb selected and scrolled into view.
    fn jump(&mut self, at: usize) {
        let Some(target) = self.rows[at].target else {
            return;
        };
        let mut above = self.rows[target].parent;
        while let Some(row) = above {
            self.folds.insert(self.rows[row].node.clone(), true);
            above = self.rows[row].parent;
        }
        self.relist();
        self.select(target);
    }

    /// The projection index of the selected row's node, e.g. the referenced step of a `↗` row.
    pub(super) fn selected_node(&self) -> Option<usize> {
        let node = &self.rows[self.selected?].node;
        self.nodes
            .iter()
            .position(|candidate| candidate.id == *node)
    }

    /// Node IDs from the selected node up to its repository, e.g. [step, task, project, repo].
    pub(super) fn selection(&self) -> Vec<&str> {
        let mut path = Vec::new();
        let mut at = self.selected.map(|at| self.rows[at].target.unwrap_or(at));
        while let Some(row) = at {
            path.push(self.rows[row].node.as_str());
            at = self.rows[row].parent;
        }
        path
    }

    /// Select the row of node `node` (a projection index) without unfolding, e.g. after the
    /// MD header's buttons.
    pub(super) fn select_node(&mut self, node: usize) {
        let Some(id) = self.nodes.get(node).map(|node| node.id.as_str()) else {
            return;
        };
        if let Some(at) = self
            .rows
            .iter()
            .position(|row| !row.reference && row.node == id)
        {
            self.select(at);
        }
    }

    /// Rows of the last paint, the page of PageUp / PageDown, e.g. 20.
    pub(super) fn page(&self) -> u16 {
        self.rect.height
    }

    /// The tree has the keyboard (and is widened). Example: after a click into it -> true.
    pub(super) fn focused(&self) -> bool {
        self.focused
    }

    /// Take the keyboard and widen, e.g. F5.
    pub(super) fn focus(&mut self) {
        self.focused = true;
        self.follow = true;
    }

    /// Give the keyboard back and narrow, closing the 「改」 input, e.g. a click on the center.
    pub(super) fn blur(&mut self) {
        self.focused = false;
        self.edit = None;
    }

    /// The 「改」 input is open.
    pub(super) fn editing(&self) -> bool {
        self.edit.is_some()
    }

    /// Text cursor of the open 「改」 input from the last paint, e.g. Some((52, 20)).
    pub(super) fn caret(&self) -> Option<(u16, u16)> {
        self.caret.filter(|_| self.edit.is_some())
    }

    /// Paste into the open 「改」 input, as one line. Example: "a\nb" -> "a b".
    pub(super) fn paste(&mut self, text: &str) {
        if let Some(edit) = &mut self.edit {
            edit.push_str(&text.replace(['\r', '\n'], " "));
        }
    }

    /// Whether (x, y) is on the last paint, e.g. a widened row over the terminal -> true.
    pub(super) fn contains(&self, x: u16, y: u16) -> bool {
        self.rect.contains(x, y)
    }

    /// The node of the row at (x, y), for its context menu. Example: a step row -> its ID.
    pub(super) fn node_at(&self, x: u16, y: u16) -> Option<&str> {
        self.hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| match hit {
                TreeHit::Toggle(at)
                | TreeHit::Row(at)
                | TreeHit::Owner(at)
                | TreeHit::Change(at) => self.rows[*at].node.as_str(),
            })
    }

    /// The whole text of a cut row at (x, y), e.g. "svc-b#bbbbbb Delete API  K1 开发中".
    pub(super) fn tip_at(&self, x: u16, y: u16) -> Option<(TuiRect, &str)> {
        self.tips
            .iter()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(rect, tip)| (*rect, tip.as_str()))
    }

    /// The user's folds, kept while another workspace is shown, e.g. {"n-…-p001": true}.
    pub(super) fn take_folds(&mut self) -> BTreeMap<String, bool> {
        std::mem::take(&mut self.folds)
    }

    /// Restore folds kept for this workspace. Example: switching back keeps p001 folded.
    pub(super) fn set_folds(&mut self, folds: BTreeMap<String, bool>) {
        self.folds = folds;
        self.relist();
    }

    /// Paint the recorded cells, e.g. a widened tree over the center after it was drawn.
    pub(super) fn paint(&self, frame: &mut [RenderLine]) {
        self.paint.paint(frame);
    }

    /// Open the row's document in the center, after a jump for a `↗` row; the tree narrows so
    /// the document shows whole. Example: `↗ svc-b#bbbbbb` -> bbbbbb selected, PreviewStep(bbbbbb).
    fn open_document(&mut self, at: usize) -> Option<NmkCanvasAction> {
        if self.rows[at].reference {
            self.jump(at);
        } else {
            self.select(at);
        }
        self.blur();
        Some(NmkCanvasAction::PreviewStep(Some(
            self.rows[at].node.clone(),
        )))
    }

    /// Handle a left click: ▸ / ▾ folds and `[改]` opens the input (both give the tree the
    /// keyboard, widening it, as a click on its blank part does); `>_` opens the owner N and
    /// elsewhere on a row selects it and opens its document, both in the center (the tree
    /// narrows). Example: a click on "t001 fav" -> PreviewStep(t001).
    pub(super) fn click(&mut self, x: u16, y: u16) -> Option<NmkCanvasAction> {
        let hit = self
            .hits
            .iter()
            .rev()
            .find(|(rect, _)| rect.contains(x, y))
            .map(|(_, hit)| *hit);
        self.focus();
        match hit? {
            TreeHit::Toggle(at) => {
                self.select(at);
                self.toggle(at);
                None
            }
            TreeHit::Row(at) => self.open_document(at),
            TreeHit::Owner(at) => {
                self.select(at);
                self.blur();
                Some(NmkCanvasAction::Select(self.rows[at].node.clone()))
            }
            TreeHit::Change(at) => {
                self.select(at);
                self.edit = Some(String::new());
                None
            }
        }
    }

    /// Scroll by three rows. Example: wheel down over a long tree.
    pub(super) fn scroll(&mut self, up: bool) {
        self.offset = if up {
            self.offset.saturating_sub(3)
        } else {
            self.offset.saturating_add(3)
        };
    }

    /// Handle a key of the open 「改」 input: text, Backspace, Enter sends (a non-empty text),
    /// Esc cancels. Example: "先做后端", Enter -> Tell { node: t001, text: "先做后端" }.
    fn edit_key(&mut self, key: KeyEvent) -> Option<NmkCanvasAction> {
        let plain = !key
            .modifiers
            .intersects(KeyModifiers::ALT | KeyModifiers::CONTROL | KeyModifiers::SUPER);
        match key.code {
            KeyCode::Esc => {
                self.edit = None;
                None
            }
            KeyCode::Enter => {
                let text = self.edit.take().unwrap_or_default();
                let text = text.trim();
                let node = &self.rows[self.selected?].node;
                (!text.is_empty()).then(|| NmkCanvasAction::Tell {
                    node: node.clone(),
                    text: text.to_owned(),
                })
            }
            KeyCode::Backspace => {
                if let Some(edit) = self.edit.as_mut() {
                    edit.pop();
                }
                None
            }
            KeyCode::Char(ch) if plain => {
                if let Some(edit) = self.edit.as_mut() {
                    edit.push(ch);
                }
                None
            }
            _ => None,
        }
    }

    /// Handle a key: the 「改」 input's while it is open; else arrows move (Right / Left also
    /// unfold / fold), Space opens the document, Enter the owner N (a `↗` row jumps), `e` (only
    /// while the tree has the keyboard: stray typing writes nothing) the
    /// 「改」 input and Esc gives the keyboard back. `previewing`: a document shows, so moving
    /// takes it along. Returns whether the key was the tree's and what it asks.
    /// Example: `e`, "先做后端", Enter -> (true, Tell { node: t001, text: "先做后端" }).
    pub(super) fn key(
        &mut self,
        key: KeyEvent,
        page: usize,
        previewing: bool,
    ) -> (bool, Option<NmkCanvasAction>) {
        if self.edit.is_some() {
            return (true, self.edit_key(key));
        }
        let row = self
            .selected
            .and_then(|at| self.visible.iter().position(|&shown| shown == at));
        let at = self.selected;
        let moved = |tree: &mut Self, to: Option<usize>| {
            let to = to?;
            tree.select(to);
            previewing.then(|| NmkCanvasAction::PreviewStep(Some(tree.rows[to].node.clone())))
        };
        let action = match key.code {
            KeyCode::Esc if self.focused => {
                self.blur();
                None
            }
            KeyCode::Up
            | KeyCode::Down
            | KeyCode::PageUp
            | KeyCode::PageDown
            | KeyCode::Home
            | KeyCode::End => {
                self.focus();
                let mut next = row.unwrap_or_default();
                if row.is_some() || matches!(key.code, KeyCode::Home | KeyCode::End) {
                    move_cursor(key.code, &mut next, self.visible.len(), page);
                }
                moved(self, self.visible.get(next).copied())
            }
            KeyCode::Right => {
                self.focus();
                match at {
                    Some(at)
                        if self.rows[at].branch && !self.rows[at].reference && !self.open(at) =>
                    {
                        self.toggle(at);
                        None
                    }
                    Some(_) => moved(self, row.and_then(|row| self.visible.get(row + 1)).copied()),
                    None => moved(self, self.visible.first().copied()),
                }
            }
            KeyCode::Left => {
                self.focus();
                match at {
                    Some(at) if self.open(at) => {
                        self.toggle(at);
                        None
                    }
                    Some(at) => moved(self, self.rows[at].parent),
                    None => None,
                }
            }
            KeyCode::Char(' ') => {
                self.focus();
                at.and_then(|at| self.open_document(at))
            }
            KeyCode::Enter => match at {
                Some(at) if self.rows[at].reference => {
                    self.focus();
                    self.open_document(at)
                }
                Some(at) => {
                    self.blur();
                    Some(NmkCanvasAction::Select(self.rows[at].node.clone()))
                }
                None => None,
            },
            KeyCode::Char('e') if at.is_some() && self.focused => {
                self.focus();
                self.edit = Some(String::new());
                None
            }
            _ => return (false, None),
        };
        (true, action)
    }
}
