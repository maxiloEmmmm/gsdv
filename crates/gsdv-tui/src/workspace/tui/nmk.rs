//! The TUI NMK view (docs/nmk-v2.md §7): on the left the NS list with each NS's tabs N / M /
//! 文档 and the global 待确认 list ([`nmk_side`]), in the center what the runtime shows (the
//! open agent's terminal, a spec document, drawn by the Markdown workbench "nmk-doc", the
//! revision of a document change, [`nmk_revision`], or the overview page, [`nmk_overview`]), and
//! beside it the detail panel of a clicked 待确认 item ([`nmk_detail`]). Clicks and keys
//! become [`NmkAction`]s for the runtime; only tabs, folds, scrolling and the keyboard owner
//! are this view's own.
use super::nmk_side::{BG, DIM, FG, HEAD, Hit, SELECTED, Side, Tab, put};
use super::*;
use gsdv_core::nmk_view::{Center, NmkAction, NmkView};
use std::sync::Arc;

/// Key of the Markdown workbench that shows a document in the center.
pub(super) const DOC_WORKBENCH: &str = "nmk-doc";

/// Which part takes the keyboard, e.g. the terminal after an agent opened.
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Focus {
    /// The left column: Up / Down, PageUp / PageDown and Home / End move, Enter clicks, Left /
    /// Right fold or switch tabs, `m` opens the row's agent menu.
    #[default]
    List,
    /// The center: the open agent's terminal, the document's workbench or the revision.
    Center,
}

/// The painted NMK view. Example: NS Main on tab M, c-main's terminal in the center.
#[derive(Default)]
pub(super) struct NmkTui {
    /// Workspace this view belongs to.
    workspace: PathBuf,
    /// The view model of the last sync.
    model: Option<Arc<NmkView>>,
    /// The left column's own state.
    side: Side,
    /// Clickable rows of the last paint, in paint order.
    hits: Vec<(TuiRect, Hit)>,
    /// The open agent's terminal pane.
    pane: Pane,
    /// Where the document workbench is drawn; empty unless a document shows.
    markdown: TuiRect,
    /// The revision of a document change shown in the center.
    revision: nmk_revision::RevisionPane,
    /// The overview page; its tab and window stay while something else shows.
    overview: nmk_overview::OverviewPane,
    /// Current keyboard owner.
    focus: Focus,
    /// The center as the last sync saw it, e.g. Agent("n1").
    seen: Center,
}

/// The open agent's terminal viewport, e.g. c-main's Codex.
#[derive(Default)]
struct Pane {
    /// The agent and CLI shown.
    target: Option<(String, AgentKind)>,
    /// PTY output cache and subscription.
    terminal: nmk_terminal::NodeTerminal,
    /// Last painted terminal bounds.
    rect: TuiRect,
}

impl NmkTui {
    /// Follow the drain's state: the workspace shown, its view model and what its center
    /// shows. Example: a 待确认 click elsewhere opened c-main -> the pane follows c-main.
    fn sync(&mut self, app: &mut WorkspaceApp) {
        let Some(path) = app.ctl.current_workspace().map(|ws| ws.path.clone()) else {
            return;
        };
        if self.workspace != path {
            *self = Self {
                workspace: path.clone(),
                ..Default::default()
            };
        }
        self.model = app.ctl.workspace.nmk_view_model(&path);
        let center = self
            .model
            .as_ref()
            .map(|model| model.center.clone())
            .unwrap_or_default();
        let target = center.agent().map(|id| {
            let ws = &app.ctl.workspace.slots[app.ctl.active_workspace()].data;
            (id.to_owned(), app.ctl.workspace.nmk_agent_kind(ws, id))
        });
        if target != self.pane.target {
            self.pane = Pane {
                target,
                ..Default::default()
            };
        }
        // The center closed elsewhere (a stopped agent, F7): the column takes the keyboard. Only
        // on the change, so a click whose action is still queued keeps the center's focus.
        if center == Center::Empty && self.seen != Center::Empty {
            self.focus = Focus::List;
        }
        self.seen = center;
    }

