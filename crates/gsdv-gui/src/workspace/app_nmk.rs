//! The desktop NMK view (docs/nmk-v2.md §7): the workspace pause with 「确认恢复」 across the
//! top ([`app_nmk_pause`](super::app_nmk_pause)); on the left the NS as tabs over the shown NS's N / M / 文档 and the global 待确认 list
//! ([`app_nmk_side`](super::app_nmk_side)); in the center what the runtime shows (the open
//! agent's terminal, a spec document, the revision of a document change or the overview page,
//! [`app_nmk_overview`](super::app_nmk_overview)). A right click anywhere opens the quick actions panel
//! ([`app_nmk_menu`](super::app_nmk_menu)). Everything shown comes from the runtime's
//! view model; clicks become [`NmkAction`]s. Only the shown NS, the tab and the folds are this
//! view's own.
use super::app_nmk_side::{Hit, Tab};
use super::*;
use gsdv_core::nmk_view::{AgentTitle, Center, MenuOp, NmkAction, NmkView};

/// Narrowest left part and center the user can drag to, in points: a terminal of about 40
/// columns, a document row with its state.
const SIDE_MIN: f32 = 260.0;
const CENTER_MIN: f32 = 360.0;
/// Height the view keeps above a docked panel: the center's header and some rows of its terminal.
const HEIGHT_MIN: f32 = 200.0;
/// The gap between the two at most.
const GAP: f32 = 16.0;

/// Width of the left part in points: what the user dragged it to as far as the window has room,
/// else a share of the window. Example: (1560, None) -> 560; (1560, Some(300)) -> 300;
/// (700, Some(600)) -> 324; (640, None) -> 264.
fn side_width(width: f32, dragged: Option<u16>) -> f32 {
    let most = side_most(width);
    match dragged {
        Some(points) => f32::from(points).clamp(SIDE_MIN, most),
        None => (width * 0.36).clamp(360.0, 560.0).min(most),
    }
    .min(width)
}

/// Widest left part that leaves the center its minimum in a view `width` wide. Example: 700 -> 324.
fn side_most(width: f32) -> f32 {
    (width - GAP - CENTER_MIN).max(SIDE_MIN)
}

/// What the view keeps beside or above a docked panel: the list as wide as the user dragged it
/// (else at its narrowest) and the center; the list gives way first when that is more than `most`
/// wide. Example: (1200, Some(300)) -> 676 by 200; (640, Some(300)) -> 640 by 200.
pub(super) fn view_min(most: f32, dragged: Option<u16>) -> egui::Vec2 {
    let side = dragged.map_or(SIDE_MIN, |points| f32::from(points).max(SIDE_MIN));
    let least = SIDE_MIN + GAP + CENTER_MIN;
    egui::vec2((side + GAP + CENTER_MIN).min(most).max(least), HEIGHT_MIN)
}

/// The line between the left part and the center, which the user drags: blue under the pointer.
/// Returns the width dragged to. Example: pointer 420 points right of `rect`'s left -> Some(420).
fn side_edge(ui: &Ui, rect: Rect, side: f32) -> Option<u16> {
    let x = rect.left() + side;
    // Mostly in the gap between the two, so neither the list nor the terminal loses its clicks.
    let gap = ui.spacing().item_spacing.x.max(4.0);
    let grip = Rect::from_x_y_ranges(x - 3.0..=x + gap, rect.y_range());
    let id = ui.scope_id().with("nmk-side-edge");
    let response = ui.interact(grip, id, Sense::drag());
    let active = response.hovered() || response.dragged();
    if active {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
    }
    let stroke = if active {
        Stroke::new(2.0, theme::primary())
    } else {
        Stroke::new(1.0, theme::border())
    };
    ui.painter().vline(x, rect.y_range(), stroke);
    let pointer = response
        .dragged()
        .then(|| response.interact_pointer_pos())??;
    let dragged = (pointer.x - rect.left()).clamp(SIDE_MIN, side_most(rect.width()));
    Some(dragged.round() as u16)
}

