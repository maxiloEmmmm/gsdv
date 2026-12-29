//! What stands over an open agent: which level and document it is for. The NS is not named: the
//! chosen NS tab shows it.
use super::NmkView;
use crate::data::AppLanguage;
use crate::i18n;
use crate::nmk_tree::{Level, Row};

/// The title over an agent, e.g. the N of a step {name: "step · 导出 CSV", task: Some("导出"), id:
/// "(n5)"}.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentTitle {
    /// Level and title of its document, or what it is, e.g. "step · 导出 CSV", "M · alpha".
    pub name: String,
    /// The task a step belongs to, shown dim behind the name.
    pub task: Option<String>,
    /// Its ID, e.g. "(n5)"; never cut.
    pub id: String,
}

impl AgentTitle {
    /// The widths `name` and `task` get of `room`, all in the same unit: the task gives way first,
    /// left out once under `least`, then the name; the ID and the `gap`s keep theirs. Example: room
    /// 40, name 20, task 20, id 4, gap 1, least 8 -> (20, 14); room 20 -> (15, 0).
    pub fn rooms(room: f32, [name, task, id]: [f32; 3], gap: f32, least: f32) -> (f32, f32) {
        let name = name.min(room - id - gap).max(0.0);
        let task = task.min(room - id - name - 2.0 * gap);
        (name, if task < least { 0.0 } else { task })
    }
}

/// Level and title of a document, e.g. step 导出 CSV -> "step · 导出 CSV"; a repository -> "仓库 ·
/// shop".
pub(super) fn node_title(row: &Row, language: AppLanguage) -> String {
    let level = match row.level {
        Level::Repo => i18n::text(language, "repository"),
        Level::Project => "project",
        Level::Task => "task",
        Level::Step => "step",
    };
    format!("{level} · {}", row.title)
}

impl NmkView {
    /// The title over agent `id`. Example: "c-main" -> "Main dialogue" "(c-main)"; n5 of a step ->
    /// "step · 导出 CSV" ‹ "导出" "(n5)"; n1 of no document -> "N · ui" "(n1)"; m1 -> "M · alpha"
    /// "(m1)"; an unknown ID -> itself.
    pub fn agent_title(&self, id: &str, language: AppLanguage) -> AgentTitle {
        let titled = |name: String, task: Option<String>| AgentTitle {
            name,
            task,
            id: format!("({id})"),
        };
        let mut rows = self.tree.iter().filter(|row| !row.reference);
        if let Some(row) = rows.find(|row| row.n.as_deref() == Some(id)) {
            let task = row.parent.filter(|_| row.level == Level::Step);
            let task = task.map(|at| self.tree[at].title.clone());
            return titled(node_title(row, language), task);
        }
        if self.ns.iter().any(|ns| ns.main == id) {
            return titled(i18n::text(language, "Main dialogue").to_owned(), None);
        }
        if let Some(n) = self.n_row(id) {
            return titled(format!("N · {}", n.label), None);
        }
        let mut ms = self.ns.iter().flat_map(|ns| &ns.m);
        match ms.find(|m| m.id == id) {
            Some(m) => titled(format!("M · {}", m.label), None),
            None => AgentTitle {
                name: id.to_owned(),
                task: None,
                id: String::new(),
            },
        }
    }

    /// The NS of the agent in the center, e.g. n3 of Search -> Some("search"); a document or
    /// nothing there -> None.
    pub fn center_ns(&self) -> Option<&str> {
        let id = self.center.agent()?;
        let own = self.ns.iter().find(|ns| {
            ns.main == id || ns.n.iter().any(|n| n.id == id) || ns.m.iter().any(|m| m.id == id)
        });
        own.map(|ns| ns.id.as_str())
    }
}

impl NmkView {
    /// What the center says of an agent it shows that does not run; None while it runs. Example:
    /// c-main after a restart of gsdv -> "The main dialogue isn't running: Enter starts it"; n1 or m1
    /// -> "It isn't running: Enter starts it".
    pub fn stopped_line(&self, id: &str, language: AppLanguage) -> Option<&'static str> {
        let source = self.ns.iter().find_map(|ns| {
            if ns.main == id {
                let line = "The main dialogue isn't running: Enter starts it";
                return Some((ns.main_live, line));
            }
            let n = ns.n.iter().find(|n| n.id == id).map(|n| n.live);
            let live = n.or_else(|| ns.m.iter().find(|m| m.id == id).map(|m| m.live))?;
            Some((live, "It isn't running: Enter starts it"))
        });
        let (live, line) = source?;
        (!live.running).then(|| i18n::text(language, line))
    }
}
