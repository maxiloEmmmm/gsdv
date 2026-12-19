//! One N per intent: which N owns a document node, which intent Ns exist, and moving work to
//! the owner when a node's owner changes. A node's owner is its intent's N (`n-i-<intent>`, the
//! intent read from the documents like the M's) or, without an intent, the workspace N. The
//! owner holds the node's changes (`source_n`) and their questions; [`WorkspaceRuntime::nmk_rehome`]
//! is the only writer that moves them after they were opened: once for a ledger of per-node Ns
//! (upgrade), and whenever the workspace N agreed an intent for documents it held.
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_journal::{self, NmkEvent};
use crate::nmk_model::{NmkDecisionKind, NmkRequirement, NmkState, WORKSPACE_N};
use serde_json::json;

/// Why a change or question moved to another N, for the journal's `by`.
#[derive(Clone, Copy)]
enum Moved {
    /// It was a per-node N's (ledgers before one N per intent).
    Upgrade,
    /// Its node's intent changed (usually: the workspace N wrote the intent line).
    Intent,
}

impl Moved {
    /// Journal wording. Example: Upgrade -> "upgrade".
    fn as_str(self) -> &'static str {
        match self {
            Self::Upgrade => "upgrade",
            Self::Intent => "intent",
        }
    }
}

/// The intents the projection gives an N: every intent the documents declare, every intent
/// with an M, and every intent N the ledger still holds work or notes for.
/// Example: a step with `意图：dark-mode` and c3 of n-i-export -> {"dark-mode", "export"}.
pub(super) fn intents(state: &NmkState, graph: &crate::spec_graph::Graph) -> BTreeSet<String> {
    let declared = graph
        .nodes
        .iter()
        .filter_map(|node| node.intent.clone())
        .chain(graph.repo_intents.values().cloned());
    let held = state
        .changes
        .values()
        .map(|change| change.source_n.as_str())
        .chain(
            state
                .decisions
                .values()
                .filter(|decision| decision.pending())
                .map(|decision| decision.source_n.as_str()),
        )
        .chain(state.handoffs.keys().map(String::as_str))
        .chain(state.news.keys().map(String::as_str))
        .filter_map(crate::nmk_model::n_intent)
        .map(str::to_owned);
    declared
        .chain(state.intents.keys().cloned())
        .chain(held)
        .collect()
}

/// The intent the documents give `node` (the one rule of M routing and N ownership): the
/// graph's [`crate::spec_graph::Graph::intent`], or for a node outside the graph (a repository
/// root) its repository's root.md. Example: a step under `意图：dark-mode` -> Some("dark-mode").
pub(super) fn node_intent<'g>(
    graph: &'g crate::spec_graph::Graph,
    node: &NmkRequirement,
) -> Option<&'g str> {
    match graph.find(&node.spec_id) {
        Some(at) => graph.intent(at),
        None => graph.repo_intents.get(&node.repo).map(String::as_str),
    }
}

/// The N that owns `node`: an N row is its own; a document node's is its intent's N, else the
/// workspace N. Example: a step under `意图：dark-mode` -> "n-i-dark-mode"; a project without
/// an intent -> "n-ws".
pub(super) fn owner_in(graph: &crate::spec_graph::Graph, node: &NmkRequirement) -> String {
    match node.kind {
        Kind::Workspace | Kind::Intent => node.id.clone(),
        _ => node_intent(graph, node)
            .map_or_else(|| WORKSPACE_N.to_owned(), crate::nmk_model::intent_n),
    }
}

impl WorkspaceRuntime {
    /// The N that owns `node` in the latest load ([`owner_in`]).
    /// Example: a step under `意图：dark-mode` -> "n-i-dark-mode".
    pub(super) fn nmk_owner(&self, index: usize, node: &NmkRequirement) -> String {
        owner_in(&self.nmk_facts(index).graph, node)
    }

    /// The agent a menu or click on `id` acts on: a document row's owner N, else `id` itself
    /// (an N, M or K). Example: a step under dark-mode -> "n-i-dark-mode"; "k2" -> "k2".
    pub fn nmk_agent_of(&self, index: usize, id: &str) -> String {
        self.nmk_owner_of(index, id)
            .unwrap_or_else(|| id.to_owned())
    }

    /// The owner of the node with ID `id`; None when the latest load has no such node.
    /// Example: "n-root-r001-p001-t001-a1b2c3" -> Some("n-i-dark-mode").
    pub(super) fn nmk_owner_of(&self, index: usize, id: &str) -> Option<String> {
        let node = self.nmk_requirement(index, id)?;
        Some(self.nmk_owner(index, node))
    }

