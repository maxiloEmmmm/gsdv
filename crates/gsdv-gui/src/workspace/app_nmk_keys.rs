//! The keyboard's way through the left part of the desktop NMK view, as in the TUI. Up and Down go
//! from the NS through the rows of the shown tab and of the lower list; Left and Right choose the
//! NS, fold in a tree, and go between the tab column and the rows; PageUp / PageDown move by a
//! list's height, Home / End to its ends; Enter opens; Tab gives the keyboard to the open terminal.
//! The left part has the keyboard only while no terminal and no text field has it.
use super::app_nmk::NmkGui;
use super::app_nmk_side::{Hit, Tab};
use super::*;
use egui::{EventFilter, Key, Modifiers};
use gsdv_core::nmk_view::{NmkView, NsView};

/// The tabs from top to bottom.
const TABS: [Tab; 3] = [Tab::N, Tab::M, Tab::Documents];

/// One clickable row as last painted, e.g. {hit: Doc("shop#p1"), fold: Some(("shop#p1", true))}.
pub(super) struct Row {
    /// What a click on it does; the cursor stands on it by this.
    pub(super) hit: Hit,
    /// The node its caret folds and whether it is open; None for a row without one.
    pub(super) fold: Option<(String, bool)>,
    /// What its `>_` opens, which `o` does too, e.g. Some(Agent("n3")); None: nothing of its own.
    pub(super) open: Option<Hit>,
}

/// One scrolling list as last painted.
#[derive(Default)]
pub(super) struct Rows {
    /// Its clickable rows in order, scrolled out ones too.
    pub(super) rows: Vec<Row>,
    /// Rows that fit into its height, e.g. 14.
    pub(super) page: usize,
}

/// The cursor of the left part and what it moves over.
#[derive(Default)]
pub(super) struct Keys {
    /// Where the cursor stands, e.g. Some(Agent("m1")); None before the first key.
    pub(super) cursor: Option<Hit>,
    /// The rows of the shown tab.
    pub(super) tab: Rows,
    /// The 待确认 and document change rows.
    pub(super) list: Rows,
    /// The left part keeps the keyboard although an agent's terminal is open: a tab or a caret was
    /// clicked last, not the terminal.
    pub(super) held: bool,
    /// The left part has the keyboard: the cursor shows.
    pub(super) active: bool,
    /// A key moved the cursor: its row scrolls into view.
    pub(super) follow: bool,
}

impl Keys {
    /// Whether the cursor shows on `hit`, e.g. m1's row under it while the list has the keyboard.
    pub(super) fn on(&self, hit: &Hit) -> bool {
        self.active && self.cursor.as_ref() == Some(hit)
    }

    /// The first row of the tab, else the first of the lower list.
    fn first(&self) -> Option<Hit> {
        let mut rows = self.tab.rows.iter().chain(&self.list.rows);
        rows.next().map(|row| row.hit.clone())
    }
}

/// The frame around what the cursor stands on. Example: on m1's row -> a blue outline.
pub(super) fn mark(ui: &Ui, rect: Rect) {
    ui.painter().rect_stroke(
        rect,
        4.0,
        Stroke::new(1.5, theme::primary()),
        egui::StrokeKind::Inside,
    );
}

impl NmkGui {
    /// Take the keys of this frame when the left part, painted in `area`, has the keyboard;
    /// `free` is false while a dialog or a menu has it. The result is what the keys click. Example:
    /// Down, Down, Enter on Main -> Some(Agent("n1")); Right on a closed task -> Some(Fold(_)).
    pub(super) fn keys(
        &mut self,
        ui: &mut Ui,
        model: &NmkView,
        area: Rect,
        free: bool,
    ) -> Option<Hit> {
        // A widget of its own holds the focus, so egui does not walk the buttons with Tab.
        let anchor = ui.interact(
            Rect::from_min_size(area.min, Vec2::splat(1.0)),
            ui.scope_id().with("nmk-list-keys"),
            Sense::focusable_noninteractive(),
        );
        let terminal = model.center.agent().is_some();
        let wanted = free && (!terminal || self.keys.held);
        let clicked = ui.input(|input| {
            let at = input.pointer.interact_pos();
            input.pointer.primary_pressed() && at.is_some_and(|at| area.contains(at))
        });
        let other = ui.memory(|memory| memory.focused().is_some_and(|id| id != anchor.id));
        if wanted && (clicked || !other) {
            uiloop::egui::keep_focus(&anchor);
        }
        self.keys.active = wanted && anchor.has_focus();
        if !self.keys.active {
            return None;
        }
        let filter = EventFilter {
            tab: true,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: false,
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(anchor.id, filter));
        let mut open = None;
        for key in [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::PageUp,
            Key::PageDown,
            Key::Home,
            Key::End,
            Key::Tab,
            Key::Enter,
            Key::O,
        ] {
            if !ui.input_mut(|input| input.consume_key(Modifiers::NONE, key)) {
                continue;
            }
            match key {
                Key::Tab if terminal => self.keys.held = false,
                Key::Tab => {}
                Key::Enter => open = self.keys.cursor.clone(),
                Key::O => {
                    let rows = &self.keys.tab.rows;
                    let row = rows
                        .iter()
                        .find(|row| Some(&row.hit) == self.keys.cursor.as_ref());
                    open = row.and_then(|row| row.open.clone());
                }
                Key::ArrowUp | Key::ArrowDown => self.step(key == Key::ArrowDown),
                Key::ArrowLeft | Key::ArrowRight => {
                    open = self.sideways(key == Key::ArrowRight, &model.ns).or(open);
                }
                _ => self.page(key, &model.ns),
            }
            self.keys.follow = true;
        }
        open
    }

