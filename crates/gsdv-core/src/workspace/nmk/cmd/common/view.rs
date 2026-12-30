//! What one read command sees: the ledger, each agent's process, the loaded document tree and
//! the caller, borrowed from the runtime for the length of the command; plus the lookups every
//! read shares (NS by ID or name, node titles, the M rows).
use super::super::Caller;
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_ledger::{AgentRole, Ledger};
use crate::nmk_model::NmkRequirement;
use crate::nmk_read::{Live, MRow, Marks, m_rows};
use crate::nmk_tree::Joint;
use crate::spec_graph::Graph;
use crate::workspace::nmk::WorkspaceRuntime;
use std::collections::BTreeMap;
use std::path::Path;

/// One read command's view of the workspace, e.g. m1:k13 reading at T.
pub(super) struct View<'a> {
    /// The workspace ledger.
    pub ledger: &'a Ledger,
    /// Each agent's process by ID; an absent agent has none.
    pub live: BTreeMap<String, Live>,
    /// What the runtime found beside the ledger (git identity, branches behind).
    pub marks: Marks,
    /// The loaded requirement projection (empty before the first workflow load).
    pub requirements: &'a [NmkRequirement],
    /// The reference graph of the same load.
    pub graph: &'a Graph,
    /// A workflow load installed the tree.
    pub loaded: bool,
    /// Who reads.
    pub caller: &'a Caller,
    /// The workspace root, e.g. /w.
    pub workspace: &'a Path,
    /// Why NMK is paused (store or ledger write failed), if it is.
    pub paused: Option<String>,
    /// Unix milliseconds of the read.
    pub now: u64,
}

impl<'a> View<'a> {
    /// The view of the caller's workspace, or why the ledger is unreadable. Example: m1 in /w
    /// -> {ledger, live: {m1: running}, …}.
    pub fn of(rt: &'a WorkspaceRuntime, caller: &'a Caller) -> Result<Self, String> {
        let ledger = rt.nmk_ledger(caller.index)?;
        let slot = &rt.slots[caller.index];
        let nodes = slot.nmk.as_ref();
        let live = rt.nmk_live(caller.index);
        static EMPTY: std::sync::OnceLock<Graph> = std::sync::OnceLock::new();
        Ok(Self {
            ledger,
            live,
            marks: rt.nmk_marks(caller.index),
            requirements: nodes.map_or(&[][..], |view| view.requirements.as_slice()),
            graph: nodes.map_or_else(
                || EMPTY.get_or_init(Graph::default),
                |view| view.facts.graph.as_ref(),
            ),
            loaded: nodes.is_some_and(|view| view.facts.loaded),
            caller,
            workspace: &slot.data.path,
            paused: rt.workspace_store_paused.borrow().clone(),
            now: crate::file_sink::now_ms(),
        })
    }

    /// The NS a `--ns` names, by ID or name (case-insensitive); None for the caller's.
    /// Example: Some("Main") -> Ok("main"); Some("x") -> Err("no NS x; NS: main (Main)").
    pub fn ns(&self, named: Option<&str>) -> Result<String, String> {
        let Some(named) = named else {
            return Ok(self.caller.ns.clone());
        };
        self.ledger
            .find_ns(named)
            .map(str::to_owned)
            .map_err(|error| format!("{error}; NS: {}", self.ns_list()))
    }

    /// Every NS as "id (name)", e.g. "main (Main), search (Search)".
    pub fn ns_list(&self) -> String {
        let ids = self.ledger.ns_ids().into_iter();
        ids.map(|id| format!("{id} ({})", self.ledger.ns_label(id)))
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// An NS's name, e.g. "main" -> "Main"; an unknown ID as is.
    pub fn ns_label(&self, ns: &str) -> String {
        self.ledger.ns_label(ns).to_owned()
    }

    /// An agent's name, e.g. "m1" -> "billing"; "" when unknown.
    pub fn label(&self, id: &str) -> &str {
        match self.ledger.agents.get_key_value(id) {
            Some((id, _)) => self.ledger.label_of(id),
            None => "",
        }
    }

    /// Check an agent ID of a role, e.g. ("m9", M) -> Err("no M \"m9\"; M: m1, m2").
    pub fn agent(&self, id: &str, role: AgentRole) -> Result<(), String> {
        if self
            .ledger
            .agents
            .get(id)
            .is_some_and(|agent| agent.role == role)
        {
            return Ok(());
        }
        let known: Vec<&str> = self
            .ledger
            .agents
            .iter()
            .filter(|(_, agent)| agent.role == role)
            .map(|(id, _)| id.as_str())
            .collect();
        Err(format!(
            "no {} {id:?}; {}: {}",
            role.title(),
            role.title(),
            if known.is_empty() {
                "none".to_owned()
            } else {
                known.join(", ")
            }
        ))
    }

    /// The loaded node with this spec ID, e.g. "shop#p1/t1/a1" -> its requirement.
    pub fn node(&self, spec: &str) -> Option<&'a NmkRequirement> {
        self.requirements
            .iter()
            .find(|node| node.kind != WorkflowAgentTargetKind::Workspace && node.spec_id == spec)
    }

    /// A node's title, e.g. "shop#p1/t1/a1" -> "导出 CSV"; "" when not loaded.
    pub fn title(&self, spec: &str) -> &'a str {
        self.node(spec).map_or("", |node| node.label.as_str())
    }

    /// The joint acceptance a step does, e.g. "web#p1/t1/a1" -> {left: [api#p1/t1/b2]}; none -> None.
    pub fn joint(&self, spec: &str) -> Option<Joint> {
        Joint::of(spec, self.ledger, self.requirements)
    }

    /// The M rows of one NS or all.
    pub fn m_rows(&self, ns: Option<&str>) -> Vec<MRow> {
        m_rows(self.ledger, &self.live, &self.marks, ns)
    }

    /// The process of an agent, e.g. "m1" -> {running, idle}.
    pub fn live_of(&self, id: &str) -> Live {
        self.live.get(id).copied().unwrap_or_default()
    }
}
