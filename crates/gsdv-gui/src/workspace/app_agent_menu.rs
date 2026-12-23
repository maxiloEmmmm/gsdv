//! What can be done to an Agent and to its place in the grid, as one list of entries. The context
//! menu of a tab or terminal draws it as rows ([`menu_rows`]), the quick actions panel as tiles
//! ([`app_quick`](super::app_quick)).
use super::*;

/// What an entry does, e.g. Act(Restart(main)).
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Run {
    /// An action of the Agent area.
    Act(AgentTabAction),
    /// Its own entries, one level down.
    Sub(Vec<Entry>),
    /// Nothing: shown, but not possible now.
    Off,
    /// A line between two groups; it has no label.
    Line,
}

/// One entry, e.g. {label: "Restart agent", icon: "reload", chosen: None, run: Act(…)}.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Entry {
    /// Its translated label.
    pub(super) label: String,
    /// Its Ant icon, e.g. "reload".
    pub(super) icon: &'static str,
    /// Whether it is the present choice; None when it is no choice, e.g. Some(true) for the effort in use.
    pub(super) chosen: Option<bool>,
    /// What it does.
    pub(super) run: Run,
}

/// An entry with an action. Example: ("Restart agent", "reload", Restart(main)) -> a row or tile.
fn act(label: impl Into<String>, icon: &'static str, action: AgentTabAction) -> Entry {
    Entry {
        label: label.into(),
        icon,
        chosen: None,
        run: Run::Act(action),
    }
}

/// An entry that opens others. Example: ("Effort", "dashboard", [low, high]) -> "Effort ▸".
fn sub(label: &str, icon: &'static str, entries: Vec<Entry>) -> Entry {
    Entry {
        label: label.to_owned(),
        icon,
        chosen: None,
        run: Run::Sub(entries),
    }
}

/// One of several values, marked when it is the present one. Example: ("high", true, …) -> chosen.
fn choice(label: &str, icon: &'static str, chosen: bool, action: AgentTabAction) -> Entry {
    Entry {
        chosen: Some(chosen),
        ..act(label, icon, action)
    }
}

/// `entry` when `possible`, else the same entry without an action. Example: (false, "Move left")
/// -> a dimmed row.
fn only_if(possible: bool, entry: Entry) -> Entry {
    if possible {
        entry
    } else {
        Entry {
            run: Run::Off,
            ..entry
        }
    }
}

/// A line between two groups.
fn line() -> Entry {
    Entry {
        label: String::new(),
        icon: "minus",
        chosen: None,
        run: Run::Line,
    }
}

impl GsdvGuiApp {
    /// What can be done to the Agent `slot` of workspace `index`; nothing for an unknown one.
    /// Example: a running main -> ["Stop agent", "Spotlight registration" ▸, ─, "Copy session ID",
    /// "Restart agent", "Set model", …, "Effort" ▸, "Switch agent" ▸].
    pub(super) fn agent_entries(&self, index: usize, slot: &AgentSlotId) -> Vec<Entry> {
        let Some(workspace) = self.ctl.workspace.slots.get(index).map(|slot| &slot.data) else {
            return Vec::new();
        };
        let agent = match slot {
            AgentSlotId::Main => Agent {
                slot,
                stopped: self.ctl.agent_slot_manually_stopped(index, slot),
                kind: workspace.agent_kind,
                model: workspace.agent_model.as_deref(),
                provider: workspace.agent_model_provider.as_deref(),
                effort: workspace.agent_effort.as_deref(),
                fast: workspace.agent_fast_mode,
                work_dir: workspace.agent_work_dir.as_deref(),
                helix_dir: workspace.helix_work_dir.as_deref(),
                name: None,
                session: workspace.session_id.as_deref(),
                spotlight: self.ctl.spotlight_agent_level(index, slot),
                allow_spotlight: true,
            },
            AgentSlotId::Subagent(id) => {
                let Some(agent) = workspace.subagents.iter().find(|agent| agent.id == *id) else {
                    return Vec::new();
                };
                Agent {
                    slot,
                    stopped: self.ctl.agent_slot_manually_stopped(index, slot),
                    kind: agent.agent_kind,
                    model: agent.agent_model.as_deref(),
                    provider: agent.agent_model_provider.as_deref(),
                    effort: agent.agent_effort.as_deref(),
                    fast: agent.agent_fast_mode,
                    work_dir: agent.agent_work_dir.as_deref(),
                    helix_dir: agent.helix_work_dir.as_deref(),
                    name: Some(&agent.name),
                    session: agent.session_id.as_deref(),
                    spotlight: self.ctl.spotlight_agent_level(index, slot),
                    allow_spotlight: agent.workflow_target.is_none(),
                }
            }
        };
        entries_of(&agent, self.ctl.app_language)
    }
}

