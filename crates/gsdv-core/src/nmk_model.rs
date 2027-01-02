//! NMK settings stored with a workspace and the requirement projection the views draw: the
//! loaded workflow tree as rows (workspace, repository, project, task, step).
#[path = "nmk_agent_config.rs"]
mod nmk_agent_config;
#[path = "nmk_folds.rs"]
mod nmk_folds;
#[path = "nmk_stored.rs"]
mod nmk_stored;
use super::agent::AgentKind;
use super::data::WorkflowAgentTargetKind;
use super::workflow::{
    WorkflowStepNode, WorkflowTree, workflow_projects_for_display, workflow_steps_for_display,
    workflow_tasks_for_display, workflow_trees_for_display,
};
use crate::workflow_docs::DocFile;
use crate::workspace_repos::Repos;
pub use nmk_agent_config::{
    Effort, ModelSetting, NmkModels, RoleModels, RoleSetting, SettingRole, default_model,
};
pub use nmk_folds::NmkFolds;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Prefix of a projected row ID, e.g. "row-root-r001".
const ROW_PREFIX: &str = "row-";
/// ID of the workspace row, the root of the projected tree.
pub const WORKSPACE_ROW: &str = "row-ws";
/// Path of the workspace row in the projection, e.g. "workspace".
pub const WORKSPACE_SCOPE: &str = "workspace";
/// Label of the workspace's own repository in the workflow tree.
pub const ROOT_LABEL: &str = "Root";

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
    /// e.g. `core/shop-build`.
    #[serde(skip)]
    pub repo: PathBuf,
    /// The document relative to its repository root, as git sees it on the spec branch,
    /// e.g. `gsdv-spec/ps/a1b2.p/c3d4.t.md`.
    #[serde(skip)]
    pub repo_document: PathBuf,
    /// Node ID in the reference graph, e.g. `shop-task#a1b2/c3d4` (a repo node: `shop-task`).
    #[serde(skip)]
    pub spec_id: String,
    /// Original Workflow selection path, e.g. the first Step is [0] even after display sorting.
    #[serde(skip)]
    pub step_path: Option<Vec<usize>>,
    /// The Markdown files of its `docs/` folder (a repository or project).
    #[serde(skip)]
    pub docs: Vec<DocFile>,
    /// True when the underlying workflow node has children.
    pub has_children: bool,
    /// True when this non-repo node has checkbox work and every checkbox in its subtree is checked.
    pub completed: bool,
    /// Digest of the node's own text (name and body, not its children or checkbox, nor the case
    /// IDs gsdv writes), so NMK tells which documents changed between two loads, e.g. a step's
    /// title and description.
    #[serde(skip)]
    pub digest: u64,
    /// A step's digest with its case IDs counted, as an older gsdv recorded it in the ledger; 0
    /// for every other node.
    #[serde(skip)]
    pub digest_with_ids: u64,
    /// An unticked step without one acceptance case: nobody can tell when it is done, so nobody
    /// begins it ([`crate::nmk_ledger::Ledger::idle`]).
    #[serde(skip)]
    pub lacks_case: bool,
    /// A step with a case of the joint acceptance ([`crate::nmk_spec::is_joint_case`]).
    #[serde(skip)]
    pub joint_case: bool,
}

/// Digest of a node's own text parts, e.g. ["导出", "正文"] -> a 64-bit xxh3 of both,
/// separated so ["a", "b"] and ["ab", ""] differ. Blank space at the end of a part does not
/// count: a step added below a task puts a blank line after the task's own text.
fn text_digest(parts: &[&str]) -> u64 {
    let mut bytes = Vec::new();
    for part in parts {
        bytes.extend_from_slice(part.trim_end().as_bytes());
        bytes.push(0);
    }
    xxhash_rust::xxh3::xxh3_64(&bytes)
}

