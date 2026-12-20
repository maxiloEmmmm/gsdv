//! Shared presentation of the NMK workflow tree and its manager tabs.

use crate::data::{AppLanguage, WorkflowAgentTargetKind};
use crate::nmk_model::{NmkRequirement, NmkState};
use crate::workspace::nmk::SpecFacts;
use crate::workspace::nmk::coord::{Coord, Index, WorkspaceSummary};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

/// Commands specific to Workflow node kinds, e.g. a Step offers Start scheduling in both
/// frontends: its N (its intent's) is asked to submit it.
pub fn step_menu(
    node: &NmkRequirement,
    language: AppLanguage,
) -> Vec<(&'static str, NmkCanvasAction)> {
    let label = |key| crate::i18n::text(language, key);
    match node.kind {
        WorkflowAgentTargetKind::Step => vec![(
            label("Start scheduling"),
            NmkCanvasAction::StartSteps(node.id.clone()),
        )],
        WorkflowAgentTargetKind::Task => vec![(
            label("Schedule all unfinished steps"),
            NmkCanvasAction::StartSteps(node.id.clone()),
        )],
        _ => Vec::new(),
    }
}

/// Result of a start from the tree, e.g. two steps asked of their N and one already developing.
#[derive(Debug, Default, serde::Serialize)]
pub struct StepStarts {
    /// Steps whose N was asked to submit them.
    pub queued: Vec<String>,
    /// Steps with an open development change.
    pub active: Vec<String>,
    /// Ns that could not be started, with why (their note still waits in their mailbox).
    pub failed: BTreeMap<String, String>,
}

/// Outcome of a Step menu command, formatted by the frontend in its language.
#[derive(Debug)]
pub enum StepsOutcome {
    /// A start of one Step or a Task's unfinished Steps.
    Started(StepStarts),
}

impl StepsOutcome {
    /// Toast text, e.g. Started -> "Queued 2 · Already active 1".
    pub fn message(&self, language: AppLanguage) -> String {
        let tr = |key| crate::i18n::text(language, key);
        let Self::Started(starts) = self;
        let mut text = format!(
            "{} {} · {} {}",
            tr("Queued"),
            starts.queued.len(),
            tr("Already active"),
            starts.active.len()
        );
        for (id, reason) in &starts.failed {
            text.push_str(&format!("\n{id}: {reason}"));
        }
        text
    }

    /// Toast severity: a failed start warns, a start summary is neutral.
    /// Example: Started with one failed N -> Warning.
    pub fn level(&self) -> crate::workspace::nmk::ToastLevel {
        use crate::workspace::nmk::ToastLevel;
        let Self::Started(starts) = self;
        if starts.failed.is_empty() {
            ToastLevel::Info
        } else {
            ToastLevel::Warning
        }
    }
}

/// Coordination badge text in the app language, e.g. Coord{1, 2, 1} -> "协同 1/2 · 阻塞 1";
/// without blocked parts -> "协同 1/2".
pub fn coord_label(coord: Coord, language: AppLanguage) -> String {
    let tr = |key| crate::i18n::text(language, key);
    let mut text = format!("{} {}/{}", tr("Coordination"), coord.done, coord.total);
    if coord.blocked > 0 {
        text.push_str(&format!(" · {} {}", tr("Blocked parts"), coord.blocked));
    }
    text
}

/// The workspace N's title wherever it is named (tree row, reply list), so it never reads like
/// a repository of the same name. Example: (Chinese, "gsdv") -> "工作区 gsdv".
pub fn workspace_title(language: AppLanguage, label: &str) -> String {
    format!("{} {label}", crate::i18n::text(language, "Workspace"))
}

/// Label of the root repository row, as the TUI columns also show it.
pub const ROOT_FILE: &str = "root.md";

/// Visible workflow rows and agent groups cached until the app drains a relevant change.
#[derive(Default)]
pub struct CanvasCache {
    /// Expanded rows presented by the desktop tree.
    graph: OnceCell<Graph>,
    /// All rows for the terminal's column browser.
    columns: OnceCell<Graph>,
    /// Each K's activity group, ordering its M's list; written only by the runtime.
    ranks: BTreeMap<String, WorkerRank>,
}

