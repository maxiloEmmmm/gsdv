//! Coordination progress (multi-repo 2.7, 2.8): the direct parts of a task / project N and the
//! workspace aggregate the workspace node shows. Pure data from the ledger, the requirement
//! projection and the reference graph; `show`, `notify`, the canvas and both frontends share it.
use crate::data::WorkflowAgentTargetKind;
use crate::nmk_model::{NmkChange, NmkRequirement, NmkState};
use crate::spec_graph::{EdgeKind, Graph, NodeKind};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

/// Whether a reference entry points at a node in the graph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Resolved {
    /// The entry names an existing step, task or project.
    Ok,
    /// The entry cannot be resolved, with the reason, e.g. "没有节点 a#x1y2".
    Unresolved(String),
}

/// Stage of an open change as the ledger shows it, e.g. a pending delivery -> Review.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// Submitted, no K dispatched on the current plan yet.
    Submitted,
    /// A K works on the current plan.
    Working,
    /// A K delivered; the Suite gate, the trial worktree or M decides next.
    Delivered,
    /// The delivery waits for the user's verdict at the N.
    Review,
    /// Accepted and queued to land on its target branch.
    Landing,
}

/// One direct part of a coordination node, e.g. `[2] zettos-task#k3f9aa` with c91 in review.
#[derive(Debug, Clone, Serialize)]
pub struct PartRow {
    /// Entry number in the References list, e.g. 2.
    pub no: u32,
    /// The target as the graph names it (resolved) or as written (unresolved).
    pub target: String,
    /// N of the part's node, e.g. `n-…-k3f9aa`; None when unresolved or not projected.
    pub n: Option<String>,
    /// Resolution of the entry.
    pub resolved: Resolved,
    /// Recursive completion of the part (2.3).
    pub done: bool,
    /// Reachable steps below the part, deduplicated: (ticked, total).
    pub steps: (usize, usize),
    /// Open changes of those steps' Ns with their phase, e.g. [("c91", Review)].
    pub changes: Vec<(String, Phase)>,
    /// Block items on those changes.
    pub blocks: usize,
    /// Entries this part waits for before landing (`前置`), e.g. [1].
    pub before: Vec<u32>,
    /// Reference in-degree of the part; above 1 is a race the N settles with the user.
    pub in_refs: usize,
}

/// Coordination badge numbers of one node, e.g. 协同 1/2 · 阻塞 1.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct Coord {
    /// Direct parts done.
    pub done: usize,
    /// Direct parts listed (resolved or not).
    pub total: usize,
    /// Direct parts whose open changes hold a block item.
    pub blocked: usize,
}

/// One repository line of the workspace aggregate.
#[derive(Debug, Clone, Serialize)]
pub struct RepoSummary {
    /// Directory name, e.g. `zettos-task`.
    pub name: String,
    /// Path relative to the workspace, e.g. `svc/zettos-task` ("" = the workspace itself).
    pub rel: PathBuf,
    /// The repository has a `gsdv-spec` tree in the workflow.
    pub spec: bool,
    /// Another repository has the same name: references by name fail.
    pub collision: bool,
    /// Steps of the repository: (ticked, total).
    pub steps: (usize, usize),
    /// Open changes on its nodes.
    pub changes: usize,
    /// Block items on those changes.
    pub blocks: usize,
}

/// One coordination node of the workspace aggregate.
#[derive(Debug, Clone, Serialize)]
pub struct CoordSummary {
    /// N of the coordination node.
    pub n: String,
    /// Readable path, e.g. `zettos-task / Upload / Retry`.
    pub path: String,
    /// Its badge numbers.
    pub coord: Coord,
}

/// What the workspace node shows when opened (2.8): per-repository progress, coordination
/// nodes, unresolved references and name collisions.
#[derive(Debug, Clone, Default, Serialize)]
pub struct WorkspaceSummary {
    /// Repositories in discovery order.
    pub repos: Vec<RepoSummary>,
    /// Every node with direct parts, in display order.
    pub coord: Vec<CoordSummary>,
    /// References the graph could not resolve.
    pub unresolved: usize,
    /// Repository names used by more than one repository, with their paths.
    pub collisions: Vec<(String, Vec<PathBuf>)>,
    /// Handoffs still waiting for their N.
    pub handoffs: usize,
}

/// Lookups over one ledger, projection and graph, built once per computation.
pub struct Index<'a> {
    /// The ledger.
    state: &'a NmkState,
    /// The requirement projection in display order.
    requirements: &'a [NmkRequirement],
    /// The reference graph.
    graph: &'a Graph,
    /// Projected node by graph ID, e.g. `zettos-task#a1b2/c3d4` -> its task requirement.
    by_spec: HashMap<&'a str, &'a NmkRequirement>,
    /// Open change IDs by the N they are about.
    open: HashMap<&'a str, Vec<&'a str>>,
    /// Docs (graph indexes) that list at least one unresolved entry.
    unresolved_docs: BTreeSet<usize>,
}