/// Digest of a task's own text. Until the task has a step, the loader leaves a trailing
/// `## References` in its description; it is split off here, so the first step added does not
/// make the task itself look changed. Example: ("t", "说明\n\n## References", "") equals ("t",
/// "说明", "## References").
fn task_digest(label: &str, desc: &str, references: &str) -> u64 {
    let start = desc
        .rfind(&format!("\n{}", crate::spec_refs::DOC_REFERENCES))
        .filter(|_| references.is_empty());
    match start {
        Some(at) => text_digest(&[label, &desc[..at], &desc[at + 1..]]),
        None => text_digest(&[label, desc, references]),
    }
}

impl NmkRequirement {
    /// Its title in lists: a repository by its name, everything else by its own title. Example:
    /// repository shop with "# 商店" -> "shop"; "## [ ]a1b2c3 导出 " -> "导出".
    pub fn title(&self) -> &str {
        match self.kind {
            WorkflowAgentTargetKind::Repo if !self.spec_id.is_empty() => &self.spec_id,
            _ => self.label.trim(),
        }
    }

    /// Open the Markdown behind a navigation label, e.g. Task -> task description, Step -> fragment.
    /// The workspace row has no document: None.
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

/// The row ID of node `local` below row `parent`: the one rule for project, task and
/// step rows.
/// Example: ("row-root-r001-p001", "t002") -> "row-root-r001-p001-t002".
pub fn child_row_id(parent: &str, local: &str) -> String {
    format!("{parent}-{local}")
}

/// Project the loaded workflow tree in display order, e.g. repo/project/task/step -> five
/// requirements: the workspace row first, then the repo under it. `repos` names each
/// repository's graph prefix (`spec_id`), which also names the repo level in labels and paths,
/// e.g. "webapp / 重构 / 接口". The workspace node's label (the directory name) is
/// filled in when the projection is installed, which knows the workspace path.
pub fn nmk_requirements(tree: &WorkflowTree, repos: &Repos) -> Vec<NmkRequirement> {
    let mut out = vec![NmkRequirement {
        id: WORKSPACE_ROW.to_owned(),
        label: String::new(),
        kind: WorkflowAgentTargetKind::Workspace,
        parent: None,
        path: WORKSPACE_SCOPE.to_owned(),
        document: PathBuf::new(),
        repo: PathBuf::new(),
        repo_document: PathBuf::new(),
        spec_id: String::new(),
        step_path: None,
        docs: Vec::new(),
        has_children: false,
        completed: false,
        digest: 0,
        digest_with_ids: 0,
        lacks_case: false,
        joint_case: false,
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
        let repo_id = format!("{}{scope}-{}", ROW_PREFIX, repo.id);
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
            // Every repository sits under the workspace row.
            parent: Some(WORKSPACE_ROW.to_owned()),
            path: repo_name.clone(),
            document: repo.root_path.clone(),
            repo: repo.repo_path.clone(),
            repo_document: repo.repo_relative(&repo.root_path),
            spec_id: prefix.clone(),
            step_path: None,
            docs: repo.docs.clone(),
            has_children: !repo.projects.is_empty(),
            completed: false,
            digest: text_digest(&[&repo.content]),
            digest_with_ids: 0,
            lacks_case: false,
            joint_case: false,
        });
        for project in workflow_projects_for_display(repo) {
            let project_id = child_row_id(&repo_id, &project.id);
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
                docs: project.docs.clone(),
                has_children: !project.tasks.is_empty(),
                completed: false,
                digest: text_digest(&[&project.label, &project.content]),
                digest_with_ids: 0,
                lacks_case: false,
                joint_case: false,
            });
            for task in workflow_tasks_for_display(project) {
                let task_id = child_row_id(&project_id, &task.id);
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
                    docs: Vec::new(),
                    has_children: !task.steps.is_empty(),
                    completed: false,
                    digest: task_digest(&task.label, &task.desc, &task.references),
                    digest_with_ids: 0,
                    lacks_case: false,
                    joint_case: false,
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
            id: child_row_id(&task.id, &step.id),
            label: step.title.clone(),
            kind: WorkflowAgentTargetKind::Step,
            parent: Some(task.id.clone()),
            path: format!("{task_path} / {}", step.title),
            document: task.document.clone(),
            repo: task.repo.clone(),
            repo_document: task.repo_document.clone(),
            spec_id: format!("{}/{}", task.spec_id, step.id),
            step_path: Some(step.path.clone()),
            docs: Vec::new(),
            has_children: false,
            completed: progress.complete(),
            digest: text_digest(&[&step.title, &crate::nmk_spec::without_case_ids(&step.desc)]),
            digest_with_ids: text_digest(&[&step.title, &step.desc]),
            lacks_case: !progress.complete() && crate::nmk_spec::lacks_case(&step.desc),
            joint_case: crate::nmk_spec::has_joint_case(&step.desc),
        });
        total.add(progress);
    }
    total
}