/// A K's activity group in its M's list, lower first; ties keep natural id order (k2, k10).
/// Example: busy k10, idle k2 with work -> k10 is listed above k2.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum WorkerRank {
    /// Its agent turn runs now (the spinning icon).
    Busy,
    /// Idle while it holds an open assignment.
    Assigned,
    /// Queued for a worktree, gave its tree up, held or depending.
    Waiting,
    /// No open assignment, or stopped.
    #[default]
    Free,
}

/// Steps whose landing `--cmd` run is running now, from the ledger, e.g. {"n-…-marjie"}.
pub fn rechecking_steps(state: &NmkState) -> BTreeSet<&str> {
    state
        .changes
        .values()
        .filter(|change| {
            change.verify.as_ref().is_some_and(|run| {
                run.purpose == crate::nmk_verify::Purpose::Land
                    && run.state == crate::nmk_verify::NmkVerifyState::Running
            })
        })
        .map(|change| change.target())
        .collect()
}

/// Keep the visible workflow animating during a landing recheck, e.g. after all agent turns end.
pub fn rechecking(state: &NmkState) -> bool {
    !rechecking_steps(state).is_empty()
}

impl CanvasCache {
    /// Prepare a view from the loaded workflow and active change data. Example: folded task -> one row.
    pub fn projection(
        &self,
        state: &NmkState,
        requirements: &[NmkRequirement],
        facts: &SpecFacts,
        expanded: &BTreeSet<String>,
    ) -> &Graph {
        self.graph
            .get_or_init(|| graph(state, requirements, facts, Some(expanded), &self.ranks))
    }

    /// Reuse the unfiltered Workflow hierarchy. Example: a folded GUI project still has TUI columns.
    pub fn columns(
        &self,
        state: &NmkState,
        requirements: &[NmkRequirement],
        facts: &SpecFacts,
    ) -> &Graph {
        self.columns
            .get_or_init(|| graph(state, requirements, facts, None, &self.ranks))
    }

    /// Ignore the previous projection after a topology change. Example: expanding a task reveals its steps.
    pub fn invalidate(&mut self) {
        self.graph.take();
        self.columns.take();
    }

    /// Install the Ks' activity groups; a changed group rebuilds the rows. Example: k10's turn
    /// starts -> k10 moves to the top of its M's list.
    pub fn rank_workers(&mut self, ranks: BTreeMap<String, WorkerRank>) {
        if self.ranks != ranks {
            self.ranks = ranks;
            self.invalidate();
        }
    }
}

/// An interaction handled by the owning app. Example: selecting a manager tab shows its K group.
#[derive(Clone, Debug)]
pub enum NmkCanvasAction {
    /// Edit the workspace's NMK defaults.
    Models,
    /// Activate a manager tab without opening its terminal.
    ActivateManager(String),
    /// Confirm recovery on the designated manager tab.
    ResumeEnvironment(String),
    /// The user pauses the whole workspace from a node menu.
    PauseWorkspace,
    /// The user starts every NMK agent over: their processes stop and their saved sessions are
    /// forgotten, so each starts a new session when it next runs.
    FreshSessions,
    /// Read one Step in the work pane, e.g. clicking its title; None returns to workers.
    PreviewStep(Option<String>),
    /// Ask the N of a Step (or of a Task's unfinished Steps) to submit development.
    StartSteps(String),
    /// Open the selected agent by its stable ID; a document node opens the N that owns it.
    Select(String),
    /// Expand or collapse a requirement branch.
    Toggle(String),
    /// Restart an agent work is stuck on, from its stall line's [重启], e.g. "m1" (resumes its
    /// session, clears a breaker stop).
    Restart(String),
    /// The user's words about a document node, for the N that owns it (the workspace N when the
    /// node has no intent), e.g. Tell { node: "n-root-r001-p001-t001", text: "先做后端" }.
    Tell {
        /// The document node the user spoke about, e.g. a task's ID.
        node: String,
        /// What the user typed, e.g. "先做后端".
        text: String,
    },
}

