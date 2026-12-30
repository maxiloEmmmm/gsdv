//! The cross-repository document tree as front-end-neutral rows (`gsdv nmk docs`, the NS
//! overview of every front end): repository > project > task > step in preorder, and after a
//! node's subtree a `↗` row for each part its References name in another repository. A row
//! carries its spec ID, title and document, the M that owns it (its own assignment or the
//! nearest assigned ancestor's, [`crate::nmk_ledger::Ledger::owner_entry`]), the NS it is listed
//! in, the N that talks about it, its open changes with their states, how many open changes sit under it, and the pending questions on them.
//! Folds, filters and selection are the front end's ([`visible`] helps); the views show a
//! repository and its only project as one ([`merge_lone_projects`]). Built from loaded data
//! only (the requirement projection, the ledger, the reference graph), never per frame.
use crate::data::{AppLanguage, WorkflowAgentTargetKind};
use crate::i18n;
use crate::nmk_ledger::{Idle, Ledger, QKind, QState};
use crate::nmk_model::NmkRequirement;
use crate::nmk_read::{Flight, flight, serial};
use crate::spec_graph::Graph;
use crate::workflow_docs::DocFile;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;

/// Level of a tree node, e.g. Step for `## [ ]a1b2c3`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Level {
    /// A repository (its `gsdv-spec` root).
    Repo,
    /// A project.
    Project,
    /// A task.
    Task,
    /// A step.
    Step,
}

impl Level {
    /// The level of a node of the documents, e.g. a `## [ ]a1b2c3` heading -> Step.
    pub fn of(kind: WorkflowAgentTargetKind) -> Self {
        match kind {
            WorkflowAgentTargetKind::Project => Self::Project,
            WorkflowAgentTargetKind::Task => Self::Task,
            WorkflowAgentTargetKind::Step => Self::Step,
            WorkflowAgentTargetKind::Repo | WorkflowAgentTargetKind::Workspace => Self::Repo,
        }
    }
}

/// The M owning a node and where that comes from, e.g. {m: "m2", at: "shop#p1", inherited:
/// true} for a task under project p1 assigned to m2.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Owner {
    /// The M, e.g. "m2".
    pub m: String,
    /// The node the assignment is on, e.g. "shop#p1".
    pub at: String,
    /// The assignment is on an ancestor, not on this node.
    pub inherited: bool,
}

/// The joint acceptance of a step: it tries the parts of a feature together once they landed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Joint {
    /// The steps still to land, by ID and title, e.g. [("api#p1/t1/b2", "接口")]; none: it can go on.
    pub left: Vec<(String, String)>,
}

impl Joint {
    /// The joint acceptance of step `node`, None when it does none. Example: a1 waiting for b2 「接口」
    /// -> {left: [(b2, "接口")]}.
    pub fn of(node: &str, ledger: &Ledger, docs: &[NmkRequirement]) -> Option<Self> {
        ledger.joint.get(node)?;
        let title = |id: &String| {
            let doc = docs.iter().find(|doc| doc.spec_id == *id);
            doc.map_or_else(String::new, |doc| doc.title().to_owned())
        };
        let left = ledger.joint_left(node, docs).into_iter();
        Some(Self {
            left: left.map(|id| (id.clone(), title(&id))).collect(),
        })
    }

    /// It on a row, by titles. Example: Chinese -> "联合验收，等 接口、设备端"; all landed ->
    /// "联合验收".
    pub fn text(&self, language: AppLanguage) -> String {
        if self.left.is_empty() {
            return i18n::text(language, "Joint acceptance").to_owned();
        }
        let steps = self.left.iter().map(|(id, title)| match title.is_empty() {
            true => crate::nmk_ledger::short_step(id),
            false => title.clone(),
        });
        i18n::text_with_arg(
            language,
            "Joint, after {steps}",
            "{steps}",
            steps.collect::<Vec<_>>().join("、"),
        )
    }

    /// It in a reply, by ID and title. Example: "联合验收，等 api#p1/t1/b2「接口」"; all landed ->
    /// "联合验收，等的都合入了".
    pub fn words(&self) -> String {
        let steps = self
            .left
            .iter()
            .map(|(id, title)| format!("{id}「{title}」"));
        match self.left.is_empty() {
            true => "联合验收，等的都合入了".to_owned(),
            false => format!("联合验收，等 {}", steps.collect::<Vec<_>>().join("、")),
        }
    }
}

