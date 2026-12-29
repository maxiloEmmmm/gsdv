//! The tiles of the quick actions panel: what each place puts in front, the icons of the shared
//! entries, and what a taken tile does.
use super::app_agent_menu::{Entry, Run, grid_entries};
use super::app_nmk_side::Hit;
use super::*;
use gsdv_core::nmk_view::{AgentOp, MenuEntry, MenuOp, NmkAction, NmkView};
use gsdv_core::workspace::quick_entries::{QuickEntry, QuickPlace};

/// What a tile does, e.g. Shared(Terminal).
#[derive(Debug, Clone)]
pub(super) enum Act {
    /// An entry every frontend has.
    Shared(QuickEntry),
    /// An action of the Agent area.
    Agent(AgentTabAction),
    /// An entry of the NMK view.
    Nmk(MenuEntry),
    /// Takes a quick reply out of the list, e.g. "ok".
    DropReply(String),
    /// Turns the pomodoro clock on or off.
    PomodoroSwitch,
    /// Starts a work phase anew.
    PomodoroWork,
    /// Starts a rest.
    PomodoroRest,
    /// Opens its own tiles as a further panel.
    Sub(Vec<Tile>),
    /// Nothing: shown, but not possible now.
    Off,
}

/// One tile, e.g. {label: "Terminal", icon: "code", chosen: false, act: Shared(Terminal)}.
#[derive(Debug, Clone)]
pub(super) struct Tile {
    /// Its translated label.
    pub(super) label: String,
    /// Its Ant icon, e.g. "setting".
    pub(super) icon: &'static str,
    /// It is the present choice, e.g. the effort in use.
    pub(super) chosen: bool,
    /// What it does.
    pub(super) act: Act,
}

/// A tile that is no choice. Example: ("Refresh", "reload", Shared(Refresh)).
fn tile(label: impl Into<String>, icon: &'static str, act: Act) -> Tile {
    Tile {
        label: label.into(),
        icon,
        chosen: false,
        act,
    }
}

/// Menu entries as tiles; the lines between their groups are left out. Example: ["Stop agent", ─,
/// "Effort" ▸] -> two tiles.
fn tiles(entries: Vec<Entry>) -> Vec<Tile> {
    let entries = entries.into_iter();
    entries
        .filter_map(|entry| {
            let act = match entry.run {
                Run::Line => return None,
                Run::Off => Act::Off,
                Run::Act(action) => Act::Agent(action),
                Run::Sub(entries) => Act::Sub(tiles(entries)),
            };
            Some(Tile {
                chosen: entry.chosen == Some(true),
                ..tile(entry.label, entry.icon, act)
            })
        })
        .collect()
}

/// The icon of an entry of the NMK view. Example: Pause -> "pause-circle".
fn nmk_icon(op: &MenuOp, label: &str, language: AppLanguage) -> &'static str {
    match op {
        MenuOp::Settings => "sliders",
        MenuOp::NewNs => "plus-square",
        MenuOp::Rename { .. } => "edit",
        MenuOp::Act(NmkAction::RemoveNs(_)) => "delete",
        MenuOp::Act(NmkAction::OpenOverview) => "bar-chart",
        MenuOp::Act(NmkAction::SetActive { on: true, .. }) => "play-circle",
        MenuOp::Act(NmkAction::SetActive { .. }) => "pause-circle",
        MenuOp::Act(NmkAction::SetListed { on: true, .. }) => "undo",
        MenuOp::Act(NmkAction::SetListed { .. }) => "eye-invisible",
        MenuOp::Act(NmkAction::Pause) => "pause-circle",
        MenuOp::Act(NmkAction::ResumePause) => "play-circle",
        MenuOp::Act(NmkAction::Agent { op, .. }) => match op {
            AgentOp::Restart if label == i18n::text(language, "Start") => "play-circle",
            AgentOp::Restart => "reload",
            AgentOp::NewSession => "message",
            AgentOp::Stop => "stop",
        },
        MenuOp::Act(_) => "code",
    }
}

/// What the NMK view puts in front: the entries of document `node`, of `agent` (None: elsewhere) and
/// of the view, while NS `ns` shows.
/// Example: m1's row -> [Restart, New session…, Stop, Overview, Role settings, New NS, Pause
/// workspace].
pub(super) fn nmk_tiles(
    model: &NmkView,
    (agent, node): (Option<&str>, Option<&str>),
    ns: &str,
    language: AppLanguage,
) -> Vec<Tile> {
    let entries = model.menu(agent, node, ns, language).into_iter().flatten();
    entries
        .map(|entry| {
            let icon = nmk_icon(&entry.op, entry.label, language);
            tile(entry.label, icon, Act::Nmk(entry))
        })
        .collect()
}