impl<'a> Index<'a> {
    /// Build the lookups. Example: two open changes on one step -> `open[step N] = [c4, c9]`.
    pub fn new(state: &'a NmkState, requirements: &'a [NmkRequirement], graph: &'a Graph) -> Self {
        let by_spec = requirements
            .iter()
            .filter(|node| !node.spec_id.is_empty())
            .map(|node| (node.spec_id.as_str(), node))
            .collect();
        let mut open: HashMap<&str, Vec<&str>> = HashMap::new();
        for (id, change) in &state.changes {
            if open_change(state, id, change) {
                open.entry(change.target()).or_default().push(id);
            }
        }
        Self {
            state,
            requirements,
            graph,
            by_spec,
            open,
            unresolved_docs: graph.unresolved.iter().map(|u| u.doc).collect(),
        }
    }

    /// Direct parts of the node of N `n` in entry order, empty when it lists none.
    /// Only the direct parts: a child coordination node shows its summed numbers.
    /// Example: task listing `[1] a#c77e01`, `[2] b#k3f9aa（前置：[1]）` -> two rows, the second
    /// with `before: [1]`.
    pub fn parts(&self, n: &str) -> Vec<PartRow> {
        let Some(doc) = self
            .requirements
            .iter()
            .find(|node| node.id == n)
            .and_then(|node| self.graph.find(&node.spec_id))
        else {
            return Vec::new();
        };
        let mut rows: Vec<PartRow> = self
            .graph
            .edges
            .iter()
            .filter(|edge| edge.kind == EdgeKind::Ref && edge.doc == Some(doc))
            .map(|edge| self.resolved_row(doc, edge.no.unwrap_or_default(), edge.to))
            .collect();
        rows.extend(
            self.graph
                .unresolved
                .iter()
                .filter(|entry| entry.doc == doc)
                .map(|entry| PartRow {
                    no: entry.no,
                    target: entry.target.clone(),
                    n: None,
                    resolved: Resolved::Unresolved(entry.reason.to_string()),
                    done: false,
                    steps: (0, 0),
                    changes: Vec::new(),
                    blocks: 0,
                    before: Vec::new(),
                    in_refs: 0,
                }),
        );
        rows.sort_by_key(|row| row.no);
        rows
    }

    /// Badge numbers of N `n`, None when its node lists no parts.
    /// Example: 2 parts, 1 done, 1 with a blocked change -> Coord{1, 2, 1}.
    pub fn coord(&self, n: &str) -> Option<Coord> {
        let rows = self.parts(n);
        (!rows.is_empty()).then(|| Coord {
            done: rows.iter().filter(|row| row.done).count(),
            total: rows.len(),
            blocked: rows.iter().filter(|row| row.blocks > 0).count(),
        })
    }

    /// The workspace aggregate. Example: two repos, one coordination task -> two repo lines and
    /// one coordination line.
    pub fn summary(&self, repos: &crate::workspace_repos::Repos) -> WorkspaceSummary {
        let repos_out = repos
            .list
            .iter()
            .map(|repo| {
                let mut steps = (0, 0);
                for node in &self.graph.nodes {
                    if node.kind == NodeKind::Step && node.repo == repo.rel {
                        steps.1 += 1;
                        steps.0 += usize::from(node.checked);
                    }
                }
                let changes: Vec<&NmkChange> = self
                    .open
                    .iter()
                    .filter(|(n, _)| self.repo_of(n).is_some_and(|rel| *rel == repo.rel))
                    .flat_map(|(_, ids)| ids.iter().map(|id| &self.state.changes[*id]))
                    .collect();
                RepoSummary {
                    name: repo.name.clone(),
                    rel: repo.rel.clone(),
                    spec: self.requirements.iter().any(|node| {
                        node.kind == WorkflowAgentTargetKind::Repo && node.repo == repo.rel
                    }),
                    collision: repos.collisions.contains_key(&repo.name),
                    steps,
                    changes: changes.len(),
                    blocks: changes.iter().map(|change| change.blocks.len()).sum(),
                }
            })
            .collect();
        let coord = self
            .requirements
            .iter()
            .filter_map(|node| {
                Some(CoordSummary {
                    n: node.id.clone(),
                    path: node.path.clone(),
                    coord: self.coord(&node.id)?,
                })
            })
            .collect();
        WorkspaceSummary {
            repos: repos_out,
            coord,
            unresolved: self.graph.unresolved.len(),
            collisions: repos
                .collisions
                .iter()
                .map(|(name, paths)| (name.clone(), paths.clone()))
                .collect(),
            handoffs: self.state.handoffs.values().map(Vec::len).sum(),
        }
    }