    /// What the center shows, e.g. Doc("shop#p1").
    fn center(&self) -> Center {
        self.model
            .as_ref()
            .map(|model| model.center.clone())
            .unwrap_or_default()
    }

    /// Draw the column, the center and the detail panel; returns the cursor of the terminal
    /// with the keyboard. Example: c-main open -> its Codex screen in the center.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        app: &mut WorkspaceApp,
        notify: Option<&(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
    ) -> Option<(u16, u16)> {
        self.sync(app);
        self.markdown = TuiRect::default();
        self.revision.rect = TuiRect::default();
        self.overview.rect = TuiRect::default();
        self.overview.due = None;
        self.pane.rect = TuiRect::default();
        let language = app.ctl.app_language;
        let Some(model) = self.model.clone() else {
            self.hits.clear();
            // An unreadable ledger keeps NMK down: say why instead of waiting forever.
            let note = match app.ctl.workspace.nmk_ledger_unreadable(&self.workspace) {
                Some(reason) => i18n::text_with_arg(
                    language,
                    "NMK ledger unreadable (file kept, NMK stays off): {reason}",
                    "{reason}",
                    reason,
                ),
                None => i18n::text(language, "Starting Agent terminal...").to_owned(),
            };
            pane_note(frame, area, &note);
            return None;
        };
        let side_width = (area.width * 45 / 100).clamp(area.width.min(30), 66);
        let side = TuiRect::new(area.x, area.y, side_width, area.height);
        self.hits = nmk_side::draw(frame, side, &model, &mut self.side, language);
        for y in area.y..area.bottom() {
            put(
                frame,
                TuiRect::new(side.right(), y, 1, 1),
                "│",
                DIM,
                BG,
                false,
            );
        }
        let mut center = TuiRect::new(
            side.right() + 1,
            area.y,
            area.right().saturating_sub(side.right() + 1),
            area.height,
        );
        if let Some(question) = &model.detail {
            let panel = if center.width >= 80 {
                let width = (center.width / 2).min(48);
                center.width -= width;
                TuiRect::new(center.right(), center.y, width, center.height)
            } else {
                let height = (center.height / 2).min(14);
                center.height -= height;
                TuiRect::new(center.x, center.bottom(), center.width, height)
            };
            let hits = nmk_detail::draw(frame, panel, question, language);
            self.hits.extend(hits);
        }
        if model.center == Center::Overview {
            if let Some(overview) = app
                .ctl
                .workspace
                .nmk_overview_model(&self.workspace, language)
            {
                let focused = self.focus == Focus::Center;
                self.overview
                    .draw(frame, center, overview, focused, language);
            }
            return None;
        }
        let header = TuiRect::new(
            center.x,
            center.y,
            center.width,
            u16::from(center.height > 0),
        );
        let body = TuiRect::new(
            center.x,
            center.y + 1,
            center.width,
            center.height.saturating_sub(1),
        );
        match &model.center {
            Center::Overview | Center::Empty => {
                pane_note(
                    frame,
                    center,
                    i18n::text(language, "Click an NS to open its main dialogue"),
                );
                None
            }
            Center::Doc(node) => {
                let title = model.doc_title(node);
                put(
                    frame,
                    TuiRect::new(header.x, header.y, header.width, 1),
                    &format!("{title}   [F7 Back]"),
                    HEAD,
                    BG,
                    true,
                );
                self.markdown = body;
                None
            }
            Center::Revision(_) => {
                if let Some(revision) = &model.revision {
                    let kind = i18n::text(language, "Document changes");
                    put(
                        frame,
                        TuiRect::new(header.x, header.y, header.width, 1),
                        &format!("{kind} · {}   [F7 Back]", revision.row.label),
                        HEAD,
                        BG,
                        true,
                    );
                    self.revision.draw(frame, body, revision, language);
                }
                None
            }
            Center::Agent(id) => {
                let title = model.agent_title(id, language);
                let title = format!("{title}   [F7 Back]  ");
                put(
                    frame,
                    TuiRect::new(header.x, header.y, header.width, 1),
                    &title,
                    FG,
                    BG,
                    true,
                );
                let button = format!("[{}]", i18n::text(language, "Actions"));
                let at = termframe::text::display_width(&title) as u16;
                let width = termframe::text::display_width(&button) as u16;
                if at + width <= header.width && header.height > 0 {
                    let at = TuiRect::new(header.x + at, header.y, width, 1);
                    put(frame, at, &button, FG, SELECTED, false);
                    self.hits.push((at, Hit::Menu(id.clone())));
                }
                let workspace = self.workspace.clone();
                let Some(host) = app.ctl.workspace.nmk_host_mut(&workspace, id) else {
                    self.pane.terminal = Default::default();
                    let note = model.statuses.get(id).map_or(
                        i18n::text(language, "Starting Agent terminal..."),
                        String::as_str,
                    );
                    pane_note(frame, body, note);
                    return None;
                };
                self.pane.rect = body;
                let cursor = self.pane.terminal.draw(frame, body, host, notify);
                (self.focus == Focus::Center).then_some(cursor).flatten()
            }
        }
    }

