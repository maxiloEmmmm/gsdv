//! Workspace-owned relationships and decisions for the requirement, manager and worker view.
#[path = "nmk_agent_config.rs"]
mod nmk_agent_config;
#[path = "nmk_defaults.rs"]
mod nmk_defaults;
use super::agent::AgentKind;
use super::data::WorkflowAgentTargetKind;
use super::workflow::{
    WorkflowStepNode, WorkflowTree, workflow_projects_for_display, workflow_steps_for_display,
    workflow_tasks_for_display, workflow_trees_for_display,
};
use crate::nmk_block::Blocks;
use crate::workspace_repos::Repos;
pub use nmk_agent_config::{
    Effort, ModelSetting, NmkAgentAction, NmkAgentConfig, NmkWorkspaceModels, RoleModels,
    RoleSetting, default_model,
};
pub use nmk_defaults::NmkDefaults;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};

/// A projected workflow node: repo, project, task or step. A step is a leaf; `###` headings in
/// its body are body text, not nodes. Example: `## [ ]aaaaaa Keyboard` -> one Step requirement.
#[derive(Debug, Clone, Serialize)]
pub struct NmkRequirement {
    /// Identity derived from stable workflow IDs in their declared scope.
    pub id: String,
    /// Visible node name.
    pub label: String,
    /// Workflow level, e.g. Step for `## [ ]aaaaaa` (only a step's N submits development).
    pub kind: WorkflowAgentTargetKind,
    /// Immediate parent in the workflow tree.
    pub parent: Option<String>,
    /// Readable path used in agent requests.
    pub path: String,
    /// Markdown document containing this node, joinable with the workspace path: relative to
    /// the workspace, or absolute inside a gsdv spec checkout, e.g. `core/a/gsdv-spec/ps/…/t.md`.
    pub document: PathBuf,
    /// Repository of the node relative to the workspace ("" for the workspace's own repo),
    /// e.g. `core/zettos-build`.
    #[serde(skip)]
    pub repo: PathBuf,
    /// The document relative to its repository root, as git sees it on the spec branch,
    /// e.g. `gsdv-spec/ps/a1b2.p/c3d4.t.md`.
    #[serde(skip)]
    pub repo_document: PathBuf,
    /// Node ID in the reference graph, e.g. `zettos-task#a1b2/c3d4` (a repo node: `zettos-task`).
    #[serde(skip)]
    pub spec_id: String,
    /// Original Workflow selection path, e.g. the first Step is [0] even after display sorting.
    #[serde(skip)]
    pub step_path: Option<Vec<usize>>,
    /// True when the underlying workflow node has children.
    pub has_children: bool,
    /// True when this non-repo node has checkbox work and every checkbox in its subtree is checked.
    pub completed: bool,
}

impl NmkRequirement {
    /// Open the Markdown behind a navigation label, e.g. Task -> task description, Step -> fragment.
    /// The workspace N has no document: None.
    pub fn markdown_target(&self) -> Option<crate::workflow::WorkflowSelectionTarget> {
        use crate::workflow::WorkflowSelectionTarget as Target;
        let path = self.document.clone();
        Some(match self.kind {
            WorkflowAgentTargetKind::Workspace => return None,
            WorkflowAgentTargetKind::Repo => Target::WorkspaceRoot { root_path: path },
            WorkflowAgentTargetKind::Project => Target::Project { root_path: path },
            WorkflowAgentTargetKind::Task => Target::Task { task_path: path },
            WorkflowAgentTargetKind::Step => Target::Step {
                task_path: path,
                step_path: self.step_path.clone()?,
            },
        })
    }
}

/// Checkbox counts for one projected subtree, e.g. an empty task contributes zero to its project.
#[derive(Clone, Copy, Default)]
struct CheckboxProgress {
    /// Number of checkboxes belonging to the node and its descendants.
    total: usize,
    /// Number of checked boxes in that same subtree.
    checked: usize,
}

impl CheckboxProgress {
    /// Start with the node's own status, e.g. a non-checkable group contributes no box.
    fn from_checkbox(checked: Option<bool>) -> Self {
        Self {
            total: usize::from(checked.is_some()),
            checked: usize::from(checked == Some(true)),
        }
    }

    /// Combine disjoint children, e.g. 1/1 plus 0/1 gives 1/2.
    fn add(&mut self, other: Self) {
        self.total += other.total;
        self.checked += other.checked;
    }

    /// Only nonempty, fully checked work gets a completion mark, e.g. 0/0 returns false.
    fn complete(self) -> bool {
        self.total > 0 && self.checked == self.total
    }
}

/// The N ID of node `local` below the node of N `parent`: the one rule for project, task and
/// step Ns.
/// Example: ("n-root-r001-p001", "t002") -> "n-root-r001-p001-t002".
pub fn child_n_id(parent: &str, local: &str) -> String {
    format!("{parent}-{local}")
}

/// Project the loaded workflow tree in display order, e.g. repo/project/task/step -> five
/// requirements: the workspace N `n-ws` first, then the repo under it. `repos` names each
/// repository's graph prefix (`spec_id`), which also names the repo level in labels and paths,
/// e.g. "webapp / 重构 / 接口". The workspace node's label (the directory name) is
/// filled in when the projection is installed, which knows the workspace path.
pub fn nmk_requirements(tree: &WorkflowTree, repos: &Repos) -> Vec<NmkRequirement> {
    let mut out = vec![NmkRequirement {
        id: WORKSPACE_N.to_owned(),
        label: String::new(),
        kind: WorkflowAgentTargetKind::Workspace,
        parent: None,
        path: WORKSPACE_SCOPE.to_owned(),
        document: PathBuf::new(),
        repo: PathBuf::new(),
        repo_document: PathBuf::new(),
        spec_id: String::new(),
        step_path: None,
        has_children: false,
        completed: false,
    }];
    for repo in workflow_trees_for_display(tree) {
        let prefix = repos
            .by_rel(&repo.repo_path)
            .map(|found| crate::spec_graph::repo_prefix(repos, &found.name, &found.rel))
            .unwrap_or_default();
        // The workflow loader supplies workspace-relative repo paths. Keep IDs independent of the GUI's cwd.
        let scope = if repo.repo_path.as_os_str().is_empty() {
            "root".to_owned()
        } else {
            format!(
                "{:016x}",
                xxhash_rust::xxh3::xxh3_64(repo.repo_path.as_os_str().as_encoded_bytes())
            )
        };
        let repo_id = format!("{}{scope}-{}", NmkRole::N.prefix(), repo.id);
        // A repository is named by its graph prefix, as on the canvas and in `repo#id`
        // references, e.g. "webapp" rather than "repos/webapp"; the workspace's own
        // repository keeps ROOT_LABEL. A repo the index does not know keeps its relative path.
        let repo_name = if repo.repo_path.as_os_str().is_empty() {
            ROOT_LABEL.to_owned()
        } else if !prefix.is_empty() {
            prefix.clone()
        } else {
            repo.repo_path.display().to_string()
        };
        out.push(NmkRequirement {
            id: repo_id.clone(),
            label: repo_name.clone(),
            kind: WorkflowAgentTargetKind::Repo,
            // Every repository sits under the workspace N (2.12).
            parent: Some(WORKSPACE_N.to_owned()),
            path: repo_name.clone(),
            document: repo.root_path.clone(),
            repo: repo.repo_path.clone(),
            repo_document: repo.repo_relative(&repo.root_path),
            spec_id: prefix.clone(),
            step_path: None,
            has_children: !repo.projects.is_empty(),
            completed: false,
        });
        for project in workflow_projects_for_display(repo) {
            let project_id = child_n_id(&repo_id, &project.id);
            let project_path = format!("{repo_name} / {}", project.label);
            let project_index = out.len();
            let mut project_progress = CheckboxProgress::default();
            out.push(NmkRequirement {
                id: project_id.clone(),
                label: project.label.clone(),
                kind: WorkflowAgentTargetKind::Project,
                parent: Some(repo_id.clone()),
                path: project_path.clone(),
                document: project.root_path.clone(),
                repo: repo.repo_path.clone(),
                repo_document: repo.repo_relative(&project.root_path),
                spec_id: format!("{prefix}#{}", project.id),
                step_path: None,
                has_children: !project.tasks.is_empty(),
                completed: false,
            });
            for task in workflow_tasks_for_display(project) {
                let task_id = child_n_id(&project_id, &task.id);
                let task_path = format!("{project_path} / {}", task.label);
                let task_index = out.len();
                out.push(NmkRequirement {
                    id: task_id.clone(),
                    label: task.label.clone(),
                    kind: WorkflowAgentTargetKind::Task,
                    parent: Some(project_id.clone()),
                    path: task_path.clone(),
                    document: task.path.clone(),
                    repo: repo.repo_path.clone(),
                    repo_document: repo.repo_relative(&task.path),
                    spec_id: format!("{prefix}#{}/{}", project.id, task.id),
                    step_path: None,
                    has_children: !task.steps.is_empty(),
                    completed: false,
                });
                let task_node = out[task_index].clone();
                let task_progress = append_steps(&mut out, &task.steps, &task_node, &task_path);
                out[task_index].completed = task_progress.complete();
                project_progress.add(task_progress);
            }
            out[project_index].completed = project_progress.complete();
        }
    }
    out[0].has_children = out.len() > 1;
    out
}

/// Project a task's steps as leaves under the task, e.g. two `## [ ]` headings -> two steps.
fn append_steps(
    out: &mut Vec<NmkRequirement>,
    steps: &[WorkflowStepNode],
    task: &NmkRequirement,
    task_path: &str,
) -> CheckboxProgress {
    let mut total = CheckboxProgress::default();
    for step in workflow_steps_for_display(steps) {
        let progress = CheckboxProgress::from_checkbox(step.checkable.then_some(step.checked));
        out.push(NmkRequirement {
            id: child_n_id(&task.id, &step.id),
            label: step.title.clone(),
            kind: WorkflowAgentTargetKind::Step,
            parent: Some(task.id.clone()),
            path: format!("{task_path} / {}", step.title),
            document: task.document.clone(),
            repo: task.repo.clone(),
            repo_document: task.repo_document.clone(),
            spec_id: format!("{}/{}", task.spec_id, step.id),
            step_path: Some(step.path.clone()),
            has_children: false,
            completed: progress.complete(),
        });
        total.add(progress);
    }
    total
}

/// Every node below `id`, nearest first. Example: a task -> its steps; a step -> nothing.
pub fn nmk_descendants<'a>(
    requirements: &'a [NmkRequirement],
    id: &str,
) -> Vec<&'a NmkRequirement> {
    let mut out: Vec<&NmkRequirement> = Vec::new();
    let mut parents = vec![id];
    while let Some(parent) = parents.pop() {
        let start = out.len();
        out.extend(
            requirements
                .iter()
                .filter(|n| n.parent.as_deref() == Some(parent)),
        );
        parents.extend(out[start..].iter().map(|n| n.id.as_str()));
    }
    out
}

/// Error for a development submit from a repo, project or task N.
pub const DEVELOPMENT_FROM_STEP: &str = "开发变更由 step 的 N 提交";

/// Work a requirement can submit to its manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkTaskKind {
    /// Implement one step; only the step's own N submits it.
    Development,
    /// Verify a requirement at any level.
    Smoke,
    /// Investigate a requirement at any level.
    Research,
}
impl std::fmt::Display for NmkTaskKind {
    /// Return the CLI spelling, e.g. Smoke -> smoke.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Development => "development",
            Self::Smoke => "smoke",
            Self::Research => "research",
        })
    }
}

/// Independent execution agent attached to one manager.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkWorker {
    /// Owning manager ID.
    pub manager: String,
    /// User-visible label.
    pub label: String,
    /// The manager released the process and retained this worker for possible reuse.
    #[serde(default)]
    pub parked: bool,
    /// Assignment the K was last handed as its one active work, e.g. c72 at queue order 3.
    /// Later dispatches wait in its queue until this one is delivered or retired.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub active: Option<NmkActive>,
    /// The change whose worktree this K gave up with its work still open, and who took the tree
    /// (O-47), e.g. c21 taken back while idle. Written only by the worktree queue: set when the
    /// tree goes, cleared when it is rebuilt. Such a K comes back only when something arrives
    /// for it (mail, the user's Start).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub yielded: Option<NmkYield>,
}

/// A worktree a K with open work gave up, until it is rebuilt, e.g. c21 taken while idle.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkYield {
    /// The K's active change when the tree went, e.g. "c21".
    pub change: String,
    /// In which state the K was when the tree went.
    pub cause: NmkYieldCause,
}

/// In which state a K gave its worktree to a queued K, e.g. `Idle`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkYieldCause {
    /// gsdv gave it to a queued K while every open assignment of this K was held.
    Held,
    /// gsdv gave it to a queued K while this K sat idle (or stopped) with open work.
    Idle,
}

/// The assignment a K was last handed, e.g. c72 at queue order 3. A redispatch or a bounced
/// delivery gets a new order, so handing it over again is noticed.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkActive {
    /// Change of the assignment.
    pub change: String,
    /// Its order in the K's queue when it was handed over.
    pub seq: u64,
}