/// The GUI NMK view's own state: which NS and tab show and the parsed document of the center; the
/// folds are the workspace's ([`gsdv_core::nmk_model::NmkFolds`]). Example: NS "main" on tab M.
#[derive(Default)]
pub(super) struct NmkGui {
    /// Workspace this state belongs to; another workspace starts fresh, e.g. "/w".
    pub(super) workspace: PathBuf,
    /// NS whose tabs show, e.g. "main"; empty or gone picks the first.
    pub(super) ns: String,
    /// Which row of NS tabs shows beside the chosen one's, when they take more than two.
    pub(super) ns_scroll: usize,
    /// Points the wheel turned over the NS tabs since they last scrolled.
    pub(super) ns_wheel: f32,
    /// The keyboard's cursor in the left part.
    pub(super) keys: super::app_nmk_keys::Keys,
    /// The shown tab, e.g. Tab::M.
    pub(super) tab: Tab,
    /// The machines as last read, while the tab 「机器」 shows.
    pub(super) machines: Arc<gsdv_core::nmk_machines::Machines>,
    /// The agent whose row has been scrolled into view since the center shows it, e.g. "n3".
    pub(super) revealed: Option<String>,
    /// The overview page: tab, window, selection.
    pub(super) overview: super::app_nmk_overview::OverviewGui,
    /// The parsed text of the center's document or revision.
    pub(super) doc: Option<super::app_nmk_doc::ParsedDoc>,
    /// Key of the revision text already scrolled to its first change, e.g. 0x3f2a….
    pub(super) landed: u64,
    /// Key of the last background parse asked for (only its result is kept), e.g. 0x3f2a….
    pub(super) doc_requested: u64,
}

/// The title of a page that is no agent's. Example: "shop / 导出" -> that alone.
fn plain_title(name: String) -> AgentTitle {
    AgentTitle {
        name,
        task: None,
        id: String::new(),
    }
}

/// The center's title in the width that is left, cut by [`AgentTitle::rooms`]. Example: n5 of a
/// step -> "step · 导出 CSV", dim "‹ 导出", "(n5)".
fn center_title(ui: &mut Ui, title: &AgentTitle) {
    let size = egui_antd::ThemeMetrics::current(ui)
        .font(egui_antd::Size::Middle)
        .size;
    let task = title.task.as_ref().map(|task| format!("‹ {task}"));
    let parts = [
        (title.name.clone(), true),
        (task.unwrap_or_default(), false),
        (title.id.clone(), true),
    ];
    let line = |(text, strong): &(String, bool), width: f32| {
        let ink = if *strong {
            theme::text()
        } else {
            theme::muted()
        };
        let mut format = egui::TextFormat::simple(egui::FontId::proportional(size), ink);
        if *strong {
            format.coords.push("wght", 600.0);
        }
        let mut job = egui::text::LayoutJob::single_section(text.clone(), format);
        job.wrap = egui::text::TextWrapping::truncate_at_width(width);
        ui.painter().layout_job(job)
    };
    let widths = [0, 1, 2].map(|at| line(&parts[at], f32::INFINITY).size().x);
    let gap = ui.spacing().item_spacing.x;
    let (name, task) = AgentTitle::rooms(ui.available_width(), widths, gap, 48.0);
    let cut = [name, task, widths[2]].map(f32::ceil);
    let shown: Vec<_> = (0..3)
        .filter(|&at| cut[at] > 0.0)
        .map(|at| line(&parts[at], cut[at]))
        .collect();
    for galley in shown {
        ui.label(galley);
    }
}