    /// Move each change and open question to its node's N (after a load). Changes: an open one
    /// (also one landing) whose node's owner differs goes to the owner; a change of a per-node
    /// N gets that node as its `node`. Questions: one about such a change follows it; a
    /// pending user question or report of a per-node N goes to that node's owner; a pending
    /// N↔N request (no longer a command) is withdrawn. Notes (`news`, handoffs) of a per-node
    /// N go to its owner. A node the load does not show keeps what it has. Each move is
    /// journaled (`n_rehome`, `by` upgrade or intent) and the new N hears what reached it.
    /// Example: c4 of step N n-…-a1b2c3 under dark-mode -> c4 {source_n: n-i-dark-mode, node:
    /// n-…-a1b2c3}, its d7 to the user too; c8 held at n-ws gets `意图：misc` -> n-i-misc.
    pub(super) fn nmk_rehome(&mut self, index: usize) {
        let path = self.slots[index].data.path.clone();
        let mut moves: Vec<(String, String, String, Moved)> = Vec::new();
        let mut told: BTreeMap<String, Vec<String>> = BTreeMap::new();
        // Changes first: their questions follow them.
        let state = &self.slots[index].data.nmk;
        let changes: Vec<(String, String, Option<String>)> = state
            .changes
            .iter()
            .filter(|(id, change)| change.open() || state.landing(id))
            .filter_map(|(id, change)| {
                let owner = self.nmk_owner_of(index, change.target())?;
                (owner != change.source_n).then(|| {
                    // A per-node N's change keeps its node.
                    let node = change.node.is_none().then(|| change.source_n.clone());
                    (id.clone(), owner, node)
                })
            })
            .collect();
        for (id, owner, node) in changes {
            let change = self.slots[index].data.nmk.changes.get_mut(&id).unwrap();
            let from = std::mem::replace(&mut change.source_n, owner.clone());
            if let Some(node) = node {
                change.node = Some(node);
            }
            let by = if crate::nmk_model::is_n_agent(&from) {
                Moved::Intent
            } else {
                Moved::Upgrade
            };
            told.entry(owner.clone()).or_default().push(id.clone());
            moves.push(("change".into(), id, format!("{from}>{owner}"), by));
        }
        // Questions: about a change -> its N; a per-node N's own -> its node's owner.
        let state = &self.slots[index].data.nmk;
        let mut withdraw: Vec<String> = Vec::new();
        let decisions: Vec<(String, String)> = state
            .decisions
            .iter()
            .filter(|(_, decision)| decision.pending())
            .filter_map(|(id, decision)| {
                if decision.kind == NmkDecisionKind::Request {
                    withdraw.push(id.clone());
                    return None;
                }
                let follows = matches!(
                    decision.kind,
                    NmkDecisionKind::Question | NmkDecisionKind::User
                ) && !decision.change_id.is_empty();
                let owner = match state.changes.get(&decision.change_id) {
                    Some(change) if follows => change.source_n.clone(),
                    _ if crate::nmk_model::is_n_agent(&decision.source_n) => return None,
                    _ => self.nmk_owner_of(index, &decision.source_n)?,
                };
                (owner != decision.source_n).then(|| (id.clone(), owner))
            })
            .collect();
        for (id, owner) in decisions {
            let decision = self.slots[index].data.nmk.decisions.get_mut(&id).unwrap();
            let from = std::mem::replace(&mut decision.source_n, owner.clone());
            let by = if crate::nmk_model::is_n_agent(&from) {
                Moved::Intent
            } else {
                Moved::Upgrade
            };
            told.entry(owner.clone()).or_default().push(id.clone());
            moves.push(("decision".into(), id, format!("{from}>{owner}"), by));
        }
        // Notes of a per-node N go to its node's owner.
        let state = &self.slots[index].data.nmk;
        let notes: Vec<(String, String)> = state
            .news
            .keys()
            .chain(state.handoffs.keys())
            .filter(|n| !crate::nmk_model::is_n_agent(n))
            .filter_map(|n| Some((n.clone(), self.nmk_owner_of(index, n)?)))
            .collect();
        for (from, owner) in notes {
            let state = &mut self.slots[index].data.nmk;
            if let Some(news) = state.news.remove(&from) {
                state.news.entry(owner.clone()).or_default().extend(news);
            }
            if let Some(handoffs) = state.handoffs.remove(&from) {
                state
                    .handoffs
                    .entry(owner.clone())
                    .or_default()
                    .extend(handoffs);
            }
            moves.push((
                "notes".into(),
                from.clone(),
                format!("{from}>{owner}"),
                Moved::Upgrade,
            ));
        }
        let changed = !moves.is_empty() || !withdraw.is_empty();
        for (what, id, fromto, by) in &moves {
            let (from, to) = fromto.split_once('>').unwrap_or_default();
            nmk_journal::record(
                &path,
                NmkEvent::Rehome,
                json!({"what": what, "id": id, "from": from, "to": to, "by": by.as_str()}),
            );
        }
        for id in withdraw {
            let decision = &self.slots[index].data.nmk.decisions[&id];
            let requester = decision.manager.clone();
            if let Err(error) = self.nmk_withdraw(
                index,
                &requester,
                &id,
                "N 之间的 request 已删除：每个意图一个 N，自己改文档",
            ) {
                log::warn!("withdraw legacy request {id}: {error}");
            }
            nmk_journal::record(
                &path,
                NmkEvent::Rehome,
                json!({"what": "request", "id": id, "withdrawn": true, "by": "upgrade"}),
            );
        }
        for (n, ids) in told {
            let text = format!(
                "[接手] {} 现在归你（这些节点的意图由你负责）：`show` 里能看到它们；照常处理，不用回复。",
                ids.join("、")
            );
            self.slots[index]
                .data
                .nmk
                .news
                .entry(n)
                .or_default()
                .push(text);
        }
        if changed {
            self.mark_nmk_topology_dirty(index);
        }
    }
}