/// A change retains its origin and manager even if another request becomes active.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkChange {
    /// Requirement that initiated this change.
    pub source_n: String,
    /// The M of the change's intent, written once (submit, or the release of a change held for
    /// its intent), e.g. "m2"; "" exactly while a [`crate::nmk_block::BlockedAction::Route`]
    /// holds it (no intent yet, given to no M). Every M command on the change checks it.
    pub manager: String,
    /// The intent the change was routed by, written once with `manager`, e.g. "dark-mode";
    /// None while it waits for one, and on changes of older ledgers until their node's intent
    /// is seeded ([`NmkState::seed_intent`]). Later edits of the documents do not move it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent: Option<String>,
    /// Approved class of work.
    pub kind: NmkTaskKind,
    /// Request as supplied by the requirement.
    pub text: String,
    /// Ordered document changes reported by the originating N after submission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub amendments: Vec<String>,
    /// Workers explicitly assigned to this change.
    pub workers: BTreeSet<String>,
    /// Explicit dispatch instructions for an individual worker on this change.
    #[serde(default)]
    pub instructions: BTreeMap<String, String>,
    /// Who sent a worker its current assignment when it was not the change's M: "gsdv" for a
    /// re-dispatch gsdv made by itself after a return or a withdrawn delivery (O-67), e.g.
    /// k3 -> "gsdv". Written only by `nmk_assign`; the announcement signs with it.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dispatchers: BTreeMap<String, String>,
    /// Last planning round delivered to each worker. Existing assignments belong to round zero.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dispatch_rounds: BTreeMap<String, u64>,
    /// Latest progress by worker on its recorded dispatch round.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub progress: BTreeMap<String, String>,
    /// Latest reported result for each participating worker.
    pub results: BTreeMap<String, String>,
    /// Summaries of consecutive failed `--cmd` runs (gate and landing), cleared only when the
    /// change lands or a pending delivery is withdrawn; the third wakes M.
    #[serde(default, skip_serializing_if = "VecDeque::is_empty")]
    pub verify_failures: VecDeque<String>,
    /// Held actions of this change, each with its reason, e.g. its landing (generic blocks).
    /// Items of actions that no longer exist are dropped on load (a held Suite item always came
    /// with its run, which `legacy_suite` keeps until gsdv gave it its next step).
    #[serde(
        default,
        deserialize_with = "crate::nmk_block::known_blocks",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub blocks: Vec<crate::nmk_block::NmkBlock>,
    /// The `--cmd` run in flight (a gate or a landing), written before it starts (the only
    /// record of it).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verify: Option<crate::nmk_verify::NmkVerifyRun>,
    /// An older ledger's Suite run (`suite`, gate or landing) still in flight or held when it
    /// was written; the Suite no longer exists. Kept as read until the git start turns it into
    /// its next step ([`crate::nmk_legacy_suite::take`]), e.g. k9's gate of c8 plan 4.
    #[serde(rename = "suite", default, skip_serializing_if = "Option::is_none")]
    pub legacy_suite: Option<crate::nmk_legacy_suite::LegacySuiteRun>,
    /// Ordered acceptance rounds. Older changes start with no submission.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reviews: Vec<NmkReview>,
    /// Step the work was about when an ancestor N submitted it with the removed `--node`,
    /// e.g. `n-…-bbbbbb`; only in older stores, where it outranks `source_n` as the target.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub node: Option<String>,
    /// Integration outcome of each worker's current result, e.g. k2 -> integrated.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub merges: BTreeMap<String, NmkMergeStatus>,
    /// Order of each worker's dispatch in its K queue, e.g. k2 -> 7; the lowest open one is active.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub dispatch_seq: BTreeMap<String, u64>,
    /// Each worker's delivered branch head, e.g. k2 -> nmk/c4 at 3f2a.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub deliveries: BTreeMap<String, NmkDelivery>,
    /// Cases some delivery of this change (any plan, any K) verified on a test machine, with the
    /// machine, e.g. {"rt03": "lab1"}: `--note` is refused for them from then on. Written only
    /// when a verified delivery is recorded.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub machine_cases: BTreeMap<String, String>,
    /// Branch of each worker on this change, e.g. k2 -> "nmk/c4" (one K per change; an
    /// older multi-K change gives a further K "nmk/c4-k5").
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub branches: BTreeMap<String, String>,
    /// Landed without checking off its step because the step document had uncommitted
    /// edits; the check-off commit follows at the next landing, continue or start.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub tick_pending: bool,
    /// Unix milliseconds when this accepted change reached the trunk.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed_at: Option<u64>,
    /// Its squash on the target branch (branch head before, after), e.g. 1b42..7c0d; the
    /// product patch a later step that names it as a prerequisite needs on a test machine.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landed_range: Option<crate::nmk_patch::Range>,
    /// The spec each plan works from, recorded by each dispatch of the plan (O-54), e.g.
    /// {0: spec 3f2a, 1: spec 9c1d after the amend}. A K reads the step from it (plus the
    /// amendments sent up to that plan), never from the latest spec checkout; later N edits
    /// reach it with its next assignment. The only writer is [`NmkState::record_plan_spec`].
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plan_specs: BTreeMap<u64, NmkSpecSnapshot>,
    /// Decision answers a K of this change received when gsdv released its wait on them
    /// (O-58), by the plan that K was on, e.g. {0: [d28 "YYYY-MM-DD，Asia/Shanghai"]}. Part of
    /// the plan's spec basis from that plan on: snapshot + amendments + these answers. The only
    /// writer is [`NmkState::record_plan_answer`], called from the decision release path.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub plan_answers: BTreeMap<u64, Vec<NmkPlanAnswer>>,
    /// Lane the change's branch was cut from (G8): repository and target branch, set when its
    /// first worktree is prepared; a changed target applies from the next plan.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base: Option<LaneKey>,
    /// The terminal state its source N put it in with `cancel` (reason, at, by); None while
    /// it is not cancelled. The only writer is [`crate::nmk_cancel::apply`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cancelled: Option<crate::nmk_cancel::NmkCancel>,
    /// When it entered the state the progress view shows, e.g. {waiting, 1_765_000_000_000};
    /// None until first seen. The only writer is [`crate::nmk_progress::stamp`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state_since: Option<crate::nmk_progress::NmkStateSince>,
    /// M's dispatch waiting for a K (every K busy and no room for a new one); None otherwise.
    /// The only writer is the runtime's scheduler (`workspace/nmk/schedule.rs`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub queued: Option<NmkQueued>,
}

/// A dispatch gsdv holds until a K is free or there is room for a new one, e.g. c9 plan 0
/// "计划页空态 UI".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkQueued {
    /// M's assignment text.
    pub text: String,
    /// The plan M dispatched; an amend after it voids the entry.
    pub plan: u64,
}

/// Where a plan's spec is (O-54): the commit of the step's repository's spec branch that
/// gsdv had loaded when the plan was first dispatched, and the step's document in it.
/// Example: {commit: "3f2a…", repo: "svc/a", document: "gsdv-spec/ps/a1b2.p/c3d4.t.md"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkSpecSnapshot {
    /// Spec branch commit, e.g. "3f2a9c…".
    pub commit: String,
    /// The step's repository relative to the workspace ("" for the workspace's own), e.g. "svc/a".
    #[serde(default)]
    pub repo: PathBuf,
    /// The document holding the step, relative to its repository, as git sees it in `commit`,
    /// e.g. "gsdv-spec/ps/a1b2.p/c3d4.t.md".
    pub document: PathBuf,
    /// The coordination nodes whose References reach the step, walked up level by level (O-59),
    /// each at the commit its repository's spec checkout was loaded from at the same dispatch,
    /// e.g. [orbit-api#cmyr/bftc at 4034262] for a step of orbit-common.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub references: Vec<NmkSpecReference>,
}

/// One coordination node of a plan's spec snapshot (O-59): where its document is read.
/// Example: {node: "orbit-api#cmyr/bftc", commit: "4034262…", repo: "core/orbit-api",
/// document: "gsdv-spec/ps/cmyr.api/bftc.task-due.md"}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkSpecReference {
    /// The node's ID in the reference graph, e.g. "orbit-api#cmyr/bftc".
    pub node: String,
    /// Spec branch commit of its repository, e.g. "4034262…".
    pub commit: String,
    /// Its repository relative to the workspace ("" for the workspace's own), e.g. "core/orbit-api".
    #[serde(default)]
    pub repo: PathBuf,
    /// The document holding the node, relative to its repository, as git sees it in `commit`.
    pub document: PathBuf,
}

/// A decision answer that reached a K with its release (O-58), e.g. d28 answered by the bftc
/// task N, received by k3 on c34 plan 0.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkPlanAnswer {
    /// The decision, e.g. "d28".
    pub decision: String,
    /// The N that answered it, e.g. "n-…-bftc".
    pub from: String,
    /// The K that received it in its release note, e.g. "k3".
    pub worker: String,
    /// The answer text as sent, e.g. "YYYY-MM-DD，Asia/Shanghai，次日 00:00 起逾期".
    pub answer: String,
}

/// A worker's delivery: its branch head at `result`, e.g. c4/k2 plan 1 at nmk/c4 3f2a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkDelivery {
    /// Plan the delivery answered.
    pub plan: u64,
    /// Branch delivered, e.g. "nmk/c4"; the change is `merge-base(trunk, head)..head`.
    #[serde(default)]
    pub branch: String,
    /// Branch head at `result`.
    pub head: String,
    /// How each case of a development delivery was verified; None for other kinds. A landing
    /// runs its `--cmd` cases again only when its candidate differs from the tree they passed
    /// on in paths they may read.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub verified: Option<crate::nmk_verify::NmkVerified>,
    /// The delivery went back to its K (it stopped merging into the trunk); the assignment
    /// message says why.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub conflict: bool,
}

/// Where a worker's delivered branch stands: trial worktree, then trunk.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkMergeStatus {
    /// Checked and waiting for the next trial-worktree rebuild.
    Queued,
    /// In the trial worktree awaiting a verdict; lists the touched paths.
    Integrated {
        /// Paths the branch changes against the trunk, e.g. `["src/a.rs"]`.
        files: Vec<String>,
    },
    /// Squashed into the trunk; lists the touched paths.
    Landed {
        /// Paths the squash commit changes, e.g. `["src/a.rs"]`.
        files: Vec<String>,
    },
    /// The branch changes nothing against the trunk, e.g. a smoke run.
    Empty,
    /// The branch no longer merges into the trunk; its K resolves and reports again.
    Conflict {
        /// What conflicts, e.g. `src/a.rs`.
        detail: String,
    },
    /// The branch merges into the trunk but not next to other deliveries awaiting a verdict;
    /// it enters the trial worktree once those are accepted or returned.
    Waiting {
        /// Changes it waits for, e.g. `["c71"]`.
        behind: Vec<String>,
    },
}

/// One K's private checkout on the branch of its active change, e.g. k2 ->
/// ~/.gsdv/nmk/<ws>/worktrees/k2 on nmk/c4.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkWorktree {
    /// Root of the worktree that git commands run in.
    pub path: PathBuf,
    /// Directory the K process runs in: the workspace's place inside the worktree.
    pub cwd: PathBuf,
    /// Change whose branch the tree holds, e.g. Some("c4").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// Plan the tree was last brought up to date for (trunk merged in), e.g. Some(2); a newer
    /// plan, or None after a delivery went back to its K, merges the trunk again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plan: Option<u64>,
    /// Repository the tree belongs to, relative to the workspace ("" = the workspace's own
    /// repo, which older ledgers always used), e.g. `svc/zettos-task`.
    #[serde(default, skip_serializing_if = "is_root_repo")]
    pub repo: PathBuf,
}

/// Skip the workspace's own repository when saving, e.g. a single-repo worktree omits `repo`.
fn is_root_repo(repo: &Path) -> bool {
    repo.as_os_str().is_empty()
}

/// One merge lane (G8=a): a target branch of one repository. Same lane runs one job at a time
/// (one ref, one CAS); different lanes run in parallel. Example: (svc/zettos-task, release/3.2).
#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct LaneKey {
    /// Repository relative to the workspace ("" = the workspace's own repo).
    #[serde(default)]
    pub repo: PathBuf,
    /// Target branch, e.g. "release/3.2".
    pub branch: String,
}

impl LaneKey {
    /// Build a key. Example: ("svc/a", "main") -> svc/a @ main.
    pub fn new(repo: impl Into<PathBuf>, branch: impl Into<String>) -> Self {
        Self {
            repo: repo.into(),
            branch: branch.into(),
        }
    }
}

impl std::fmt::Display for LaneKey {
    /// Short label for replies and journal rows, e.g. `svc/a · release/3.2`; the workspace's own
    /// repo shows as `.`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let repo = if self.repo.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            self.repo.display().to_string()
        };
        write!(f, "{repo} · {}", self.branch)
    }
}

/// Ledger record of one lane: the branch head gsdv last saw and the lane's trial worktree.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkLane {
    /// Repository and target branch.
    pub key: LaneKey,
    /// Head gsdv last saw or advanced the branch to, e.g. "1b42a4e…".
    #[serde(default)]
    pub head: String,
    /// The lane's trial worktree, while deliveries await a verdict (G9=a: removed when none).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trial: Option<NmkIntegration>,
}

/// The workspace's trial worktree (the integration worktree of v1): the trunk head plus every
/// branch awaiting a verdict, merged in order, e.g. main + nmk/c4 + nmk/c6.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkIntegration {
    /// Root of the trial worktree, e.g. ~/.gsdv/nmk/<ws>/integration.
    pub path: PathBuf,
    /// The workspace's place inside it, where the user builds and tries deliveries.
    pub cwd: PathBuf,
    /// Trunk head the branches are merged onto.
    pub base: String,
    /// Commit checked out in the integration worktree.
    pub head: String,
    /// Applied deliveries in order.
    pub entries: Vec<NmkIntegrated>,
    /// Every delivery the last rebuild was asked for, in order, including the ones left out
    /// (waiting or conflicting); the rebuild is redone when this list changes.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tried: Vec<NmkIntegrated>,
}

/// One delivery applied in the integration worktree, e.g. c4 by k2 at head 3f2a.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkIntegrated {
    /// Change the patch belongs to.
    pub change_id: String,
    /// Worker that produced it.
    pub worker: String,
    /// Delivery head, so a redelivery of the same change is noticed.
    pub head: String,
}

/// A K↔K or M→K note copied to the ledger without waking M, e.g. k2 tells k3 about an API.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkLogEntry {
    /// Monotonic sequence number used for digest deltas, e.g. 41.
    pub seq: u64,
    /// Sender agent ID.
    pub from: String,
    /// Recipient agent ID.
    pub to: String,
    /// Change the note refers to, when given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
    /// Message body.
    pub text: String,
}

impl NmkChange {
    /// Requirement the work is about: its source N, or the legacy `node`.
    pub fn target(&self) -> &str {
        self.node.as_deref().unwrap_or(&self.source_n)
    }

    /// Workers dispatched on the current plan, e.g. {k2} after a single-K dispatch.
    pub fn current_workers(&self) -> Vec<&str> {
        let plan = self.plan_round();
        self.workers
            .iter()
            .filter(|worker| self.dispatch_rounds.get(*worker).copied().unwrap_or(0) == plan)
            .map(String::as_str)
            .collect()
    }
}

impl NmkChange {
    /// The decision answers in the spec basis of `plan` (O-58): those received on it or an
    /// earlier plan (a later amend builds on them), with the plan each arrived on.
    /// Example: d28 on plan 0 -> plan 0 and plan 1 both list (0, d28).
    pub fn plan_basis_answers(&self, plan: u64) -> Vec<(u64, &NmkPlanAnswer)> {
        self.plan_answers
            .range(..=plan)
            .flat_map(|(at, answers)| answers.iter().map(move |answer| (*at, answer)))
            .collect()
    }

    /// Identify the current plan for dispatch retries, e.g. returning review one opens a new plan for the same K.
    pub fn plan_round(&self) -> u64 {
        let returns = self
            .reviews
            .iter()
            .filter(|review| matches!(review.status, NmkReviewStatus::Returned { .. }))
            .count();
        (returns as u64).saturating_add(self.amendments.len() as u64)
    }
    /// Look up the current actionable delivery, e.g. returning round one removes it from the N inbox.
    pub fn pending_review(&self) -> Option<&NmkReview> {
        self.reviews
            .last()
            .filter(|review| review.status == NmkReviewStatus::Pending)
    }

    /// Recognize a finished dependency. Example: c2 with accepted review -> true.
    pub fn accepted(&self) -> bool {
        self.reviews
            .last()
            .is_some_and(|review| review.status == NmkReviewStatus::Accepted)
    }

    /// Still open for work: neither accepted nor cancelled. Example: c22 cancelled -> false;
    /// c4 accepted -> false; c7 in development -> true.
    pub fn open(&self) -> bool {
        !self.accepted() && self.cancelled.is_none()
    }