    /// Read damage of the open terminal before repainting. Example: m1 streams output -> true.
    pub(super) fn update(&mut self) -> bool {
        self.pane.terminal.update()
    }

    /// Release the hidden terminal's output subscription. Example: F8 back to the Agent grid.
    pub(super) fn unmount_terminal(&mut self) {
        self.pane.terminal = Default::default();
    }

    /// Whether keys go to an agent's terminal, e.g. after `>_` opened n1 -> true.
    pub(super) fn terminal_selected(&self, app: &WorkspaceApp) -> bool {
        app.tui_nmk_active() && self.focus == Focus::Center && self.pane.target.is_some()
    }

    /// The spec node whose document the center shows, e.g. Some("shop#p1/t1").
    pub(super) fn doc_node(&self) -> Option<String> {
        self.center().doc().map(str::to_owned)
    }

    /// Whether the document has the keyboard: shown and focused (keys then reach its
    /// workbench, never while a terminal shows). Example: after clicking into the document ->
    /// true; after opening n1 -> false.
    pub(super) fn doc_focused(&self) -> bool {
        self.focus == Focus::Center && self.center().doc().is_some() && !self.markdown.is_empty()
    }

    /// Where the document workbench is drawn; empty when none shows.
    pub(super) fn markdown_area(&self) -> TuiRect {
        self.markdown
    }

    /// The center takes the keyboard, e.g. a click into the document.
    pub(super) fn focus_center(&mut self) {
        self.focus = Focus::Center;
    }

    /// A key of what this view shows: the workspace, the center and the keyboard owner. A
    /// different key is a view switch and queues a file check. Example: F7 changes it.
    pub(super) fn view_key(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut hasher = std::hash::DefaultHasher::new();
        (&self.workspace, self.center(), self.focus).hash(&mut hasher);
        hasher.finish()
    }

