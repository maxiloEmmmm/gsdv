//! The TUI NMK view (docs/nmk-v2.md §7): on the left the NS as tabs over the shown NS's N / M /
//! 文档 and the global 待确认 list ([`nmk_side`]), in the center what the runtime shows (the
//! open agent's terminal, a spec document, drawn by the Markdown workbench "nmk-doc", the
//! revision of a document change, [`nmk_revision`], or the overview page, [`nmk_overview`]). A
//! right click anywhere, or
//! `m`, opens the menu ([`nmk_menu`]): the agent's own actions, the overview, the role settings, a
//! new NS, the pause. Clicks and keys become [`NmkAction`]s for the runtime; only tabs, folds,
//! scrolling and the keyboard owner are this view's own.
use super::nmk_side::{BG, DIM, FG, HEAD, Hit, SELECTED, Side, put};
use super::*;
use gsdv_core::nmk_view::{AgentTitle, Center, NmkAction, NmkView};
use std::sync::Arc;

/// Key of the Markdown workbench that shows a document in the center.
pub(super) const DOC_WORKBENCH: &str = "nmk-doc";

/// Which part takes the keyboard, e.g. the terminal after an agent opened.
#[derive(Default, Clone, Copy, PartialEq, Eq, Hash)]
enum Focus {
    /// The left part: the arrows, PageUp / PageDown and Home / End move ([`nmk_paging`]), Enter
    /// clicks, `m` opens the menu of the row.
    #[default]
    List,
    /// The center: the open agent's terminal, the document's workbench or the revision.
    Center,
}

/// The painted NMK view. Example: NS Main on tab M, c-main's terminal in the center.
#[derive(Default)]
pub(super) struct NmkTui {
    /// The line the user drags between the left part and the center.
    edge: nmk_edge::Edge,
    /// Workspace this view belongs to.
    workspace: PathBuf,
    /// The view model of the last sync.
    model: Option<Arc<NmkView>>,
    /// The left part's own state.
    side: Side,
    /// Where the view was last painted; a right click there opens its menu.
    area: TuiRect,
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
    /// The agent the left part's keys brought to the center: shown, not typed to, e.g. "c-shop".
    passed: Option<String>,
    /// Entries a key or click asked to see in the quick actions panel, e.g. m1's and the view's.
    asked: Option<Vec<MenuItem>>,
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
    /// Its title line with the terminal or the note in its place: a right click there is on the
    /// agent.
    area: TuiRect,
}

/// The document or step a row stands for. Example:
/// Doc("shop#p1/t1/a1") -> Some("shop#p1/t1/a1"); Agent("n1") -> None.
fn node_of(hit: &Hit) -> Option<&str> {
    match hit {
        Hit::Node(node) | Hit::Doc(node) => Some(node),
        _ => None,
    }
}

/// Cells a title keeps at least beside its buttons, e.g. "step · 导出… (n5)".
const TITLE_LEAST: u16 = 20;