    /// Refuse a command on a cancelled change, naming who cancelled it and why.
    /// Example: c22 cancelled "不做了" by n-a -> Err("c22 was cancelled by n-a: 不做了 …"); open -> Ok.
    pub fn refuse_cancelled(&self, id: &str) -> Result<(), String> {
        match &self.cancelled {
            Some(done) => Err(format!(
                "{id} was cancelled by {}: {}. It takes no more work, holds or questions.",
                done.by, done.reason
            )),
            None => Ok(()),
        }
    }

    /// Check for unfinished work in the current plan. Example: a reported K is free for reuse.
    pub fn worker_has_open_assignment(&self, worker: &str) -> bool {
        self.workers.contains(worker)
            && self.open()
            && self.pending_review().is_none()
            && self
                .dispatch_rounds
                .get(worker)
                .copied()
                .unwrap_or_default()
                == self.plan_round()
            && !self.results.contains_key(worker)
    }

    /// The one plan check of every K command on this change (`id`): the K must hold the
    /// current plan's assignment and name that plan (`None` is accepted only before any
    /// amend). The refusal says what the K can do: wait for its new assignment when the plan
    /// moved on (amend or return) and M has not given it yet, else the plan number to pass.
    /// Example: c12 at plan 1, k1 dispatched at plan 0 -> Err("c12 is now on plan 1 and M has
    /// not given you that assignment yet: stop work on c12 …"); k1 dispatched at plan 1
    /// passing 0 -> Err("c12 is on plan 1 for you; use --plan 1"); passing 1 -> Ok.
    pub fn check_worker_plan(
        &self,
        id: &str,
        worker: &str,
        plan: Option<u64>,
    ) -> Result<(), String> {
        if !self.workers.contains(worker) {
            return Err("Worker is not assigned this change".into());
        }
        let current = self.plan_round();
        if self.dispatch_rounds.get(worker).copied().unwrap_or(0) != current {
            return Err(format!(
                "{id} is now on plan {current} and M has not given you that assignment yet: stop work on {id} and end this turn; if M gives it to you, the new assignment arrives as your next message"
            ));
        }
        let named = match plan {
            Some(plan) => plan == current,
            None => self.amendments.is_empty(),
        };
        if !named {
            return Err(format!(
                "{id} is on plan {current} for you; use --plan {current}"
            ));
        }
        Ok(())
    }

    /// Whether a worker's open assignment waits on the ledger rather than on the worker: its
    /// work is held (`depend`, M's `block`), or it delivered and the gate on the current plan is
    /// queued, running or held (O-42). Such a K idles by design, so a quiet turn of it is not
    /// 「未交付」. Example: c21 with k1's `depend c20` -> true; c20 while k4's gate runs -> true;
    /// c7 that k2 just has not delivered -> false.
    pub fn worker_waits(&self, worker: &str) -> bool {
        use crate::nmk_block::BlockedAction;
        let held = self.blocks.iter().any(|block| match &block.action {
            BlockedAction::Work { agent } => agent == worker,
            BlockedAction::Land | BlockedAction::Ready { .. } | BlockedAction::Route { .. } => {
                false
            }
        });
        let gate = self.verify.as_ref().is_some_and(|run| {
            run.purpose == crate::nmk_verify::Purpose::Gate
                && run.worker == worker
                && run.plan == self.plan_round()
        });
        held || gate
    }
}

/// Manager's delivery and the originating requirement's verdict for a single round.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkReview {
    /// Monotonically increasing round number, scoped to the change.
    pub round: u64,
    /// Delivery summary submitted by the change's manager.
    pub summary: String,
    /// Worker reports visible when the manager submitted this round.
    pub results: BTreeMap<String, String>,
    /// Outstanding approval or the user's recorded disposition.
    pub status: NmkReviewStatus,
    /// Unix milliseconds when the manager delivered it; 0 in ledgers older than this field.
    #[serde(default)]
    pub at: u64,
    /// Why the change's M reads the diff and decides this round instead of its N (a development
    /// delivery that changes only tests, or has a `--note` case), e.g. "改动全在测试路径".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manager_review: Option<String>,
}

/// Persisted outcome of a delivery round, e.g. returned work can be submitted in a later round.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkReviewStatus {
    /// Waiting for the user at the change's originating requirement.
    Pending,
    /// The user accepted this delivery.
    Accepted,
    /// The requirement changed while this delivery was waiting for acceptance.
    Superseded,
    /// The user requested another planning pass.
    Returned {
        /// Instructions carried back to the manager.
        feedback: String,
    },
}

/// What an N is asked to decide, e.g. a question on its own change or a defect report. Only
/// [`NmkDecisionKind::User`] reaches the user; the others are the N's inbox.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkDecisionKind {
    /// M's question about the N's own change (`escalate`), for the N to settle.
    #[default]
    Question,
    /// A question for the user (product or architecture-level): an N's `ask-user`, or M's
    /// `block --user` (what only the user can do) relayed to the change's N. The N answers it
    /// with `answer` after talking to the user. Ledgers before this called an N's own question
    /// `local_question`.
    #[serde(alias = "local_question")]
    User,
    /// A defect in the N's step found while M worked on another step's change (`report`).
    Report,
    /// Another N asks this N to change its document (`request`, O-14); `manager` holds the
    /// requesting N, which gets the answer, and `change_id` is empty.
    Request,
}

impl NmkDecisionKind {
    /// Keep the ledger shape of ordinary questions, e.g. Question -> field omitted.
    fn is_question(&self) -> bool {
        *self == Self::Question
    }
}

/// One decision addressed to a requirement: the one that initiated the change or, for a
/// report, the step the defect belongs to.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkDecision {
    /// Requirement allowed to answer.
    pub source_n: String,
    /// Manager responsible for relaying the answer.
    pub manager: String,
    /// Originating worker if a worker raised the question.
    pub worker: Option<String>,
    /// Assignment plan for a question sent directly by an assigned worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub worker_plan: Option<u64>,
    /// Change to which the question belongs.
    pub change_id: String,
    /// Question presented to the user.
    pub question: String,
    /// User answer after resolution.
    pub answer: Option<String>,
    /// Reason the manager closed the question without a user answer.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub withdrawal_reason: Option<String>,
    /// Question on the N's own change, or a defect report from another change.
    #[serde(default, skip_serializing_if = "NmkDecisionKind::is_question")]
    pub kind: NmkDecisionKind,
    /// What its N waits for before the user can answer (`depend … --decision`), e.g.
    /// [Decision("d46")]; while one is not done the decision is not in its N's inbox. Replaced
    /// wholly by the next `depend`; done ones are read from the ledger, never removed.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub waits_for: Vec<crate::nmk_block::WaitTarget>,
    /// Unix milliseconds when it was asked; 0 in ledgers older than this field.
    #[serde(default)]
    pub at: u64,
    /// A user question's choices as the N wrote them (`--option`), e.g. ["只要 CSV", "CSV 和 Excel"].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub options: Vec<String>,
    /// The N's recommended choice (`--recommend`), e.g. Some("只要 CSV").
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommend: Option<String>,
    /// A user question's Markdown detail (`--detail-file`), e.g. the design or pseudocode
    /// behind an architecture choice; shown in the right panel when the user clicks it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl NmkDecision {
    /// Identify the author shown in the ledger, e.g. an N's `ask-user` -> that N; M's
    /// `block --user` -> the M.
    pub fn asked_by(&self) -> &str {
        if self.kind == NmkDecisionKind::User && self.manager.is_empty() {
            &self.source_n
        } else {
            self.worker.as_deref().unwrap_or(&self.manager)
        }
    }

    /// Check whether N still needs a user answer, e.g. a withdrawn question is closed.
    pub fn pending(&self) -> bool {
        self.answer.is_none() && self.withdrawal_reason.is_none()
    }

    /// Route direct clarifications back to K. Example: a legacy M question resumes its M.
    pub fn recipient(&self) -> &str {
        self.worker_plan
            .and(self.worker.as_deref())
            .unwrap_or(&self.manager)
    }
}

/// A handoff note from the workspace N to the N of a node it created (2.12): background, why
/// the work was split this way, what comes next; it is news for that N, gone once delivered.
/// Runtime state, never in a document.
/// Example: n-ws -> zettos-task#a1b2/c3d4 "协同文档已建好，下一步和用户定验收".
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkHandoff {
    /// Stable identity, e.g. 7313; a handoff from a
    /// ledger older than this field gets a fresh one when loaded.
    #[serde(default = "crate::nmk_model::handoff_id")]
    pub id: u64,
    /// Sender: the workspace N, or the N that created the node (O-65), e.g. "n-ws".
    pub from: String,
    /// The note as written.
    pub text: String,
    /// Unix milliseconds when it was recorded.
    pub at: u64,
    /// The sender created the node (else the workspace N hands over an existing node, e.g. to
    /// have its N change it); only the wording of the note differs.
    #[serde(default)]
    pub created: bool,
}

/// A fresh handoff ID, 52 bits so the web frontend's JSON numbers keep it exact, e.g. 7313.
pub fn handoff_id() -> u64 {
    rand::random::<u64>() >> 12
}

/// A one-time permission for a step's N to submit development, recorded when the user starts
/// the step (`start-steps` in its task N, or the tree menu) and used up by the first development
/// submit of that step (O-46). Example: {by: "n-orbit-api-cmyr-ner8", at: 1765400613000}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkSubmitGrant {
    /// Who granted it: the task N whose `start-steps` asked for it, or [`GRANT_BY_USER`].
    pub by: String,
    /// Unix milliseconds when it was recorded.
    pub at: u64,
}

/// Grantor of a submit permission the user gave from the tree menu (O-46).
pub const GRANT_BY_USER: &str = "user";

/// Why a submit permission was withdrawn without a submit (O-46 G7, O-51).
/// Example: the user's Stop of the step N -> `StoppedByUser`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkGrantRevoke {
    /// The user stopped the step's N.
    StoppedByUser,
    /// The step was ticked in its document.
    StepCompleted,
    /// The step was deleted from the spec branch.
    StepRemoved,
}

impl NmkGrantRevoke {
    /// Journal wording, e.g. `StoppedByUser` -> "stopped by the user".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::StoppedByUser => "stopped by the user",
            Self::StepCompleted => "step completed",
            Self::StepRemoved => "step removed",
        }
    }

    /// Wording for the step's N, e.g. `StoppedByUser` -> "用户停止了本 step 的 N".
    pub fn reason_zh(self) -> &'static str {
        match self {
            Self::StoppedByUser => "用户停止了本 step 的 N",
            Self::StepCompleted => "本 step 已勾选完成",
            Self::StepRemoved => "本 step 已从规格里删除",
        }
    }
}

/// A submit permission withdrawn before it was used (O-51): kept so the step's N is told once
/// and a later submit outside a user turn is refused with the reason, until a new permission
/// or a development submit of that step.
/// Example: {grant: {by: "user", at: …}, at: …, why: StoppedByUser}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkSubmitRevocation {
    /// The permission that was withdrawn.
    pub grant: NmkSubmitGrant,
    /// Unix milliseconds when it was withdrawn.
    pub at: u64,
    /// Why it was withdrawn.
    pub why: NmkGrantRevoke,
}

/// What became of a submit permission an N granted (`start-steps`, also `--parts`), owed to
/// that N until it was delivered: results go back to whoever started the work.
/// Example: {step: "n-…-llllll", label: "Lima", spec_id: "root#p001/t001/llllll",
/// outcome: Submitted {change: "c22"}, at: 1765400613000}.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NmkGrantResult {
    /// The step N that held the permission.
    pub step: String,
    /// The step's title when the result came, or its N ID once the step left the spec.
    pub label: String,
    /// The step's graph ID, e.g. "root#p001/t001/llllll"; empty once the step left the spec.
    pub spec_id: String,
    /// What happened.
    pub outcome: NmkGrantOutcome,
    /// Unix milliseconds when it happened; with `step` it keys the one delivery.
    pub at: u64,
}

/// The end of a granted start: the step's N submitted, or the permission was withdrawn first.
/// Example: `Submitted { change: "c22" }`, `Withdrawn { why: StoppedByUser }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NmkGrantOutcome {
    /// The step's development change was submitted under the permission.
    Submitted {
        /// The change, e.g. "c22".
        change: String,
    },
    /// The permission was withdrawn before a submit; no change comes from that start.
    Withdrawn {
        /// Why.
        why: NmkGrantRevoke,
    },
}

/// An execution question from K to its manager, retained across provider restarts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkManagerQuestion {
    /// Change owning the assignment.
    pub change_id: String,
    /// Current assignment plan when the worker asked.
    pub plan: u64,
    /// Manager authorized to answer.
    pub manager: String,
    /// Worker receiving the answer.
    pub worker: String,
    /// Execution question and context.
    pub question: String,
    /// The manager's answer, available to the worker even when offline.
    pub answer: Option<String>,
}

/// A shared execution fault that must be acknowledged in the manager's workspace view.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkEnvironmentPause {
    /// Manager whose tab shows the confirmation controls.
    pub manager: String,
    /// K, M, or workspace subsystem that first detected the failure.
    pub reported_by: String,
    /// Brief description of the fault and where execution stopped.
    pub reason: String,
    /// When the pause began, in milliseconds since the epoch (0 in stores from before).
    #[serde(default)]
    pub at: u64,
    /// Agents that were running when the pause stopped them, e.g. ["m1", "k2"].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stopped: Vec<String>,
    /// Requirement agents (N) told about the pause; a pause never stops an N, e.g. ["n-root"].
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub informed: Vec<String>,
}

impl NmkEnvironmentPause {
    /// What a running N is told when the workspace pauses, e.g. "… paused at … by k14 …".
    pub fn requirement_text(&self) -> String {
        let reason = self.reason.lines().next().unwrap_or_default();
        format!(
            "[NMK workspace paused]\nThe workspace was paused at {} by {} (reason: {reason}). gsdv stopped every M and K and the processes they started; you keep running and this conversation is not affected. Until the user resumes the workspace (M tab, or Resume workspace in a node menu), commands that change work (submit, amend, accept, return, answer) are refused. Keep writing documents and run those commands after the resume.",
            clock(self.at),
            self.reported_by,
        )
    }
}

/// The last pause the user resumed, told once to each agent it stopped.
/// Example: m1 halted for ENOSPC -> m1's next recovery summary says "do not halt again".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NmkResumeNote {
    /// The pause as it was recorded.
    pub pause: NmkEnvironmentPause,
    /// When the user resumed, in milliseconds since the epoch.
    pub resumed_at: u64,
    /// Agents that still have to hear about it, e.g. {"k2"} after m1 got its summary.
    pub pending: BTreeSet<String>,
}

/// Phrase every resume note contains, so a summary that carried it can be recognized.
pub const RESUME_MARK: &str = "That pause is over and already handled";

impl NmkResumeNote {
    /// One line for a recovery summary, e.g. "The workspace was paused at … by m1 …".
    pub fn text(&self) -> String {
        let reason = self.pause.reason.lines().next().unwrap_or_default();
        format!(
            "The workspace was paused at {} by {} (reason: {reason}) and resumed by the user at {}. {RESUME_MARK}: do not run `halt` again for it. Halt only for a new failure you observe yourself.",
            clock(self.pause.at),
            self.pause.reported_by,
            clock(self.resumed_at),
        )
    }