/// One workflow row or agent slot, identified by its stable NMK ID.
#[derive(Debug)]
pub struct Node {
    /// Identity reused for terminal selection and menus.
    pub id: String,
    /// Visible workflow name, manager label or K identity.
    pub label: String,
    /// Whether this row has a Markdown preview and separate Agent button.
    pub is_step: bool,
    /// Indentation within the workflow tree.
    pub depth: usize,
    /// Index of the parent requirement in this projection.
    pub parent: Option<usize>,
    /// Metadata on a root, project, or worker slot.
    pub description: String,
    /// A worker's M, e.g. "m2"; empty for requirements and managers (a change, not a node,
    /// belongs to an M).
    pub manager: String,
    /// Expansion caret is available for this requirement.
    pub branch: bool,
    /// All checkboxes in this requirement are checked.
    pub completed: bool,
    /// Questions for the user from this row's N.
    pub questions: usize,
    /// Changes with a block item on this row or below it, e.g. "c84, c90" on their task.
    pub blocked: String,
    /// The block items behind `blocked`, one label per line, for a tooltip.
    pub block_reasons: String,
    /// This Step's landing `--cmd` run is running.
    pub rechecking: bool,
    /// Questions of descendants, surfaced by the column browser on unopened branches.
    pub descendant_questions: usize,
    /// Questions hidden under this collapsed requirement.
    pub hidden: usize,
    /// Coordination badge of a node with direct parts, e.g. 协同 1/2 · 阻塞 1.
    pub coord: Option<Coord>,
    /// A repository row whose default (spec) branch is unknown: gsdv has none set for it
    /// and no `origin/HEAD` (「未定默认分支」).
    pub branch_unknown: bool,
}

/// Workflow rows, manager tabs, and worker groups projected from one workspace.
pub struct Graph {
    /// Flat node indices shared by the TUI cursor and mouse hit map.
    pub nodes: Arc<[Node]>,
    /// Workflow rows in preorder.
    pub demands: Range<usize>,
    /// Manager tabs in workspace order.
    pub managers: Range<usize>,
    /// The contiguous K slots for each manager.
    workers: BTreeMap<String, Range<usize>>,
    /// The workspace node (`n-ws`), outside the repo hierarchy: frontends draw it as one row
    /// above the Repo level, e.g. index 42 after the workers.
    pub workspace: Option<usize>,
    /// The intents' Ns (`N · dark-mode`), drawn as tabs after the workspace node, in intent
    /// order, e.g. 43..45.
    pub intents: Range<usize>,
    /// Aggregate the workspace node shows when opened.
    pub summary: WorkspaceSummary,
}

impl Graph {
    /// Resolve a tab to its worker slots. Example: M2 with no K -> an empty range.
    pub fn workers(&self, manager: &str) -> Range<usize> {
        self.workers.get(manager).cloned().unwrap_or_default()
    }
}