/// One row of the tree, in preorder.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    /// Level of its node.
    pub level: Level,
    /// Indent level, e.g. 0 for a repository, 3 for a step or for a `↗` row under a task.
    pub depth: usize,
    /// Spec ID (reference-graph ID), e.g. "shop#p1/t1/a1b2c3"; a repository's is its name.
    pub node: String,
    /// Title, e.g. "导出 CSV"; a repository's name.
    pub title: String,
    /// Readable path, e.g. "shop / 导出 / 按钮 / 导出 CSV".
    pub path: String,
    /// The Markdown document holding it, joinable with the workspace path.
    pub document: PathBuf,
    /// The Markdown files of its `docs/` folder; those of an only project are its repository's.
    #[serde(skip)]
    pub docs: Vec<DocFile>,
    /// A `↗` row: a part in another repository that this row's parent references.
    pub reference: bool,
    /// The row it sits under; None for a repository.
    pub parent: Option<usize>,
    /// For a `↗` row, the row of the referenced node itself.
    pub target: Option<usize>,
    /// It has rows under it (it can fold).
    pub branch: bool,
    /// Work on it may begin or goes on ([`Ledger::idle`]).
    pub active: bool,
    /// The user began it, but it is a step without an acceptance case: not active until it has one.
    pub no_case: bool,
    /// The same for a step of a joint acceptance without a case of it.
    pub no_joint_case: bool,
    /// It does the joint acceptance of a feature; None once it is done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joint: Option<Joint>,
    /// Every checkbox in its subtree is ticked (never for a repository).
    pub completed: bool,
    /// The M its document changes go to; None when nothing above it is assigned.
    pub owner: Option<Owner>,
    /// The NS it is listed in, e.g. Some("main") ([`Ledger::ns_of`]); None for one nobody claimed.
    pub ns: Option<String>,
    /// The NS whose lists leave it out ([`Ledger::unlisted_in`]), e.g. ["main"]; a `↗` row goes with
    /// the row it is under.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub unlisted: Vec<String>,
    /// The N of this document, e.g. Some("n3"); None until someone opens it.
    pub n: Option<String>,
    /// Its own open changes, oldest first.
    pub flights: Vec<Flight>,
    /// Open changes on nodes under it, e.g. 3.
    pub in_flight_below: usize,
    /// Pending questions on its own open changes, e.g. 1.
    pub questions: usize,
    /// The pending "which M" item on this node (steps no M owns), e.g. Some("d7").
    pub route: Option<String>,
    /// Steps to do on or under it that no M owns, e.g. 2.
    pub without_m: usize,
    /// The only project of its repository, shown as one with it: its tasks sit right under the
    /// repository ([`merge_lone_projects`]).
    #[serde(skip)]
    pub merged: bool,
}

impl Row {
    /// Whether it still has work: not ticked, or something in flight on or under it.
    /// Example: a ticked step with an open change (its text changed) -> true.
    pub fn unfinished(&self) -> bool {
        !self.completed || !self.flights.is_empty() || self.in_flight_below > 0
    }

    /// Whether a front end marks it 「没有 M」: a step or task with steps no M owns; a project or
    /// repository only while folded (`fold`), standing for what is under it. Example: task t1 with
    /// one such step -> true; its project unfolded -> false, folded -> true.
    pub fn marks_no_m(&self, fold: Option<bool>) -> bool {
        self.without_m > 0
            && (matches!(self.level, Level::Task | Level::Step) || fold == Some(false))
    }

    /// Whether it belongs to NS `ns`: it is of it, or a change of that NS works on it.
    /// Example: an unowned task c-search wrote -> true for "search", false for "main".
    pub fn of_ns(&self, ns: &str) -> bool {
        self.ns.as_deref() == Some(ns) || self.flights.iter().any(|flight| flight.ns == ns)
    }

    /// Whether no NS has it: nobody claimed it, and the user took it off no list.
    pub fn unclaimed(&self) -> bool {
        self.ns.is_none() && self.unlisted.is_empty()
    }

    /// Whether the user took it, or a document above it, off the lists of NS `ns`.
    pub fn unlisted_from(&self, ns: &str) -> bool {
        self.unlisted.iter().any(|one| one == ns)
    }

    /// Whether NS `ns` lists it: it belongs there ([`Row::of_ns`]) and was not taken off.
    pub fn in_ns(&self, ns: &str) -> bool {
        self.of_ns(ns) && !self.unlisted_from(ns)
    }
}

