//! What the user can do to one agent from its row (restart, new session, stop), with the
//! question a front end asks first, and the mark of an agent still running with older settings.
use super::NmkView;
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

/// Why a running agent does not match the saved settings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SettingsDue {
    /// Its CLI, model, effort or provider changed: a restart applies them.
    Restart,
    /// Its session stays on the provider it was made on: only a new session applies the new one.
    NewSession,
}

impl SettingsDue {
    /// The mark under the agent's row, e.g. (Restart, English) -> "Restart to apply the
    /// settings".
    pub fn text(self, language: AppLanguage) -> &'static str {
        i18n::text(
            language,
            match self {
                Self::Restart => "Restart to apply the settings",
                Self::NewSession => "New session to apply the provider",
            },
        )
    }
}

/// One entry of an agent's menu, e.g. {Stop, "Stop", confirm: Some("Stop m1? …")}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpEntry {
    /// What it does.
    pub op: AgentOp,
    /// Its menu label, e.g. "New session…".
    pub label: &'static str,
    /// The question to ask first; None runs it at once.
    pub confirm: Option<String>,
}

impl NmkView {
    /// The menu of agent `id`; empty for an unknown one. An M with open changes asks before
    /// anything that ends its K, a new session always asks. Example: m1 running with c34 open
    /// -> [Restart (asks), New session… (asks), Stop (asks)]; n1 parked -> [Start, New
    /// session… (asks)].
    pub fn agent_ops(&self, id: &str, language: AppLanguage) -> Vec<OpEntry> {
        let Some((live, open)) = self.agent_work(id) else {
            return Vec::new();
        };
        let tr = |source: &'static str| i18n::text(language, source);
        let ask = |source: &'static str| {
            tr(source)
                .replace("{id}", id)
                .replace("{changes}", &open.join(", "))
        };
        let busy_m = live.running && !open.is_empty();
        let mut entries = vec![
            OpEntry {
                op: AgentOp::Restart,
                label: tr(if live.running { "Restart" } else { "Start" }),
                confirm: busy_m.then(|| {
                    ask("Restart {id}? Its K stop with it; it brings back those on its open changes ({changes}).")
                }),
            },
            OpEntry {
                op: AgentOp::NewSession,
                label: tr("New session…"),
                confirm: Some(if busy_m {
                    ask("Start {id} over in a new session? This conversation is not resumed again, its K stop with it; the new session gets its open changes ({changes}) as a Resume mail.")
                } else {
                    ask("Start {id} over in a new session? This conversation is not resumed again.")
                }),
            },
        ];
        if live.running {
            entries.push(OpEntry {
                op: AgentOp::Stop,
                label: tr("Stop"),
                confirm: busy_m.then(|| {
                    ask("Stop {id}? Its K stop with it, and nobody works on its open changes ({changes}) until it starts again.")
                }),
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