    /// Recursive completion of a coordination node: done when its graph node is done and none of
    /// its entries is unresolved; None for a node without parts (it keeps its checkbox count).
    /// Example: coordination task whose two parts are ticked -> Some(true).
    pub fn recursive_done(&self, node: &NmkRequirement) -> Option<bool> {
        let at = self.graph.find(&node.spec_id)?;
        let listed = !self.graph.parts(at).is_empty() || self.unresolved_docs.contains(&at);
        listed.then(|| self.graph.done(at) && !self.unresolved_docs.contains(&at))
    }

    /// Row of one resolved entry: progress, open changes and blocks below the part.
    /// Example: part step k3f9aa with c91 in review -> steps (0, 1), changes [(c91, Review)].
    fn resolved_row(&self, doc: usize, no: u32, to: usize) -> PartRow {
        let mut seen = vec![false; self.graph.nodes.len()];
        let mut stack = vec![to];
        let mut steps = (0, 0);
        let mut changes = Vec::new();
        let mut blocks = 0;
        while let Some(current) = stack.pop() {
            if std::mem::replace(&mut seen[current], true) {
                continue;
            }
            let node = &self.graph.nodes[current];
            if node.kind == NodeKind::Step {
                steps.1 += 1;
                steps.0 += usize::from(node.checked);
                let open = self
                    .by_spec
                    .get(node.id.as_str())
                    .and_then(|step| self.open.get(step.id.as_str()));
                for id in open.into_iter().flatten() {
                    let change = &self.state.changes[*id];
                    blocks += change.blocks.len();
                    changes.push(((*id).to_owned(), phase(change)));
                }
            }
            stack.extend(self.graph.children(current));
            stack.extend(self.graph.parts(current));
        }
        changes.sort_by_key(|(id, _)| crate::nmk_scheduler::serial(id));
        let before = self
            .graph
            .edges
            .iter()
            .filter(|edge| edge.kind == EdgeKind::Before && edge.doc == Some(doc) && edge.to == to)
            .filter_map(|edge| edge.no)
            .collect();
        let target = &self.graph.nodes[to];
        PartRow {
            no,
            target: target.id.clone(),
            n: self
                .by_spec
                .get(target.id.as_str())
                .map(|node| node.id.clone()),
            resolved: Resolved::Ok,
            done: self.graph.done(to),
            steps,
            changes,
            blocks,
            before,
            in_refs: self.graph.in_refs(to),
        }
    }

    /// Repository of the node of N `n`, e.g. a step in `svc/a` -> Some("svc/a").
    fn repo_of(&self, n: &str) -> Option<&PathBuf> {
        self.requirements
            .iter()
            .find(|node| node.id == n)
            .map(|node| &node.repo)
    }
}

/// Whether a change is still in flight: not accepted, or accepted and not landed yet.
/// Example: c4 accepted and in the land queue -> true.
fn open_change(state: &NmkState, id: &str, change: &NmkChange) -> bool {
    !change.accepted() || state.landing(id)
}

/// Phase of an open change from the ledger alone. Example: pending review -> Review.
fn phase(change: &NmkChange) -> Phase {
    let workers = change.current_workers();
    if change.accepted() {
        Phase::Landing
    } else if change.pending_review().is_some() {
        Phase::Review
    } else if workers
        .iter()
        .any(|worker| change.results.contains_key(*worker))
    {
        Phase::Delivered
    } else if !workers.is_empty() {
        Phase::Working
    } else {
        Phase::Submitted
    }
}

/// Apply recursive completion to every coordination node of a fresh projection (2.8); other
/// nodes keep their checkbox counts. Example: task with no steps whose parts are ticked ->
/// `completed = true`.
pub fn apply_recursive_completion(
    requirements: &mut [NmkRequirement],
    state: &NmkState,
    graph: &Graph,
) {
    let done: Vec<(usize, bool)> = {
        let index = Index::new(state, requirements, graph);
        requirements
            .iter()
            .enumerate()
            .filter(|(_, node)| {
                matches!(
                    node.kind,
                    WorkflowAgentTargetKind::Task | WorkflowAgentTargetKind::Project
                )
            })
            .filter_map(|(at, node)| Some((at, index.recursive_done(node)?)))
            .collect()
    };
    for (at, completed) in done {
        requirements[at].completed = completed;
    }
}

impl<D: Default> super::WorkspaceRuntime<D> {
    /// Direct parts of N `n` in this workspace (see [`Index::parts`]), e.g. for `show` and
    /// `notify`. Example: a coordination task N -> its two part rows.
    pub(super) fn nmk_parts(&self, index: usize, n: &str) -> Vec<PartRow> {
        let facts = self.nmk_facts(index);
        Index::new(
            &self.slots[index].data.nmk,
            self.nmk_requirements(index),
            &facts.graph,
        )
        .parts(n)
    }
}