/// The tree's rows from the requirement projection (preorder, as loaded), the ledger and the
/// reference graph. Example: task fav in shop listing `[1] svc-b#bbbbbb` -> [shop, p1, fav,
/// aaaaaa, ↗ svc-b#bbbbbb, svc-b, …], the `↗` row's target the row of bbbbbb.
pub fn rows(requirements: &[NmkRequirement], ledger: &Ledger, graph: &Graph) -> Vec<Row> {
    let nodes: Vec<&NmkRequirement> = requirements
        .iter()
        .filter(|node| node.kind != WorkflowAgentTargetKind::Workspace)
        .collect();
    let at_of: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(at, node)| (node.id.as_str(), at))
        .collect();
    let parent_of: Vec<Option<usize>> = nodes
        .iter()
        .map(|node| node.parent.as_deref().and_then(|id| at_of.get(id).copied()))
        .collect();
    let mut own: Vec<Row> = nodes
        .iter()
        .enumerate()
        .map(|(at, node)| own_row(node, depth(&parent_of, at), ledger, requirements))
        .collect();
    // Count each node's open changes and each step without an M on every ancestor.
    for at in 0..own.len() {
        let count = own[at].flights.len();
        let step = own[at].level == Level::Step;
        let without_m = if step { own[at].without_m } else { 0 };
        let mut up = parent_of[at];
        while let Some(parent) = up {
            own[parent].in_flight_below += count;
            own[parent].without_m += without_m;
            up = parent_of[parent];
        }
    }
    layout(&nodes, &parent_of, own, graph)
}

/// Depth of node `at` by its parent chain, e.g. a repository -> 0, a step -> 3.
fn depth(parent_of: &[Option<usize>], at: usize) -> usize {
    let mut depth = 0;
    let mut up = parent_of[at];
    while let Some(parent) = up {
        depth += 1;
        up = parent_of[parent];
    }
    depth
}

/// One node's row before layout (no parent, target or branch yet). Example: step a1b2c3 with
/// open c34 and {"shop#p1": m2} -> {owner m2 at shop#p1 inherited, flights [c34]}.
fn own_row(node: &NmkRequirement, depth: usize, ledger: &Ledger, docs: &[NmkRequirement]) -> Row {
    let level = Level::of(node.kind);
    let mut flights: Vec<Flight> = ledger
        .changes
        .iter()
        .filter(|(_, change)| change.node == node.spec_id && change.is_open())
        .map(|(id, change)| flight(ledger, id, change))
        .collect();
    flights.sort_by_key(|flight| serial(&flight.change));
    let questions = ledger
        .questions
        .values()
        .filter(|question| question.state == QState::Pending)
        .filter(|question| {
            question
                .change
                .as_deref()
                .is_some_and(|id| flights.iter().any(|flight| flight.change == id))
        })
        .count();
    let route = ledger
        .questions
        .iter()
        .find(|(_, question)| {
            question.state == QState::Pending
                && matches!(&question.kind, QKind::Route { node: routed } if *routed == node.spec_id)
        })
        .map(|(id, _)| id.clone());
    let owner = ledger.owner_entry(&node.spec_id).map(|(at, m)| Owner {
        m: m.to_owned(),
        at: at.to_owned(),
        inherited: at != node.spec_id,
    });
    let idle = ledger.idle(node);
    Row {
        level,
        depth,
        node: node.spec_id.clone(),
        title: node.title().to_owned(),
        path: node.path.clone(),
        document: node.document.clone(),
        docs: node.docs.clone(),
        reference: false,
        parent: None,
        target: None,
        branch: false,
        active: idle.is_none(),
        no_case: idle == Some(Idle::NoCase),
        no_joint_case: idle == Some(Idle::NoJointCase),
        joint: (!node.completed || !flights.is_empty())
            .then(|| Joint::of(&node.spec_id, ledger, docs))
            .flatten(),
        completed: level != Level::Repo && node.completed,
        owner,
        ns: ledger.ns_of(&node.spec_id).map(str::to_owned),
        unlisted: ledger.unlisted_in(&node.spec_id),
        n: ledger.n_of(&node.spec_id).map(str::to_owned),
        flights,
        in_flight_below: 0,
        questions,
        route,
        without_m: usize::from(ledger.needs_m(node)),
        merged: false,
    }
}