    /// The resume as an N hears it, e.g. "… resumed by the user at … M and K run again".
    pub fn requirement_text(&self) -> String {
        let reason = self.pause.reason.lines().next().unwrap_or_default();
        format!(
            "The workspace was paused at {} by {} (reason: {reason}) and resumed by the user at {}. M and K run again, and submit, amend, accept, return and answer work again.",
            clock(self.pause.at),
            self.pause.reported_by,
            clock(self.resumed_at),
        )
    }
}

/// Local time of a millisecond timestamp, e.g. 1796151166285 -> "2026-12-02T02:52:46.285+08:00".
fn clock(ms: u64) -> String {
    if ms == 0 {
        return "an unrecorded time".into();
    }
    super::file_sink::local_stamp(ms)
}

/// Kind of NMK agent. The role is part of the agent ID ("n-…", "m3", "k2"), and
/// [`NmkRole::of`] is the only place that reads it from there; everything else matches on
/// the enum. Example: NmkRole::of("k2") -> Some(K).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NmkRole {
    /// Requirement: talks with the user about one workflow node.
    N,
    /// Manager: splits work and rules on questions.
    M,
    /// Worker: develops and verifies in its own worktree.
    K,
}

impl NmkRole {
    /// Every role in settings-table order.
    pub const ALL: [Self; 3] = [Self::N, Self::M, Self::K];

    /// Position in [`Self::ALL`] and in per-role settings arrays, e.g. M -> 1.
    pub fn index(self) -> usize {
        self as usize
    }

    /// Short label shown in settings tables, e.g. K -> "K".
    pub fn title(self) -> &'static str {
        match self {
            Self::N => "N",
            Self::M => "M",
            Self::K => "K",
        }
    }

    /// Role of an agent ID, e.g. "n-root-r001" -> N, "m2" -> M, "k14" -> K, "x1" -> None.
    pub fn of(id: &str) -> Option<Self> {
        if id.starts_with(Self::N.prefix()) {
            return Some(Self::N);
        }
        [Self::M, Self::K].into_iter().find(|role| {
            id.strip_prefix(role.prefix()).is_some_and(|serial| {
                !serial.is_empty() && serial.bytes().all(|b| b.is_ascii_digit())
            })
        })
    }

    /// ID prefix, e.g. N -> "n-", M -> "m" (as in "m2").
    pub fn prefix(self) -> &'static str {
        match self {
            Self::N => "n-",
            Self::M => "m",
            Self::K => "k",
        }
    }

    /// Value of `GSDV_NMK_ROLE` and of "Your gsdv NMK role is …", e.g. K -> "k".
    pub fn as_str(self) -> &'static str {
        match self {
            Self::N => "n",
            Self::M => "m",
            Self::K => "k",
        }
    }

    /// This role's rules from the gsdv-wf-view skill, e.g. K -> k.md.
    pub fn rules(self) -> &'static str {
        match self {
            Self::N => include_str!("../../../assets/skills/gsdv-wf-view/n.md"),
            Self::M => include_str!("../../../assets/skills/gsdv-wf-view/m.md"),
            Self::K => include_str!("../../../assets/skills/gsdv-wf-view/k.md"),
        }
    }
}

/// The default manager, which always exists and cannot be deleted.
pub const FIRST_MANAGER: &str = "m1";
/// The workspace N (2.12): one per workspace, no document; creates nodes in any repository and
/// hands them over.
pub const WORKSPACE_N: &str = "n-ws";
/// Refusal of the commands that need a node of one's own, for the workspace N.
pub const WORKSPACE_N_NO_NODE: &str = "工作区 N 没有节点：在对应仓库建好文档后 handoff";
/// Scope of the workspace N in its role prompt and `path`, e.g. "Scope: workspace".
pub const WORKSPACE_SCOPE: &str = "workspace";
/// Label of the workspace's own repository in the workflow tree.
pub const ROOT_LABEL: &str = "Root";
/// Actor name of gsdv itself, e.g. a delivery gsdv withdrew because it stopped applying.
pub const GSDV_ACTOR: &str = "gsdv";
/// Reporter of a pause the user started from a node menu.
pub const USER_ACTOR: &str = "user";
/// Reporter of a pause the free-space guard started.
pub const DISK_GUARD_ACTOR: &str = "disk guard";
/// Reporter of a pause caused by failing to save the workspace store.
pub const STORE_ACTOR: &str = "workspace store";
/// Reporter of a pause because the shared checkout cannot run NMK yet (no git, no identity, a
/// git older than 2.40); resuming re-runs the git check.
pub const GIT_ACTOR: &str = "git check";

/// Which view a workspace shows. Only a view: the NMK runtime (ledger, lanes, running N, M
/// and K) does not depend on it. Stored as the older `enabled` flag, e.g. `true` -> `Nmk`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(from = "bool", into = "bool")]
pub enum WorkspaceMode {
    /// The ordinary Agent grid.
    #[default]
    Agents,
    /// The N:M:K canvas.
    Nmk,
}

impl WorkspaceMode {
    /// Whether the N:M:K canvas is shown, e.g. `Agents` -> false.
    pub fn is_nmk(self) -> bool {
        self == Self::Nmk
    }

    /// The other view, for the rail toggle, e.g. `Agents` -> `Nmk`.
    pub fn toggled(self) -> Self {
        match self {
            Self::Agents => Self::Nmk,
            Self::Nmk => Self::Agents,
        }
    }
}

impl From<bool> for WorkspaceMode {
    /// Read the stored flag, e.g. `true` -> `Nmk`.
    fn from(nmk: bool) -> Self {
        if nmk { Self::Nmk } else { Self::Agents }
    }
}

impl From<WorkspaceMode> for bool {
    /// Write the stored flag, e.g. `Agents` -> `false`.
    fn from(mode: WorkspaceMode) -> Self {
        mode == WorkspaceMode::Nmk
    }
}

/// Durable workspace relationships. Requirement labels and topology come from the live workflow.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkState {
    /// The view the workspace shows (stored under the older name `enabled`).
    #[serde(rename = "enabled")]
    pub mode: WorkspaceMode,
    /// Shared model defaults and backend for all NMK sessions in the workspace.
    pub models: NmkWorkspaceModels,
    /// Explicit manager IDs and user-visible names: m1 -> "M1" until it takes the first intent
    /// line, then one M per intent named after it, e.g. m1 -> "standalone", m2 -> "dark-mode".
    /// Intent names are written only by [`NmkState::route_intent`].
    pub managers: BTreeMap<String, String>,
    /// The M of each intent line, e.g. "dark-mode" -> "m2". Written only by
    /// [`NmkState::route_intent`], except older changes seeded into their M by
    /// [`NmkState::seed_intent`].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub intents: BTreeMap<String, String>,
    /// Independent worker IDs and owners.
    pub workers: BTreeMap<String, NmkWorker>,
    /// Instantiated changes, keyed by stable ID.
    pub changes: BTreeMap<String, NmkChange>,
    /// Questions and their correlated answers, keyed by stable ID.
    pub decisions: BTreeMap<String, NmkDecision>,
    /// Drafts of ledgers written before N commands took effect at once, kept as read (also
    /// through saves) until the workspace's NMK is restored, which tells each N what was
    /// dropped ([`crate::nmk_legacy_drafts::drop_into_news`]) and empties it for good.
    #[serde(rename = "drafts", skip_serializing_if = "BTreeMap::is_empty")]
    pub legacy_drafts: BTreeMap<String, Vec<serde_json::Value>>,
    /// One-time notes owed to an N until they reach it, e.g. n-a -> ["升级说明：…"]: read in its
    /// next digest (or startup backlog) and dropped once delivered.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub news: BTreeMap<String, Vec<String>>,
    /// The document change feed, oldest first ([`crate::nmk_doc_change`]).
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub doc_changes: VecDeque<crate::nmk_doc_change::NmkDocChange>,
    /// Internal execution questions, keyed by stable ID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub manager_questions: BTreeMap<String, NmkManagerQuestion>,
    /// User confirmation remains pending after the environment becomes writable.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub environment_pause: Option<NmkEnvironmentPause>,
    /// The last resumed pause, until every agent it stopped has been told.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resume_note: Option<NmkResumeNote>,
    /// Handoffs on their way to their target N, e.g. n-…-c3d4 -> [one note]: each is in that
    /// N's inbox until it was delivered there, then it is gone (2.12).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub handoffs: BTreeMap<String, Vec<NmkHandoff>>,
    /// Development submit permissions per step N, e.g. n-…-3231bf -> {by: n-…-ner8} (O-46);
    /// written only by `grant_submit`, `take_submit_grant` and `revoke_submit_grant`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    submit_grants: BTreeMap<String, NmkSubmitGrant>,
    /// Submit permissions withdrawn before use, per step N (O-51), e.g. n-…-ogbyv0 ->
    /// {why: stopped_by_user}; written only by the same three methods as `submit_grants`.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    submit_revocations: BTreeMap<String, NmkSubmitRevocation>,
    /// Results of the permissions an N granted, per granting N, until delivered to it, e.g.
    /// n-…-t001 -> [Lima submitted c22]; pushed by `nmk_report_grant`, dropped once delivered
    /// or once the granting node left the spec.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub grant_results: BTreeMap<String, Vec<NmkGrantResult>>,
    /// Nodes an N created and still owns, by graph ID, with that N (G14=b, O-65), e.g.
    /// "orbit-api#cmyr/qtqw" -> "n-ws", "orbit-api#085292" -> "n-orbit-api-cmyr-gy4g". The
    /// creator may hand the node over until it does or a change is submitted on the node or
    /// below it; then it belongs to its own N. The workspace N may also still edit its nodes.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub created: BTreeMap<String, String>,
    /// Hashes of messages already delivered per agent, newest last, e.g. k1 -> [0xab…].
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub delivered: BTreeMap<String, VecDeque<u64>>,
    /// Agents stopped by the repeat breaker, with the reason shown to the user.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub unhealthy: BTreeMap<String, String>,
    /// Agents gsdv restarted once after a breaker trip; the next trip leaves them stopped. A turn
    /// of real progress or the user's Start / Restart gives the restart back, e.g. {"m1"}.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub breaker_restarted: BTreeSet<String>,
    /// Open work nothing moves, with the cause (runtime only; the stall check is its only
    /// writer), e.g. [m1 stopped by the breaker, blocking 6 messages].
    #[serde(skip)]
    pub stalls: Vec<crate::nmk_stall::NmkStall>,
    /// Changes whose next worker result must wake their manager, e.g. {c4}.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub awaits: BTreeSet<String>,
    /// Bounded CC log of peer notes, oldest first.
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub log: VecDeque<NmkLogEntry>,
    /// Last log sequence included in each manager's digest, e.g. m1 -> 40.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub digest_seen: BTreeMap<String, u64>,
    /// Private checkouts of workers, keyed by worker ID.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub worktrees: BTreeMap<String, NmkWorktree>,
    /// Merge lanes gsdv has worked on: branch head last seen and trial worktree, per
    /// (repository, target branch).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lanes: Vec<NmkLane>,
    /// Accepted changes waiting to be squashed into the trunk, in acceptance order.
    #[serde(skip_serializing_if = "VecDeque::is_empty")]
    pub land_queue: VecDeque<String>,
    /// Last dispatch sequence handed out, ordering each K's queue.
    #[serde(skip_serializing_if = "is_zero")]
    pub dispatch_counter: u64,
    /// The test environment object: machines, deployed components, uses (verification v2).
    #[serde(default, skip_serializing_if = "is_default_envs")]
    pub envs: crate::nmk_env::NmkEnvs,
    /// Target branches gsdv owns: per repository (also its spec branch) and a step's own one.
    /// Written only by `gsdv nmk branch` and the import of lines left in older documents.
    #[serde(
        default,
        skip_serializing_if = "crate::nmk_target::TargetBranches::is_empty"
    )]
    pub branches: crate::nmk_target::TargetBranches,
    /// Node-specific launch settings and explicit process stops.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    agent_configs: BTreeMap<String, NmkAgentConfig>,
    /// Agent the user chose from a node's menu; it outranks every other choice.
    providers: BTreeMap<String, AgentKind>,
    /// Independent provider session slots for each logical agent.
    sessions: BTreeMap<String, BTreeMap<AgentKind, String>>,
    /// Model provider each saved session was created on ("" = the CLI default), e.g. k2/codex -> "example-provider".
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    session_providers: BTreeMap<String, BTreeMap<AgentKind, String>>,
    /// Global provider inherited at the last Codex launch, e.g. clearing it restores the workspace backend.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    global_codex_providers: BTreeMap<String, String>,
    /// Codex sessions kept with the backend that created them, provider -> node -> thread. The
    /// only record of a node's threads on other providers: a node with no thread on its current
    /// provider is told about these when its new session starts (O-40). Ledgers written before
    /// this carried a `continue_sessions` copy of the same threads; it is ignored on load.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    inactive_codex_sessions: BTreeMap<String, BTreeMap<String, String>>,
    /// Hash of the role rules each node's session was last given (at its start, or in a
    /// rules-update note on resume, O-31), e.g. n-ws -> 0x5f…; a resumed session whose hash
    /// differs (or was never recorded) hears the current rules once.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    rules_hashes: BTreeMap<String, u64>,
}
impl Default for NmkState {
    /// Start with m1 and no sessions, e.g. opening an existing workspace starts zero processes.
    fn default() -> Self {
        Self {
            mode: WorkspaceMode::Agents,
            models: Default::default(),
            managers: BTreeMap::from([(FIRST_MANAGER.into(), FIRST_MANAGER.to_uppercase())]),
            intents: Default::default(),
            workers: Default::default(),
            changes: Default::default(),
            decisions: Default::default(),
            legacy_drafts: Default::default(),
            news: Default::default(),
            doc_changes: Default::default(),
            manager_questions: Default::default(),
            environment_pause: None,
            resume_note: None,
            handoffs: Default::default(),
            submit_grants: Default::default(),
            submit_revocations: Default::default(),
            grant_results: Default::default(),
            created: Default::default(),
            delivered: Default::default(),
            unhealthy: Default::default(),
            breaker_restarted: Default::default(),
            stalls: Vec::new(),
            awaits: Default::default(),
            log: Default::default(),
            digest_seen: Default::default(),
            worktrees: Default::default(),
            lanes: Vec::new(),
            land_queue: Default::default(),
            dispatch_counter: 0,
            envs: Default::default(),
            branches: Default::default(),
            agent_configs: Default::default(),
            providers: Default::default(),
            sessions: Default::default(),
            session_providers: Default::default(),
            global_codex_providers: Default::default(),
            inactive_codex_sessions: Default::default(),
            rules_hashes: Default::default(),
        }
    }
}

/// Skip an empty environment object when saving. Example: no machine -> true.
fn is_default_envs(envs: &crate::nmk_env::NmkEnvs) -> bool {
    envs.machines.is_empty()
}

