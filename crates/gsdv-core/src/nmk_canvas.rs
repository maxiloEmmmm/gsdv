//! Shared presentation of the NMK workflow tree and its manager tabs.

use crate::data::AppLanguage;
use crate::nmk_model::{NmkRequirement, NmkState};
use std::{
    cell::OnceCell,
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    sync::Arc,
};

/// Commands specific to Workflow node kinds, e.g. a Step offers Start scheduling in both frontends.
pub fn step_menu(
    node: &NmkRequirement,
    language: AppLanguage,
) -> Vec<(&'static str, NmkCanvasAction)> {
    use crate::data::WorkflowAgentTargetKind;
    let label = |key| crate::i18n::text(language, key);
    match node.kind {
        WorkflowAgentTargetKind::Step => vec![(
            label("Start scheduling"),
            NmkCanvasAction::SubmitStep(node.id.clone()),
        )],
        WorkflowAgentTargetKind::Task => vec![
            (
                label("Schedule all unfinished steps"),
                NmkCanvasAction::StartSteps(node.id.clone()),
            ),
            (
                label("Stop completed Step agents"),
                NmkCanvasAction::StopDoneSteps(node.id.clone()),
            ),
        ],
        _ => Vec::new(),
    }
}

/// Result of a Task-wide start, e.g. two new requests and one Step already developing.
#[derive(Debug, Default, serde::Serialize)]
pub struct StepStarts {
    /// Steps whose N received a new request in its mailbox.
    pub queued: Vec<String>,
    /// Steps with an outstanding request or an existing development change.
    pub active: Vec<String>,
    /// Per-Step launch errors; other Steps still proceed.
    pub failed: BTreeMap<String, String>,
}

/// Result of stopping a Task's completed Steps, e.g. two stopped and one error.
#[derive(Debug, Default, serde::Serialize)]
pub struct StepStops {
    /// Step agents stopped.
    pub stopped: usize,
    /// Per-Step stop errors; other Steps still stop.
    pub failed: BTreeMap<String, String>,
}

/// Outcome of a Step menu command, formatted by the frontend in its language.
#[derive(Debug)]
pub enum StepsOutcome {
    /// One Step's request: true when newly queued, false when one was already pending.
    Requested(bool),
    /// A Task-wide start.
    Started(StepStarts),
    /// A Task-wide stop of completed Steps.
    Stopped(StepStops),
}

impl StepsOutcome {
    /// Toast text, e.g. Started -> "Queued 2 · Already active 1".
    pub fn message(&self, language: AppLanguage) -> String {
        let tr = |key| crate::i18n::text(language, key);
        let (mut text, failed) = match self {
            Self::Requested(true) => (tr("Development request queued").to_owned(), None),
            Self::Requested(false) => (tr("Development already requested").to_owned(), None),
            Self::Started(starts) => (
                format!(
                    "{} {} · {} {}",
                    tr("Queued"),
                    starts.queued.len(),
                    tr("Already active"),
                    starts.active.len()
                ),
                Some(&starts.failed),
            ),
            Self::Stopped(stops) => (
                format!("{} {}", tr("Step agents stopped"), stops.stopped),
                Some(&stops.failed),
            ),
        };
        for (id, reason) in failed.into_iter().flatten() {
            text.push_str(&format!("\n{id}: {reason}"));
        }
        text
    }

    /// Toast severity: a failed Step warns, a start summary is neutral.
    /// Example: Stopped with one error -> Warning.
    pub fn level(&self) -> crate::workspace::nmk::ToastLevel {
        use crate::workspace::nmk::ToastLevel;
        match self {
            Self::Started(starts) if !starts.failed.is_empty() => ToastLevel::Warning,
            Self::Stopped(stops) if !stops.failed.is_empty() => ToastLevel::Warning,
            Self::Started(_) => ToastLevel::Info,
            Self::Requested(_) | Self::Stopped(_) => ToastLevel::Success,
        }
    }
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
    /// Full requirement ID of the Step whose accepted candidate is being rechecked.
    pub(crate) landing_step: Option<String>,
}

impl CanvasCache {
    /// Update both trees at Suite boundaries, e.g. finishing c2 removes its recheck label.
    pub(crate) fn set_landing_recheck(&mut self, step: Option<String>) {
        self.landing_step = step;
        self.invalidate();
    }

    /// Keep the visible workflow animating during a recheck, e.g. after all agent turns end.
    pub fn rechecking(&self) -> bool {
        self.landing_step.is_some()
    }

    /// Prepare a view from the loaded workflow and active change data. Example: folded task -> one row.
    pub fn projection(
        &self,
        state: &NmkState,
        requirements: &[NmkRequirement],
        expanded: &BTreeSet<String>,
    ) -> &Graph {
        self.graph.get_or_init(|| {
            graph(
                state,
                requirements,
                Some(expanded),
                self.landing_step.as_deref(),
            )
        })
    }

    /// Reuse the unfiltered Workflow hierarchy. Example: a folded GUI project still has TUI columns.
    pub fn columns(&self, state: &NmkState, requirements: &[NmkRequirement]) -> &Graph {
        self.columns
            .get_or_init(|| graph(state, requirements, None, self.landing_step.as_deref()))
    }

