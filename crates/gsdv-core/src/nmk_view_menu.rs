//! The menu of the NMK view, one for the TUI and the GUI: what can be done to the agent it opens
//! on (begin or leave alone a document, take it off tab N or put it back; restart, new session, stop of an agent), then to the workspace (overview, role settings, new NS,
//! pause), each with the question a front end asks first.
use super::{NmkAction, NmkView};
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_read::Live;

/// One thing done to an agent's process and session.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentOp {
    /// A new process in the recorded session (starts one that is not running).
    Restart,
    /// The recorded session is forgotten; a new process starts a new one.
    NewSession,
    /// The process ends; an M stays down until someone starts it.
    Stop,
}

/// What a menu entry does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MenuOp {
    /// The runtime does it, e.g. Act(Pause).
    Act(NmkAction),
    /// The front end opens the role settings.
    Settings,
    /// The front end asks for the ID and name of a new NS.
    NewNs,
}

/// One entry of the menu, e.g. {Act(Agent(m1, Stop)), "Stop", confirm: Some("Stop m1? …")}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuEntry {
    /// What it does.
    pub op: MenuOp,
    /// Its label, e.g. "New session…".
    pub label: &'static str,
    /// The question to ask first; None does it at once.
    pub confirm: Option<String>,
}

impl MenuEntry {
    /// An entry the runtime carries out at once. Example: act("Overview", OpenOverview).
    pub(super) fn act(label: &'static str, action: NmkAction) -> Self {
        Self {
            op: MenuOp::Act(action),
            label,
            confirm: None,
        }
    }
}

impl NmkView {
    /// The menu opened on `agent`'s row or terminal and on the row of document `node` (None:
    /// elsewhere in the view) while NS `ns` shows, in groups, a separator between them. Example: on an
    /// inactive task with n3 -> [[开始做, 从 N 列表移除], [Restart, …], [Overview, …]]; on m1 -> [[Restart, New session…, Stop], [Overview, Role
    /// settings, New NS, Pause workspace]]; elsewhere while paused -> [[Overview, Role settings,
    /// New NS, Confirm resume]].
    pub fn menu(
        &self,
        agent: Option<&str>,
        node: Option<&str>,
        ns: &str,
        language: AppLanguage,
    ) -> Vec<Vec<MenuEntry>> {
        let tr = |source: &'static str| i18n::text(language, source);
        let open = |op: MenuOp, label: &'static str| MenuEntry {
            op,
            label: tr(label),
            confirm: None,
        };
        let pause = match self.pause {
            Some(_) => MenuEntry::act(tr("Confirm resume"), NmkAction::ResumePause),
            None => MenuEntry {
                confirm: Some(
                    tr("Pause this workspace? Landing and --cmd runs stop until you confirm the resume; agents keep running.")
                        .to_owned(),
                ),
                ..MenuEntry::act(tr("Pause workspace"), NmkAction::Pause)
            },
        };
        let workspace = vec![
            MenuEntry::act(tr("Overview"), NmkAction::OpenOverview),
            open(MenuOp::Settings, "Role settings"),
            open(MenuOp::NewNs, "New NS"),
            pause,
        ];
        let mut document = Vec::new();
        let row = self.tree.iter().find(|row| match node {
            Some(node) => row.node == node,
            // An N stands for its document.
            None => agent.is_some() && row.n.as_deref() == agent,
        });
        if let Some(row) = row {
            let label = if row.active { "Not now" } else { "Begin" };
            let action = NmkAction::SetActive {
                node: row.node.clone(),
                on: !row.active,
            };
            document.push(MenuEntry::act(tr(label), action));
        }
        // An N opened from another NS is listed in its own.
        let home = agent.and_then(|id| self.ns.iter().find(|ns| ns.n.iter().any(|n| n.id == id)));
        if let Some(ns) = home.or_else(|| self.ns(ns)) {
            document.extend(self.listing_entry(ns, (row, agent), language));
        }
        // The row of a document is also its N's.
        let agent = agent.or(row.and_then(|row| row.n.as_deref()));
        let agent = agent.map_or_else(Vec::new, |id| self.agent_ops(id, language));
        [document, agent, workspace]
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect()
    }

    /// What can be done to agent `id`; nothing for an unknown one. An M with open changes asks
    /// before anything that ends its K, a new session always asks. Example: m1 running with c34
    /// open -> [Restart (asks), New session… (asks), Stop (asks)]; n1 parked -> [Start, New
    /// session… (asks)].
    fn agent_ops(&self, id: &str, language: AppLanguage) -> Vec<MenuEntry> {
        let Some((live, open)) = self.agent_work(id) else {
            return Vec::new();
        };
        let tr = |source: &'static str| i18n::text(language, source);
        let ask = |source: &'static str| {
            tr(source)
                .replace("{id}", id)
                .replace("{changes}", &open.join(", "))
        };
        let entry = |op: AgentOp, label: &'static str, confirm: Option<String>| {
            let action = NmkAction::Agent {
                id: id.to_owned(),
                op,
                confirmed: confirm.is_some(),
            };
            MenuEntry {
                confirm,
                ..MenuEntry::act(tr(label), action)
            }
        };
        let busy_m = live.running && !open.is_empty();
        let mut entries = vec![
            entry(
                AgentOp::Restart,
                if live.running { "Restart" } else { "Start" },
                busy_m.then(|| {
                    ask("Restart {id}? Its K stop with it; it brings back those on its open changes ({changes}).")
                }),
            ),
            entry(
                AgentOp::NewSession,
                "New session…",
                Some(if busy_m {
                    ask("Start {id} over in a new session? This conversation is not resumed again, its K stop with it; the new session gets its open changes ({changes}) as a Resume mail.")
                } else {
                    ask("Start {id} over in a new session? This conversation is not resumed again.")
                }),
            ),
        ];
        if live.running {
            entries.push(entry(
                AgentOp::Stop,
                "Stop",
                busy_m.then(|| {
                    ask("Stop {id}? Its K stop with it, and nobody works on its open changes ({changes}) until it starts again.")
                }),
            ));
        }
        entries
    }

    /// The process of agent `id` and, for an M, its open changes. Example: "m1" -> (running,
    /// ["c34"]); "c-main" -> (running, []); "x" -> None.
    fn agent_work(&self, id: &str) -> Option<(Live, Vec<&str>)> {
        self.ns.iter().find_map(|ns| {
            if ns.main == id {
                return Some((ns.main_live, Vec::new()));
            }
            if let Some(n) = ns.n.iter().find(|n| n.id == id) {
                return Some((n.live, Vec::new()));
            }
            let m = ns.m.iter().find(|m| m.id == id)?;
            let open = m.flights.iter().map(|f| f.change.as_str()).collect();
            Some((m.live, open))
        })
    }
}