/// Skip a zero counter when saving, e.g. a ledger without dispatches omits `dispatch_counter`.
fn is_zero(value: &u64) -> bool {
    *value == 0
}

/// Return the next unused ID in a domain, e.g. m1, m2 -> m3.
fn next_id<T>(records: &BTreeMap<String, T>, prefix: &str) -> String {
    let mut serial = records.len().saturating_add(1);
    loop {
        let id = format!("{prefix}{serial}");
        if !records.contains_key(&id) {
            return id;
        }
        serial += 1;
    }
}

/// Reject blank input while preserving the submitted content, e.g. spaces -> error.
fn require_text(text: &str) -> Result<(), String> {
    if text.trim().is_empty() {
        Err("A nonempty message is required".into())
    } else {
        Ok(())
    }
}

impl NmkState {
    /// The ledger record of a lane, e.g. (svc/a, main) -> head 1b42…; None before its first job.
    pub fn lane(&self, key: &LaneKey) -> Option<&NmkLane> {
        self.lanes.iter().find(|lane| &lane.key == key)
    }

    /// The ledger record of a lane, created empty on first use. Example: a first landing on
    /// (svc/a, release/3.2) -> new lane with no head yet.
    pub fn lane_mut(&mut self, key: &LaneKey) -> &mut NmkLane {
        let at = match self.lanes.iter().position(|lane| &lane.key == key) {
            Some(at) => at,
            None => {
                self.lanes.push(NmkLane {
                    key: key.clone(),
                    head: String::new(),
                    trial: None,
                });
                self.lanes.len() - 1
            }
        };
        &mut self.lanes[at]
    }

    /// Transfer a development branch between K assignments, e.g. c84/k3 -> c84/k5.
    pub fn reassign_branch(&mut self, change_id: &str, from: &str, to: &str) {
        let Some(change) = self.changes.get_mut(change_id) else {
            return;
        };
        if let Some(branch) = change.branches.remove(from) {
            change.branches.insert(to.to_owned(), branch);
        }
        change.workers.remove(from);
        change.instructions.remove(from);
        change.dispatch_rounds.remove(from);
        change.dispatch_seq.remove(from);
        change.progress.remove(from);
        change.results.remove(from);
        change.merges.remove(from);
        change.deliveries.remove(from);
        let held = crate::nmk_block::BlockedAction::Work {
            agent: from.to_owned(),
        };
        for block in &mut change.blocks {
            if block.action == held {
                block.action = crate::nmk_block::BlockedAction::Work {
                    agent: to.to_owned(),
                };
            }
        }
        // A gate of the previous K no longer counts; its late result is dropped.
        if change.verify.as_ref().is_some_and(|run| run.worker == from) {
            change.verify = None;
        }
        if let Some(worker) = self.workers.get_mut(from)
            && worker
                .active
                .as_ref()
                .is_some_and(|active| active.change == change_id)
        {
            worker.active = None;
        }
        if let Some(tree) = self.worktrees.get_mut(from)
            && tree.change.as_deref() == Some(change_id)
        {
            tree.change = None;
            tree.plan = None;
        }
    }

    /// Whether an accepted change still waits to be squashed into the trunk, e.g. c4 queued -> true.
    pub fn landing(&self, change_id: &str) -> bool {
        self.land_queue.iter().any(|id| id == change_id)
    }