    /// Ignore the previous projection after a topology change. Example: expanding a task reveals its steps.
    pub fn invalidate(&mut self) {
        self.graph.take();
        self.columns.take();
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
    /// Read one Step in the work pane, e.g. clicking its title; None returns to workers.
    PreviewStep(Option<String>),
    /// Send the clicked Step a user request to submit development.
    SubmitStep(String),
    /// Start the unfinished Steps belonging to a Task.
    StartSteps(String),
    /// Stop running agents belonging to completed Steps of a Task.
    StopDoneSteps(String),
    /// Open the selected agent by its stable ID.
    Select(String),
    /// Expand or collapse a requirement branch.
    Toggle(String),
    /// Create a manually managed scheduler.
    CreateManager,
    /// Delete a scheduler that has no changes or workers, e.g. an M2 created by mistake.
    DeleteManager(String),
    /// Route a requirement to a scheduler.
    AssignManager {
        /// Requirement ID.
        requirement: String,
        /// Scheduler ID.
        manager: String,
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
    /// The manager assigned to this requirement or worker.
    pub manager: String,
    /// Expansion caret is available for this requirement.
    pub branch: bool,
    /// All checkboxes in this requirement are checked.
    pub completed: bool,
    /// Pending user decisions addressed to this row.
    pub questions: usize,
    /// Pending delivery reviews addressed to this row.
    pub reviews: usize,
    /// Active prerequisites for this workflow row, e.g. "c4" while c4 waits to land.
    pub blocked_by: String,
    /// This Step's landing Suite is running.
    pub rechecking: bool,
    /// Decisions on descendants, surfaced by the column browser on unopened branches.
    pub descendant_questions: usize,
    /// Reviews on descendants, surfaced by the column browser on unopened branches.
    pub descendant_reviews: usize,
    /// Pending items hidden under this collapsed requirement.
    pub hidden: usize,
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
}

impl Graph {
    /// Resolve a tab to its worker slots. Example: M2 with no K -> an empty range.
    pub fn workers(&self, manager: &str) -> Range<usize> {
        self.workers.get(manager).cloned().unwrap_or_default()
    }
}

/// Project visible requirements and group K agents by their current manager.
fn graph(
    state: &NmkState,
    requirements: &[NmkRequirement],
    expanded: Option<&BTreeSet<String>>,
    landing_step: Option<&str>,
) -> Graph {
    let mut nodes: Vec<Node> = Vec::new();
    let mut questions = BTreeMap::<&str, usize>::new();
    for decision in state
        .decisions
        .values()
        .filter(|d| state.decision_pending(d))
    {
        *questions.entry(&decision.source_n).or_default() += 1;
    }
    let mut reviews = BTreeMap::<&str, usize>::new();
    let mut blockers = BTreeMap::<&str, BTreeSet<&str>>::new();
    let mut assignments = BTreeMap::<&str, &str>::new();
    for change in state.changes.values() {
        if !change.accepted() {
            for blocker in change
                .dependencies
                .keys()
                .filter_map(|agent| state.blocking_change(change, agent))
            {
                blockers.entry(change.target()).or_default().insert(blocker);
            }
        }
        if change.pending_review().is_some() {
            *reviews.entry(&change.source_n).or_default() += 1;
        }
        for worker in &change.workers {
            if change.worker_has_open_assignment(worker) {
                let instructions = change.instructions.get(worker).unwrap_or(&change.text);
                assignments.insert(worker.as_str(), instructions.as_str());
            }
        }
    }
    let mut index = BTreeMap::<&str, usize>::new();
    let mut hidden_under = BTreeMap::<&str, usize>::new();
    for requirement in requirements {
        let id = requirement.id.as_str();
        let own_questions = questions.get(id).copied().unwrap_or_default();
        let own_reviews = reviews.get(id).copied().unwrap_or_default();
        if let Some(&ancestor) = requirement
            .parent
            .as_deref()
            .and_then(|parent| hidden_under.get(parent))
        {
            nodes[ancestor].hidden += own_reviews + own_questions;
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
            0 => (format!("{}/{ROOT_FILE}", requirement.label), "ROOT"),
            1 => (requirement.label.clone(), "PROJECT"),
            _ => (requirement.label.clone(), ""),
        };
        nodes.push(Node {
            id: id.to_owned(),
            label,
            depth,
            is_step: requirement.step_path.is_some(),
            parent,
            description: description.to_owned(),
            manager: state.manager_for(id).to_owned(),
            branch: requirement.has_children,
            completed: requirement.completed,
            rechecking: landing_step == Some(id),
            questions: own_questions,
            reviews: own_reviews,
            blocked_by: blockers
                .remove(id)
                .map(|ids| ids.into_iter().collect::<Vec<_>>().join(", "))
                .unwrap_or_default(),
            descendant_questions: 0,
            descendant_reviews: 0,
            hidden: 0,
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
                let reviews = nodes[child].reviews + nodes[child].descendant_reviews;
                nodes[parent].descendant_questions += questions;
                nodes[parent].descendant_reviews += reviews;
            }
        }
    }
    for (id, label) in &state.managers {
        nodes.push(agent_node(
            id,
            agent_caption(id, label),
            String::new(),
            String::new(),
        ));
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
    for (manager, group) in by_manager {
        let first = nodes.len();
        for (id, label) in group {
            let description = assignments
                .get(id)
                .and_then(|text| text.lines().map(str::trim).find(|line| !line.is_empty()))
                .filter(|line| *line != label.trim())
                .unwrap_or_default();
            nodes.push(agent_node(
                id,
                agent_caption(id, label),
                description.chars().take(160).collect(),
                manager.to_owned(),
            ));
        }
        workers.insert(manager.to_owned(), first..nodes.len());
    }
    Graph {
        nodes: nodes.into(),
        demands,
        managers,
        workers,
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
        reviews: 0,
        blocked_by: String::new(),
        descendant_questions: 0,
        descendant_reviews: 0,
        hidden: 0,
    }
}

/// Keep a stable visible ID for a named agent. Example: "m2/Export" -> "M2 Export".
fn agent_caption(id: &str, label: &str) -> String {
    if label.eq_ignore_ascii_case(id) {
        id.to_uppercase()
    } else {
        format!("{} {label}", id.to_uppercase())
    }
}