/// Project visible requirements and group K agents by their current manager, each group by
/// activity (`ranks`) then natural id. The workspace node stays out of the repo hierarchy
/// (repos are roots at depth 0) and comes last. Example: busy k10, idle k2 -> [k10, k2].
fn graph(
    state: &NmkState,
    requirements: &[NmkRequirement],
    facts: &SpecFacts,
    expanded: Option<&BTreeSet<String>>,
    ranks: &BTreeMap<String, WorkerRank>,
) -> Graph {
    let coord_index = Index::new(state, requirements, &facts.graph);
    let mut nodes: Vec<Node> = Vec::new();
    let mut workspace_row = None;
    // Question badges count each asker's questions for the user (an N, M or K).
    let mut questions = BTreeMap::<&str, usize>::new();
    for (source, _, _) in crate::nmk_replies::questions(state) {
        *questions.entry(source).or_default() += 1;
    }
    // Each K card names the change it is on: its active assignment's name and ID.
    let assignments: BTreeMap<&str, String> = state
        .workers
        .keys()
        .filter_map(|worker| {
            let change = state.active_assignment(worker)?;
            let named = crate::nmk_board::named(state, requirements, change);
            Some((worker.as_str(), named))
        })
        .collect();
    // Block items count on their step and on every row above it, e.g. a task shows c84.
    let parents: BTreeMap<&str, &str> = requirements
        .iter()
        .filter_map(|r| Some((r.id.as_str(), r.parent.as_deref()?)))
        .collect();
    let mut blocked = BTreeMap::<&str, (BTreeSet<&str>, Vec<String>)>::new();
    for (id, change, block) in state.blocks() {
        let mut row = Some(change.target());
        while let Some(current) = row {
            let (ids, reasons) = blocked.entry(current).or_default();
            ids.insert(id);
            reasons.push(block.label(id, state));
            row = parents.get(current).copied();
        }
    }
    let rechecking = rechecking_steps(state);
    let mut index = BTreeMap::<&str, usize>::new();
    let mut hidden_under = BTreeMap::<&str, usize>::new();
    let mut intent_rows = Vec::new();
    for requirement in requirements {
        let id = requirement.id.as_str();
        if requirement.kind == WorkflowAgentTargetKind::Workspace {
            workspace_row = Some(requirement);
            continue;
        }
        if requirement.kind == WorkflowAgentTargetKind::Intent {
            intent_rows.push(requirement);
            continue;
        }
        let own_questions = questions.get(id).copied().unwrap_or_default();
        if let Some(&ancestor) = requirement
            .parent
            .as_deref()
            .and_then(|parent| hidden_under.get(parent))
        {
            nodes[ancestor].hidden += own_questions;
            hidden_under.insert(id, ancestor);
            continue;
        }
        let parent = requirement
            .parent
            .as_deref()
            .and_then(|parent| index.get(parent))
            .copied();
        let depth = parent.map_or(0, |parent| nodes[parent].depth + 1);
        let row = nodes.len();
        if requirement.has_children && expanded.is_some_and(|expanded| !expanded.contains(id)) {
            hidden_under.insert(id, row);
        }
        let (label, description) = match depth {
            0 if requirement.label == super::nmk_model::ROOT_LABEL => {
                (ROOT_FILE.to_owned(), "ROOT")
            }
            // A nested repository shows its name (its path when the name is taken twice).
            0 => (
                facts
                    .repos
                    .by_rel(&requirement.repo)
                    .map(|repo| {
                        if facts.repos.collisions.contains_key(&repo.name) {
                            format!("{} ({})", repo.name, repo.rel.display())
                        } else {
                            repo.name.clone()
                        }
                    })
                    .unwrap_or_else(|| requirement.label.clone()),
                "ROOT",
            ),
            1 => (requirement.label.clone(), "PROJECT"),
            _ => (requirement.label.clone(), ""),
        };
        let (blocked, block_reasons) = blocked
            .remove(id)
            .map(|(ids, reasons)| {
                (
                    ids.into_iter().collect::<Vec<_>>().join(", "),
                    reasons.join("\n"),
                )
            })
            .unwrap_or_default();
        nodes.push(Node {
            id: id.to_owned(),
            label,
            depth,
            is_step: requirement.step_path.is_some(),
            parent,
            description: description.to_owned(),
            manager: String::new(),
            branch: requirement.has_children,
            completed: requirement.completed,
            rechecking: rechecking.contains(id),
            questions: own_questions,
            blocked,
            block_reasons,
            descendant_questions: 0,
            hidden: 0,
            coord: matches!(
                requirement.kind,
                WorkflowAgentTargetKind::Task | WorkflowAgentTargetKind::Project
            )
            .then(|| coord_index.coord(id))
            .flatten(),
            branch_unknown: requirement.kind == WorkflowAgentTargetKind::Repo
                && facts.loaded
                && !facts.spec_branches.contains_key(&requirement.repo),
        });
        index.insert(id, row);
    }
    let demands = 0..nodes.len();
    if expanded.is_none() {
        // The column browser keeps every branch in the projection. Its selected path
        // determines which descendant badges are visible to the user.
        for child in demands.clone().rev() {
            if let Some(parent) = nodes[child].parent {
                let questions = nodes[child].questions + nodes[child].descendant_questions;
                nodes[parent].descendant_questions += questions;
            }
        }
    }
    for (id, label) in &state.managers {
        let mut node = agent_node(id, manager_caption(id, label), String::new(), String::new());
        // An M or K may ask the user too; its row carries the badge like an N's.
        node.questions = questions.get(id.as_str()).copied().unwrap_or_default();
        nodes.push(node);
    }
    let managers = demands.end..nodes.len();
    let mut by_manager = BTreeMap::<&str, Vec<(&str, &str)>>::new();
    for (id, worker) in &state.workers {
        if !worker.parked {
            by_manager
                .entry(&worker.manager)
                .or_default()
                .push((id, &worker.label));
        }
    }
    let mut workers = BTreeMap::new();
    for (manager, mut group) in by_manager {
        // Active Ks first; within a group k2 before k10.
        group.sort_by_cached_key(|&(id, _)| {
            let rank = ranks.get(id).copied().unwrap_or_default();
            (rank, crate::nmk_scheduler::serial(id), id)
        });
        let first = nodes.len();
        for (id, label) in group {
            let description = assignments.get(id).cloned().unwrap_or_default();
            let mut node = agent_node(
                id,
                agent_caption(id, label),
                description,
                manager.to_owned(),
            );
            node.questions = questions.get(id).copied().unwrap_or_default();
            nodes.push(node);
        }
        workers.insert(manager.to_owned(), first..nodes.len());
    }
    let workspace = workspace_row.map(|requirement| {
        let mut node = agent_node(
            &requirement.id,
            requirement.label.clone(),
            String::new(),
            String::new(),
        );
        node.questions = questions
            .get(requirement.id.as_str())
            .copied()
            .unwrap_or_default();
        nodes.push(node);
        nodes.len() - 1
    });
    let first_intent = nodes.len();
    for requirement in intent_rows {
        let mut node = agent_node(
            &requirement.id,
            intent_caption(&requirement.label),
            String::new(),
            String::new(),
        );
        node.questions = questions
            .get(requirement.id.as_str())
            .copied()
            .unwrap_or_default();
        nodes.push(node);
    }
    let intents = first_intent..nodes.len();
    Graph {
        nodes: nodes.into(),
        demands,
        managers,
        workers,
        workspace,
        intents,
        summary: workspace
            .map(|_| coord_index.summary(facts))
            .unwrap_or_default(),
    }
}

