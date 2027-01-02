//! The menu of the NMK view, one for the TUI and the GUI: what can be done to the agent it opens
//! on (begin or leave alone a document, take it off tab N or put it back; restart, new session, stop,
//! another name of an agent; another name and removal of an NS, on its tab), then to the workspace
//! (overview, role settings, new NS, pause), each with the question a front end asks first.
use super::{Named, NmkAction, NmkView, NsView};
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
    /// The front end asks for another name.
    Rename {
        /// What gets it.
        of: Named,
        /// The name it has, to begin with, e.g. "Main".
        name: String,
    },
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
                    tr("Pause this workspace? Every M and its K stop now, nothing lands and no test starts until you confirm the resume; a test already on a machine finishes.")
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
        let mains = |ns: &&NsView| agent.is_some_and(|id| ns.main == id);
        let area = self.ns.iter().find(mains);
        let area = area.map_or_else(Vec::new, |ns| self.ns_ops(ns, language));
        // The row of a document is also its N's.
        let agent = agent.or(row.and_then(|row| row.n.as_deref()));
        let agent = agent.map_or_else(Vec::new, |id| self.agent_ops(id, language));
        [document, agent, area, workspace]
            .into_iter()
            .filter(|group| !group.is_empty())
            .collect()
    }

    /// What can be done to NS `ns`, in the menu of its tab and of its main dialogue. The question
    /// before a removal says what it ends; an NS that cannot go says why at once, and the only one has
    /// no such entry. Example: Main next to ops, c-main and m1 running -> [Rename NS…, Remove NS
    /// (asks, naming both)].
    fn ns_ops(&self, ns: &NsView, language: AppLanguage) -> Vec<MenuEntry> {
        let tr = |source: &'static str| i18n::text(language, source);
        let rename = MenuEntry {
            op: MenuOp::Rename {
                of: Named::Ns(ns.id.clone()),
                name: ns.label.clone(),
            },
            label: tr("Rename NS…"),
            confirm: None,
        };
        let mut entries = vec![rename];
        if self.ns.len() > 1 {
            let agents = ns.n.iter().map(|n| (&n.id, n.live));
            let agents = agents.chain(ns.m.iter().map(|m| (&m.id, m.live)));
            let running: Vec<&str> = std::iter::once((&ns.main, ns.main_live))
                .chain(agents)
                .filter(|(_, live)| live.running)
                .map(|(id, _)| id.as_str())
                .collect();
            let source = match running.is_empty() {
                true => {
                    "Remove NS {name}? Its documents, branches and conversations stay; a new NS of the same name brings all of it back."
                }
                false => {
                    "Remove NS {name}? This stops {agents}. Its documents, branches and conversations stay; a new NS of the same name brings all of it back."
                }
            };
            let ask = tr(source)
                .replace("{name}", &ns.label)
                .replace("{agents}", &running.join(", "));
            entries.push(MenuEntry {
                confirm: ns.kept.is_none().then_some(ask),
                ..MenuEntry::act(tr("Remove NS"), NmkAction::RemoveNs(ns.id.clone()))
            });
        }
        entries
    }

    /// The name of agent `id` when it is its own to change: an M's, or that of an N without a
    /// document. Example: "m1" -> Some("billing"); n3 of a task, c-main -> None.
    fn own_name(&self, id: &str) -> Option<&str> {
        self.ns.iter().find_map(|ns| {
            let m = ns.m.iter().find(|m| m.id == id).map(|m| &m.label);
            let n = ns.n.iter().find(|n| n.id == id && n.node.is_none());
            m.or(n.map(|n| &n.label)).map(String::as_str)
        })
    }

    /// What can be done to agent `id`; nothing for an unknown one. An M with open changes asks
    /// before anything that ends its K, a new session always asks. Example: m1 running with c34
    /// open -> [Restart (asks), New session… (asks), Stop (asks), Rename…]; n3 of a task, parked ->
    /// [Start, New session… (asks)].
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
        if let Some(name) = self.own_name(id) {
            entries.push(MenuEntry {
                op: MenuOp::Rename {
                    of: Named::Agent(id.to_owned()),
                    name: name.to_owned(),
                },
                label: tr("Rename…"),
                confirm: None,
            });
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
