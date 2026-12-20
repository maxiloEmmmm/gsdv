//! The cross-repository NMK tree as front-end-neutral rows (the TUI draws them, the web view
//! will too): repository > project > task > step in preorder, and after a coordination node's
//! subtree a `↗` row for each part its References name in another repository. A row carries its
//! ID (`repo#id`), title, owner N, the Ks on its in-flight change and a status from the ledger
//! (the progress state the 进度 board and the K cards read): who works on it and the stage, what
//! it waits for and since when, or landed; plus how many in-flight nodes sit under it. Folds and
//! selection are the front end's. Built from loaded data only (the canvas projection, the ledger,
//! the reference graph), once per projection or ledger change, never per frame.

use crate::data::{AppLanguage, WorkflowAgentTargetKind};
use crate::nmk_canvas::Graph;
use crate::nmk_model::{NmkRequirement, NmkState, WORKSPACE_N};
use crate::nmk_progress::ChangeState;
use crate::workspace::nmk::SpecFacts;
use crate::workspace::nmk::coord::{Index, Resolved, open_change};
use serde::Serialize;
use std::collections::HashMap;

/// Level of a tree node.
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

/// How a status reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StatusKind {
    /// Someone works on it now: a K develops or verifies it, or it lands, e.g. "K13 开发中".
    Moving,
    /// It waits: for changes or decisions, a K, an intent, acceptance or its turn to land.
    Waiting,
    /// It landed, or its boxes are ticked, e.g. "✓ 已合入".
    Landed,
}

/// A node's status, e.g. {Waiting, c9, Waiting("d165"), "等 d165", Some("d165"), Some(T)}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Status {
    /// How it reads.
    pub kind: StatusKind,
    /// The change it is about, e.g. Some("c9"); None for a node ticked without one in flight.
    pub change: Option<String>,
    /// The change's stage, e.g. Some(Developing); None when nothing is in flight.
    pub state: Option<ChangeState>,
    /// The words without the time, e.g. "K13 开发中", "等 d165", "等合入", "✓ 已合入".
    pub text: String,
    /// What it waits for, e.g. Some("d165"), Some("c40、d7"); None unless it waits on targets.
    pub waits_for: Option<String>,
    /// Since when it waits (unix ms), for a waiting status, e.g. Some(T).
    pub since: Option<u64>,
}

impl Status {
    /// Whole minutes it has waited at `now`; None for a status that does not wait.
    /// Example: since T, now T + 12 min -> Some(12).
    pub fn minutes(&self, now: u64) -> Option<u64> {
        self.since.map(|since| now.saturating_sub(since) / 60_000)
    }

    /// The words with how long it has waited at `now`. Example: "等 d165" since 12 minutes ->
    /// "等 d165 · 12 分钟"; "K13 开发中" -> "K13 开发中".
    pub fn line(&self, language: AppLanguage, now: u64) -> String {
        match self.minutes(now) {
            Some(minutes) => {
                let span = crate::nmk_replies::span_text(language, minutes);
                format!("{} · {span}", self.text)
            }
            None => self.text.clone(),
        }
    }
}

/// One row of the tree, in preorder.
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    /// Level of its node.
    pub level: Level,
    /// Indent level, e.g. 0 for a repository, 3 for a `↗` row under a task.
    pub depth: usize,
    /// Its node (for a `↗` row, the referenced node), e.g. "n-root-r001-p001-t001".
    pub node: String,
    /// Reference-style ID, e.g. "orbitws#t001", "svc-b#bbbbbb"; a repository's is its name.
    pub id: String,
    /// The node's own ID segment, e.g. "t001"; empty for a repository.
    pub short: String,
    /// Its repository's name, e.g. "svc-b".
    pub repo: String,
    /// Full title, e.g. "Delete API"; a repository's name ("" when its spec ID names none).
    pub title: String,
    /// A `↗` row under a coordination node, naming a part in another repository.
    pub reference: bool,
    /// The row it sits under; None for a repository.
    pub parent: Option<usize>,
    /// For a `↗` row, the row of the referenced node itself, where a click jumps.
    pub target: Option<usize>,
    /// It has rows under it (it can fold).
    pub branch: bool,
    /// The N that owns the node: its intent's N, else the workspace N, e.g. "n-i-fav-delete".
    pub owner: String,
    /// The Ks on its in-flight change, e.g. ["k13"].
    pub workers: Vec<String>,
    /// Its own status: its in-flight change's, else landed / ticked.
    pub status: Option<Status>,
    /// It has an in-flight change of its own.
    pub in_flight_own: bool,
    /// Nodes under it with an in-flight change, e.g. 3.
    pub in_flight: usize,
    /// The status of the first in-flight node under it, in tree order.
    pub below: Option<Status>,
    /// Questions for the user from its node.
    pub questions: usize,
    /// Questions for the user from nodes under it.
    pub questions_below: usize,
}