/// The title of a page that is no agent's. Example: "shop / 导出" -> that alone.
fn plain_title(name: String) -> AgentTitle {
    AgentTitle {
        name,
        task: None,
        id: String::new(),
    }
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
            // Where the user was in this workspace, also before gsdv was closed.
            if let Some(ws) = app.ctl.current_workspace() {
                let place = &ws.nmk_settings.place;
                self.side.ns.clone_from(&place.ns);
                self.side.tab = place.tab;
            }
        }
        self.model = app.ctl.workspace.nmk_view_model(&path);
        if self.model.is_some() && !self.side.ns.is_empty() {
            app.ctl
                .workspace
                .nmk_remember_tab(&path, &self.side.ns, self.side.tab);
        }
        // While it shows it is read again each second.
        if self.model.is_some() && self.side.tab == nmk_side::Tab::Machines {
            self.side.machines = app.ctl.workspace.nmk_look_at_machines(&path);
        }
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
        // The center closed elsewhere (a stopped agent, F7): the left part takes the keyboard. Only
        // on the change, so a click whose action is still queued keeps the center's focus.
        if center == Center::Empty && self.seen != Center::Empty {
            self.focus = Focus::List;
        }
        // An agent opens, also the one restored at gsdv's start: the user types to it. One the
        // left part's keys only came by leaves them the keyboard.
        let opened = center
            .agent()
            .filter(|_| self.seen == Center::Empty)
            .filter(|id| self.passed.as_deref() != Some(*id));
        if opened.is_some() {
            self.focus = Focus::Center;
        }
        // The menu opened the overview.
        if center == Center::Overview && self.seen != Center::Overview {
            self.overview.open(&self.side.ns);
            self.focus = Focus::Center;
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

    /// Take what concerns the line between the left part and the center, before anything under the
    /// pointer gets it; returns (consumed, to be drawn again). Example: a drag over the terminal
    /// -> the left part follows, the CLI sees nothing.
    pub(super) fn edge_mouse(
        &mut self,
        event: &MouseEvent,
        app: &mut WorkspaceApp,
    ) -> (bool, bool) {
        let (used, changed, width) = self.edge.mouse(event);
        if let Some(points) = width {
            app.ctl
                .workspace
                .nmk_remember_side_width(&self.workspace, points);
        }
        (used, changed)
    }

    /// Draw the left part and the center; returns the cursor of the terminal
    /// with the keyboard. Example: c-main open -> its Codex screen in the center.
    pub(super) fn draw(
        &mut self,
        frame: &mut [RenderLine],
        area: TuiRect,
        app: &mut WorkspaceApp,
        notify: Option<&(tokio::runtime::Handle, uiloop::Coalescer<AppEvent>)>,
    ) -> Option<(u16, u16)> {
        self.sync(app);
        self.area = area;
        self.markdown = TuiRect::default();
        self.revision.rect = TuiRect::default();
        self.overview.rect = TuiRect::default();
        self.overview.due = None;
        self.pane.rect = TuiRect::default();
        self.pane.area = TuiRect::default();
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
        let place = app.ctl.current_workspace().map(|ws| &ws.nmk_settings.place);
        let dragged = place.and_then(|place| place.side_width);
        let side = self.edge.draw(frame, area, dragged);
        let none = Default::default();
        let folds = place.map_or(&none, |place| &place.folds);
        self.hits = nmk_side::draw(frame, side, &model, (&mut self.side, folds), language);
        let center = TuiRect::new(
            side.right() + 1,
            area.y,
            area.right().saturating_sub(side.right() + 1),
            area.height,
        );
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
                for (note, area) in [
                    ("Click an NS to open its main dialogue", header),
                    (
                        "Right click for overview, role settings, new NS and pause",
                        body,
                    ),
                ] {
                    pane_note(frame, area, i18n::text(language, note));
                }
                None
            }
            Center::Doc(node) => {
                let twin = model.twin_document(node).map(|(label, other)| {
                    let label = i18n::text(language, label);
                    (label, Hit::EditDoc(other.to_owned()))
                });
                let title = plain_title(model.doc_title(node));
                self.header(frame, header, &title, HEAD, twin, language);
                self.markdown = body;
                None
            }
            Center::Revision(_) => {
                if let Some(revision) = &model.revision {
                    let kind = i18n::text(language, "Document changes");
                    let title = plain_title(format!("{kind} · {}", revision.row.label));
                    self.header(frame, header, &title, HEAD, None, language);
                    let document = revision.document(&self.workspace);
                    let links = self.revision.draw(frame, body, revision, language);
                    self.hits.extend(links.into_iter().map(|area| {
                        let (document, link) = (document.clone(), area.target);
                        (area.rect, Hit::Reference { document, link })
                    }));
                }
                None
            }
            Center::Agent(id) => {
                self.pane.area = center;
                let title = model.agent_title(id, language);
                let menu = (i18n::text(language, "Actions"), Hit::Menu(id.clone()));
                self.header(frame, header, &title, FG, Some(menu), language);
                let workspace = self.workspace.clone();
                // One that ended keeps its last screen under the line that starts it again.
                let mut body = body;
                let stopped = model.stopped_line(id, language);
                if let Some(line) = stopped {
                    pane_note(frame, body, line);
                    let line = TuiRect::new(body.x, body.y, body.width, body.height.min(1));
                    self.hits.push((line, Hit::Agent(id.clone())));
                    let below = body.height.saturating_sub(2);
                    body = TuiRect::new(body.x, body.y + 2, body.width, below);
                }
                let Some(host) = app.ctl.workspace.nmk_host_mut(&workspace, id) else {
                    self.pane.terminal = Default::default();
                    let status = model.statuses.get(id).map(String::as_str);
                    let starting = i18n::text(language, "Starting Agent terminal...");
                    if let Some(note) = status.or(stopped.is_none().then_some(starting)) {
                        pane_note(frame, body, note);
                    }
                    return None;
                };
                self.pane.rect = body;
                let cursor = self.pane.terminal.draw(frame, body, host, notify);
                (self.focus == Focus::Center).then_some(cursor).flatten()
            }
        }
    }

    /// The center's title with its buttons: back, then the page's own. A long title is cut to leave
    /// them room ([`AgentTitle::rooms`]). Example: n5 of a step, Actions -> "step · 导出 CSV  ‹ 导出
    /// (n5)   [F7 Back]  [Actions]".
    fn header(
        &mut self,
        frame: &mut [RenderLine],
        header: TuiRect,
        title: &AgentTitle,
        color: (u8, u8, u8),
        own: Option<(&str, Hit)>,
        language: AppLanguage,
    ) {
        if header.height == 0 {
            return;
        }
        put(frame, header, "", color, BG, false);
        let cells = |text: &str| termframe::text::display_width(text) as u16;
        let back = format!("F7 {}", i18n::text(language, "Back"));
        let buttons: Vec<(String, Hit)> = [Some((back.as_str(), Hit::Back)), own]
            .into_iter()
            .flatten()
            .map(|(label, hit)| (format!("[{label}]"), hit))
            .collect();
        let taken: u16 = buttons.iter().map(|(label, _)| cells(label) + 2).sum();
        // Too narrow for both: the title alone.
        let room = match header.width.checked_sub(taken + 1) {
            Some(room) if room >= TITLE_LEAST => room,
            _ => header.width,
        };
        let task = title.task.as_ref().map(|task| format!(" ‹ {task}"));
        let task = task.unwrap_or_default();
        let widths = [&title.name, &task, &title.id].map(|text| f32::from(cells(text)));
        let (name, above) = AgentTitle::rooms(f32::from(room), widths, 1.0, 6.0);
        let mut x = header.x;
        for (text, width, ink, bold) in [
            (title.name.as_str(), name as usize, color, true),
            (&task, above as usize, DIM, false),
            (&title.id, widths[2] as usize, color, true),
        ] {
            let text = nmk_overview::shorten(text, width);
            let width = cells(&text).min(header.right() - x);
            if width == 0 {
                continue;
            }
            put(
                frame,
                TuiRect::new(x, header.y, width, 1),
                &text,
                ink,
                BG,
                bold,
            );
            x = (x + width + 1).min(header.right());
        }
        x += 2;
        for (button, hit) in buttons {
            let width = cells(&button);
            if x + width > header.right() {
                return;
            }
            let rect = TuiRect::new(x, header.y, width, 1);
            put(frame, rect, &button, FG, SELECTED, false);
            self.hits.push((rect, hit));
            x += width + 2;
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
    /// a revision, which its other keys scroll); the left part moves the cursor, clicks with
    /// Enter, opens the menu with `m`.
    /// Example: Down, Enter on "n1" -> n1 opens and takes the keyboard.
    pub(super) fn key(&mut self, key: KeyEvent, app: &mut WorkspaceApp) {
        self.sync(app);
        let press = key.kind != KeyEventKind::Release;
        if self.focus == Focus::Center {
            if key.code == KeyCode::F(7) && key.modifiers.is_empty() {
                if press {
                    self.close(app);
                }
            } else if let Some(id) = self.stopped(app) {
                if press && key.code == KeyCode::Enter {
                    self.click(Hit::Agent(id), app);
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
        let Some(model) = self.model.clone() else {
            return;
        };
        match key.code {
            KeyCode::Up | KeyCode::Down => {
                let tab = self.side.tab;
                self.side.step(key.code == KeyCode::Down);
                if self.side.tab != tab {
                    self.come_back(app);
                }
            }
            KeyCode::Left | KeyCode::Right => {
                let ns = self.side.ns.clone();
                let fold = self.side.sideways(key.code == KeyCode::Right, &model.ns);
                if let Some(node) = fold {
                    self.click(Hit::Fold(node), app);
                } else if self.side.ns != ns {
                    self.come_to_ns(app);
                }
            }
            KeyCode::PageUp | KeyCode::PageDown | KeyCode::Home | KeyCode::End => {
                let ns = self.side.ns.clone();
                self.side.page(key.code, &model.ns);
                if self.side.ns != ns {
                    self.come_to_ns(app);
                }
            }
            KeyCode::Char('m') if key.modifiers.is_empty() => {
                let cursor = self.side.cursor.clone();
                let agent = cursor.as_ref().and_then(|hit| self.agent_of(hit));
                let node = cursor.as_ref().and_then(node_of);
                self.ask_menu((agent.as_deref(), node), app);
            }
            KeyCode::Enter => {
                if let Some(hit) = self.side.cursor.clone() {
                    self.click(hit, app);
                }
            }
            KeyCode::Char('o') if key.modifiers.is_empty() => {
                if let Some(hit) = self.cursor_open() {
                    self.click(hit, app);
                }
            }
            KeyCode::Tab if self.center() != Center::Empty => self.focus = Focus::Center,
            KeyCode::F(7) if key.modifiers.is_empty() => self.close(app),
            _ => {}
        }
    }

    /// The agent in the center when it does not run: Enter starts it, no other key does
    /// anything. Example: c-main after a restart of gsdv -> Some("c-main").
    fn stopped(&self, app: &WorkspaceApp) -> Option<String> {
        let id = &self.pane.target.as_ref()?.0;
        let model = self.model.as_ref()?;
        model.stopped_line(id, app.ctl.app_language)?;
        Some(id.clone())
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
        if self.stopped(app).is_some() {
            return;
        }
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
            if self.side.ns_rect.contains(x, y) {
                self.click(Hit::MoreNs(delta > 0), app);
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
                // The cursor goes along on what it can stand on.
                if matches!(hit, Hit::Ns(_) | Hit::Tab(_)) || self.side.order.contains(&hit) {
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

    /// The text at this cell that the mouse selects by itself: the open agent's terminal unless its
    /// program handles the mouse, or a revision. Example: on c-main's Codex -> its pane.
    pub(super) fn text_area_at(&self, x: u16, y: u16) -> Option<TuiRect> {
        let pane = Some(self.pane.rect).filter(|_| !self.pane.terminal.takes_mouse());
        pane.into_iter()
            .chain([self.revision.rect])
            .find(|rect| rect.contains(x, y))
    }

    /// Do what the overview page asks for. Example: Act(Pending("d7")) -> as the 待确认 row d7.
    fn answer(&mut self, ask: nmk_overview::Ask, app: &mut WorkspaceApp) {
        match ask {
            nmk_overview::Ask::Nothing => {}
            nmk_overview::Ask::Close => self.close(app),
            nmk_overview::Ask::Act(NmkAction::Pending(id)) => self.click(Hit::Pending(id), app),
            nmk_overview::Ask::Act(NmkAction::OpenDoc(node)) => self.click(Hit::Doc(node), app),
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
            Hit::Ns(ns) => {
                let shown = ns == self.side.ns;
                self.side.show_ns(&ns);
                match shown {
                    true => self.act(NmkAction::OpenNs(ns), app),
                    false => self.come_to_ns(app),
                }
                self.focus = Focus::Center;
            }
            Hit::MoreNs(down) => {
                let by = if down { 1 } else { -1 };
                self.side.ns_scroll = self.side.ns_scroll.saturating_add_signed(by);
            }
            Hit::Menu(id) => self.ask_menu((Some(&id), None), app),
            Hit::Tab(tab) if tab == self.side.tab => self.side.show_tab(tab),
            Hit::Tab(tab) => {
                self.side.show_tab(tab);
                self.come_back(app);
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
                let tab = self.side.tab;
                app.ctl.workspace.nmk_turn_fold(&self.workspace, tab, &node);
            }
            // Beside the agent, which keeps the center and the keyboard.
            Hit::Doc(node) => {
                let show = gsdv_core::panel::host::PanelUiCommand::ShowDocument(node);
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                    gsdv_core::panel::host::PanelAppEvent::Ui(show),
                )));
            }
            Hit::File(path) => {
                let show = gsdv_core::panel::host::PanelUiCommand::ShowFile(path);
                app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                    gsdv_core::panel::host::PanelAppEvent::Ui(show),
                )));
            }
            Hit::Reference { document, link } => app.ctl.open_reference(document, &link),
            Hit::EditDoc(node) => {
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
            Hit::Back => self.close(app),
            Hit::Resume => self.act(NmkAction::ResumePause, app),
        }
    }

    /// The user came to another tab: the agent they last opened of it shows again; the keyboard
    /// stays in the left part. Example: n5 opened, tab M with m1, tab N -> n5 in the center.
    fn come_back(&mut self, app: &mut WorkspaceApp) {
        let (ns, tab) = (&self.side.ns, self.side.tab);
        let agent = app.ctl.workspace.nmk_come_back(&self.workspace, ns, tab);
        if let Some(id) = agent {
            self.passed = Some(id.clone());
            self.act(NmkAction::ReturnTo(id), app);
        }
    }

    /// The user switched to the NS that shows now: what the center had of it last shows again, with
    /// its tab, else its main dialogue; by keys, the keyboard stays in the left part.
    /// Example: n5 opened in Main, a look at Shop, Main -> n5.
    fn come_to_ns(&mut self, app: &mut WorkspaceApp) {
        let ns = self.side.ns.clone();
        let action = match app.ctl.workspace.nmk_back_to_ns(&self.workspace, &ns) {
            Some((id, tab)) => {
                self.side.show_tab(tab);
                self.passed = Some(id.clone());
                NmkAction::ReturnTo(id)
            }
            None => {
                self.passed = self.agent_of(&Hit::Ns(ns.clone()));
                NmkAction::OpenNs(ns)
            }
        };
        self.act(action, app);
    }

    /// Ask for the quick actions panel with the entries of `agent` (None: the view's own alone).
    /// Example: `⋯` of m1 -> [Restart, …, Overview, …] at the next [`Self::take_menu`].
    fn ask_menu(&mut self, on: (Option<&str>, Option<&str>), app: &WorkspaceApp) {
        if let Some(model) = &self.model {
            self.asked = Some(nmk_menu::items(app, model, on, &self.side.ns));
        }
    }

    /// The entries asked for since the last call; the caller opens the panel. Example: after `m` on
    /// m1's row -> Some([Restart, …]); then None.
    pub(super) fn take_menu(&mut self) -> Option<Vec<MenuItem>> {
        self.asked.take()
    }

    /// What the `>_` of the row under the keyboard cursor opens. Example: the cursor on task 导出 with
    /// n3 -> Some(Agent("n3")); on a row without one -> None.
    fn cursor_open(&self) -> Option<Hit> {
        let cursor = self.side.cursor.as_ref()?;
        let row = self.hits.iter().find(|(_, hit)| hit == cursor)?.0;
        let mut on_row = self
            .hits
            .iter()
            .filter(|(rect, _)| row.contains(rect.x, rect.y));
        let open = on_row.find(|(_, hit)| matches!(hit, Hit::Agent(_) | Hit::Node(_)));
        open.map(|(_, hit)| hit.clone())
    }

    /// The agent a part stands for: an NS its main dialogue, an N or M row itself. Example:
    /// Agent("n1") -> Some("n1"); Pending(_) -> None.
    fn agent_of(&self, hit: &Hit) -> Option<String> {
        match hit {
            Hit::Ns(ns) => Some(self.model.as_ref()?.ns(ns)?.main.clone()),
            Hit::Agent(id) | Hit::Menu(id) => Some(id.clone()),
            _ => None,
        }
    }

    /// The menu a right click at this cell opens: that of the agent whose row or open terminal is
    /// there, anywhere else in the view the workspace's own actions. The terminal's program never
    /// gets the right click. Example: on n1's row -> [Restart, …, ─, Overview, …]; on a 待确认 row
    /// -> [Overview, …]; outside the view -> None.
    pub(super) fn right_click(&self, x: u16, y: u16, app: &WorkspaceApp) -> Option<Vec<MenuItem>> {
        let model = self.model.as_ref().filter(|_| self.area.contains(x, y))?;
        let (agent, node) = if self.pane.area.contains(x, y) {
            (self.pane.target.as_ref().map(|(id, _)| id.clone()), None)
        } else {
            let mut under = self.hits.iter().filter(|(rect, _)| rect.contains(x, y));
            let agent = under.clone().find_map(|(_, hit)| self.agent_of(hit));
            (agent, under.find_map(|(_, hit)| node_of(hit)))
        };
        let on = (agent.as_deref(), node);
        Some(nmk_menu::items(app, model, on, &self.side.ns))
    }

    /// Queue an action for the runtime. Example: OpenNs("main") -> RuntimeEvent::Action.
    fn act(&self, action: NmkAction, app: &mut WorkspaceApp) {
        app.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
            RuntimeEvent::Action(self.workspace.clone(), action),
        )));
    }

    /// Close the center without stopping anything; the column takes the keyboard.
    /// Example: F7 on n1 -> n1 keeps running; F7 on a document or revision -> the agent behind it.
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
        self.passed = None;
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