    /// The reason M holds an agent's work on a change, e.g. c84/k3 -> "wait for c80's API".
    pub fn blocking_change<'a>(&self, change: &'a NmkChange, agent: &str) -> Option<&'a str> {
        change
            .blocks
            .held(&crate::nmk_block::BlockedAction::Work {
                agent: agent.to_owned(),
            })
            .map(|block| block.reason.as_str())
    }

    /// Whether M may hold a K's (or its own) unfinished work on the current plan; only the
    /// user releases such a hold. Example: m1 block c1 "wait for c4's API" --worker k2 -> Ok.
    pub fn check_block_work(
        &self,
        manager: &str,
        change_id: &str,
        worker: Option<&str>,
        reason: &str,
    ) -> Result<(), String> {
        require_text(reason)?;
        let change = self.change_of_manager(manager, change_id)?;
        change.refuse_cancelled(change_id)?;
        let plan = change.plan_round();
        if change.accepted()
            || change.pending_review().is_some()
            || worker.is_some_and(|worker| {
                !change.workers.contains(worker)
                    || change.results.contains_key(worker)
                    || change
                        .dispatch_rounds
                        .get(worker)
                        .copied()
                        .unwrap_or_default()
                        != plan
            })
        {
            return Err("Only unfinished work on the current plan can be blocked".into());
        }
        Ok(())
    }

    /// Block items of every change in change order, e.g. [(c4, Land item), (c9, Work item)].
    pub fn blocks(&self) -> impl Iterator<Item = (&str, &NmkChange, &crate::nmk_block::NmkBlock)> {
        self.changes.iter().flat_map(|(id, change)| {
            change
                .blocks
                .iter()
                .map(move |block| (id.as_str(), change, block))
        })
    }

    /// Resolve a node's launch model. Example: a K without an override uses the workspace K model.
    pub fn agent_model<'a>(
        &'a self,
        id: &str,
        kind: AgentKind,
        defaults: &'a NmkDefaults,
    ) -> &'a str {
        self.agent_config(id)
            .model_override(kind)
            .unwrap_or_else(|| self.models.model(id, kind, defaults))
    }

    /// Resolve the provider at launch. Example: K2's example-provider overrides the inherited backend.
    pub fn agent_codex_model_provider(&self, id: &str, inherited: Option<&str>) -> Option<String> {
        self.agent_config(id)
            .model_provider
            .as_deref()
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .or_else(|| self.models.codex_provider(id, inherited))
            .map(str::to_owned)
    }

    /// Move a single Codex resume ID between provider slots. Example: k2 example-provider -> openai -> example-provider.
    pub fn set_agent_model_provider(
        &mut self,
        id: &str,
        provider: Option<String>,
        inherited: Option<&str>,
    ) -> bool {
        let mut config = self.agent_config(id).clone();
        if config.model_provider == provider {
            return false;
        }
        let previous = self
            .agent_codex_model_provider(id, inherited)
            .unwrap_or_default();
        config.model_provider = provider;
        self.set_agent_config(id, config);
        let current = self
            .agent_codex_model_provider(id, inherited)
            .unwrap_or_default();
        if previous != current
            && (self.session_provider(id, AgentKind::Codex).is_some()
                || current.is_empty()
                || self.session(id, AgentKind::Codex).is_none())
        {
            self.swap_codex_session(id, previous, &current);
        }
        true
    }

    /// Preserve the old node's Codex thread and restore its thread for the new backend.
    /// Example: a K2 backend switch leaves K3 sessions alone.
    fn swap_codex_session(&mut self, id: &str, previous: String, current: &str) {
        if let Some(session) = self.session(id, AgentKind::Codex).map(str::to_owned) {
            // File the thread under the provider it was created on when that is known.
            let owner = self
                .session_provider(id, AgentKind::Codex)
                .map_or(previous, str::to_owned);
            self.clear_session(id, AgentKind::Codex);
            self.inactive_codex_sessions
                .entry(owner)
                .or_default()
                .insert(id.to_owned(), session);
        }
        if let Some(sessions) = self.inactive_codex_sessions.get_mut(current)
            && let Some(session) = sessions.remove(id)
        {
            if sessions.is_empty() {
                self.inactive_codex_sessions.remove(current);
            }
            // Back on a provider with its own thread: that thread is resumed as it was.
            self.set_session(id, AgentKind::Codex, session);
            self.record_session_provider(id, AgentKind::Codex, current);
        }
    }

    /// Record the rules hash a node's session now has; true when a resumed session had other
    /// rules (or none recorded) and must hear the current ones (O-31).
    /// Example: n-ws resumed from round 1 (no hash) -> true; the same rules again -> false.
    pub fn note_rules(&mut self, id: &str, hash: u64, resumed: bool) -> bool {
        let previous = self.rules_hashes.insert(id.to_owned(), hash);
        resumed && previous != Some(hash)
    }

    /// The node's Codex threads on providers other than `current` ("" = the CLI default),
    /// which a new session on `current` is told to continue (O-40). Derived from the inactive
    /// threads, so a switch made by any gsdv release counts, and once the new session registers
    /// it is resumed instead (no note). Example: n-ws with a frank thread, now on openai ->
    /// ["01a25cf5…"]; back on frank (its thread restored) -> [].
    pub fn other_provider_threads(&self, id: &str, current: &str) -> Vec<String> {
        self.inactive_codex_sessions
            .iter()
            .filter(|(provider, _)| provider.as_str() != current)
            .filter_map(|(_, sessions)| sessions.get(id).cloned())
            .collect()
    }

    /// Select the thread owned by an explicitly requested backend, e.g. A → B leaves A resumable.
    pub fn select_codex_session(&mut self, id: &str, target: &str) -> bool {
        let owner = self.session_provider(id, AgentKind::Codex);
        if owner == Some(target) {
            return false;
        }
        let saved = self
            .inactive_codex_sessions
            .get(target)
            .is_some_and(|sessions| sessions.contains_key(id));
        if self.session(id, AgentKind::Codex).is_none() && !saved {
            return false;
        }
        self.swap_codex_session(id, owner.unwrap_or_default().to_owned(), target);
        true
    }

    /// On the next launch select the inherited backend's own thread, e.g. global A → B → A.
    pub fn prepare_global_codex_provider(
        &mut self,
        id: &str,
        global: &str,
        workspace: &str,
    ) -> bool {
        if self.agent_codex_model_provider(id, None).is_some() {
            return self.global_codex_providers.remove(id).is_some();
        }
        let previous = self
            .global_codex_providers
            .get(id)
            .map(String::as_str)
            .unwrap_or("");
        if previous == global {
            return false;
        }
        let next = if global.is_empty() { workspace } else { global };
        if self.session_provider(id, AgentKind::Codex) != Some(next) {
            let previous = if previous.is_empty() {
                workspace
            } else {
                previous
            };
            self.swap_codex_session(id, previous.to_owned(), next);
        }
        if global.is_empty() {
            self.global_codex_providers.remove(id);
        } else {
            self.global_codex_providers
                .insert(id.to_owned(), global.to_owned());
        }
        true
    }

    /// Save workbench defaults and swap Codex session IDs when its backend changes.
    /// Example: example-provider -> openai -> example-provider restores every saved example-provider transcript.
    pub fn set_workspace_models(&mut self, models: NmkWorkspaceModels, inherited: Option<&str>) {
        let previous_models = std::mem::replace(&mut self.models, models);
        let agents: BTreeSet<String> = self
            .sessions
            .keys()
            .chain(
                self.inactive_codex_sessions
                    .values()
                    .flat_map(|sessions| sessions.keys()),
            )
            .filter(|id| {
                self.agent_config(id)
                    .model_provider
                    .as_deref()
                    .is_none_or(|name| name.trim().is_empty())
            })
            .cloned()
            .collect();
        for agent in agents {
            let previous = previous_models
                .codex_provider(&agent, inherited)
                .unwrap_or_default();
            let current = self
                .models
                .codex_provider(&agent, inherited)
                .unwrap_or_default();
            if previous != current {
                let current = current.to_owned();
                self.swap_codex_session(&agent, previous.to_owned(), &current);
            }
        }
    }

    /// Get one node's effective settings. Example: an untouched node returns the empty defaults.
    pub fn agent_config(&self, id: &str) -> &NmkAgentConfig {
        static DEFAULTS: std::sync::LazyLock<NmkAgentConfig> =
            std::sync::LazyLock::new(NmkAgentConfig::default);
        self.agent_configs.get(id).unwrap_or(&DEFAULTS)
    }

    /// Persist a node override. Example: clearing the last override removes its store entry.
    pub fn set_agent_config(&mut self, id: &str, config: NmkAgentConfig) {
        if config == NmkAgentConfig::default() {
            self.agent_configs.remove(id);
        } else {
            self.agent_configs.insert(id.to_owned(), config);
        }
    }

    /// Forget the selected provider's resume token. Example: restarting a Codex session leaves the Claude token intact.
    pub fn clear_session(&mut self, id: &str, kind: AgentKind) {
        if let Some(sessions) = self.sessions.get_mut(id) {
            sessions.remove(&kind);
            if sessions.is_empty() {
                self.sessions.remove(id);
            }
        }
        self.forget_session_provider(id, kind);
    }

    /// The M of an intent line, given the first time the intent is seen: the one writer of
    /// `intents` and of the intent-named `managers` entries (seeding older changes aside). A
    /// new intent goes to m1 while m1 owns no intent and no change (a fresh workspace), else to
    /// a new M. Returns the M and whether it was created now; m1 takes its name from the intent.
    /// Example: fresh, "standalone" -> ("m1", false) with managers m1 -> "standalone";
    /// {export-csv: m1}, "dark-mode" -> ("m2", true); "dark-mode" again -> ("m2", false).
    pub fn route_intent(&mut self, intent: &str) -> (String, bool) {
        if let Some(manager) = self.intents.get(intent) {
            return (manager.clone(), false);
        }
        // An idle tab next to the real M is noise: the first line goes to the untouched m1.
        let first_free = !self.intents.values().any(|owner| owner == FIRST_MANAGER)
            && !self
                .changes
                .values()
                .any(|change| change.manager == FIRST_MANAGER);
        let manager = if first_free {
            FIRST_MANAGER.to_owned()
        } else {
            next_id(&self.managers, NmkRole::M.prefix())
        };
        let created = !self.managers.contains_key(&manager);
        self.managers.insert(manager.clone(), intent.to_owned());
        self.intents.insert(intent.to_owned(), manager.clone());
        (manager, created)
    }

    /// Seed the intent of a change routed before intents existed (an older ledger): the
    /// change keeps its M, and the intent line goes to that M unless it already has one.
    /// True when the change got its intent now. Example: c3 {m1, no intent}, "export-csv" ->
    /// c3.intent = export-csv, intents {export-csv: m1}; c3 again -> false.
    pub fn seed_intent(&mut self, change_id: &str, intent: &str) -> bool {
        let Some(change) = self
            .changes
            .get_mut(change_id)
            .filter(|change| !change.manager.is_empty() && change.intent.is_none())
        else {
            return false;
        };
        change.intent = Some(intent.to_owned());
        let manager = change.manager.clone();
        self.intents.entry(intent.to_owned()).or_insert(manager);
        true
    }

    /// Give a change held for its intent to that intent's M (its one write of `manager` and
    /// `intent`) and drop its intent hold. Returns the M and whether it was created now.
    /// Example: c8 {"", Route p003}, "misc-fix" -> ("m3", true), c8 {m3, misc-fix}, no Route.
    pub fn release_route(
        &mut self,
        change_id: &str,
        intent: &str,
    ) -> Result<(String, bool), String> {
        let change = self.changes.get(change_id).ok_or("Unknown change")?;
        if !change.manager.is_empty() || !change.open() {
            return Err(format!("{change_id} is not waiting for an intent"));
        }
        let (manager, created) = self.route_intent(intent);
        let change = self.changes.get_mut(change_id).expect("checked above");
        change.manager = manager.clone();
        change.intent = Some(intent.to_owned());
        change
            .blocks
            .retain(|block| !matches!(block.action, crate::nmk_block::BlockedAction::Route { .. }));
        Ok((manager, created))
    }

    /// The change `actor` commands as its M: every M command on another M's change is refused
    /// with whose it is, one on a change held for its intent with where the intent goes.
    /// Example: m2 on c7 {m2} -> Ok; m1 on c7 -> Err("c7 belongs to m2"); m1 on c8 held under
    /// shop-web#p003 -> Err("c8 has no M yet: it waits for an intent in shop-web#p003").
    pub fn change_of_manager(&self, actor: &str, change_id: &str) -> Result<&NmkChange, String> {
        let change = self.changes.get(change_id).ok_or("Unknown change")?;
        if change.manager.is_empty() {
            let anchor = change
                .blocks
                .iter()
                .find_map(|block| match &block.action {
                    crate::nmk_block::BlockedAction::Route { anchor, .. } => Some(anchor.as_str()),
                    _ => None,
                })
                .unwrap_or("its node");
            return Err(format!(
                "{change_id} has no M yet: it waits for an intent in {anchor}"
            ));
        }
        if change.manager != actor {
            return Err(format!("{change_id} belongs to {}", change.manager));
        }
        Ok(change)
    }

    /// Check that `worker` is a K of M `actor`: a K belongs to the M that created it.
    /// Example: m2 with k4 {m2} -> Ok; m2 with k1 {m1} -> Err("k1 belongs to m1").
    pub fn worker_of_manager(&self, actor: &str, worker: &str) -> Result<(), String> {
        match self.workers.get(worker) {
            None => Err(format!("{worker} is not a worker")),
            Some(k) if k.manager != actor => Err(format!("{worker} belongs to {}", k.manager)),
            Some(_) => Ok(()),
        }
    }
    /// Mark the resume note as told to `agent`; the note goes once nobody is left.
    /// Example: pending {m1, k2}, m1 got its summary -> {k2}.
    pub fn forget_resume_note(&mut self, agent: &str) {
        if let Some(note) = self.resume_note.as_mut() {
            note.pending.remove(agent);
            if note.pending.is_empty() {
                self.resume_note = None;
            }
        }
    }
    /// Create an independent K owned by `manager`, labelled by its ID, e.g. m1 -> k3 "K3".
    pub fn create_worker(&mut self, manager: &str) -> Result<String, String> {
        if !self.managers.contains_key(manager) {
            return Err("Only a manager can create a worker".into());
        }
        let id = next_id(&self.workers, NmkRole::K.prefix());
        self.workers.insert(
            id.clone(),
            NmkWorker {
                manager: manager.to_owned(),
                label: id.to_uppercase(),
                parked: false,
                active: None,
                yielded: None,
            },
        );
        Ok(id)
    }
    /// Resolve one node's agent: the user's menu choice, then the role setting, e.g. k2 set to
    /// Claude by the user stays Claude.
    pub fn provider(&self, agent: &str, fallback: AgentKind) -> AgentKind {
        self.providers
            .get(agent)
            .copied()
            .or_else(|| self.models.agent(agent))
            .unwrap_or(fallback)
    }
    /// Record the user's menu choice while keeping both resume IDs, e.g. k2 -> Claude.
    pub fn set_provider(&mut self, agent: &str, provider: AgentKind) {
        self.providers.insert(agent.to_owned(), provider);
    }
    /// Recover the opaque session ID for a specific provider, e.g. k2/Claude -> session UUID.
    pub fn session(&self, agent: &str, provider: AgentKind) -> Option<&str> {
        self.sessions.get(agent)?.get(&provider).map(String::as_str)
    }
    /// Record a provider-reported session, e.g. the first Codex turn establishes its resume token.
    /// A different session ID forgets the old one's model provider.
    pub fn set_session(&mut self, agent: &str, provider: AgentKind, session_id: String) {
        let previous = self
            .sessions
            .entry(agent.to_owned())
            .or_default()
            .insert(provider, session_id.clone());
        if previous.as_ref() != Some(&session_id) {
            self.forget_session_provider(agent, provider);
        }
    }
    /// Model provider a saved session was created on, e.g. k2/codex -> Some("example-provider"); None if unknown.
    pub fn session_provider(&self, agent: &str, kind: AgentKind) -> Option<&str> {
        self.session_providers
            .get(agent)?
            .get(&kind)
            .map(String::as_str)
    }
    /// Remember the provider a session runs on, e.g. (k2, codex, "example-provider"); "" is the CLI default.
    pub fn record_session_provider(&mut self, agent: &str, kind: AgentKind, provider: &str) {
        self.session_providers
            .entry(agent.to_owned())
            .or_default()
            .insert(kind, provider.to_owned());
    }
    /// Drop one provider record, e.g. after the session itself was cleared.
    fn forget_session_provider(&mut self, agent: &str, kind: AgentKind) {
        if let Some(providers) = self.session_providers.get_mut(agent) {
            providers.remove(&kind);
            if providers.is_empty() {
                self.session_providers.remove(agent);
            }
        }
    }
    /// Whether `spec_id` is `owner` or lies below it in the graph ID scheme, e.g.
    /// ("api#a1b2/c3d4/k3f9aa", "api#a1b2") -> true; ("api#a1b2x", "api#a1b2") -> false.
    pub fn spec_id_within(spec_id: &str, owner: &str) -> bool {
        spec_id == owner
            || spec_id
                .strip_prefix(owner)
                .is_some_and(|rest| rest.starts_with('/') || rest.starts_with('#'))
    }

    /// The development submit permission of a step N, if any (O-46).
    /// Example: after `start-steps` of its task -> Some({by: "n-…-ner8", …}).
    pub fn submit_grant(&self, step: &str) -> Option<&NmkSubmitGrant> {
        self.submit_grants.get(step)
    }

    /// Steps holding a submit permission, e.g. ["n-…-3231bf"].
    pub fn granted_steps(&self) -> impl Iterator<Item = &str> {
        self.submit_grants.keys().map(String::as_str)
    }

    /// The permission of `step` withdrawn before use and not replaced since (O-51).
    /// Example: after the user stopped n-…-ogbyv0 -> Some({why: StoppedByUser, …}).
    pub fn submit_revocation(&self, step: &str) -> Option<&NmkSubmitRevocation> {
        self.submit_revocations.get(step)
    }

    /// Record a one-time development submit permission for `step`; an existing one is kept
    /// as it is (its time too). A new permission replaces an earlier withdrawal (O-51).
    /// Example: ("n-…-3231bf", "n-…-ner8", t) -> true, again -> false.
    pub fn grant_submit(&mut self, step: &str, by: &str, at: u64) -> bool {
        if self.submit_grants.contains_key(step) {
            return false;
        }
        let grant = NmkSubmitGrant {
            by: by.to_owned(),
            at,
        };
        self.submit_revocations.remove(step);
        self.submit_grants.insert(step.to_owned(), grant);
        true
    }

    /// Use up `step`'s permission after its development submit went through; that submit also
    /// settles an earlier withdrawal (O-51). Example: c24 submitted by n-…-3231bf ->
    /// Some({by: "n-…-ner8", …}), then None.
    pub fn take_submit_grant(&mut self, step: &str) -> Option<NmkSubmitGrant> {
        self.submit_revocations.remove(step);
        self.submit_grants.remove(step)
    }

    /// Withdraw `step`'s permission without a submit and remember why (O-51): the user stopped
    /// that N, or the step was ticked; a removed step has no N left to tell, nothing is kept.
    /// Example: Stop on n-…-3231bf at t -> Some({why: StoppedByUser, at: t, …}).
    pub fn revoke_submit_grant(
        &mut self,
        step: &str,
        why: NmkGrantRevoke,
        at: u64,
    ) -> Option<NmkSubmitRevocation> {
        let grant = self.submit_grants.remove(step)?;
        let revocation = NmkSubmitRevocation { grant, at, why };
        if why != NmkGrantRevoke::StepRemoved {
            self.submit_revocations
                .insert(step.to_owned(), revocation.clone());
        }
        Some(revocation)
    }

    /// The workspace N still owns this node (G14=b): it created it, has not handed it off and
    /// no change was submitted on it or below it. Example: a task n-ws added a minute ago -> true.
    pub fn ws_owns(&self, spec_id: &str) -> bool {
        self.creator(spec_id) == Some(WORKSPACE_N)
    }

    /// The N that created this node and still owns it (G14=b, O-65): not handed over, no
    /// change on it or below it yet. Example: step 085292 the gy4g task N just added ->
    /// Some("n-orbit-api-cmyr-gy4g"); after its handoff -> None.
    pub fn creator(&self, spec_id: &str) -> Option<&str> {
        self.created.get(spec_id).map(String::as_str)
    }

    /// Hand every created node at or above `spec_id` over to its own N, e.g. a submit on
    /// step "api#a1b2/c3d4/k3f9aa" releases "api#a1b2/c3d4" and "api#a1b2". Returns whether any went.
    pub fn release_created(&mut self, spec_id: &str) -> bool {
        let before = self.created.len();
        self.created
            .retain(|owned, _| !Self::spec_id_within(spec_id, owned));
        before != self.created.len()
    }

    /// Open a change for the submitting node and route it by the intent gsdv read from the
    /// documents: to that intent's M (created on first sight), or to no M (`manager` "") when
    /// there is none; the caller then holds it for its intent. Development comes only from a
    /// step's N; smoke and research from any N. Returns the change and the M created for it.
    /// Example: step N + Some("dark-mode") -> ("c7", Some("m2")); task N + smoke + None ->
    /// ("c8", None) with c8.manager "".
    pub fn submit_change(
        &mut self,
        source: &NmkRequirement,
        kind: NmkTaskKind,
        text: &str,
        intent: Option<&str>,
    ) -> Result<(String, Option<String>), String> {
        require_text(text)?;
        if kind == NmkTaskKind::Development && source.kind != WorkflowAgentTargetKind::Step {
            return Err(DEVELOPMENT_FROM_STEP.into());
        }
        // The first change on a node (or below it) hands the created nodes above it over to
        // their own N (G14=b, O-65).
        self.release_created(&source.spec_id);
        let (manager, created) = match intent {
            Some(intent) => {
                let (manager, created) = self.route_intent(intent);
                (manager.clone(), created.then_some(manager))
            }
            None => (String::new(), None),
        };
        let id = next_id(&self.changes, "c");
        self.changes.insert(
            id.clone(),
            NmkChange {
                source_n: source.id.clone(),
                manager,
                intent: intent.map(str::to_owned),
                kind,
                text: text.to_owned(),
                amendments: Vec::new(),
                workers: Default::default(),
                instructions: Default::default(),
                dispatchers: Default::default(),
                dispatch_rounds: Default::default(),
                progress: Default::default(),
                results: Default::default(),
                verify_failures: Default::default(),
                blocks: Vec::new(),
                verify: None,
                legacy_suite: None,
                reviews: Vec::new(),
                node: None,
                merges: Default::default(),
                dispatch_seq: Default::default(),
                deliveries: Default::default(),
                machine_cases: Default::default(),
                branches: Default::default(),
                tick_pending: false,
                landed_at: None,
                landed_range: None,
                plan_specs: BTreeMap::new(),
                plan_answers: BTreeMap::new(),
                base: None,
                cancelled: None,
                state_since: None,
                queued: None,
            },
        );
        Ok((id, created))
    }

    /// Apply an update from its source N. Example: amending c5 retires its pending review.
    pub fn amend_change(
        &mut self,
        source_n: &str,
        change_id: &str,
        text: &str,
    ) -> Result<bool, String> {
        require_text(text)?;
        let change = self.changes.get_mut(change_id).ok_or("Unknown change")?;
        change.refuse_cancelled(change_id)?;
        if change.source_n != source_n {
            return Err("Only the originating requirement may amend this change".into());
        }
        if change
            .reviews
            .last()
            .is_some_and(|r| r.status == NmkReviewStatus::Accepted)
        {
            return Err("Submit a new change for work after an accepted delivery".into());
        }
        if change
            .amendments
            .last()
            .is_some_and(|previous| previous == text)
        {
            return Ok(false);
        }
        change.amendments.push(text.to_owned());
        // A gate of the previous plan no longer decides anything.
        change.verify = None;
        if let Some(review) = change.reviews.last_mut()
            && review.status == NmkReviewStatus::Pending
        {
            review.status = NmkReviewStatus::Superseded;
        }
        Ok(true)
    }
    /// Record the spec a plan works from at each dispatch (O-54): N's edits since the last one
    /// reach the K with this assignment. True when it changed.
    /// Example: c31 plan 0 at spec 3f2a, then N edits the step -> a redispatch of plan 0 records
    /// 9c1d; the same spec again -> false.
    pub fn record_plan_spec(&mut self, change_id: &str, plan: u64, spec: NmkSpecSnapshot) -> bool {
        let Some(change) = self.changes.get_mut(change_id) else {
            return false;
        };
        if change.plan_specs.get(&plan) == Some(&spec) {
            return false;
        }
        change.plan_specs.insert(plan, spec);
        true
    }

    /// Record a decision answer that reached a K of `change_id` on `plan` with its release
    /// (O-58); the same decision on the same change is kept once. True when recorded now.
    /// Example: d28 released k3 on c34 plan 0 -> plan_answers {0: [d28]}; again -> false.
    pub fn record_plan_answer(
        &mut self,
        change_id: &str,
        plan: u64,
        answer: NmkPlanAnswer,
    ) -> bool {
        let Some(change) = self.changes.get_mut(change_id) else {
            return false;
        };
        if change
            .plan_answers
            .values()
            .flatten()
            .any(|known| known.decision == answer.decision)
        {
            return false;
        }
        change.plan_answers.entry(plan).or_default().push(answer);
        true
    }

    /// Whether `manager` may dispatch `change_id` on `plan` now: its own change, open for work,
    /// on the current plan. Read-only; the K is chosen afterwards (or the dispatch queues).
    /// Example: m1, c1 plan 0 in development -> Ok; c1 accepted -> Err("Dispatch requires …").
    pub fn check_dispatch(
        &self,
        manager: &str,
        change_id: &str,
        plan: Option<u64>,
    ) -> Result<(), String> {
        let change = self.change_of_manager(manager, change_id)?;
        change.refuse_cancelled(change_id)?;
        if plan.is_some_and(|plan| plan != change.plan_round())
            || (!change.amendments.is_empty() && plan.is_none())
        {
            return Err("Read the current document and pass its plan to dispatch".into());
        }
        if change.reviews.last().is_some_and(|review| {
            matches!(
                review.status,
                NmkReviewStatus::Pending | NmkReviewStatus::Accepted
            )
        }) {
            return Err("Dispatch requires a change currently open for work".into());
        }
        Ok(())
    }

    /// Assign an owned worker to a change belonging to the same manager, e.g. m1/c1/k2.
    pub fn dispatch(
        &mut self,
        manager: &str,
        change_id: &str,
        worker: &str,
        plan: Option<u64>,
    ) -> Result<(), String> {
        self.check_dispatch(manager, change_id, plan)?;
        self.worker_of_manager(manager, worker)?;
        let change = self.changes.get_mut(change_id).ok_or("Unknown change")?;
        change.workers.insert(worker.to_owned());
        // Assigned: whatever waited for a K is handed over now.
        change.queued = None;
        Ok(())
    }
    /// Record a participating worker's result, e.g. k2/c1 -> its manager's result slot.
    pub fn result(
        &mut self,
        worker: &str,
        change_id: &str,
        text: &str,
        plan: Option<u64>,
    ) -> Result<(), String> {
        require_text(text)?;
        let change = self.worker_report_target(worker, change_id, plan)?;
        change.results.insert(worker.to_owned(), text.to_owned());
        change.merges.remove(worker);
        Ok(())
    }

    /// Append a CC note to the bounded ledger log, e.g. k2 -> k3 about c4 gets seq 7.
    pub fn log_note(&mut self, from: &str, to: &str, change_id: Option<&str>, text: &str) -> u64 {
        let seq = self.log.back().map_or(1, |entry| entry.seq + 1);
        self.log.push_back(NmkLogEntry {
            seq,
            from: from.to_owned(),
            to: to.to_owned(),
            change_id: change_id.map(str::to_owned),
            text: text.chars().take(4000).collect(),
        });
        // Keep the store small: the log is a CC trail, not an archive.
        while self.log.len() > 200 {
            self.log.pop_front();
        }
        seq
    }

    /// Remember a delivered message hash, e.g. k1 + 0xab -> true the first time, false after.
    pub fn remember_delivery(&mut self, agent: &str, hash: u64) -> bool {
        let seen = self.delivered.entry(agent.to_owned()).or_default();
        if seen.contains(&hash) {
            return false;
        }
        seen.push_back(hash);
        while seen.len() > 256 {
            seen.pop_front();
        }
        true
    }

    /// Check whether this exact message already reached the agent, e.g. a replayed result -> true.
    pub fn was_delivered(&self, agent: &str, hash: u64) -> bool {
        self.delivered
            .get(agent)
            .is_some_and(|seen| seen.contains(&hash))
    }

    /// Keep a checkpoint available without completing the assignment. Example: K2 saves progress while a decision is pending.
    pub fn report_progress(
        &mut self,
        worker: &str,
        change_id: &str,
        text: &str,
        plan: u64,
    ) -> Result<bool, String> {
        require_text(text)?;
        let change = self.worker_report_target(worker, change_id, Some(plan))?;
        if change.results.contains_key(worker) {
            return Err("This assignment already has a result".into());
        }
        if change
            .progress
            .get(worker)
            .is_some_and(|previous| previous == text)
        {
            return Ok(false);
        }
        change.progress.insert(worker.to_owned(), text.to_owned());
        Ok(true)
    }

    /// Validate the reporting worker against its current assignment. Example: plan 0 cannot update plan 1.
    fn worker_report_target(
        &mut self,
        worker: &str,
        change_id: &str,
        plan: Option<u64>,
    ) -> Result<&mut NmkChange, String> {
        self.check_report(worker, change_id, plan)?;
        Ok(self.changes.get_mut(change_id).expect("checked change"))
    }

    /// [`Self::result`]'s ledger checks without recording anything, so the git check of the
    /// branch can run first; an accepted change takes none ([`Self::refuse_settled`]).
    /// Example: k9 on plan 0 of a change now at plan 1 -> Err.
    pub fn check_result(
        &self,
        worker: &str,
        change_id: &str,
        text: &str,
        plan: u64,
    ) -> Result<(), String> {
        require_text(text)?;
        self.refuse_settled(change_id)?;
        self.check_report(worker, change_id, Some(plan))
    }

    /// Refuse a `result` on an accepted change (landing or landed), even a repeat: its delivery
    /// is settled. Example: c4 auto-accepted, in the land queue -> Err("c4 已验收，正在合入：…");
    /// c4 under development -> Ok.
    pub fn refuse_settled(&self, change_id: &str) -> Result<(), String> {
        let change = self.changes.get(change_id).ok_or("Unknown change")?;
        if !change.accepted() && !self.landing(change_id) {
            return Ok(());
        }
        let stage = if change.landed_at.is_some() {
            "并已合入"
        } else {
            "，正在合入"
        };
        Err(format!(
            "{change_id} 已验收{stage}：交付已定，result 不再改变它。还有要改的，`ask` M（它会开新的变更）；否则结束本轮"
        ))
    }

    /// Validate the reporting worker against its current assignment, read-only.
    /// Example: k1 reports c12 with --plan 0 after c12 was amended -> Err (see
    /// [`NmkChange::check_worker_plan`]); with the current plan on its active change -> Ok.
    fn check_report(&self, worker: &str, change_id: &str, plan: Option<u64>) -> Result<(), String> {
        let change = self.changes.get(change_id).ok_or("Unknown change")?;
        change.refuse_cancelled(change_id)?;
        change.check_worker_plan(change_id, worker, plan)?;
        self.require_active(worker, change_id)
    }

    /// The K's one active assignment: its open dispatch with the lowest queue order.
    /// Example: k9 holds c72 (seq 3) and c75 (seq 5) -> Some("c72"); c75 waits in its queue.
    pub fn active_assignment(&self, worker: &str) -> Option<&str> {
        self.changes
            .iter()
            .filter(|(_, change)| change.worker_has_open_assignment(worker))
            .min_by_key(|(id, change)| {
                let seq = change.dispatch_seq.get(worker).copied().unwrap_or(0);
                (seq, super::nmk_scheduler::serial(id))
            })
            .map(|(id, _)| id.as_str())
    }

    /// The active assignment with its queue order, e.g. k9 -> c72 at 3.
    pub fn active_marker(&self, worker: &str) -> Option<NmkActive> {
        let change = self.active_assignment(worker)?;
        Some(NmkActive {
            change: change.to_owned(),
            seq: self.changes[change]
                .dispatch_seq
                .get(worker)
                .copied()
                .unwrap_or(0),
        })
    }

    /// Open assignments waiting behind the active one, in queue order, e.g. k9 -> ["c75", "c78"].
    pub fn queued_assignments(&self, worker: &str) -> Vec<&str> {
        let active = self.active_assignment(worker);
        let mut queued: Vec<(&String, &NmkChange)> = self
            .changes
            .iter()
            .filter(|(id, change)| {
                change.worker_has_open_assignment(worker) && Some(id.as_str()) != active
            })
            .collect();
        queued.sort_by_key(|(id, change)| {
            let seq = change.dispatch_seq.get(worker).copied().unwrap_or(0);
            (seq, super::nmk_scheduler::serial(id))
        });
        queued.into_iter().map(|(id, _)| id.as_str()).collect()
    }

    /// Allow K commands only on its active work, plus a corrected result while its tree still
    /// holds that change. Example: k9 runs `result c75` while c72 is active -> rejected.
    fn require_active(&self, worker: &str, change_id: &str) -> Result<(), String> {
        let active = self.active_assignment(worker);
        let redelivery = active.is_none()
            && self
                .workers
                .get(worker)
                .and_then(|k| k.active.as_ref())
                .is_some_and(|active| active.change == change_id);
        if active == Some(change_id) || redelivery {
            return Ok(());
        }
        Err(match active {
            Some(active) => format!(
                "{change_id} waits in your queue behind {active}. Finish and deliver {active} first; gsdv hands you {change_id} after that."
            ),
            None => format!("{change_id} is not your active assignment"),
        })
    }

    /// Next dispatch order for a K queue, e.g. 7 -> 8.
    pub fn next_dispatch_seq(&mut self) -> u64 {
        self.dispatch_counter += 1;
        self.dispatch_counter
    }

    /// Send a delivery that stopped merging back to its K's queue, e.g. c4/k2 after the trunk
    /// moved: result cleared, queued behind the K's current work; its tree merges the trunk
    /// again when it gets the change back.
    pub fn reopen_conflict(&mut self, change_id: &str, worker: &str, detail: &str) {
        let seq = self.next_dispatch_seq();
        if let Some(tree) = self.worktrees.get_mut(worker)
            && tree.change.as_deref() == Some(change_id)
        {
            tree.plan = None;
        }
        let Some(change) = self.changes.get_mut(change_id) else {
            return;
        };
        change.results.remove(worker);
        change.merges.insert(
            worker.to_owned(),
            NmkMergeStatus::Conflict {
                detail: detail.to_owned(),
            },
        );
        if let Some(delivery) = change.deliveries.get_mut(worker) {
            delivery.conflict = true;
        }
        change.dispatch_seq.insert(worker.to_owned(), seq);
    }

    /// Turn an accepted round that could not be squashed into the trunk into a return,
    /// e.g. c4 round 2 accepted -> returned with gsdv's explanation. Returns the round.
    pub fn fail_landing(&mut self, change_id: &str, feedback: &str) -> Option<u64> {
        self.land_queue.retain(|id| id != change_id);
        let change = self.changes.get_mut(change_id)?;
        // The landing and its `--cmd` run are over; a late result of the run is dropped.
        change
            .blocks
            .release(&crate::nmk_block::BlockedAction::Land);
        change.verify = None;
        let review = change.reviews.last_mut()?;
        if review.status != NmkReviewStatus::Accepted {
            return None;
        }
        review.status = NmkReviewStatus::Returned {
            feedback: feedback.to_owned(),
        };
        let round = review.round;
        let workers: Vec<String> = review.results.keys().cloned().collect();
        for worker in workers {
            if let Some(delivery) = change.deliveries.get_mut(&worker) {
                delivery.conflict = true;
            }
        }
        Some(round)
    }

    /// Withdraw a pending delivery whose patch stopped applying, e.g. c4 round 1 -> returned.
    /// Returns the round, or None when no review is pending.
    pub fn withdraw_review(&mut self, change_id: &str, feedback: &str) -> Option<u64> {
        let change = self.changes.get_mut(change_id)?;
        let review = change.reviews.last_mut()?;
        if review.status != NmkReviewStatus::Pending {
            return None;
        }
        review.status = NmkReviewStatus::Returned {
            feedback: feedback.to_owned(),
        };
        let round = review.round;
        let workers: Vec<String> = review.results.keys().cloned().collect();
        // A withdrawal starts the consecutive failure count over (G5).
        change.verify_failures.clear();
        for worker in workers {
            if let Some(delivery) = change.deliveries.get_mut(&worker) {
                delivery.conflict = true;
            }
        }
        Some(round)
    }

    /// Publish a manager-selected delivery, e.g. a returned first round can be followed by round two.
    pub fn ready_for_review(
        &mut self,
        manager: &str,
        change_id: &str,
        summary: &str,
        plan: Option<u64>,
    ) -> Result<u64, String> {
        require_text(summary)?;
        self.change_of_manager(manager, change_id)?;
        let change = self.changes.get_mut(change_id).ok_or("Unknown change")?;
        change.refuse_cancelled(change_id)?;
        let current = change.plan_round();
        if plan.is_some_and(|plan| plan != current)
            || (!change.amendments.is_empty() && plan.is_none())
        {
            return Err("Review the current document and pass its plan to ready-for-review".into());
        }
        if change.workers.iter().any(|worker| {
            change.dispatch_rounds.get(worker).copied().unwrap_or(0) == current
                && !change.results.contains_key(worker)
        }) {
            return Err("Wait for the workers dispatched on the current plan to report".into());
        }
        // A result outside the integration worktree could not be tried, nor land on accept.
        if let Some((worker, _)) = change.merges.iter().find(|(worker, status)| {
            change.dispatch_rounds.get(*worker).copied().unwrap_or(0) == current
                && matches!(
                    status,
                    NmkMergeStatus::Queued | NmkMergeStatus::Waiting { .. }
                )
        }) {
            return Err(format!(
                "The result of {worker} is not in the integration worktree yet; gsdv wakes you when it is"
            ));
        }
        let round = match change.reviews.last() {
            None => 1,
            Some(review) => match review.status {
                NmkReviewStatus::Pending => {
                    return Err("The change already has a pending review".into());
                }
                NmkReviewStatus::Accepted => return Err("The change was already accepted".into()),
                NmkReviewStatus::Returned { .. } | NmkReviewStatus::Superseded => {
                    review.round.checked_add(1).ok_or("Review round overflow")?
                }
            },
        };
        change.reviews.push(NmkReview {
            round,
            summary: summary.to_owned(),
            results: change
                .results
                .iter()
                .filter(|(worker, _)| {
                    change.dispatch_rounds.get(*worker).copied().unwrap_or(0) == current
                })
                .map(|(worker, result)| (worker.clone(), result.clone()))
                .collect(),
            status: NmkReviewStatus::Pending,
            at: crate::file_sink::now_ms(),
            manager_review: None,
        });
        Ok(round)
    }

    /// Decide the displayed round, e.g. a stale return for round one cannot replace round two.
    pub fn review_change(
        &mut self,
        source_n: &str,
        change_id: &str,
        round: u64,
        return_feedback: Option<&str>,
    ) -> Result<(), String> {
        let change = self.changes.get_mut(change_id).ok_or("Unknown change")?;
        let manager = change.manager.clone();
        let source = change.source_n.clone();
        let review = change
            .reviews
            .last_mut()
            .ok_or("The change has no review")?;
        // One decider per round: M when it reads the diff, else the source N.
        match &review.manager_review {
            Some(_) if source_n != manager => {
                return Err(format!(
                    "This round is decided by {manager} after reading the diff"
                ));
            }
            None if source_n != source => {
                return Err("Only the originating requirement may review this change".into());
            }
            _ => {}
        }
        if review.round != round || review.status != NmkReviewStatus::Pending {
            return Err("This review round is no longer pending".into());
        }
        review.status = match return_feedback {
            Some(feedback) => {
                require_text(feedback)?;
                NmkReviewStatus::Returned {
                    feedback: feedback.to_owned(),
                }
            }
            None => NmkReviewStatus::Accepted,
        };
        Ok(())
    }
    /// Open a decision for the user, e.g. m1 escalates a change in scope on c1.
    pub fn ask(&mut self, actor: &str, change_id: &str, question: &str) -> Result<String, String> {
        require_text(question)?;
        self.change_of_manager(actor, change_id)?
            .refuse_cancelled(change_id)?;
        Ok(self.record_decision(change_id, question, NmkDecisionKind::Question, None))
    }

    /// Register `actor`'s question for the user (`ask-user`): one plain line, its choices, the
    /// recommended one and an optional Markdown detail; repeating the same pending question
    /// returns it. Example: ("n-a", "导出要不要 Excel？", ["只要 CSV", "CSV 和 Excel"],
    /// Some("只要 CSV"), None) -> ("d7", true); the same again -> ("d7", false).
    pub fn ask_user(
        &mut self,
        actor: &str,
        question: &str,
        options: Vec<String>,
        recommend: Option<String>,
        detail: Option<String>,
    ) -> Result<(String, bool), String> {
        require_text(question)?;
        let question = question.trim();
        if question.contains('\n') {
            return Err("ask-user takes one line: the phenomenon in plain words; put the choices in --option".into());
        }
        let options: Vec<String> = options
            .iter()
            .map(|option| option.trim().to_owned())
            .filter(|option| !option.is_empty())
            .collect();
        let recommend = recommend.map(|choice| choice.trim().to_owned());
        if let Some(choice) = &recommend
            && !options.is_empty()
            && !options.contains(choice)
        {
            return Err(format!(
                "--recommend {choice:?} is not one of the --option values"
            ));
        }
        if let Some((id, _)) = self.decisions.iter().find(|(_, d)| {
            d.kind == NmkDecisionKind::User
                && d.source_n == actor
                && d.manager.is_empty()
                && d.question == question
                && d.pending()
        }) {
            return Ok((id.clone(), false));
        }
        let id = next_id(&self.decisions, "d");
        self.decisions.insert(
            id.clone(),
            NmkDecision {
                source_n: actor.to_owned(),
                manager: String::new(),
                worker: None,
                worker_plan: None,
                change_id: String::new(),
                question: question.to_owned(),
                answer: None,
                withdrawal_reason: None,
                kind: NmkDecisionKind::User,
                waits_for: Vec::new(),
                at: crate::file_sink::now_ms(),
                options,
                recommend,
                // A blank detail file adds nothing to show.
                detail: detail.filter(|text| !text.trim().is_empty()),
            },
        );
        Ok((id, true))
    }

    /// Relay M's `block --user` on `change_id` as a question to the change's N: what only
    /// the user can do, e.g. ("m1", "c15", "接上测试设备") -> "d9"; the same pending relay again
    /// returns it.
    pub fn ask_user_for_manager(
        &mut self,
        manager: &str,
        change_id: &str,
        reason: &str,
    ) -> Result<String, String> {
        require_text(reason)?;
        let reason = reason.trim();
        let change = self.change_of_manager(manager, change_id)?;
        change.refuse_cancelled(change_id)?;
        if let Some((id, _)) = self.decisions.iter().find(|(_, d)| {
            d.kind == NmkDecisionKind::User
                && d.change_id == change_id
                && d.manager == manager
                && d.question == reason
                && d.pending()
        }) {
            return Ok(id.clone());
        }
        Ok(self.record_decision(change_id, reason, NmkDecisionKind::User, None))
    }

    /// Keep a worker's execution question before notifying M. Example: retrying the same question returns q1.
    pub fn ask_manager(
        &mut self,
        worker: &str,
        change_id: &str,
        question: &str,
    ) -> Result<(String, bool), String> {
        require_text(question)?;
        let change = self.changes.get(change_id).ok_or("Unknown change")?;
        let plan = change.plan_round();
        if !change.worker_has_open_assignment(worker)
            || !self.current_worker_decision(change_id, worker, plan)
        {
            return Err("Ask against an unfinished assignment on the current plan".into());
        }
        self.require_active(worker, change_id)?;
        let question = question.trim();
        if let Some((id, _)) = self.manager_questions.iter().find(|(_, saved)| {
            saved.change_id == change_id
                && saved.worker == worker
                && saved.plan == plan
                && saved.question == question
        }) {
            return Ok((id.clone(), false));
        }
        let id = next_id(&self.manager_questions, "q");
        self.manager_questions.insert(
            id.clone(),
            NmkManagerQuestion {
                change_id: change_id.into(),
                plan,
                manager: change.manager.clone(),
                worker: worker.into(),
                question: question.into(),
                answer: None,
            },
        );
        Ok((id, true))
    }

    /// Determine whether M still owes an execution answer. Example: a new plan makes q1 obsolete.
    pub fn manager_question_pending(&self, question: &NmkManagerQuestion) -> bool {
        question.answer.is_none()
            && self.changes.get(&question.change_id).is_some_and(|change| {
                change.plan_round() == question.plan
                    && change.worker_has_open_assignment(&question.worker)
            })
    }

    /// Save M's execution answer. Example: a retry with the same answer leaves q1 unchanged.
    pub fn answer_manager_question(
        &mut self,
        manager: &str,
        id: &str,
        answer: &str,
    ) -> Result<bool, String> {
        require_text(answer)?;
        let question = self
            .manager_questions
            .get(id)
            .ok_or("Unknown manager question")?;
        // A K's question is its change's M's to answer, e.g. m1 on q3 of c7 -> "c7 belongs to m2".
        if question.manager != manager || !self.managers.contains_key(manager) {
            return Err(format!(
                "{} belongs to {}",
                question.change_id, question.manager
            ));
        }
        if question.answer.as_deref() == Some(answer) {
            return Ok(false);
        }
        if !self.manager_question_pending(question) {
            return Err("This question no longer needs an answer".into());
        }
        self.manager_questions.get_mut(id).unwrap().answer = Some(answer.into());
        Ok(true)
    }

    /// Save a question after authorization. Example: no worker records an M decision.
    fn record_decision(
        &mut self,
        change_id: &str,
        question: &str,
        kind: NmkDecisionKind,
        worker: Option<(&str, u64)>,
    ) -> String {
        let change = &self.changes[change_id];
        let id = next_id(&self.decisions, "d");
        self.decisions.insert(
            id.clone(),
            NmkDecision {
                source_n: change.source_n.clone(),
                manager: change.manager.clone(),
                worker: worker.map(|(id, _)| id.to_owned()),
                worker_plan: worker.map(|(_, plan)| plan),
                change_id: change_id.to_owned(),
                question: question.to_owned(),
                answer: None,
                withdrawal_reason: None,
                kind,
                waits_for: Vec::new(),
                at: crate::file_sink::now_ms(),
                options: Vec::new(),
                recommend: None,
                detail: None,
            },
        );
        id
    }

    /// Record a defect found in `change_id` for another step's N (`target`), who decides on a
    /// fix and answers M. Retrying the same open report returns it, e.g. -> ("d4", false).
    pub fn report(
        &mut self,
        manager: &str,
        change_id: &str,
        target: &str,
        text: &str,
    ) -> Result<(String, bool), String> {
        require_text(text)?;
        let change = self.change_of_manager(manager, change_id)?;
        change.refuse_cancelled(change_id)?;
        if change.source_n == target {
            return Err(format!(
                "{target} is the step of {change_id}: handle the defect inside {change_id}"
            ));
        }
        let text = text.trim();
        if let Some((id, _)) = self.decisions.iter().find(|(_, decision)| {
            decision.kind == NmkDecisionKind::Report
                && decision.pending()
                && decision.change_id == change_id
                && decision.source_n == target
                && decision.question == text
        }) {
            return Ok((id.clone(), false));
        }
        let id = next_id(&self.decisions, "d");
        self.decisions.insert(
            id.clone(),
            NmkDecision {
                source_n: target.to_owned(),
                manager: manager.to_owned(),
                worker: None,
                worker_plan: None,
                change_id: change_id.to_owned(),
                question: text.to_owned(),
                answer: None,
                withdrawal_reason: None,
                kind: NmkDecisionKind::Report,
                waits_for: Vec::new(),
                at: crate::file_sink::now_ms(),
                options: Vec::new(),
                recommend: None,
                detail: None,
            },
        );
        Ok((id, true))
    }

    /// Open (or find the same pending) document change request from one N to the N of the
    /// document, e.g. step N n-…-mbliyd -> project N n-…-cmyr "契约加 DELETE" -> ("d21", true).
    pub fn request(
        &mut self,
        requester: &str,
        target: &str,
        text: &str,
    ) -> Result<(String, bool), String> {
        require_text(text)?;
        let text = text.trim();
        if let Some((id, _)) = self.decisions.iter().find(|(_, decision)| {
            decision.kind == NmkDecisionKind::Request
                && decision.pending()
                && decision.manager == requester
                && decision.source_n == target
                && decision.question == text
        }) {
            return Ok((id.clone(), false));
        }
        let id = next_id(&self.decisions, "d");
        self.decisions.insert(
            id.clone(),
            NmkDecision {
                source_n: target.to_owned(),
                manager: requester.to_owned(),
                worker: None,
                worker_plan: None,
                change_id: String::new(),
                question: text.to_owned(),
                answer: None,
                withdrawal_reason: None,
                kind: NmkDecisionKind::Request,
                waits_for: Vec::new(),
                at: crate::file_sink::now_ms(),
                options: Vec::new(),
                recommend: None,
                detail: None,
            },
        );
        Ok((id, true))
    }

    /// Check whether the work that raised a question is still open. Example: a newer c1 plan retires old questions from K.
    fn current_worker_decision(&self, change_id: &str, worker: &str, plan: u64) -> bool {
        self.changes.get(change_id).is_some_and(|change| {
            change.workers.contains(worker)
                && self
                    .workers
                    .get(worker)
                    .is_some_and(|k| k.manager == change.manager)
                && change.plan_round() == plan
                && change.dispatch_rounds.get(worker).copied().unwrap_or(0) == plan
                && change.reviews.last().is_none_or(|review| {
                    !matches!(
                        review.status,
                        NmkReviewStatus::Pending | NmkReviewStatus::Accepted
                    )
                })
        })
    }

    /// Check whether the user can still answer a question. Example: d1 on an older plan is closed.
    pub fn decision_pending(&self, decision: &NmkDecision) -> bool {
        decision.pending()
            && decision.worker_plan.is_none_or(|plan| {
                decision.worker.as_deref().is_some_and(|worker| {
                    self.current_worker_decision(&decision.change_id, worker, plan)
                })
            })
    }
    /// Resolve a specific originating requirement's decision, e.g. n2 cannot answer n1's question.
    pub fn answer(&mut self, source_n: &str, decision_id: &str, text: &str) -> Result<(), String> {
        require_text(text)?;
        let decision = self.decisions.get(decision_id).ok_or("Unknown decision")?;
        if decision.source_n != source_n {
            return Err("Only the originating requirement can answer".into());
        }
        if decision.withdrawal_reason.is_some() {
            return Err("Decision was withdrawn".into());
        }
        if decision.answer.is_some() {
            return Err("Decision already answered".into());
        }
        if !self.decision_pending(decision) {
            return Err("Decision no longer matches the current assignment".into());
        }
        self.decisions.get_mut(decision_id).unwrap().answer = Some(text.to_owned());
        Ok(())
    }

    /// What a hold may wait for under this ID (O-53): a change neither landed nor cancelled, or
    /// a decision the user can still answer; None for anything settled or unknown. The ledger
    /// decides the kind, not the spelling. Example: "c7" open -> Some(Change("c7")); "c22"
    /// cancelled -> None; "d24" pending -> Some(Decision("d24")); "d24" answered -> None.
    pub fn wait_target(&self, id: &str) -> Option<crate::nmk_block::WaitTarget> {
        use crate::nmk_block::WaitTarget;
        if let Some(change) = self.changes.get(id) {
            return (change.landed_at.is_none() && change.cancelled.is_none())
                .then(|| WaitTarget::Change(id.to_owned()));
        }
        self.decisions
            .get(id)
            .filter(|decision| self.decision_pending(decision))
            .map(|_| WaitTarget::Decision(id.to_owned()))
    }

    /// Whether a hold's target is done (O-53): its change landed or was cancelled, or its
    /// decision was answered or withdrawn; an ID no longer in the ledger counts as done.
    /// Example: Change("c7") landed -> true; Change("c22") cancelled -> true; Decision("d24")
    /// pending -> false.
    pub fn wait_done(&self, target: &crate::nmk_block::WaitTarget) -> bool {
        use crate::nmk_block::WaitTarget;
        match target {
            WaitTarget::Change(id) => self
                .changes
                .get(id)
                .is_none_or(|change| change.landed_at.is_some() || change.cancelled.is_some()),
            WaitTarget::Decision(id) => self.decisions.get(id).is_none_or(|decision| {
                decision.answer.is_some() || decision.withdrawal_reason.is_some()
            }),
            WaitTarget::Env { machine, agent } => !crate::nmk_env::waits(self, machine, agent),
        }
    }

    /// Why `id` is nothing to wait for (the refusal of `depend`), e.g. "d24 is already answered:
    /// Asia/Shanghai" — the K continues with that answer instead; "c22 was cancelled: 不做了".
    pub fn wait_refusal(&self, id: &str) -> String {
        if let Some(change) = self.changes.get(id) {
            return match &change.cancelled {
                Some(done) => format!("{id} was cancelled: {}", done.reason),
                None => format!("{id} has already landed"),
            };
        }
        match self.decisions.get(id) {
            Some(decision) => match (&decision.answer, &decision.withdrawal_reason) {
                (Some(answer), _) => format!("{id} is already answered: {answer}"),
                (None, Some(reason)) => format!("{id} was withdrawn: {reason}"),
                (None, None) => format!("{id} no longer needs an answer (its plan is over)"),
            },
            None => "Unknown change or decision".to_owned(),
        }
    }

    /// Whether `actor` may withdraw `decision_id`: a local question by its own N, any other
    /// decision by its manager (the requesting N for a request) or by the K that asked it.
    /// Example: ("m1", d1 escalated by m1) -> Ok; ("n-a", d2 asked by m1 of n-a) -> Err.
    pub fn may_withdraw(&self, actor: &str, decision_id: &str) -> Result<(), String> {
        let decision = self.decisions.get(decision_id).ok_or("Unknown decision")?;
        if decision.kind == NmkDecisionKind::User {
            // The N that asked the user, or the M whose `block --user` it relays.
            if decision.source_n != actor && decision.manager != actor {
                return Err(
                    "Only the N that asks the user (or the M it relays) may withdraw it".into(),
                );
            }
        } else if decision.manager != actor
            && !(decision.worker_plan.is_some() && decision.worker.as_deref() == Some(actor))
        {
            return Err("Only the decision's manager or asking worker may withdraw".into());
        }
        Ok(())
    }

    /// Close an obsolete question and retain its explanation, e.g. m1 withdraws d1 after resolving it with K.
    pub fn withdraw_decision(
        &mut self,
        manager: &str,
        decision_id: &str,
        reason: &str,
    ) -> Result<Option<String>, String> {
        require_text(reason)?;
        self.may_withdraw(manager, decision_id)?;
        let decision = self
            .decisions
            .get_mut(decision_id)
            .ok_or("Unknown decision")?;
        if decision.withdrawal_reason.as_deref() == Some(reason) {
            return Ok(None);
        }
        if !decision.pending() {
            return Err("Decision is no longer pending".into());
        }
        decision.withdrawal_reason = Some(reason.to_owned());
        Ok(Some(decision.source_n.clone()))
    }
    /// Allow notes only toward a K: M -> its own K, or K -> a peer K of the same M.
    /// Example: m1 -> k2 true, k2 -> k3 (both m1) true, k2 -> m1 false.
    pub fn can_tell(&self, actor: &str, target: &str) -> bool {
        let Some(worker) = self.workers.get(target) else {
            return false;
        };
        if actor == target {
            return false;
        }
        worker.manager == actor
            || self
                .workers
                .get(actor)
                .is_some_and(|peer| peer.manager == worker.manager)
    }
}