/// Put the node rows in preorder with their parents, and after a node's subtree one `↗` row
/// per part it references in another repository (a copy of the part's row pointing at it).
/// Example: fav (shop) referencing svc-b#bbbbbb -> …, fav, aaaaaa, ↗ bbbbbb, ….
fn layout(
    nodes: &[&NmkRequirement],
    parent_of: &[Option<usize>],
    own: Vec<Row>,
    graph: &Graph,
) -> Vec<Row> {
    let by_spec: HashMap<&str, usize> = nodes
        .iter()
        .enumerate()
        .map(|(at, node)| (node.spec_id.as_str(), at))
        .collect();
    let mut rows: Vec<Row> = Vec::with_capacity(own.len());
    let mut row_of: Vec<Option<usize>> = vec![None; own.len()];
    // Rows whose subtree is still open, with the nodes of their `↗` rows.
    let mut pending: Vec<(usize, Vec<usize>)> = Vec::new();
    // `↗` rows wait for every node row, to point at their target's row.
    let mut references: Vec<(usize, usize)> = Vec::new();
    let close = |rows: &mut Vec<Row>,
                 references: &mut Vec<(usize, usize)>,
                 (at, targets): (usize, Vec<usize>)| {
        rows[at].branch = true;
        let depth = rows[at].depth + 1;
        let unlisted = rows[at].unlisted.clone();
        for node in targets {
            references.push((rows.len(), node));
            rows.push(Row {
                depth,
                reference: true,
                parent: Some(at),
                target: None,
                branch: false,
                unlisted: unlisted.clone(),
                ..own[node].clone()
            });
        }
    };
    for (at, node) in nodes.iter().enumerate() {
        let mut row = own[at].clone();
        while pending
            .last()
            .is_some_and(|(open, _)| rows[*open].depth >= row.depth)
        {
            let done = pending.pop().expect("checked above");
            close(&mut rows, &mut references, done);
        }
        row.parent = parent_of[at].and_then(|parent| row_of[parent]);
        if let Some(parent) = row.parent {
            rows[parent].branch = true;
        }
        row_of[at] = Some(rows.len());
        rows.push(row);
        let targets: Vec<usize> = graph
            .find(&node.spec_id)
            .map(|index| graph.parts(index))
            .unwrap_or_default()
            .iter()
            .filter(|&&part| graph.nodes[part].repo != node.repo)
            .filter_map(|&part| by_spec.get(graph.nodes[part].id.as_str()).copied())
            .collect();
        if !targets.is_empty() {
            pending.push((rows.len() - 1, targets));
        }
    }
    while let Some(done) = pending.pop() {
        close(&mut rows, &mut references, done);
    }
    for (at, node) in references {
        rows[at].target = row_of[node];
    }
    rows
}

/// The project of repository `repo` (its row ID) when it has just one, finished or not; the views
/// show both as one. Example: shop with p1 -> Some(p1); with p1 and a finished p2 -> None.
pub fn lone_project<'a>(
    requirements: &'a [NmkRequirement],
    repo: &str,
) -> Option<&'a NmkRequirement> {
    let mut projects = requirements.iter().filter(|node| {
        node.kind == WorkflowAgentTargetKind::Project && node.parent.as_deref() == Some(repo)
    });
    projects.next().filter(|_| projects.next().is_none())
}

/// Take the level of an only project out of the rows as the views show them: what is under it
/// moves under its repository, and paths leave it out. Its own row stays, marked `merged`, for
/// its N and its document. Example: shop > p1 "app" > t1 "导出" -> shop > [p1 merged, t1 "shop /
/// 导出"]; a repository of two projects stays as it is.
pub fn merge_lone_projects(rows: &mut [Row], requirements: &[NmkRequirement]) {
    let repositories = requirements
        .iter()
        .filter(|node| node.kind == WorkflowAgentTargetKind::Repo);
    for repo in repositories {
        let Some(project) = lone_project(requirements, &repo.id) else {
            continue;
        };
        let Some(at) = rows
            .iter()
            .position(|row| !row.reference && row.node == project.spec_id)
        else {
            continue;
        };
        let parent = rows[at].parent;
        rows[at].merged = true;
        if let Some(repo) = parent {
            let docs = std::mem::take(&mut rows[at].docs);
            rows[repo].docs.extend(docs);
        }
        let mut under = vec![false; rows.len()];
        for row in at + 1..rows.len() {
            let Some(above) = rows[row].parent else {
                break;
            };
            under[row] = above == at || under[above];
            if above == at {
                rows[row].parent = parent;
            }
            if under[row] {
                rows[row].depth -= 1;
            }
        }
        let below = format!("{}/", project.spec_id);
        for row in rows.iter_mut().filter(|row| row.node.starts_with(&below)) {
            if let Some(rest) = row.path.strip_prefix(&project.path) {
                row.path = format!("{}{rest}", repo.path);
            }
        }
    }
}

/// Which rows to show: the rows `keep` accepts and every row above them, so the tree keeps its
/// shape. Example: keep = unfinished, a ticked task with one open step -> the repository, the
/// project, the task and that step.
pub fn visible(rows: &[Row], keep: impl Fn(&Row) -> bool) -> Vec<bool> {
    let mut shown = vec![false; rows.len()];
    for at in 0..rows.len() {
        if !keep(&rows[at]) {
            continue;
        }
        let mut up = Some(at);
        while let Some(row) = up {
            if shown[row] {
                break;
            }
            shown[row] = true;
            up = rows[row].parent;
        }
    }
    shown
}