/// An Agent as its menu needs it, e.g. {slot: main, kind: Codex, stopped: false, …}.
struct Agent<'a> {
    /// The Agent.
    slot: &'a AgentSlotId,
    /// The user stopped its process.
    stopped: bool,
    /// Its CLI.
    kind: AgentKind,
    /// Its model; None is the CLI's default.
    model: Option<&'a str>,
    /// Its model provider; None is the CLI's default.
    provider: Option<&'a str>,
    /// Its effort; None is the CLI's default.
    effort: Option<&'a str>,
    /// Its fast mode; None is the CLI's default.
    fast: Option<bool>,
    /// Its working directory; None is the workspace.
    work_dir: Option<&'a Path>,
    /// Where its files open in Helix; None is the working directory.
    helix_dir: Option<&'a Path>,
    /// Its name, for a subagent.
    name: Option<&'a str>,
    /// Its session, once it has one.
    session: Option<&'a str>,
    /// Its spotlight level; None is not registered.
    spotlight: Option<u8>,
    /// Whether it can be registered for the spotlight (Workflow Agents cannot).
    allow_spotlight: bool,
}

/// The entries of [`GsdvGuiApp::agent_entries`] in order. Example: a stopped Codex -> ["Start
/// agent", …, "Set model provider", …].
fn entries_of(agent: &Agent<'_>, language: AppLanguage) -> Vec<Entry> {
    let tr = |key| i18n::text(language, key);
    let slot = || agent.slot.clone();
    let path = |dir: Option<&Path>| {
        dir.map(|dir| dir.to_string_lossy().to_string())
            .unwrap_or_default()
    };
    let mut entries = vec![if agent.stopped {
        act(
            tr("Start agent"),
            "play-circle",
            AgentTabAction::Start(slot()),
        )
    } else {
        act(tr("Stop agent"), "stop", AgentTabAction::Stop(slot()))
    }];
    if agent.allow_spotlight {
        let mut levels = Vec::new();
        if agent.spotlight.is_some() {
            let remove = AgentTabAction::RemoveSpotlight(slot());
            levels.push(act(tr("Remove spotlight registration"), "close", remove));
            levels.push(line());
        }
        for (level, label) in [
            (1, "Spotlight level 1"),
            (2, "Spotlight level 2"),
            (3, "Spotlight level 3"),
        ] {
            let action = AgentTabAction::SetSpotlightLevel(slot(), level);
            let chosen = agent.spotlight == Some(level);
            levels.push(choice(tr(label), "star", chosen, action));
        }
        entries.push(sub(tr("Spotlight registration"), "star", levels));
    }
    entries.push(line());
    // gsdv-core decides label and state, so the TUI menu shows the same entry.
    let copy = gsdv_core::workspace::model::copy_session_entry(language, agent.session);
    let action = AgentTabAction::CopySessionId(copy.session_id.clone().unwrap_or_default());
    entries.push(only_if(
        copy.session_id.is_some(),
        act(copy.label, "copy", action),
    ));
    entries.push(act(
        tr("Restart agent"),
        "reload",
        AgentTabAction::Restart(slot()),
    ));
    entries.push(act(
        tr("Set model"),
        "robot",
        AgentTabAction::SetModel {
            slot: slot(),
            model: agent.model.unwrap_or_default().to_owned(),
        },
    ));
    if agent.kind.supports_model_provider() {
        let label = tr("Set model provider");
        let label = agent
            .provider
            .map_or_else(|| label.to_owned(), |name| format!("{label} ({name})"));
        entries.push(act(
            label,
            "api",
            AgentTabAction::SetModelProvider {
                slot: slot(),
                model_provider: agent.provider.unwrap_or_default().to_owned(),
            },
        ));
    }
    entries.push(act(
        tr("Set work-dir"),
        "folder",
        AgentTabAction::SetWorkDir {
            slot: slot(),
            work_dir: path(agent.work_dir),
        },
    ));
    entries.push(act(
        tr("Set Code work-dir"),
        "folder-open",
        AgentTabAction::SetHelixWorkDir {
            slot: slot(),
            work_dir: path(agent.helix_dir),
        },
    ));
    if let (Some(name), AgentSlotId::Subagent(id)) = (agent.name, agent.slot) {
        let (id, name) = (id.clone(), name.to_owned());
        let rename = AgentTabAction::RenameSubagent { id, name };
        entries.push(act(tr("Rename subagent"), "edit", rename));
    }
    let effort = |value: Option<&str>| AgentTabAction::SetEffort {
        slot: slot(),
        effort: value.map(str::to_owned),
    };
    let current = agent.effort.unwrap_or_default();
    let mut efforts = vec![choice(
        tr("Default effort"),
        "dashboard",
        current.is_empty(),
        effort(None),
    )];
    efforts.extend(
        (agent.kind.effort_levels().iter())
            .map(|level| choice(level, "dashboard", current == *level, effort(Some(level)))),
    );
    entries.push(sub(tr("Effort"), "dashboard", efforts));
    if agent.kind.supports_fast_mode() {
        let modes = [
            (tr("Default fast mode"), None),
            ("On", Some(true)),
            ("Off", Some(false)),
        ];
        let modes = modes.map(|(label, fast_mode)| {
            let slot = slot();
            let action = AgentTabAction::SetFastMode { slot, fast_mode };
            choice(label, "thunderbolt", agent.fast == fast_mode, action)
        });
        entries.push(sub(tr("Fast mode"), "thunderbolt", modes.into()));
    }
    let kinds = AgentKind::all().into_iter();
    let kinds = kinds.filter(|kind| *kind != agent.kind).map(|next_kind| {
        let slot = slot();
        let action = AgentTabAction::Switch { slot, next_kind };
        act(next_kind.title(), "robot", action)
    });
    entries.push(sub(tr("Switch agent"), "swap", kinds.collect()));
    entries
}