/// Which view a workspace shows. Only a view: the NMK runtime (ledger, running agents) does not
/// depend on it, e.g. `Nmk` shows the NS tabs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkspaceMode {
    /// The ordinary Agent grid.
    #[default]
    Agents,
    /// The N:M:K view.
    Nmk,
}

impl WorkspaceMode {
    /// Whether the N:M:K view is shown, e.g. `Agents` -> false.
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

/// The tabs of an NS in the NMK view, e.g. Documents for 文档.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum NsTab {
    /// Its N.
    #[default]
    N,
    /// Its M.
    M,
    /// 文档: its unfinished document tree.
    Documents,
    /// 机器: the workspace's test machines, the same under every NS.
    Machines,
}

/// Where the user was in the NMK view, so that gsdv opens there again. Example: {ns: "shop", tab:
/// M, center: Agent("c-shop")}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct NmkPlace {
    /// The NS whose tabs show; "" before the first look.
    pub ns: String,
    /// Its tab.
    pub tab: NsTab,
    /// What the center shows.
    pub center: crate::nmk_view::Center,
    /// The agents the center showed last of each NS, the latest first, one of a role, e.g. {"main":
    /// ["n5", "c-main", "m1"]}: switching to the NS shows the first again, coming back to its tab M
    /// the M, to its tab N the later of the N and the main dialogue. Written only by `nodes/center.rs`.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub opened: std::collections::BTreeMap<String, Vec<String>>,
    /// Width of the left part in points once the user dragged its edge, e.g. 420 (a terminal
    /// column is 8); None follows the window.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub side_width: Option<u16>,
    /// The rows the user folded or unfolded in tab N, 文档 and 机器.
    pub folds: NmkFolds,
}

/// What the store keeps of a workspace's NMK (`nmk_settings`); everything else is in its
/// ledger. Example: {mode: Nmk, ns: {main: {m on Claude}}}.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "nmk_stored::StoredSettings")]
pub struct NmkSettings {
    /// The view the workspace shows.
    pub mode: WorkspaceMode,
    /// Where the user was in the NMK view.
    pub place: NmkPlace,
    /// What the agents of each NS launch with, by NS ID; an NS without an entry inherits the
    /// global settings.
    #[serde(skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ns: std::collections::BTreeMap<String, NmkModels>,
}

/// The nodes above `node` whose documents hold for it too, from the top: its repository, project
/// and task, as far as there are. Example: step a1b2c3 of shop#p1/t1 -> [shop, shop#p1, shop#p1/t1];
/// a repository -> [].
pub fn above<'a>(
    node: &NmkRequirement,
    documents: &'a [NmkRequirement],
) -> Vec<&'a NmkRequirement> {
    let mut chain = Vec::new();
    let mut parent = node.parent.as_deref();
    while let Some(row) = parent.and_then(|id| documents.iter().find(|row| row.id == id)) {
        if row.kind != WorkflowAgentTargetKind::Workspace {
            chain.push(row);
        }
        parent = row.parent.as_deref();
    }
    chain.reverse();
    chain
}