impl GsdvGuiApp {
    /// Present the NMK view of the active workspace. Example: Main with c-main in the center
    /// -> NS tabs and lists | c-main's terminal.
    pub(super) fn nmk_surface(&mut self, ui: &mut Ui) {
        let index = self.ctl.active_workspace();
        let path = self.ctl.workspace.slots[index].data.path.clone();
        let language = self.ctl.app_language;
        if let Some(error) = self.ctl.workspace.slots[index].workflow.load_error.as_ref() {
            egui_antd::typography(ui, egui_antd::TextKind::Secondary, error);
        }
        let Some(model) = self.ctl.workspace.nmk_view_model(&path) else {
            // An unreadable ledger keeps NMK down: say why instead of waiting forever.
            let note = match self.ctl.workspace.nmk_ledger_unreadable(&path) {
                Some(reason) => i18n::text_with_arg(
                    language,
                    "NMK ledger unreadable (file kept, NMK stays off): {reason}",
                    "{reason}",
                    reason,
                ),
                None => i18n::text(language, "Starting Agent terminal...").to_owned(),
            };
            ui.centered_and_justified(|ui| {
                egui_antd::typography(ui, egui_antd::TextKind::Secondary, note)
            });
            return;
        };
        if self.nmk.workspace != path {
            // Where the user was in this workspace, also before gsdv was closed.
            let place = &self.ctl.workspace.slots[index].data.nmk_settings.place;
            self.nmk = NmkGui {
                workspace: path.clone(),
                ns: place.ns.clone(),
                tab: place.tab,
                ..Default::default()
            };
        }
        if model.ns(&self.nmk.ns).is_none() {
            self.nmk.ns = model.ns.first().map(|ns| ns.id.clone()).unwrap_or_default();
        }
        self.ctl
            .workspace
            .nmk_remember_tab(&path, &self.nmk.ns, self.nmk.tab);
        // While it shows it is read again each second.
        if self.nmk.tab == Tab::Machines {
            self.nmk.machines = self.ctl.workspace.nmk_look_at_machines(&path);
        }
        let before = (self.nmk.ns.clone(), self.nmk.tab);
        let mut hit = None;
        let id = ui.make_persistent_id("nmk-view");
        let view = ui.interact(ui.available_rect_before_wrap(), id, egui::Sense::hover());
        if let Some(pause) = &model.pause {
            super::app_nmk_pause::pause_line(ui, pause, language, &mut hit);
        }
        let rect = ui.available_rect_before_wrap();
        let dragged = self.ctl.workspace.slots[index]
            .data
            .nmk_settings
            .place
            .side_width;
        let side = side_width(rect.width(), dragged);
        // The strip puts its spacing between the two cells.
        let center = (rect.width() - side - ui.spacing().item_spacing.x).max(1.0);
        let mut center_rect = Rect::NOTHING;
        let free =
            self.center_surface_accepts_keyboard_input() && !egui::Popup::is_any_open(ui.ctx());
        StripBuilder::new(ui)
            .clip(true)
            .size(Size::exact(side))
            .size(Size::exact(center))
            .horizontal(|mut strip| {
                strip.cell(|ui| {
                    let area = ui.max_rect();
                    let opened = self.nmk.keys(ui, &model, area, free);
                    let folds = &self.ctl.workspace.slots[index]
                        .data
                        .nmk_settings
                        .place
                        .folds;
                    let state = (&mut self.nmk, folds);
                    super::app_nmk_side::side(ui, &model, state, language, &mut hit);
                    hit = hit.take().or(opened);
                });
                strip.cell(|ui| {
                    center_rect = ui.max_rect();
                    self.nmk_center(ui, &path, &model, &mut hit);
                });
            });
        // After both parts, so the edge is above them.
        if let Some(points) = side_edge(ui, rect, side) {
            self.ctl.workspace.nmk_remember_side_width(&path, points);
        }
        self.nmk_menu(ui, (&view, center_rect), &model, &mut hit);
        // By a key: the left part keeps the keyboard.
        if self.nmk.ns != before.0 {
            self.nmk.keys.held = true;
            let action = self.nmk_come_to_ns(&path);
            self.nmk_act(&path, action);
        }
        if let Some(hit) = hit {
            self.nmk_click(&path, &model, hit);
        }
        // By a click or a key: the agent last opened of the tab shows again, its row in view.
        if self.nmk.ns == before.0 && self.nmk.tab != before.1 {
            self.nmk.revealed = None;
            ui.ctx().request_repaint();
            let (ns, tab) = (&self.nmk.ns, self.nmk.tab);
            if let Some(id) = self.ctl.workspace.nmk_come_back(&path, ns, tab) {
                self.nmk_act(&path, NmkAction::ReturnTo(id));
            }
        }
    }

    /// The user switched to the NS that shows now: what the center had of it last is to show again,
    /// with its tab, else its main dialogue. Example: n5 opened in Main, a look at Shop, Main ->
    /// ReturnTo("n5"), tab N.
    fn nmk_come_to_ns(&mut self, path: &Path) -> NmkAction {
        let ns = self.nmk.ns.clone();
        match self.ctl.workspace.nmk_back_to_ns(path, &ns) {
            Some((id, tab)) => {
                self.nmk.tab = tab;
                self.nmk.revealed = None;
                NmkAction::ReturnTo(id)
            }
            None => NmkAction::OpenNs(ns),
        }
    }