impl Row {
    /// The status the row shows folded: its own in-flight one, else the first in flight under
    /// it, else its own (landed, ticked). Example: a task with one step waiting -> "等 c40".
    pub fn folded_status(&self) -> Option<&Status> {
        self.status
            .as_ref()
            .filter(|_| self.in_flight_own)
            .or(self.below.as_ref())
            .or(self.status.as_ref())
    }
}

/// The tree's rows from the canvas projection `graph` (its `demands`), the ledger, the
/// requirement projection and the reference graph in `facts`, with statuses at `now` (unix ms).
/// Example: task fav in orbitws listing `[1] svc-b#bbbbbb` -> [orbitws, coord, fav, aaaaaa,
/// ↗ svc-b#bbbbbb, svc-b, …], the `↗` row's target the row of bbbbbb.
pub fn rows(
    graph: &Graph,
    state: &NmkState,
    requirements: &[NmkRequirement],
    facts: &SpecFacts,
    language: AppLanguage,
    now: u64,
) -> Vec<Row> {
    let nodes = &graph.nodes;
    let by_req: HashMap<&str, &NmkRequirement> = requirements
        .iter()
        .map(|node| (node.id.as_str(), node))
        .collect();
    let mut changes: HashMap<&str, Vec<&str>> = HashMap::new();
    for (id, change) in &state.changes {
        changes.entry(change.target()).or_default().push(id);
    }
    // One row per node, indexed like `nodes`; `↗` rows copy their target's.
    let mut own: Vec<Option<Row>> = (0..nodes.len()).map(|_| None).collect();
    for at in graph.demands.clone() {
        let node = &nodes[at];
        let requirement = by_req.get(node.id.as_str()).copied();
        let spec_id = requirement.map_or("", |node| node.spec_id.as_str());
        let (short, repo) = match spec_id.split_once('#') {
            Some((repo, path)) => (path.rsplit('/').next().unwrap_or(path), repo),
            None => ("", spec_id),
        };
        let level = match requirement.map(|node| node.kind) {
            Some(WorkflowAgentTargetKind::Repo) => Level::Repo,
            Some(WorkflowAgentTargetKind::Project) => Level::Project,
            Some(WorkflowAgentTargetKind::Step) => Level::Step,
            _ if node.depth == 0 => Level::Repo,
            _ if node.is_step => Level::Step,
            _ if node.depth == 1 => Level::Project,
            _ => Level::Task,
        };
        let ids = changes.get(node.id.as_str()).map_or(&[][..], Vec::as_slice);
        // The newest in-flight change speaks for the node.
        let open = ids
            .iter()
            .copied()
            .filter(|id| open_change(state, id, &state.changes[*id]))
            .max_by_key(|id| crate::nmk_scheduler::serial(id));
        let workers = open.map_or_else(Vec::new, |id| {
            let change = &state.changes[id];
            change
                .current_workers()
                .into_iter()
                .filter(|worker| change.worker_has_open_assignment(worker))
                .map(str::to_owned)
                .collect()
        });
        let status = match open {
            Some(id) => Some(change_status(state, id, &workers, language, now)),
            None if node.completed => {
                let landed = ids.iter().any(|id| state.changes[*id].landed_at.is_some());
                Some(Status {
                    kind: StatusKind::Landed,
                    change: None,
                    state: None,
                    text: if landed {
                        format!("✓ {}", crate::i18n::text(language, "Landed"))
                    } else {
                        "✓".to_owned()
                    },
                    waits_for: None,
                    since: None,
                })
            }
            None => None,
        };
        // The workspace's own repository is labelled root.md: it reads by its name too.
        let title = if level == Level::Repo && node.label == crate::nmk_canvas::ROOT_FILE {
            repo.to_owned()
        } else {
            node.label.clone()
        };
        own[at] = Some(Row {
            level,
            depth: node.depth,
            node: node.id.clone(),
            id: if short.is_empty() {
                repo.to_owned()
            } else {
                format!("{repo}#{short}")
            },
            short: short.to_owned(),
            repo: repo.to_owned(),
            title,
            reference: false,
            parent: None,
            target: None,
            branch: false,
            owner: requirement.map_or_else(
                || WORKSPACE_N.to_owned(),
                |node| crate::workspace::nmk::owner_in(&facts.graph, node),
            ),
            workers,
            status,
            in_flight_own: open.is_some(),
            in_flight: 0,
            below: None,
            questions: node.questions,
            questions_below: node.descendant_questions,
        });
    }
    // Children follow their parent in preorder: walking backwards, a node is complete before
    // its parent reads it, and the first child in tree order writes last.
    for at in graph.demands.clone().rev() {
        let Some(parent) = nodes[at].parent else {
            continue;
        };
        let Some(row) = own[at].as_ref() else {
            continue;
        };
        let inner = row.in_flight + usize::from(row.in_flight_own);
        let first = row
            .status
            .clone()
            .filter(|_| row.in_flight_own)
            .or_else(|| row.below.clone());
        if let Some(up) = own[parent].as_mut() {
            up.in_flight += inner;
            if first.is_some() {
                up.below = first;
            }
        }
    }
    layout(graph, state, requirements, facts, own)
}