/// What can be done to the pane at (`row_index`, `column_index`) of the grid. Example: the only pane
/// -> ["Add row", "Add col", ─, "Collapse col", "Collapse other cols", "Collapse row", …].
pub(super) fn grid_entries(
    row_index: usize,
    column_index: usize,
    workspace: &AgentSurfaceSnapshot,
    language: AppLanguage,
) -> Vec<Entry> {
    let act = |label, icon, action| act(i18n::text(language, label), icon, action);
    let mut entries = vec![
        act(
            "Add row",
            "insert-row-below",
            AgentTabAction::AddRow { row_index },
        ),
        act(
            "Add col",
            "insert-row-right",
            AgentTabAction::AddColumn { row_index },
        ),
    ];
    if row_index > 0 {
        let close = AgentTabAction::CloseRow { row_index };
        entries.push(act("Close row", "close", close));
    }
    if row_index != 0 || column_index != 0 {
        let close = AgentTabAction::CloseColumn {
            row_index,
            column_index,
        };
        entries.push(act("Close col", "close", close));
    }
    entries.extend([
        line(),
        act(
            "Collapse col",
            "vertical-right",
            AgentTabAction::CollapseColumn {
                row_index,
                column_index,
            },
        ),
        act(
            "Collapse other cols",
            "vertical-left",
            AgentTabAction::CollapseOtherColumns {
                row_index,
                column_index,
            },
        ),
        act(
            "Collapse row",
            "vertical-align-top",
            AgentTabAction::CollapseRow { row_index },
        ),
        act(
            "Collapse other rows",
            "vertical-align-middle",
            AgentTabAction::CollapseOtherRows { row_index },
        ),
    ]);
    let row = workspace.agent_rows.get(row_index);
    if row.is_some_and(|row| row.columns.len() > 1) {
        let equal = AgentTabAction::EqualizeColumns { row_index };
        entries.push(act("Equalize cols", "column-width", equal));
    }
    if workspace.agent_rows.len() > 1 {
        let equal = AgentTabAction::EqualizeRows;
        entries.push(act("Equalize rows", "column-height", equal));
    }
    entries
}

/// Draw entries as menu rows; a click goes to `action` and closes the menu. Example: "Effort" ▸
/// opens its levels, the present one highlighted.
pub(super) fn menu_rows(ui: &mut Ui, entries: &[Entry], action: &mut Option<AgentTabAction>) {
    for entry in entries {
        match &entry.run {
            Run::Line => {
                egui_antd::divider(ui, None);
            }
            Run::Off => {
                ui.add_enabled_ui(false, |ui| egui_antd::menu_action(ui, &entry.label));
            }
            Run::Sub(entries) => {
                egui_antd::submenu(ui, &entry.label, |ui| menu_rows(ui, entries, action));
            }
            Run::Act(run) => {
                let row = match entry.chosen {
                    Some(chosen) => egui_antd::menu_option(ui, chosen, &entry.label),
                    None => egui_antd::menu_action(ui, &entry.label),
                };
                if row.clicked() {
                    *action = Some(run.clone());
                    ui.close();
                }
            }
        }
    }
}