    /// The center: a header with what shows and 「Close」, then the agent's terminal, the
    /// document or the revision. Example: Agent("c-main") -> "Main · Main dialogue (c-main)" over its PTY.
    fn nmk_center(&mut self, ui: &mut Ui, path: &Path, model: &NmkView, hit: &mut Option<Hit>) {
        let language = self.ctl.app_language;
        let title = match &model.center {
            Center::Overview => {
                if let Some(overview) = self.ctl.workspace.nmk_overview_model(path, language) {
                    let state = &mut self.nmk.overview;
                    super::app_nmk_overview::page(ui, &overview, state, language, hit);
                }
                return;
            }
            Center::Empty => {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() / 2.0 - 24.0).max(0.0));
                    for note in [
                        "Click an NS to open its main dialogue",
                        "Right click for overview, role settings, new NS and pause",
                    ] {
                        let note = i18n::text(language, note);
                        egui_antd::typography(ui, egui_antd::TextKind::Secondary, note);
                    }
                });
                return;
            }
            Center::Agent(id) => model.agent_title(id, language),
            Center::Doc(node) => plain_title(model.doc_title(node)),
            Center::Revision(_) => {
                let kind = i18n::text(language, "Document changes");
                let label = model
                    .revision
                    .as_ref()
                    .map(|shown| shown.row.label.as_str());
                plain_title(format!("{kind} · {}", label.unwrap_or_default()))
            }
        };
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add(
                        egui_antd::Button::new(i18n::text(language, "Close"))
                            .size(egui_antd::Size::Small),
                    )
                    .clicked()
                {
                    *hit = Some(Hit::CloseCenter);
                }
                if let Center::Doc(node) = &model.center {
                    self.nmk_doc_buttons(ui, node);
                    if let Some((label, other)) = model.twin_document(node) {
                        let label = i18n::text(language, label);
                        let button = egui_antd::Button::new(label).size(egui_antd::Size::Small);
                        if ui.add(button).clicked() {
                            *hit = Some(Hit::EditDoc(other.to_owned()));
                        }
                    }
                }
                // The buttons first: the title has what they leave.
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    center_title(ui, &title);
                });
            });
        });
        match &model.center {
            Center::Overview | Center::Empty => {}
            Center::Doc(node) => {
                if !self.nmk_doc_editor(ui, node) {
                    self.nmk_doc(ui, node);
                }
            }
            Center::Revision(_) => {
                if let Some(revision) = &model.revision {
                    self.nmk_revision(ui, revision);
                }
            }
            Center::Agent(id) => {
                // The open agent's terminal has one quick-reply row under it; dimmed until the
                // terminal is up.
                let replies = self.ctl.runtime_settings.agent_quick_replies.clone();
                let enabled = self.ctl.workspace.nmk_host(path, id).is_some();
                let stopped = model.stopped_line(id, language);
                if let Some(line) = stopped
                    && self.nmk_stopped_line(ui, line)
                {
                    *hit = Some(Hit::Agent(id.clone()));
                }
                let enabled = enabled && stopped.is_none();
                let ((), reply) = super::app_terminal_ui::with_agent_quick_reply_row(
                    ui,
                    &replies,
                    enabled,
                    |ui| self.nmk_terminal_surface(ui, path, id, stopped.is_none()),
                );
                if let Some(reply) = reply {
                    let kind = self.nmk_kind(id);
                    self.queue_nmk_input(
                        path,
                        id,
                        kind,
                        gsdv_core::workspace::nmk::NmkInput::Reply(reply),
                    );
                }
            }
        }
    }

    /// Do what `hit` stands for in the NMK view shown, e.g. Op(Stop of m1) from the quick actions
    /// panel -> the question; nothing without a view.
    pub(super) fn nmk_hit(&mut self, hit: Hit) {
        let index = self.ctl.active_workspace();
        let Some(slot) = self.ctl.workspace.slots.get(index) else {
            return;
        };
        let path = slot.data.path.clone();
        if let Some(model) = self.ctl.workspace.nmk_view_model(&path) {
            self.nmk_click(&path, &model, hit);
        }
    }

    /// The CLI of agent `id` in the active workspace, e.g. "c-main" -> Codex.
    pub(super) fn nmk_kind(&self, id: &str) -> AgentKind {
        let workspace = &self.ctl.workspace.slots[self.ctl.active_workspace()].data;
        self.ctl.workspace.nmk_agent_kind(workspace, id)
    }

    /// Do what a click does: view state changes here, everything else is an action for the
    /// runtime. Example: Pending("d1") -> d1's NS shows, RuntimeEvent::Action(Pending("d1")).
    fn nmk_click(&mut self, path: &Path, model: &NmkView, hit: Hit) {
        self.nmk.keys_after(&hit);
        let action = match hit {
            Hit::Ns(ns) if ns == self.nmk.ns => NmkAction::OpenNs(ns),
            Hit::Ns(ns) => {
                self.nmk.ns = ns;
                self.nmk_come_to_ns(path)
            }
            // The menu took it.
            Hit::Menu(_) | Hit::DocMenu(_) => return,
            Hit::Op(entry) => {
                let dialog = match (entry.op, entry.confirm) {
                    (MenuOp::Act(action), None) => {
                        if action == NmkAction::OpenOverview {
                            self.nmk.overview.page.open(&self.nmk.ns);
                        }
                        self.nmk_act(path, action);
                        return;
                    }
                    (MenuOp::Act(action), Some(message)) => AppDialog::NmkConfirm {
                        workspace: path.to_owned(),
                        message,
                        action,
                    },
                    (MenuOp::Settings, _) => {
                        let index = self.ctl.active_workspace();
                        AppDialog::NmkSettings {
                            workspace: path.to_owned(),
                            settings: Box::new(self.ctl.workspace.nmk_model_settings(index)),
                            ns: Some(self.nmk.ns.clone()),
                        }
                    }
                    (MenuOp::Rename { of, name }, _) => AppDialog::NmkRename {
                        workspace: path.to_owned(),
                        of,
                        name,
                    },
                    (MenuOp::NewNs, _) => AppDialog::NewNs {
                        workspace: path.to_owned(),
                        id: String::new(),
                        label: String::new(),
                    },
                };
                self.ctl.set_active_app_dialog(Some(dialog));
                return;
            }
            Hit::Tab(tab) => {
                self.nmk.tab = tab;
                return;
            }
            Hit::Fold(node) => {
                let tab = self.nmk.tab;
                self.ctl.workspace.nmk_turn_fold(path, tab, &node);
                return;
            }
            Hit::Agent(id) => NmkAction::OpenAgent(id),
            Hit::Node(node) => NmkAction::OpenNode {
                ns: self.nmk.ns.clone(),
                node,
            },
            // Beside the agent, which keeps the center.
            Hit::Doc(node) => {
                let show = gsdv_core::panel::host::PanelUiCommand::ShowDocument(node);
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                    gsdv_core::panel::host::PanelAppEvent::Ui(show),
                )));
                return;
            }
            Hit::File(file) => {
                let show = gsdv_core::panel::host::PanelUiCommand::ShowFile(file);
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Panel(
                    gsdv_core::panel::host::PanelAppEvent::Ui(show),
                )));
                return;
            }
            Hit::EditDoc(node) => NmkAction::OpenDoc(node),
            Hit::Revision(id) => NmkAction::OpenRevision(id),
            Hit::Pending(id) => {
                if let Some(ns) = model
                    .ns
                    .iter()
                    .find(|ns| ns.pending.iter().any(|question| question.id == id))
                {
                    self.nmk.ns = ns.id.clone();
                }
                NmkAction::Pending(id)
            }
            Hit::Resume => NmkAction::ResumePause,
            Hit::CloseCenter => match &model.center {
                Center::Agent(id) => {
                    // Closing hides the terminal; the agent keeps running.
                    let kind = self.nmk_kind(id);
                    self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::Nmk(
                        RuntimeEvent::Close(path.to_owned(), id.clone(), kind),
                    )));
                    return;
                }
                Center::Doc(_) | Center::Revision(_) | Center::Overview => NmkAction::CloseDoc,
                Center::Empty => return,
            },
        };
        self.nmk_act(path, action);
    }
}