/// Make one tab or card. Example: m1 only has a title, K1 also has a dispatch summary.
fn agent_node(id: &str, label: String, description: String, manager: String) -> Node {
    Node {
        id: id.to_owned(),
        label,
        depth: 0,
        is_step: false,
        parent: None,
        description,
        manager,
        branch: false,
        completed: false,
        rechecking: false,
        questions: 0,
        blocked: String::new(),
        block_reasons: String::new(),
        descendant_questions: 0,
        hidden: 0,
        coord: None,
        branch_unknown: false,
    }
}

/// An intent N's tab: the role, then the intent it owns. Example: "dark-mode" -> "N · dark-mode".
pub fn intent_caption(intent: &str) -> String {
    format!("N · {intent}")
}

/// An M's or K's caption as the tree shows it, for an agent named outside the tree (a reply
/// row of its question for the user). Example: m2 owning dark-mode -> "M2 · dark-mode"; k3
/// labelled "ui" -> "K3 ui"; an unknown "k9" -> "K9".
pub fn agent_title(state: &NmkState, id: &str) -> String {
    if let Some(label) = state.managers.get(id) {
        manager_caption(id, label)
    } else if let Some(worker) = state.workers.get(id) {
        agent_caption(id, &worker.label)
    } else {
        id.to_uppercase()
    }
}

/// An M's tab: its ID, then the intent line it owns. Example: ("m2", "dark-mode") ->
/// "M2 · dark-mode"; ("m1", "M1") -> "M1".
fn manager_caption(id: &str, label: &str) -> String {
    if label.eq_ignore_ascii_case(id) {
        id.to_uppercase()
    } else {
        format!("{} · {label}", id.to_uppercase())
    }
}

/// A K's caption: its ID, then its label when M named it. Example: ("k3", "ui") -> "K3 ui".
fn agent_caption(id: &str, label: &str) -> String {
    if label.eq_ignore_ascii_case(id) {
        id.to_uppercase()
    } else {
        format!("{} {label}", id.to_uppercase())
    }
}