impl GsdvGuiApp {
    /// What the Agent `slot` of the shown workspace puts in front; `pane` is its row and column in
    /// the grid. Example: main at (0, 0) -> [Stop agent, …, Switch agent ▸, Layout ▸].
    pub(super) fn agent_tiles(
        &self,
        slot: &AgentSlotId,
        pane: Option<(usize, usize, &AgentSurfaceSnapshot)>,
    ) -> Vec<Tile> {
        let mut found = tiles(self.agent_entries(self.ctl.active_workspace(), slot));
        if let Some((row, column, workspace)) = pane {
            let language = self.ctl.app_language;
            if let AgentSlotId::Subagent(id) = slot {
                let close = AgentTabAction::CloseSubagent { id: id.clone() };
                let label = i18n::text(language, "Close subagent");
                found.push(tile(label, "close", Act::Agent(close)));
            }
            let layout = tiles(grid_entries(row, column, workspace, language));
            let label = i18n::text(language, "Layout");
            found.push(tile(label, "layout", Act::Sub(layout)));
        }
        found
    }

    /// The tile of a shared entry. Example: Pomodoro -> "Pomodoro" ▸ [Enable pomodoro, Work, Rest].
    pub(super) fn quick_tile(&self, place: &QuickPlace, entry: QuickEntry) -> Tile {
        let icon = match entry {
            QuickEntry::Back => "rollback",
            QuickEntry::Focus => "aim",
            QuickEntry::Close => "close",
            QuickEntry::Nmk => "apartment",
            QuickEntry::Refresh => "sync",
            QuickEntry::Sidebar if place.sidebar == Some(true) => "menu-unfold",
            QuickEntry::Sidebar => "menu-fold",
            QuickEntry::Directory => "folder",
            QuickEntry::Workflow => "branches",
            QuickEntry::Terminal => "code",
            QuickEntry::Helix => "edit",
            QuickEntry::NewWorkspace => "folder-add",
            QuickEntry::Settings => "setting",
            QuickEntry::QuickReplies => "enter",
            QuickEntry::Pomodoro => "clock-circle",
        };
        let act = match entry {
            QuickEntry::QuickReplies => Act::Sub(self.reply_tiles()),
            QuickEntry::Pomodoro => Act::Sub(self.pomodoro_tiles()),
            entry => Act::Shared(entry),
        };
        tile(
            i18n::text(self.ctl.app_language, place.label(entry)),
            icon,
            act,
        )
    }

    /// The list of quick replies: each one's tile takes it out, the last opens the settings, where
    /// one is added. Example: ["ok"] -> ["× ok", "Add quick reply…"].
    fn reply_tiles(&self) -> Vec<Tile> {
        let replies = self.ctl.runtime_settings.agent_quick_replies.iter();
        let mut found: Vec<Tile> = replies
            .map(|reply| tile(format!("× {reply}"), "enter", Act::DropReply(reply.clone())))
            .collect();
        let label = i18n::text(self.ctl.app_language, "Add quick reply");
        let settings = Act::Shared(QuickEntry::Settings);
        found.push(tile(format!("{label}…"), "plus-square", settings));
        found
    }

    /// The pomodoro clock. Example: off -> ["Enable pomodoro", "Work" (off), "Rest" (off),
    /// "Settings"].
    fn pomodoro_tiles(&self) -> Vec<Tile> {
        let tr = |key| i18n::text(self.ctl.app_language, key);
        let enabled = self.ctl.runtime_settings.pomodoro_enabled;
        let (label, icon) = if enabled && self.ctl.pomodoro.phase == PomodoroPhase::Working {
            ("Reset", "reload")
        } else {
            ("Work", "play-circle")
        };
        let when_on = |act| if enabled { act } else { Act::Off };
        vec![
            Tile {
                chosen: enabled,
                ..tile(tr("Enable pomodoro"), "clock-circle", Act::PomodoroSwitch)
            },
            tile(tr(label), icon, when_on(Act::PomodoroWork)),
            tile(tr("Rest"), "coffee", when_on(Act::PomodoroRest)),
            tile(tr("Settings"), "setting", Act::Shared(QuickEntry::Settings)),
        ]
    }

    /// Do what a tile is for. Example: DropReply("ok") -> the list without "ok", saved.
    pub(super) fn quick_act(&mut self, ctx: &egui::Context, act: Act) {
        match act {
            Act::Shared(entry) => self.quick_shared(ctx, entry),
            Act::Agent(action) => self.ctl.handle_agent_tab_action(action),
            Act::Nmk(entry) => self.nmk_hit(Hit::Op(entry)),
            Act::DropReply(reply) => {
                if self.ctl.runtime_settings.remove_agent_quick_reply(&reply) {
                    self.ctl.pending_runtime_settings_save = true;
                }
            }
            Act::PomodoroSwitch => {
                let settings = &mut self.ctl.runtime_settings;
                settings.pomodoro_enabled = !settings.pomodoro_enabled;
                self.ctl.pending_runtime_settings_save = true;
            }
            Act::PomodoroWork => {
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroWork))
            }
            Act::PomodoroRest => {
                self.queue_frontend_event(AppEvent::Workspace(WorkspaceEvent::StartPomodoroRest))
            }
            // Handled by the panel.
            Act::Sub(_) | Act::Off => {}
        }
        self.ctl.request_app_repaint();
    }
}
