//! The desktop NMK view (docs/nmk-v2.md §7): the workspace pause with 「确认恢复」 across the
//! top; on the left the NS as tabs over the shown NS's N / M / 文档 and the global 待确认 list
//! ([`app_nmk_side`](super::app_nmk_side)); in the center what the runtime shows (the open
//! agent's terminal, a spec document, the revision of a document change or the overview page,
//! [`app_nmk_overview`](super::app_nmk_overview)); beside it the detail panel of a clicked 待确认 item
//! ([`app_nmk_detail`](super::app_nmk_detail)). A right click anywhere opens the quick actions panel
//! ([`app_nmk_menu`](super::app_nmk_menu)). Everything shown comes from the runtime's
//! view model; clicks become [`NmkAction`]s. Only the shown NS, the tab and the folds are this
//! view's own.
use super::app_nmk_side::{Hit, Tab};
use super::*;
use gsdv_core::nmk_view::{Center, MenuOp, NmkAction, NmkView};

/// Width of the left part in points, e.g. 520 in a 1560-point window.
fn side_width(width: f32) -> f32 {
    (width * 0.36).clamp(360.0_f32.min(width), 560.0)
}

/// Width of the detail panel in points, e.g. 340.
const DETAIL_WIDTH: f32 = 340.0;

/// The GUI NMK view's own state: which NS and tab show, the unfolded document nodes and the parsed
/// document of the center. Example: NS "main" on tab M with {"shop"} unfolded.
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
    /// The shown tab, e.g. Tab::M.
    pub(super) tab: Tab,
    /// Unfolded document nodes by spec ID (every node starts folded), e.g. {"shop"}.
    pub(super) unfolded: BTreeSet<String>,
    /// The overview page: tab, window, selection.
    pub(super) overview: super::app_nmk_overview::OverviewGui,
    /// The parsed text of the center's document or revision.
    pub(super) doc: Option<super::app_nmk_doc::ParsedDoc>,
    /// Key of the revision text already scrolled to its first change, e.g. 0x3f2a….
    pub(super) landed: u64,
    /// Key of the last background parse asked for (only its result is kept), e.g. 0x3f2a….
    pub(super) doc_requested: u64,
}

impl GsdvGuiApp {
    /// Present the NMK view of the active workspace. Example: Main with c-main in the center
    /// and d1's detail open -> NS tabs and lists | c-main's terminal | "Awaiting reply d1".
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
        let mut hit = None;
        let id = ui.make_persistent_id("nmk-view");
        let view = ui.interact(ui.available_rect_before_wrap(), id, egui::Sense::hover());
        if let Some(pause) = &model.pause {
            nmk_pause_banner(ui, pause, language, &mut hit);
        }
        let rect = ui.available_rect_before_wrap();
        let side = side_width(rect.width());
        let detail = if model.detail.is_some() {
            DETAIL_WIDTH.min((rect.width() - side) / 2.0)
        } else {
            0.0
        };
        // The strip puts its spacing between the three cells.
        let gaps = ui.spacing().item_spacing.x * 2.0;
        let center = (rect.width() - side - detail - gaps).max(1.0);
        let mut center_rect = Rect::NOTHING;
        StripBuilder::new(ui)
            .clip(true)
            .size(Size::exact(side))
            .size(Size::exact(center))
            .size(Size::exact(detail))
            .horizontal(|mut strip| {
                strip.cell(|ui| {
                    super::app_nmk_side::side(ui, &model, &mut self.nmk, language, &mut hit);
                    let line = ui.max_rect().right_top()..=ui.max_rect().right_bottom();
                    ui.painter()
                        .line_segment([*line.start(), *line.end()], (1.0, theme::border()));
                });
                strip.cell(|ui| {
                    center_rect = ui.max_rect();
                    self.nmk_center(ui, &path, &model, &mut hit);
                });
                strip.cell(|ui| {
                    if let Some(question) = &model.detail {
                        super::app_nmk_detail::detail(ui, question, language, &mut hit);
                    }
                });
            });
        self.nmk_menu(ui, (&view, center_rect), &model, &mut hit);
        if let Some(hit) = hit {
            self.nmk_click(&path, &model, hit);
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
            Center::Doc(node) => model.doc_title(node),
            Center::Revision(_) => {
                let kind = i18n::text(language, "Document changes");
                let label = model
                    .revision
                    .as_ref()
                    .map(|shown| shown.row.label.as_str());
                format!("{kind} · {}", label.unwrap_or_default())
            }
        };
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            egui_antd::typography(ui, egui_antd::TextKind::Strong, &title);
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
                            *hit = Some(Hit::Doc(other.to_owned()));
                        }
                    }
                }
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
                let ((), reply) = super::app_terminal_ui::with_agent_quick_reply_row(
                    ui,
                    &replies,
                    enabled,
                    |ui| self.nmk_terminal_surface(ui, path, id),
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
        let action = match hit {
            Hit::Ns(ns) => {
                self.nmk.ns = ns.clone();
                NmkAction::OpenNs(ns)
            }
            // The menu took it.
            Hit::Menu(_) => return,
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
                if !self.nmk.unfolded.remove(&node) {
                    self.nmk.unfolded.insert(node);
                }
                return;
            }
            Hit::Agent(id) => NmkAction::OpenAgent(id),
            Hit::Node(node) => NmkAction::OpenNode {
                ns: self.nmk.ns.clone(),
                node,
            },
            Hit::Doc(node) => NmkAction::OpenDoc(node),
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
            Hit::CloseDetail => NmkAction::CloseDetail,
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

/// The workspace pause across the top with what it stops and 「确认恢复」. Example: m1:k13 halted
/// for a full disk -> error icon, "NMK paused by m1:k13: disk full [Confirm resume]", "Landing
/// and --cmd runs wait; agents keep running".
fn nmk_pause_banner(
    ui: &mut Ui,
    pause: &gsdv_core::nmk_ledger::EnvironmentPause,
    language: AppLanguage,
    hit: &mut Option<Hit>,
) {
    let text = pause.line(language);
    let note = i18n::text(language, "Landing and --cmd runs wait; agents keep running");
    let result = egui_antd::alert_with(
        ui,
        &text,
        Some(note),
        egui_antd::AlertOptions {
            status: egui_antd::Status::Error,
            show_icon: true,
            banner: true,
            ..Default::default()
        },
        |ui| {
            ui.add(egui_antd::Button::primary(i18n::text(
                language,
                "Confirm resume",
            )))
            .clicked()
        },
    );
    if result.inner {
        *hit = Some(Hit::Resume);
    }
}