/// Put the node rows in preorder with their parents, and after a coordination node's subtree
/// one `↗` row per resolved part in another repository (a copy of the part's row, pointing at
/// it). Example: fav (orbitws) listing svc-b#bbbbbb -> …, fav, aaaaaa, ↗ bbbbbb, ….
fn layout(
    graph: &Graph,
    state: &NmkState,
    requirements: &[NmkRequirement],
    facts: &SpecFacts,
    own: Vec<Option<Row>>,
) -> Vec<Row> {
    let nodes = &graph.nodes;
    let index = Index::new(state, requirements, &facts.graph);
    let by_id: HashMap<&str, usize> = graph
        .demands
        .clone()
        .map(|at| (nodes[at].id.as_str(), at))
        .collect();
    let mut rows: Vec<Row> = Vec::new();
    let mut row_of: Vec<Option<usize>> = vec![None; nodes.len()];
    // Coordination rows whose subtree is still open, with the nodes of their `↗` rows.
    let mut pending: Vec<(usize, Vec<usize>)> = Vec::new();
    // `↗` rows wait for every node row, to point at their target's row.
    let mut references: Vec<(usize, usize)> = Vec::new();
    let close = |rows: &mut Vec<Row>,
                 references: &mut Vec<(usize, usize)>,
                 (at, targets): (usize, Vec<usize>)| {
        rows[at].branch = true;
        let depth = rows[at].depth + 1;
        for node in targets {
            let Some(row) = own[node].as_ref() else {
                continue;
            };
            references.push((rows.len(), node));
            rows.push(Row {
                depth,
                reference: true,
                parent: Some(at),
                branch: false,
                ..row.clone()
            });
        }
    };
    for at in graph.demands.clone() {
        let node = &nodes[at];
        let Some(mut row) = own[at].clone() else {
            continue;
        };
        while pending
            .last()
            .is_some_and(|(open, _)| rows[*open].depth >= node.depth)
        {
            let done = pending.pop().expect("checked above");
            close(&mut rows, &mut references, done);
        }
        row.parent = node.parent.and_then(|parent| row_of[parent]);
        if let Some(parent) = row.parent {
            rows[parent].branch = true;
        }
        row_of[at] = Some(rows.len());
        let repo = row.repo.clone();
        rows.push(row);
        if node.coord.is_some() {
            let targets: Vec<usize> = index
                .parts(&node.id)
                .into_iter()
                .filter(|part| part.resolved == Resolved::Ok)
                .filter_map(|part| by_id.get(part.n?.as_str()).copied())
                .filter(|&target| own[target].as_ref().is_some_and(|row| row.repo != repo))
                .collect();
            if !targets.is_empty() {
                pending.push((rows.len() - 1, targets));
            }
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

/// The status of in-flight change `id` worked on by `workers`: its K and stage while someone
/// works on it, what it waits for with the time, or its place in the land queue. Example:
/// k13 developing -> "K13 开发中"; `depend d165` since T -> "等 d165" since T; second in the
/// land queue -> "等合入".
fn change_status(
    state: &NmkState,
    id: &str,
    workers: &[String],
    language: AppLanguage,
    now: u64,
) -> Status {
    let change = &state.changes[id];
    let (shown, since) = crate::nmk_progress::state_since(state, id, change, now);
    let waits_for = match &shown {
        ChangeState::Waiting(what) => Some(what.clone()),
        _ => None,
    };
    let (kind, text) = match &shown {
        ChangeState::Developing | ChangeState::Verifying | ChangeState::Failed(_) => (
            StatusKind::Moving,
            match workers.first() {
                Some(worker) => format!("{} {}", worker.to_uppercase(), shown.text(language)),
                None => shown.text(language),
            },
        ),
        ChangeState::Landing if state.land_queue.front().map(String::as_str) == Some(id) => {
            (StatusKind::Moving, shown.text(language))
        }
        ChangeState::Landing => (
            StatusKind::Waiting,
            crate::i18n::text(language, "Waiting to land").to_owned(),
        ),
        _ => (StatusKind::Waiting, shown.text(language)),
    };
    Status {
        kind,
        change: Some(id.to_owned()),
        state: Some(shown),
        text,
        waits_for,
        since: (kind == StatusKind::Waiting).then_some(since),
    }
}
