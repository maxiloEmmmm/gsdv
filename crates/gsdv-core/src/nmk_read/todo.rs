//! What is left to do, checked against the documents: every unticked step is to be done, so a
//! step without an open change is work nobody started, also when its last change was cancelled.
//! Derived from the loaded steps and the ledger on each read, nothing stored.
use super::{Flight, flight, serial};
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_ledger::{Ledger, MAIN_NS, QKind, QState, doc_parent};
use crate::nmk_model::NmkRequirement;
use crate::spec_graph::Graph;
use serde::Serialize;

/// An unticked step without an open change, e.g. shop#p1/t1/a1「导出」of m1.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TodoStep {
    /// Its graph ID, e.g. "shop#p1/t1/a1b2c3".
    pub node: String,
    /// Its title, e.g. "导出".
    pub title: String,
    /// The M it belongs to; None when no M owns it.
    pub m: Option<String>,
    /// The NS it is listed in: its M's; without one, that of the pending "which M" question on
    /// it or a node above it, else "main".
    pub ns: String,
    /// Its unfinished prerequisites (`前置`), e.g. ["api#p1/t1/c77e01"]; empty: it can start.
    pub waits: Vec<String>,
}

/// Everything unfinished in some scope, in tree / ID order.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct Todo {
    /// Steps of an M that can start and have not.
    pub not_started: Vec<TodoStep>,
    /// Steps of an M that wait for unfinished prerequisites.
    pub waiting: Vec<TodoStep>,
    /// Open changes nobody works on.
    pub unclaimed: Vec<Flight>,
    /// The other open changes, with their K and state.
    pub working: Vec<Flight>,
    /// Steps no M owns.
    pub unowned: Vec<TodoStep>,
}

/// Whose unfinished work, e.g. Ns("main").
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TodoScope<'a> {
    /// One M's steps and changes.
    M(&'a str),
    /// One NS's.
    Ns(&'a str),
    /// The whole workspace's.
    All,
}

/// The unfinished prerequisites of a node, its parents' included, as graph IDs; the same that
/// hold its landing. Example: step k3f9aa listed `（前置：[1]）` with [1] unticked -> ["a#c77e01"].
fn unfinished_prerequisites(graph: &Graph, node: &str) -> Vec<String> {
    let Some(at) = graph.find(node) else {
        return Vec::new();
    };
    let mut waits: Vec<String> = graph
        .waits(at)
        .iter()
        .filter(|wait| !graph.done(wait.from))
        .map(|wait| graph.nodes[wait.from].id.clone())
        .collect();
    waits.sort();
    waits.dedup();
    waits
}

/// The NS an unowned step is listed in ([`TodoStep::ns`]), e.g. a1 under shop#p1 with d7 (NS
/// search) pending on shop#p1 -> "search"; no question -> "main".
fn unowned_ns(ledger: &Ledger, node: &str) -> String {
    let mut at = Some(node);
    while let Some(id) = at {
        let asked = ledger.questions.values().find(|question| {
            question.state == QState::Pending
                && matches!(&question.kind, QKind::Route { node: routed, .. } if routed == id)
        });
        if let Some(question) = asked {
            return question.ns.clone();
        }
        at = doc_parent(id);
    }
    MAIN_NS.to_owned()
}

/// What is unfinished in `scope`. A step whose change landed and only owes its check-off is
/// gsdv's to finish and not listed; steps without an M show in every scope but an M's (NS Main
/// lists all of them). Example: M("m1") with a1 unstarted, b2 after a1, c7 developing by k3 ->
/// {not_started: [a1], waiting: [b2 waits a1], working: [c7]}.
pub fn todo(
    ledger: &Ledger,
    requirements: &[NmkRequirement],
    graph: &Graph,
    scope: TodoScope,
) -> Todo {
    let mut todo = Todo::default();
    let taken: std::collections::HashSet<&str> = ledger
        .changes
        .values()
        .filter(|change| change.is_open() || change.tick_pending)
        .map(|change| change.node.as_str())
        .collect();
    let steps = requirements.iter().filter(|node| {
        node.kind == WorkflowAgentTargetKind::Step
            && !node.completed
            && !taken.contains(node.spec_id.as_str())
    });
    for step in steps {
        let m = ledger.owner_of(&step.spec_id);
        let ns = match m.and_then(|m| ledger.agents.get(m)) {
            Some(agent) => agent.ns.clone(),
            None => unowned_ns(ledger, &step.spec_id),
        };
        let shown = match scope {
            TodoScope::M(id) => m == Some(id),
            TodoScope::Ns(id) => ns == id || (m.is_none() && id == MAIN_NS),
            TodoScope::All => true,
        };
        if !shown {
            continue;
        }
        let row = TodoStep {
            node: step.spec_id.clone(),
            title: step.label.trim().to_owned(),
            m: m.map(str::to_owned),
            ns,
            waits: unfinished_prerequisites(graph, &step.spec_id),
        };
        match (&row.m, row.waits.is_empty()) {
            (None, _) => todo.unowned.push(row),
            (Some(_), true) => todo.not_started.push(row),
            (Some(_), false) => todo.waiting.push(row),
        }
    }
    let mut flights: Vec<Flight> = ledger
        .changes
        .iter()
        .filter(|(_, change)| change.is_open())
        .filter(|(_, change)| match scope {
            TodoScope::M(id) => change.m == id,
            TodoScope::Ns(id) => change.ns == id,
            TodoScope::All => true,
        })
        .map(|(id, change)| flight(ledger, id, change))
        .collect();
    flights.sort_by_key(|flight| serial(&flight.change));
    (todo.unclaimed, todo.working) = flights.into_iter().partition(|flight| flight.unclaimed);
    todo
}