    /// Up / Down: one row on; in the tab column the next tab, which shows at once, and past its ends
    /// the NS or the lower list. Example: Down on NS Main -> the first row of its tab.
    fn step(&mut self, down: bool) {
        let to = |at: usize, count: usize| {
            if down {
                (at + 1).min(count.saturating_sub(1))
            } else {
                at.saturating_sub(1)
            }
        };
        if let Some(Hit::Tab(tab)) = self.keys.cursor {
            let at = TABS.iter().position(|shown| *shown == tab).unwrap_or(0);
            let next = TABS[to(at, TABS.len())];
            self.keys.cursor = if next != tab {
                self.tab = next;
                Some(Hit::Tab(next))
            } else if down {
                let below = self.keys.list.rows.first().map(|row| row.hit.clone());
                below.or(Some(Hit::Tab(tab)))
            } else {
                Some(Hit::Ns(self.ns.clone()))
            };
            return;
        }
        let rows = self.keys.tab.rows.iter().chain(&self.keys.list.rows);
        let mut order = vec![Hit::Ns(self.ns.clone())];
        order.extend(rows.map(|row| row.hit.clone()));
        let cursor = self.keys.cursor.as_ref();
        let at = cursor.and_then(|cursor| order.iter().position(|hit| hit == cursor));
        let next = at.map_or(0, |at| to(at, order.len()));
        self.keys.cursor = Some(order.swap_remove(next));
    }

    /// Left / Right on the cursor's part; the result is the row to fold or unfold. Example: Right on NS Main -> the tabs of the next NS show;
    /// Left on a row with nothing left to fold -> the tab column; Right there -> the first row.
    fn sideways(&mut self, right: bool, all: &[NsView]) -> Option<Hit> {
        match self.keys.cursor.clone() {
            Some(Hit::Ns(_)) => {
                let at = all.iter().position(|ns| ns.id == self.ns).unwrap_or(0);
                self.choose_ns(if right { at + 1 } else { at.saturating_sub(1) }, all);
            }
            Some(Hit::Tab(tab)) => {
                if right {
                    self.keys.cursor = self.keys.first().or(Some(Hit::Tab(tab)));
                }
            }
            Some(cursor) => {
                let row = self.keys.tab.rows.iter().find(|row| row.hit == cursor);
                match row.map(|row| row.fold.clone()) {
                    Some(Some((node, open))) if right != open => return Some(Hit::Fold(node)),
                    Some(_) if !right => self.keys.cursor = Some(Hit::Tab(self.tab)),
                    _ => {}
                }
            }
            None => self.step(true),
        }
        None
    }

    /// The cursor goes to NS number `at` (the last one beyond the end) and its tabs show.
    /// Example: (9, [Main, Search]) -> Search.
    fn choose_ns(&mut self, at: usize, all: &[NsView]) {
        if let Some(ns) = all.get(at.min(all.len().saturating_sub(1))) {
            self.ns.clone_from(&ns.id);
            self.keys.cursor = Some(Hit::Ns(ns.id.clone()));
        }
    }

    /// PageUp / PageDown / Home / End in the list the cursor is in (the tab's rows without one); on
    /// the NS Home / End choose the first and the last. Example: the cursor on d1 of 40 pending
    /// items, PageDown -> d11.
    fn page(&mut self, key: Key, all: &[NsView]) {
        if matches!(self.keys.cursor, Some(Hit::Ns(_))) && matches!(key, Key::Home | Key::End) {
            return self.choose_ns(if key == Key::Home { 0 } else { usize::MAX }, all);
        }
        let cursor = self.keys.cursor.as_ref();
        let find = |list: &Rows| {
            let mut rows = list.rows.iter();
            rows.position(|row| Some(&row.hit) == cursor)
        };
        let (list, at) = match (find(&self.keys.tab), find(&self.keys.list)) {
            (None, Some(at)) => (&self.keys.list, at),
            (at, _) => (&self.keys.tab, at.unwrap_or(0)),
        };
        let last = list.rows.len().saturating_sub(1);
        let to = match key {
            Key::PageUp => at.saturating_sub(list.page),
            Key::PageDown => (at + list.page).min(last),
            Key::Home => 0,
            _ => last,
        };
        if let Some(row) = list.rows.get(to) {
            self.keys.cursor = Some(row.hit.clone());
        }
    }

    /// After a click or Enter did `hit`: the cursor stands there, and what opened a terminal gives
    /// it the keyboard. Example: Tab(M) -> the left part keeps the keyboard; Agent("m1") -> m1's
    /// terminal has it.
    pub(super) fn keys_after(&mut self, hit: &Hit) {
        let rows = self.keys.tab.rows.iter().chain(&self.keys.list.rows);
        let row = |hit: &Hit| rows.clone().any(|row| row.hit == *hit);
        if matches!(hit, Hit::Ns(_) | Hit::Tab(_)) || row(hit) {
            self.keys.cursor = Some(hit.clone());
        }
        match hit {
            Hit::Tab(_) | Hit::Fold(_) => self.keys.held = true,
            Hit::Ns(_) | Hit::Agent(_) | Hit::Node(_) | Hit::Pending(_) => self.keys.held = false,
            _ => {}
        }
    }
}