    /// Route a key: the center takes everything but F7 (and Tab from a document or
    /// a revision, which its other keys scroll); the column
    /// moves the cursor, clicks with Enter, folds or switches tabs with Left / Right.
    /// Example: Down, Enter on "n1" -> n1 opens and takes the keyboard.
    pub(super) fn key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        self.sync(app);
        let press = key.kind != KeyEventKind::Release;
        if self.focus == Focus::Center {
            if key.code == KeyCode::F(7) && key.modifiers.is_empty() {
                if press {
                    self.close(app);
                }
            } else if self.pane.target.is_some() {
                self.pane_key(key, app);
            } else if press && key.code == KeyCode::Tab {
                self.focus = Focus::List;
            } else if press && self.center() == Center::Overview {
                let ask = self.overview.key(key.code);
                self.answer(ask, app);
            } else if press && self.center().revision().is_some() {
                self.revision.key(key.code);
            }
            return;
        }
        if !press {
            return;
        }
        let order = &self.side.order;
        let at = self
            .side
            .cursor
            .as_ref()
            .and_then(|cursor| order.iter().position(|hit| hit == cursor));
        match key.code {
            KeyCode::Up => {
                self.side.cursor = order.get(at.map_or(0, |at| at.saturating_sub(1))).cloned();
                self.side.follow = true;
            }
            KeyCode::Down => {
                let next = at.map_or(0, |at| (at + 1).min(order.len().saturating_sub(1)));
                self.side.cursor = order.get(next).cloned();
                self.side.follow = true;
            }
            KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                self.side.page(key.code);
            }
            KeyCode::Char('m') if key.modifiers.is_empty() => {
                if let Some(id) = self.cursor_agent() {
                    self.click(Hit::Menu(id), app);
                }
            }
            KeyCode::Enter => {
                if let Some(hit) = at.and_then(|at| order.get(at)).cloned() {
                    self.click(hit, app);
                }
            }
            KeyCode::Left | KeyCode::Right => {
                let right = key.code == KeyCode::Right;
                if let Some(node) = self.cursor_fold() {
                    if right {
                        self.side.unfolded.insert(node);
                    } else {
                        self.side.unfolded.remove(&node);
                    }
                } else {
                    let tabs = [Tab::N, Tab::M, Tab::Documents];
                    let at = tabs
                        .iter()
                        .position(|tab| *tab == self.side.tab)
                        .unwrap_or(0);
                    let next = if right {
                        (at + 1).min(2)
                    } else {
                        at.saturating_sub(1)
                    };
                    self.side.tab = tabs[next];
                    self.side.tab_scroll = 0;
                }
            }
            KeyCode::Tab if self.center() != Center::Empty => self.focus = Focus::Center,
            KeyCode::F(7) if key.modifiers.is_empty() => self.close(app),
            _ => {}
        }
    }

    /// Paste into the open terminal when it has the keyboard. Example: a multiline answer to n1.
    pub(super) fn paste(&mut self, text: &str, app: &mut WorkspaceApp) {
        self.sync(app);
        if self.focus != Focus::Center {
            return;
        }
        let Some((id, kind)) = self.pane.target.clone() else {
            return;
        };
        self.pane.terminal.live();
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Input(
                self.workspace.clone(),
                id,
                kind,
                NmkInput::Paste(text.to_owned()),
            ),
        )));
    }

    /// Route the pointer outside the document: a row click, the wheel over a list, the
    /// terminal's own events. Returns whether the view took the event. Example: click on
    /// "d1 …" -> the 待确认 flow of d1.
    pub(super) fn mouse(&mut self, event: MouseEvent, app: &mut WorkspaceApp) -> bool {
        let (x, y) = (event.column, event.row);
        let click = event.kind == MouseEventKind::Down(MouseButton::Left);
        let wheel = match event.kind {
            MouseEventKind::ScrollUp => Some(-3_isize),
            MouseEventKind::ScrollDown => Some(3),
            _ => None,
        };
        // A drag that began on the plot goes on wherever the pointer is.
        let dragging = matches!(event.kind, MouseEventKind::Drag(_) | MouseEventKind::Up(_))
            && self.center() == Center::Overview;
        if dragging || self.overview.rect.contains(x, y) {
            if click {
                self.focus = Focus::Center;
            }
            let ask = self.overview.mouse(event);
            self.answer(ask, app);
            return true;
        }
        if let Some(delta) = wheel {
            if self.revision.rect.contains(x, y) {
                self.revision.scroll_by(delta);
                return true;
            }
            let scroll = if self.side.tab_rect.contains(x, y) {
                Some(&mut self.side.tab_scroll)
            } else if self.side.list_rect.contains(x, y) {
                Some(&mut self.side.list_scroll)
            } else {
                None
            };
            if let Some(scroll) = scroll {
                *scroll = scroll.saturating_add_signed(delta);
                return true;
            }
        }
        if let Some((_, hit)) = self.hits.iter().find(|(rect, _)| rect.contains(x, y)) {
            if click {
                let hit = hit.clone();
                if !matches!(hit, Hit::Fold(_) | Hit::CloseDetail | Hit::Menu(_)) {
                    self.side.cursor = Some(hit.clone());
                }
                self.click(hit, app);
            }
            return true;
        }
        if self.revision.rect.contains(x, y) {
            if click {
                self.focus = Focus::Center;
            }
            return true;
        }
        if self.pane.rect.contains(x, y) {
            if click {
                self.focus = Focus::Center;
                // A click on a path or URL opens it, like in the Agent panes; elsewhere the
                // CLI gets it.
                let (column, row) = (x - self.pane.rect.x, y - self.pane.rect.y);
                if let Some(found) = self.pane.terminal.output_at(column, row) {
                    app.queue_frontend_event(AppEvent::TuiAction(TuiAppAction::OpenNmkOutput {
                        path: self.workspace.clone(),
                        click: found.click,
                    }));
                    return true;
                }
            }
            let workspace = self.workspace.clone();
            if let Some((id, _)) = &self.pane.target
                && let Some(host) = app.ctl.workspace.nmk_host_mut(&workspace, id)
            {
                self.pane.terminal.mouse(host, self.pane.rect, event);
            }
            return true;
        }
        false
    }

    /// Do what the overview page asks for. Example: Act(Pending("d7")) -> as the 待确认 row d7.
    fn answer(&mut self, ask: nmk_overview::Ask, app: &mut WorkspaceApp) {
        match ask {
            nmk_overview::Ask::Nothing => {}
            nmk_overview::Ask::Close => self.close(app),
            nmk_overview::Ask::Act(NmkAction::Pending(id)) => self.click(Hit::Pending(id), app),
            nmk_overview::Ask::Act(action) => self.act(action, app),
        }
    }

    /// How long until the shown overview looks different though nothing happened, e.g. 15 s; None
    /// while it is hidden or nothing on it grows.
    pub(super) fn next_overview_delay(&self, app: &WorkspaceApp) -> Option<Duration> {
        let due = self.overview.due.filter(|_| app.tui_nmk_active())?;
        Some(due.saturating_duration_since(Instant::now()))
    }

    /// Whether that time has come; true once, until the page is drawn again (a frame that is not
    /// drawn, e.g. while the host terminal selects text, is not asked for over and over).
    pub(super) fn overview_moves_on(&mut self) -> bool {
        self.overview
            .due
            .take_if(|due| *due <= Instant::now())
            .is_some()
    }

    /// Do what a row does. Example: Pending("d1") -> the runtime's 待确认 flow, its NS's tabs
    /// show and the center (its main dialogue) takes the keyboard.
    fn click(&mut self, hit: Hit, app: &mut WorkspaceApp) {
        match hit {
            Hit::Overview => {
                self.overview.open(&self.side.ns);
                self.act(NmkAction::OpenOverview, app);
                self.focus = Focus::Center;
            }
            Hit::Ns(ns) => {
                self.side.ns = ns.clone();
                self.side.tab_scroll = 0;
                self.act(NmkAction::OpenNs(ns), app);
                self.focus = Focus::Center;
            }
            Hit::NewNs => app.open_tui_layer(TuiLayer::Form(new_ns_form(
                self.workspace.clone(),
                app.ctl.app_language,
            ))),
            Hit::Settings => {
                let index = app.ctl.active_workspace();
                if let Some(model) = self.model.clone() {
                    let items = nmk_settings::menu(app, index, &model);
                    self.open_menu(&hit, items, app);
                }
            }
            Hit::Pause => {
                let message = i18n::text(
                    app.ctl.app_language,
                    "Pause this workspace? Landing and --cmd runs stop until you confirm the resume; agents keep running.",
                );
                app.open_tui_layer(TuiLayer::Confirm(termframe::widgets::Confirm::new(
                    message,
                    TuiAppAction::Nmk(self.workspace.clone(), NmkAction::Pause),
                )));
            }
            Hit::Menu(ref id) => {
                let items = self.agent_menu(id, app.ctl.app_language);
                self.open_menu(&hit, items, app);
            }
            Hit::Tab(tab) => {
                self.side.tab = tab;
                self.side.tab_scroll = 0;
            }
            Hit::Agent(id) => {
                self.act(NmkAction::OpenAgent(id), app);
                self.focus = Focus::Center;
            }
            Hit::Node(node) => {
                let ns = self.side.ns.clone();
                self.act(NmkAction::OpenNode { ns, node }, app);
                self.focus = Focus::Center;
            }
            Hit::Fold(node) => {
                if !self.side.unfolded.remove(&node) {
                    self.side.unfolded.insert(node);
                }
            }
            Hit::Doc(node) => {
                self.act(NmkAction::OpenDoc(node), app);
                self.focus = Focus::List;
            }
            Hit::Revision(id) => {
                self.act(NmkAction::OpenRevision(id), app);
                self.focus = Focus::List;
            }
            Hit::Pending(id) => {
                if let Some(ns) = self.model.as_ref().and_then(|model| {
                    model
                        .ns
                        .iter()
                        .find(|ns| ns.pending.iter().any(|question| question.id == id))
                }) {
                    self.side.ns = ns.id.clone();
                }
                self.act(NmkAction::Pending(id), app);
                self.focus = Focus::Center;
            }
            Hit::Resume => self.act(NmkAction::ResumePause, app),
            Hit::CloseDetail => self.act(NmkAction::CloseDetail, app),
        }
    }

    /// Open a menu beside the row or button `hit` was painted at (the cursor's row for a menu
    /// opened with `m`). Example: (Menu("m1"), [Restart, …]) -> the menu at m1's `⋯`.
    fn open_menu(&self, hit: &Hit, items: Vec<MenuItem>, app: &mut WorkspaceApp) {
        if items.is_empty() {
            return;
        }
        let rect_of = |hit: &Hit| {
            let found = self.hits.iter().find(|(_, painted)| painted == hit);
            found.map(|(rect, _)| *rect)
        };
        let rect = rect_of(hit)
            .or_else(|| self.side.cursor.as_ref().and_then(rect_of))
            .unwrap_or_default();
        let menu = ContextMenu::new(rect.x, rect.y + 1, items);
        app.open_tui_layer(TuiLayer::Menu(menu));
    }

    /// The menu entries of agent `id`, e.g. "m1" -> [Restart, New session…, Stop].
    fn agent_menu(&self, id: &str, language: AppLanguage) -> Vec<MenuItem> {
        self.model.as_ref().map_or_else(Vec::new, |model| {
            nmk_agent_menu::items(model, &self.workspace, id, language)
        })
    }

    /// The agent of the row under the keyboard cursor, e.g. Ns("main") -> Some("c-main");
    /// Pending(_) -> None.
    fn cursor_agent(&self) -> Option<String> {
        self.agent_of(self.side.cursor.as_ref()?)
    }

    /// What the row under the keyboard cursor folds: the fold mark painted on its line. Example: the
    /// cursor on a project of the 文档 tree -> Some("shop#p1"); on n1 -> None.
    fn cursor_fold(&self) -> Option<String> {
        let cursor = self.side.cursor.as_ref()?;
        if let Hit::Fold(node) = cursor {
            return Some(node.clone());
        }
        let row = self.hits.iter().find(|(_, hit)| hit == cursor)?.0;
        self.hits.iter().find_map(|(rect, hit)| match hit {
            Hit::Fold(node) if row.contains(rect.x, rect.y) => Some(node.clone()),
            _ => None,
        })
    }

    /// The agent a row stands for: an NS row its main dialogue, an N or M row itself. Example:
    /// Agent("n1") -> Some("n1"); NewNs -> None.
    fn agent_of(&self, hit: &Hit) -> Option<String> {
        match hit {
            Hit::Ns(ns) => Some(self.model.as_ref()?.ns(ns)?.main.clone()),
            Hit::Agent(id) | Hit::Menu(id) => Some(id.clone()),
            _ => None,
        }
    }

    /// What a right click at this cell offers: the menu of the agent whose row or open terminal
    /// is there, and whether it is a row (its own menu) or the terminal (on top of the quick
    /// actions). Example: on n1's row -> (items, true); on a 待确认 row -> None.
    pub(super) fn right_click(
        &self,
        x: u16,
        y: u16,
        language: AppLanguage,
    ) -> Option<(Vec<MenuItem>, bool)> {
        if self.pane.rect.contains(x, y) {
            let (id, _) = self.pane.target.as_ref()?;
            return Some((self.agent_menu(id, language), false));
        }
        let (_, hit) = self.hits.iter().find(|(rect, _)| rect.contains(x, y))?;
        let id = self.agent_of(hit)?;
        Some((self.agent_menu(&id, language), true))
    }

    /// Queue an action for the runtime. Example: OpenNs("main") -> RuntimeEvent::Action.
    fn act(&self, action: NmkAction, app: &mut WorkspaceApp) {
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Action(self.workspace.clone(), action),
        )));
    }

    /// Close the center without stopping anything; the column takes the keyboard.
    /// Example: F7 on n1 -> n1 keeps running; F7 on a document or revision -> nothing shows.
    fn close(&mut self, app: &mut WorkspaceApp) {
        match self.center() {
            Center::Agent(id) => {
                let kind = self
                    .pane
                    .target
                    .as_ref()
                    .map_or(AgentKind::Codex, |(_, kind)| *kind);
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                    RuntimeEvent::Close(self.workspace.clone(), id, kind),
                )));
            }
            Center::Doc(_) | Center::Revision(_) | Center::Overview => {
                self.act(NmkAction::CloseDoc, app)
            }
            Center::Empty => {}
        }
        self.pane = Pane::default();
        self.focus = Focus::List;
    }

    /// Forward a key to the open terminal in its native protocol, through the runtime's one
    /// input route. Example: an arrow encoded for the CLI's current mode.
    fn pane_key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        let Some((id, kind)) = self.pane.target.clone() else {
            return;
        };
        self.pane.terminal.live();
        let modes = app
            .ctl
            .workspace
            .nmk_host(&self.workspace, &id)
            .map(WorkspaceTerminalHost::tui_key_modes)
            .unwrap_or_default();
        if let Some(bytes) = termframe::input::encode_key(&key, modes) {
            app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                RuntimeEvent::Input(self.workspace.clone(), id, kind, NmkInput::Keys(bytes)),
            )));
        }
    }
}

/// The 「+ NS」 form: the new NS's ID (letters, digits, -) and name. Example: ("search",
/// "Search") -> NS search with its main dialogue c-search.
fn new_ns_form(workspace: PathBuf, language: AppLanguage) -> FormDialog {
    FormDialog {
        title: i18n::text(language, "New NS").to_owned(),
        fields: vec![
            FormField::Text {
                label: i18n::text(language, "NS ID (a-z, 0-9, -)").to_owned(),
                value: String::new(),
            },
            FormField::Text {
                label: i18n::text(language, "Name").to_owned(),
                value: String::new(),
            },
        ],
        active: 0,
        submit: FormSubmit::NewNs(workspace),
        error: None,
    }
}

/// Paint a one-line note where nothing else is, e.g. "Starting Agent terminal...".
fn pane_note(frame: &mut [RenderLine], area: TuiRect, text: &str) {
    if area.is_empty() {
        return;
    }
    put(
        frame,
        TuiRect::new(area.x, area.y, area.width, 1),
        text,
        DIM,
        BG,
        false,
    );
}
