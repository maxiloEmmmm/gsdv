//! Apply scoped requirement changes on each repository's spec branch (NMK multi-repo 3.3).
//!
//! A spec command writes the node's repository (`node.repo`) on its spec branch, never a
//! working tree: `commit_document` / `spec_source::commit_files` + `nmk_trunk::advance`, then the
//! repository's spec checkout follows and the workflow tree reloads.

use super::draft::Action;
use super::load_check::{self, LoadChecked, LoadVerdict, LoadWaiter, Loaded};
use super::*;
use crate::nmk_model::{NmkRequirement, WORKSPACE_N};
use crate::nmk_socket::Reply;
use crate::spec_graph::RefError;
use crate::spec_refs::{self, Level};
use crate::workspace_repos::RepoLookupError;
use crate::{nmk_git, nmk_spec, nmk_trunk, spec_source};
use serde_json::json;

/// Who issues a spec command, e.g. `Node("n-ws")` for the workspace N.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpecActor<'a> {
    /// Any N, including the workspace N ([`WORKSPACE_N`]).
    Node(&'a str),
    /// A plain agent after the user said ok (`gsdv spec add-step`): only `AddStep` into any task.
    Agent,
}

/// Inputs captured before dispatching a spec edit to the background runtime.
pub struct Job {
    /// Shared workspace.
    workspace: PathBuf,
    /// Absolute path of the node's repository, e.g. /w/svc/a.
    repo: PathBuf,
    /// The same repository, workspace-relative, e.g. svc/a.
    rel: PathBuf,
    /// The ID the created node gets, taken when an N drafted this edit; None for a new one.
    preset: Option<String>,
    /// Repository name used in messages, e.g. `zettos-task`.
    repo_name: String,
    /// The repository's reference prefix in the graph, e.g. `zettos-task`.
    prefix: String,
    /// The repository's spec branch, e.g. `main`.
    branch: String,
    /// The repository's spec checkout, synced after a commit when it exists.
    checkout: Option<spec_source::Checkout>,
    /// The edit itself declares `branch` (`目标分支：` in root.md): the checkout is created
    /// right after the commit, so the next load reads the declaration from it even when the
    /// repository directory is on another branch.
    declares: bool,
    /// Authorized requirement document and scope; None for `Init` (no spec yet).
    node: Option<NmkRequirement>,
    /// Existing ledger IDs reserved in document fragments.
    ids: BTreeSet<String>,
    /// Step IDs already used in the repository (a new step ID is unique there).
    repo_steps: BTreeSet<String>,
    /// Repositories and reference graph of the latest load (lint resolves part entries).
    facts: SpecFacts,
    /// Requested document operation.
    edit: nmk_spec::Edit,
    /// Changes of the edited node (or below it) in development on a plan's spec snapshot,
    /// told to N with the commit: the edit does not reach their K, an amend does (O-54).
    in_development: Option<String>,
    /// Frontend requests: reload the tree after a commit, rescan on an unknown repository.
    present: Arc<dyn Fn(Presentation) + Send + Sync>,
}

impl Job {
    /// The same edit creating its node under `id`, the ID its draft took (O-56 drafts).
    /// Example: add-task drafted as c3d4 -> the commit writes `c3d4.task-….md`.
    pub(super) fn with_id(mut self, id: Option<String>) -> Self {
        self.preset = id;
        self
    }

    /// The repository it writes, workspace-relative. Example: "svc/a"; "" for the root repo.
    pub(super) fn rel(&self) -> &Path {
        &self.rel
    }
}

/// Files earlier queued drafts of the same N write in one repository, by repository-relative
/// path, laid over the spec branch head when a later draft is checked, e.g. the task file an
/// add-task draft creates, which the add-step draft after it writes into.
type Overlay = BTreeMap<String, Vec<u8>>;

/// The spec command of an N the user has not typed into, checked against its spec branch in the
/// background ([`preview`]) and handed to the drain, which drafts it or refuses it.
pub struct SpecDrafted {
    /// Workspace of the N.
    workspace: PathBuf,
    /// The N that gave the command.
    actor: String,
    /// The node `done` names: the checked node's N ID, or the repository name of `init`.
    target: String,
    /// The edit as given.
    edit: nmk_spec::Edit,
    /// What the check found: the node it creates (if any), or why `done` could not apply it.
    outcome: Result<Option<crate::nmk_draft::Created>, String>,
    /// The `cmd` journal row of the command: (workspace, agent, command).
    journal: Option<(PathBuf, String, serde_json::Value)>,
    /// The caller waiting for the reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// The N's checked `--for-user` text the draft carries.
    for_user: String,
}

/// A creating spec edit that committed (Init / AddProject / AddTask / AddStep), handed to the
/// drain so its reply waits for the node to be loaded (O-56).
pub struct SpecCreated {
    /// Workspace holding the edited repository.
    pub(super) workspace: PathBuf,
    /// Graph ID of the new node, e.g. `orbit-api#cmyr/bftc`.
    spec_id: String,
    /// The N that made it, e.g. "n-ws" or a task N adding a step (G14=b, O-65: it may hand the
    /// node over until it does or a change is submitted); None for an ordinary agent.
    creator: Option<String>,
    /// The commit's reply to its caller.
    value: serde_json::Value,
    /// The caller waiting for that reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

/// A held reply of a creating spec edit: sent once the installed load shows the new node, or
/// once it has read the commit without showing it, or could not read the repository (then
/// with a note naming why; [`load_check::loaded`] decides, as for `done`). Example: add-task
/// bftc -> held until the reload that has `orbit-api#cmyr/bftc`, so the next `add-step
/// orbit-api#cmyr/bftc` finds it.
pub struct SpecReplyWait {
    /// Graph ID of the new node.
    spec_id: String,
    /// The commit's reply to its caller (carries `repo_rel`, `repo`, `branch`, `commit`).
    value: serde_json::Value,
    /// The caller waiting for that reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// The repository written, workspace-relative, e.g. "svc/a".
    repo: PathBuf,
    /// The spec commit, e.g. "3f2a…".
    commit: String,
    /// A git check of the loaded head against the commit is running.
    checking: bool,
}

/// Why the references of new text were refused.
enum RefsProblem {
    /// Format, numbering, citations, self first …: the lint messages.
    Lint(String),
    /// A part entry names a repository the latest scan did not know.
    UnknownRepo(String),
    /// A part entry does not resolve (ambiguous step ID, missing node, duplicate repo name).
    Resolve(String),
}

/// The note of a reply whose committed node the load that has read the commit does not show
/// (a genuine failure, never "retry"): `why` says what that load did, from its own facts.
/// Example: ("a#wehg", {repo: "a", branch: "main", commit: "5f13…"}, "the latest load could
/// not read a's spec branch: 规格检出同步失败：…") -> "a#wehg is committed on main (5f13…) but
/// the latest load could not read a's spec branch: 规格检出同步失败：…".
fn unloaded_note(spec_id: &str, value: &serde_json::Value, why: &str) -> String {
    let branch = value["branch"].as_str().unwrap_or_default();
    let commit = value["commit"].as_str().unwrap_or_default();
    format!("{spec_id} is committed on {branch} ({commit}) but {why}")
}

/// Graph ID of the node a creating edit made, e.g. AddTask `c3d4` under `zettos-task#a1b2` ->
/// `zettos-task#a1b2/c3d4`; None for a Replace.
fn created_spec_id(job: &Job, node: &str) -> Option<String> {
    let parent = job.node.as_ref().map(|parent| parent.spec_id.as_str());
    match (&job.edit, parent) {
        (nmk_spec::Edit::Init { .. }, _) => Some(job.prefix.clone()),
        (nmk_spec::Edit::AddProject { .. }, _) => Some(format!("{}#{node}", job.prefix)),
        (nmk_spec::Edit::AddTask { .. } | nmk_spec::Edit::AddStep { .. }, Some(parent)) => {
            Some(format!("{parent}/{node}"))
        }
        _ => None,
    }
}

/// The `目标分支：` a root.md text declares, e.g. "intro\n目标分支：main\n" -> Some("main").
fn declared_branch(text: &str) -> Option<String> {
    spec_refs::parse(text, Level::Repo)
        .decl(spec_refs::DeclKey::TargetBranch)
        .map(str::to_owned)
}

/// Lint new text's declarations and references and resolve its part entries against the
/// latest graph. Example: a task listing `[1] zettos-build#c77e01` that exists -> Ok.
fn check_refs(text: &str, level: Level, facts: &SpecFacts) -> Result<(), RefsProblem> {
    let refs = spec_refs::parse(text, level);
    let errors = spec_refs::lint(&refs, level);
    if !errors.is_empty() {
        let joined = errors
            .iter()
            .map(ToString::to_string)
            .collect::<Vec<_>>()
            .join("；");
        return Err(RefsProblem::Lint(joined));
    }
    for entry in refs.entries.iter().filter(|entry| entry.target.is_part()) {
        match facts.graph.resolve(&facts.repos, &entry.text) {
            Ok(_) => {}
            Err(RefError::Repo(RepoLookupError::Unknown(name))) => {
                return Err(RefsProblem::UnknownRepo(name));
            }
            Err(reason) => {
                return Err(RefsProblem::Resolve(format!(
                    "[{}] {}：{reason}",
                    entry.no, entry.text
                )));
            }
        }
    }
    Ok(())
}

/// The text and level the references check looks at for an edit, e.g. a step's new body.
/// Example: Replace on a task -> (whole task file, Task).
fn refs_scope<'a>(job: &Job, next: &'a str, node_id: &str) -> Option<(&'a str, Level)> {
    use data::WorkflowAgentTargetKind::{Project, Repo, Step, Task};
    let node = job.node.as_ref()?;
    match (&job.edit, node.kind) {
        (nmk_spec::Edit::AddStep { .. }, _) => {
            Some((nmk_spec::step_body(next, node_id)?, Level::Step))
        }
        (nmk_spec::Edit::Replace { .. }, Step) => {
            Some((nmk_spec::step_body(next, node_id)?, Level::Step))
        }
        (nmk_spec::Edit::Replace { .. }, Task) => Some((next, Level::Task)),
        (nmk_spec::Edit::Replace { .. }, Project) => Some((next, Level::Project)),
        (nmk_spec::Edit::Replace { .. }, Repo) => Some((next, Level::Repo)),
        _ => None,
    }
}

/// Turn a references problem into the command's error; an unknown repository is looked up once
/// more on disk first (design 2.1: scan once, then judge). Example: a repo cloned a minute ago ->
/// a rescan is requested and the caller retries.
async fn refs_error(job: &Job, problem: RefsProblem) -> anyhow::Error {
    match problem {
        RefsProblem::Lint(text) => anyhow::anyhow!("References lint: {text}"),
        RefsProblem::Resolve(text) => anyhow::anyhow!("引用解析失败：{text}"),
        RefsProblem::UnknownRepo(name) => {
            let root = job.workspace.clone();
            let found =
                crate::task::spawn_blocking(move || crate::workspace_repos::discover(&root))
                    .await
                    .map(|repos| repos.by_name(&name).is_ok())
                    .unwrap_or(false);
            if found {
                (job.present)(Presentation::Rescan(job.workspace.clone()));
                anyhow::anyhow!("仓库 {name} 是新发现的：规格树正在重新扫描加载，完成后重试")
            } else {
                anyhow::anyhow!("{}", RepoLookupError::Unknown(name))
            }
        }
    }
}

/// Every file of a commit, e.g. "gsdv-spec/ps/a1b2.p/root.md" (repository-relative).
async fn tree_paths(repo: &Path, commit: &str) -> anyhow::Result<BTreeSet<String>> {
    let names =
        nmk_git::git_raw(repo, &["ls-tree", "-r", "--name-only", "-z", commit], &[]).await?;
    Ok(names
        .split(|byte| *byte == 0)
        .filter_map(|name| std::str::from_utf8(name).ok())
        .filter(|name| !name.is_empty())
        .map(str::to_owned)
        .collect())
}

/// What an edit writes on top of one spec branch commit: checked (scope, IDs, references), not
/// written yet.
enum Composed {
    /// The new text equals the document: nothing to write.
    Unchanged {
        /// The edited node's ID.
        node: String,
    },
    /// New files of a creating edit (Init / AddProject / AddTask).
    Files {
        /// (repository-relative path, bytes) of each new file.
        files: nmk_spec::SpecFiles,
        /// The new node's ID.
        node: String,
        /// Commit message.
        message: String,
    },
    /// One document's new text (Replace / AddStep).
    Document {
        /// Repository-relative document path.
        document: PathBuf,
        /// Its new text.
        text: String,
        /// The edited (or new step's) node ID.
        node: String,
        /// The edit unticked the step's checkbox (its cases changed).
        unticked: bool,
        /// Commit message.
        message: String,
    },
}

/// The head of the job's spec branch, e.g. "3f2a…"; an error names a branch with no commit.
async fn spec_head(job: &Job) -> anyhow::Result<String> {
    nmk_trunk::branch_head(&job.repo, &job.branch)
        .await?
        .ok_or_else(|| {
            anyhow::anyhow!(
                "{} 的规格分支 {} 还不存在（仓库没有提交？）",
                job.repo_name,
                job.branch
            )
        })
}

/// Apply the job's edit to spec branch commit `old` with `overlay` (files earlier queued drafts
/// write) laid over it, in memory, with every check a commit makes; a created node takes the
/// job's preset ID when it has one. Example: a Replace whose old text is not in the document ->
/// Err; AddTask -> Files with the new task file; AddStep into a task file only in the overlay
/// -> Document of that file with the step.
async fn compose(job: &Job, old: &str, overlay: &Overlay) -> anyhow::Result<Composed> {
    let mut paths = tree_paths(&job.repo, old).await?;
    paths.extend(overlay.keys().cloned());
    let preset = job.preset.as_deref();
    if job.edit.creates() {
        let parent = job.node.as_ref().map(|node| node.repo_document.as_path());
        let (files, node) = nmk_spec::create(&job.edit, parent, &job.ids, &paths, preset)?;
        let body = match &job.edit {
            nmk_spec::Edit::Init { body }
            | nmk_spec::Edit::AddProject { body, .. }
            | nmk_spec::Edit::AddTask { body, .. } => body.as_str(),
            _ => "",
        };
        let level = match &job.edit {
            nmk_spec::Edit::Init { .. } => Level::Repo,
            nmk_spec::Edit::AddProject { .. } => Level::Project,
            _ => Level::Task,
        };
        if let Err(problem) = check_refs(body, level, &job.facts) {
            return Err(refs_error(job, problem).await);
        }
        let message = format!(
            "spec({node}): {}",
            job.edit.summary().chars().take(100).collect::<String>()
        );
        return Ok(Composed::Files {
            files,
            node,
            message,
        });
    }
    let target = job
        .node
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("unknown requirement"))?;
    let document = target.repo_document.clone();
    let document_arg = document
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))?;
    let raw = match overlay.get(document_arg) {
        Some(bytes) => bytes.clone(),
        None => {
            nmk_git::git_raw(&job.repo, &["show", &format!("{old}:{document_arg}")], &[]).await?
        }
    };
    let text = String::from_utf8(raw)?;
    let (next, node, unticked) = nmk_spec::edit(
        &text,
        target,
        &job.edit,
        &job.ids,
        &paths,
        &job.repo_steps,
        preset,
    )?;
    if next == text {
        return Ok(Composed::Unchanged { node });
    }
    if let Some((scope, level)) = refs_scope(job, &next, &node)
        && let Err(problem) = check_refs(scope, level, &job.facts)
    {
        return Err(refs_error(job, problem).await);
    }
    // The commit names the node by its title, not the fragment's first line (O-28); a new step
    // is named by its own title, not its task's.
    let subject = match &job.edit {
        nmk_spec::Edit::AddStep { title, .. } => title.as_str(),
        _ => target.label.as_str(),
    };
    let message = format!(
        "spec({node}): {}",
        subject.trim().chars().take(100).collect::<String>()
    );
    Ok(Composed::Document {
        document,
        text: next,
        node,
        unticked,
        message,
    })
}

/// Check a spec command against the head of its spec branch without writing it, as the draft
/// of an N the user has not typed into: `done` should not be surprised by what can be seen now.
/// `earlier` are the jobs of the N's spec drafts queued before it in the same repository, laid
/// over the head first in run order (a task they create can take a step). Returns the node it
/// creates, under the ID `done` will commit it with.
/// Example: add-step into a task an earlier add-task draft creates -> Some({id: "e5f6a7"});
/// old text not in the step -> Err("…"); the new text equals the document -> Err.
pub(super) async fn preview(
    earlier: &[Job],
    job: &Job,
) -> anyhow::Result<Option<crate::nmk_draft::Created>> {
    let old = spec_head(job).await?;
    let mut overlay = Overlay::new();
    for queued in earlier {
        match compose(queued, &old, &overlay).await {
            Ok(Composed::Files { files, .. }) => overlay.extend(files),
            Ok(Composed::Document { document, text, .. }) => {
                overlay.insert(document.display().to_string(), text.into_bytes());
            }
            Ok(Composed::Unchanged { .. }) => {}
            Err(error) => anyhow::bail!(
                "an earlier pending spec draft of yours no longer applies ({error:#}); discard or redraft it first"
            ),
        }
    }
    let created = |id: String, file: Option<String>| crate::nmk_draft::Created { id, file };
    match compose(job, &old, &overlay).await? {
        Composed::Unchanged { .. } => {
            anyhow::bail!("the new text is already the document's: nothing to change")
        }
        Composed::Files { files, node, .. } => Ok(Some(created(
            node,
            files.first().map(|(path, _)| path.clone()),
        ))),
        Composed::Document { node, .. } => {
            Ok(matches!(job.edit, nmk_spec::Edit::AddStep { .. }).then(|| created(node, None)))
        }
    }
}

/// Update one document (or create files) on the repository's spec branch, e.g. return the
/// commit and the generated step ID. The repository directory may be on any branch.
async fn commit(job: Job) -> anyhow::Result<serde_json::Value> {
    for _ in 0..4 {
        let old = spec_head(&job).await?;
        let (new, node, unticked, created) = match compose(&job, &old, &Overlay::new()).await? {
            Composed::Unchanged { node } => return Ok(json!({"node": node, "changed": false})),
            Composed::Files {
                files,
                node,
                message,
            } => {
                let created = files
                    .iter()
                    .map(|(path, _)| path.clone())
                    .collect::<Vec<_>>();
                let new = spec_source::commit_files(&job.repo, &old, &files, &message).await?;
                (new, node, false, created)
            }
            Composed::Document {
                document,
                text,
                node,
                unticked,
                message,
            } => {
                let new = nmk_trunk::commit_document(
                    &job.repo,
                    &old,
                    &document,
                    text.into_bytes(),
                    &message,
                )
                .await?;
                (new, node, unticked, vec![document.display().to_string()])
            }
        };
        match nmk_trunk::advance(&job.repo, &job.branch, &old, &new).await? {
            nmk_trunk::Advanced::Done => {
                // The checkout follows the spec branch; the next load creates it if it is new.
                if let Some(checkout) = &job.checkout
                    && (job.declares || checkout.current().await.is_some())
                    && let Err(error) = spec_source::sync(&job.repo, checkout, &job.branch).await
                {
                    log::warn!("spec checkout sync after {new} failed: {error:#}");
                }
                (job.present)(Presentation::Refresh(job.workspace.clone()));
                let mut reply = json!({
                    "node": node, "commit": new, "unticked": unticked,
                    "repo": job.repo_name, "repo_rel": job.rel, "branch": job.branch, "paths": created,
                });
                if let Some(spec_id) = created_spec_id(&job, &node) {
                    reply["spec_id"] = json!(spec_id);
                }
                if let Some(note) = &job.in_development {
                    reply["note"] = json!(note);
                }
                return Ok(reply);
            }
            nmk_trunk::Advanced::Overlap(paths) => anyhow::bail!(
                "uncommitted edits in {} block this spec update: {}",
                job.repo.display(),
                paths.join(", ")
            ),
            nmk_trunk::Advanced::Held(path) => {
                anyhow::bail!("{} 在 {} 检出", job.branch, path.display())
            }
            nmk_trunk::Advanced::Moved(_) => continue,
        }
    }
    anyhow::bail!("{} kept moving while updating the requirement", job.branch)
}

/// A user-authorized development submission whose committed cases must be checked.
pub struct SubmitJob {
    /// Workspace holding the requirements.
    pub workspace: PathBuf,
    /// Source N that opened the request.
    pub actor: String,
    /// Caller capability revalidated after the asynchronous read.
    pub token: String,
    /// User's development instructions.
    pub text: String,
    /// Source step and its Markdown path.
    pub node: NmkRequirement,
    /// Absolute path of the step's repository, e.g. /w/svc/a.
    pub repo: PathBuf,
    /// The repository's spec branch, e.g. `main`.
    pub branch: String,
    /// The plain agent that asked (2.11), when the step's N is not the caller; its `ok` turn
    /// is checked again after the read instead of the N's capability.
    pub agent: Option<String>,
}

/// Completion of the background requirement read.
pub struct SubmitChecked {
    /// Request with its source and authorization.
    job: SubmitJob,
    /// Verification status against the committed document.
    outcome: Result<(), String>,
    /// Socket response sent after checking live state.
    reply: tokio::sync::oneshot::Sender<Reply>,
}

impl std::fmt::Debug for SubmitChecked {
    /// Show the source step without printing the socket capability.
    fn fmt(&self, fmt: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        fmt.debug_struct("SubmitChecked")
            .field("actor", &self.job.actor)
            .field("outcome", &self.outcome)
            .finish()
    }
}

/// Reject a step with no accepted case declarations before development is queued: read
/// `refs/heads/<branch>:<repo_document>` in the step's repository `repo`.
/// Example: step marjie whose document has one `#### … case` -> Ok; none -> Err.
pub(super) async fn check_cases(
    repo: &Path,
    branch: &str,
    node: &NmkRequirement,
) -> anyhow::Result<()> {
    let name = node
        .repo_document
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("document path is not UTF-8"))?;
    let tree = format!("refs/heads/{branch}:{name}");
    let text = String::from_utf8(nmk_git::git_raw(repo, &["show", &tree], &[]).await?)?;
    let step = node.id.rsplit('-').next().unwrap_or(&node.id);
    if nmk_spec::cases(&text, step)?.is_empty() {
        anyhow::bail!("step {step} has no committed verification cases; add them with spec edit");
    }
    Ok(())
}
impl WorkspaceRuntime {
    /// A node named by a spec command: its N ID, `仓库名`, `仓库名#pppp`, `仓库名#pppp/tttt` or a
    /// step reference; also a node the caller's queued drafts will create (`planned`, named the
    /// same ways). An unknown repository asks the frontend for one rescan (design 2.1).
    /// Example: "zettos-task#a1b2/c3d4" -> that task's requirement; the same task drafted by an
    /// earlier add-task of the caller -> its planned requirement.
    fn nmk_spec_target(
        &self,
        index: usize,
        text: &str,
        planned: &[NmkRequirement],
    ) -> Result<NmkRequirement, String> {
        if let Some(node) = crate::nmk_draft::planned_named(planned, text) {
            return Ok(node.clone());
        }
        let nodes = self.nmk_requirements(index);
        if let Some(node) = nodes.iter().find(|node| node.id == text) {
            return Ok(node.clone());
        }
        let facts = self.nmk_facts(index);
        let unknown = |name: String| {
            (self.present)(Presentation::Rescan(self.slots[index].data.path.clone()));
            format!("工作区里没有仓库 {name}：已重新扫描仓库，扫描完成后重试")
        };
        let spec_id = if text.contains('#') {
            match facts.graph.resolve(&facts.repos, text) {
                Ok(at) => facts.graph.nodes[at].id.clone(),
                Err(RefError::Repo(RepoLookupError::Unknown(name))) => return Err(unknown(name)),
                Err(error) => return Err(format!("{text}：{error}")),
            }
        } else {
            match facts.repos.by_name(text) {
                Ok(repo) => crate::spec_graph::repo_prefix(&facts.repos, &repo.name, &repo.rel),
                Err(RepoLookupError::Unknown(name)) => return Err(unknown(name)),
                Err(error) => return Err(error.to_string()),
            }
        };
        nodes
            .iter()
            .find(|node| node.spec_id == spec_id)
            .cloned()
            .ok_or_else(|| format!("{text} 没有对应的节点（仓库还没有规格？）"))
    }

    /// Resolve the caller's authorized target and capture a background job (design 2.12, G14=b):
    /// any N keeps its scope (Replace its own node, AddStep in its task); the workspace N creates
    /// (Init / AddProject / AddTask / AddStep, any repository) and edits only what it created and
    /// still owns (`NmkState::ws_owns`); an ordinary agent only adds steps. `planned` are the
    /// nodes the caller's queued drafts will create: it may name them and owns them.
    /// Example: (Node("n-ws"), "zettos-build", Init) -> a job on zettos-build's spec branch;
    /// (Node("n-ws"), a task its add-task draft creates, AddStep) -> a job adding into it.
    pub(super) fn nmk_spec_job(
        &self,
        index: usize,
        actor: SpecActor<'_>,
        target: &str,
        edit: nmk_spec::Edit,
        planned: &[NmkRequirement],
    ) -> Result<Job, String> {
        use data::WorkflowAgentTargetKind::{Project, Repo, Step, Task};
        use nmk_spec::Edit;
        let facts = self.nmk_facts(index);
        // (node, repository relative path)
        let (node, rel): (Option<NmkRequirement>, PathBuf) = match actor {
            SpecActor::Node(id) if id == WORKSPACE_N => match &edit {
                Edit::Replace { new, .. } => {
                    let node = self.nmk_spec_target(index, target, planned)?;
                    // One exception to "only create": a repository with no default branch yet
                    // gets its first `目标分支：` declaration (otherwise nothing can be written
                    // there, by any N), e.g. seven local-only repositories at once.
                    let bootstrap = node.kind == Repo
                        && self.nmk_spec_branch(index, &node.repo).is_err()
                        && declared_branch(new).is_some();
                    // G14=b: a node it created, not handed off and without any change yet.
                    let owned = self.slots[index].data.nmk.ws_owns(&node.spec_id)
                        || planned.iter().any(|mine| mine.id == node.id);
                    if !bootstrap && !owned {
                        return Err(format!(
                            "工作区 N 只能修改自己新建、尚未交接且还没有变更的节点：修改 {target} 交给 {}",
                            node.id
                        ));
                    }
                    let rel = node.repo.clone();
                    (Some(node), rel)
                }
                Edit::Init { .. } => {
                    let repo = facts.repos.by_name(target).map_err(|error| match error {
                        RepoLookupError::Unknown(_) => {
                            (self.present)(Presentation::Rescan(
                                self.slots[index].data.path.clone(),
                            ));
                            format!("{error}：已重新扫描仓库，扫描完成后重试")
                        }
                        other => other.to_string(),
                    })?;
                    (None, repo.rel.clone())
                }
                Edit::AddProject { .. } | Edit::AddTask { .. } | Edit::AddStep { .. } => {
                    let node = self.nmk_spec_target(index, target, planned)?;
                    let wanted = match &edit {
                        Edit::AddProject { .. } => Repo,
                        Edit::AddTask { .. } => Project,
                        _ => Task,
                    };
                    if node.kind != wanted {
                        return Err(format!("{target} 不是 {wanted:?}：检查目标写法"));
                    }
                    let rel = node.repo.clone();
                    (Some(node), rel)
                }
            },
            SpecActor::Node(id) => {
                let nodes = self.nmk_requirements(index);
                let own = nodes
                    .iter()
                    .find(|node| node.id == id)
                    .ok_or("only an N may edit requirements")?;
                let authorized = match &edit {
                    Edit::Replace { .. } => &own.id,
                    Edit::AddStep { .. } => own
                        .parent
                        .as_ref()
                        .filter(|_| own.kind == Step)
                        .unwrap_or(&own.id),
                    Edit::Init { .. } | Edit::AddProject { .. } | Edit::AddTask { .. } => {
                        return Err("只有工作区 N 新建仓库规格、project 与 task：`gsdv nmk request n-ws TEXT` 写清要建什么、为什么".into());
                    }
                };
                let node = nodes
                    .iter()
                    .find(|node| &node.id == authorized)
                    .cloned()
                    .ok_or("unknown requirement")?;
                // `仓库名#stepid` (or any other spelling) of the authorized node is that node,
                // not a scope violation (O-36).
                let same = target == authorized
                    || authorized.rsplit('-').next() == Some(target)
                    || target == node.spec_id
                    || self
                        .nmk_spec_target(index, target, planned)
                        .is_ok_and(|named| &named.id == authorized);
                if !same {
                    return Err(format!(
                        "spec edit is outside your requirement scope: you may change {} (and add steps to your task); ask the N of another node with `gsdv nmk request NODE TEXT`",
                        node.spec_id
                    ));
                }
                let rel = node.repo.clone();
                (Some(node), rel)
            }
            SpecActor::Agent => {
                if !matches!(edit, Edit::AddStep { .. }) {
                    return Err("an agent may only add steps".into());
                }
                let node = self.nmk_spec_target(index, target, planned)?;
                if node.kind != Task {
                    return Err(format!("{target} 不是 task"));
                }
                let rel = node.repo.clone();
                (Some(node), rel)
            }
        };
        let repo = facts
            .repos
            .by_rel(&rel)
            .cloned()
            .ok_or_else(|| format!("{} 不在任何 git 仓库里", rel.display()))?;
        // A root.md text that declares `目标分支：X` names where it is written: the commit goes
        // to X, which is the spec branch from then on. This is how a local-only repository (no
        // origin/HEAD) gets its default branch, with its first spec (Init) or later (Replace).
        let declared = match (&edit, node.as_ref().map(|node| node.kind)) {
            (Edit::Init { body }, _) => declared_branch(body),
            (Edit::Replace { new, .. }, Some(Repo)) => declared_branch(new),
            _ => None,
        };
        let declares = declared.is_some();
        let branch = match declared {
            Some(branch) => branch,
            None => self.nmk_spec_branch(index, &rel)?,
        };
        let workspace = &self.slots[index].data;
        let state = &workspace.nmk;
        let ids = state
            .changes
            .keys()
            .chain(state.decisions.keys())
            .chain(state.manager_questions.keys())
            .chain(state.workers.keys())
            .chain(state.managers.keys())
            .cloned()
            .collect();
        let repo_steps = facts
            .graph
            .nodes
            .iter()
            .filter(|node| node.kind == crate::spec_graph::NodeKind::Step && node.repo == rel)
            .filter_map(|node| node.id.rsplit('/').next().map(str::to_owned))
            // Steps the caller's queued drafts will add take their IDs too.
            .chain(
                planned
                    .iter()
                    .filter(|node| node.kind == Step && node.repo == rel)
                    .filter_map(|node| node.spec_id.rsplit('/').next().map(str::to_owned)),
            )
            .collect();
        // Only a Replace changes text a K may be working from (O-54).
        let in_development = match (&edit, node.as_ref()) {
            (Edit::Replace { .. }, Some(node)) => self.nmk_spec_edit_note(index, node),
            _ => None,
        };
        Ok(Job {
            in_development,
            workspace: workspace.path.clone(),
            repo: self.nmk_repo_path(index, &rel),
            rel,
            preset: None,
            repo_name: repo.name.clone(),
            prefix: crate::spec_graph::repo_prefix(&facts.repos, &repo.name, &repo.rel),
            branch,
            checkout: crate::nmk_worktree::workspace_dir(&workspace.path)
                .map(|dir| spec_source::Checkout::of(&dir, &repo)),
            declares,
            node,
            ids,
            repo_steps,
            facts,
            edit,
            present: self.present.clone(),
        })
    }

    /// Commit a scoped edit in the background, journal it and return its commit to the caller.
    /// Example: an edit that changes a ticked step's cases -> `cmd`, `spec` and `spec_untick` rows.
    pub(super) fn nmk_execute_spec(
        &self,
        job: Job,
        journal: Option<(PathBuf, String, serde_json::Value)>,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        use crate::nmk_journal::{NmkEvent, record};
        let tx = self.app_event_tx.clone();
        let workspace = job.workspace.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let result = commit(job).await.map_err(|error| format!("{error:#}"));
            // Only an N owns what it creates (an ordinary agent's step is its N's at once).
            let creator = journal
                .as_ref()
                .map(|(_, agent, _)| agent.clone())
                .filter(|agent| {
                    crate::nmk_model::NmkRole::of(agent) == Some(crate::nmk_model::NmkRole::N)
                });
            if let Some((path, agent, command)) = journal {
                record(
                    &path,
                    NmkEvent::Cmd,
                    json!({"agent": agent, "command": command, "ok": result.is_ok(),
                        "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
                );
                if let Ok(done) = &result
                    && done.get("commit").is_some()
                {
                    let row =
                        json!({"agent": agent, "node": done["node"], "commit": done["commit"]});
                    record(&path, NmkEvent::Spec, row.clone());
                    if done["unticked"] == true {
                        record(&path, NmkEvent::SpecUntick, row);
                    }
                }
            }
            // A new node: the reply waits in the drain until a load shows it (O-56); the
            // workspace N's handoff words a node it created differently from an existing one.
            match result {
                Ok(value) if value["spec_id"].is_string() => {
                    let spec_id = value["spec_id"].as_str().unwrap_or_default().to_owned();
                    (tx)(RuntimeEvent::SpecCreated(Box::new(SpecCreated {
                        workspace,
                        spec_id,
                        creator,
                        value,
                        reply,
                    })));
                }
                result => {
                    let _ = reply.send(result);
                }
            }
        });
    }

    /// The spec command of an N the user has not typed into: check it against the spec branch
    /// in the background ([`preview`]); the drain then stores it as the N's draft for `done`
    /// ([`Self::nmk_spec_drafted`]). `earlier` are the jobs of the N's spec drafts queued before
    /// it in the same repository (checked on top of them). `named` is the node as the N wrote
    /// it, kept for `init` (no node yet). Example: unattended n-f `spec edit ffffff` ->
    /// {"pending": true, "draft": "改规格 Foxtrot：「…」→「…」"}, nothing committed.
    pub(super) fn nmk_draft_spec(
        &self,
        earlier: Vec<Job>,
        job: Job,
        (actor, for_user): (&str, String),
        named: &str,
        journal: Option<(PathBuf, String, serde_json::Value)>,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
        let actor = actor.to_owned();
        let target = job
            .node
            .as_ref()
            .map_or_else(|| named.to_owned(), |node| node.id.clone());
        crate::task::spawn_on(&self.background_runtime, async move {
            let outcome = preview(&earlier, &job)
                .await
                .map_err(|error| format!("{error:#}"));
            (tx)(RuntimeEvent::SpecDrafted(Box::new(SpecDrafted {
                workspace: job.workspace,
                actor,
                target,
                edit: job.edit,
                outcome,
                journal,
                reply,
                for_user,
            })));
        });
    }

    /// A checked spec command of an unattended N: draft it (or say why `done` could not apply
    /// it), journal the command and answer the N.
    /// Example: old text found -> draft 「改规格 Foxtrot：…」; old text missing -> Err(…).
    pub(super) fn nmk_spec_drafted(&mut self, drafted: SpecDrafted) {
        let SpecDrafted {
            workspace,
            actor,
            target,
            edit,
            outcome,
            journal,
            reply,
            for_user,
        } = drafted;
        let result = outcome.and_then(|created| {
            let index = self
                .slot_index_by_path(&workspace)
                .ok_or("the workspace is closed")?;
            let node = created.as_ref().map(|created| created.id.clone());
            let mut reply = self.nmk_draft(
                index,
                &actor,
                Action::Spec {
                    target,
                    edit,
                    created,
                },
                Some(&for_user),
            )?;
            // The IDs the new node will have, so later drafts can name it now, e.g. created
            // "c3d4", spec_id "orbit#p001/c3d4", node "n-…-p001-c3d4".
            if let Some(node) = node {
                let suffix = format!("-{node}");
                let planned = crate::nmk_draft::planned(
                    &self.slots[index].data.nmk,
                    &actor,
                    self.nmk_requirements(index),
                );
                if let Some(found) = planned.iter().rev().find(|p| p.id.ends_with(&suffix)) {
                    reply["spec_id"] = json!(found.spec_id);
                    reply["node"] = json!(found.id);
                }
                reply["created"] = json!(node);
            }
            Ok(reply)
        });
        if let Some((path, agent, command)) = journal {
            crate::nmk_journal::record(
                &path,
                crate::nmk_journal::NmkEvent::Cmd,
                json!({"agent": agent, "command": command, "ok": result.is_ok(),
                    "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
            );
        }
        let _ = reply.send(result);
    }

    /// A creating spec edit committed (O-56): record which N made the node (G14=b, O-65: the
    /// only writer of `NmkState::created`), then hold the reply until the installed load has
    /// the commit ([`Self::nmk_release_spec_replies`]): the same judgement as a `done` waiting
    /// for its spec commit ([`load_check::loaded`]). No polling and no load counting: loads
    /// are what wake it, and the commit's own refresh always brings one that read it.
    /// Example: n-ws add-task bftc at 00:17:11 -> reply sent with the reload that has bftc, so
    /// its add-step at 00:17:13 resolves `orbit-api#cmyr/bftc`.
    pub(super) fn nmk_spec_created(&mut self, created: SpecCreated) {
        let SpecCreated {
            workspace,
            spec_id,
            creator,
            value,
            reply,
        } = created;
        let Some(index) = self.slot_index_by_path(&workspace) else {
            let _ = reply.send(Ok(value));
            return;
        };
        if let Some(creator) = creator {
            self.slots[index]
                .data
                .nmk
                .created
                .insert(spec_id.clone(), creator);
            self.mark_workspace_store_dirty();
        }
        let repo = PathBuf::from(value["repo_rel"].as_str().unwrap_or_default());
        let commit = value["commit"].as_str().unwrap_or_default().to_owned();
        let Some(view) = self.nmk_view_entry(&workspace) else {
            let _ = reply.send(Ok(value));
            return;
        };
        view.spec_replies.push(SpecReplyWait {
            spec_id,
            value,
            reply,
            repo,
            commit,
            checking: false,
        });
        self.nmk_release_spec_replies(&workspace);
    }

    /// Send the held replies the installed load answers: its node shows -> plain reply; the
    /// load has the commit but not the node, could not read the repository, or does not list
    /// it -> reply with a note naming why (and a WARN); an older head -> git tells
    /// ([`load_check`], answer in [`Self::nmk_spec_reply_checked`]); no spec yet -> wait.
    /// Called when a load is installed and when a reply is held.
    /// Example: add-task bftc held, the reload has bftc -> its reply goes out now; the reload
    /// could not sync -> the reply says 「…could not read …: 规格检出同步失败…」.
    pub(super) fn nmk_release_spec_replies(&mut self, path: &Path) {
        let Some(index) = self.slot_index_by_path(path) else {
            return;
        };
        let Some(view) = self.nmk_view_mut(path) else {
            return;
        };
        let facts = view.facts.clone();
        let mut checks = Vec::new();
        for mut wait in std::mem::take(&mut view.spec_replies) {
            let why = if view.shows_spec(&wait.spec_id) {
                None
            } else {
                let name = wait.repo.display().to_string();
                match load_check::loaded(&facts, &wait.repo, &wait.commit) {
                    Loaded::NotYet => {
                        view.spec_replies.push(wait);
                        continue;
                    }
                    Loaded::Compare(head) => {
                        if !wait.checking {
                            wait.checking = true;
                            checks.push((
                                wait.spec_id.clone(),
                                wait.repo.clone(),
                                wait.commit.clone(),
                                head,
                            ));
                        }
                        view.spec_replies.push(wait);
                        continue;
                    }
                    Loaded::Has => Some(format!(
                        "the latest load read {name} at {} without it",
                        facts
                            .spec_heads
                            .get(&wait.repo)
                            .map_or("its directory", String::as_str)
                    )),
                    Loaded::Unread(reason) => Some(format!(
                        "the latest load could not read {name}'s spec branch: {reason}"
                    )),
                    Loaded::Missing => {
                        Some(format!("the latest load does not list repository {name}"))
                    }
                }
            };
            send_held(path, wait, why);
        }
        for (spec_id, repo, commit, head) in checks {
            self.nmk_check_load(index, LoadWaiter::Reply(spec_id), &repo, commit, head);
        }
    }

    /// A held reply's git check of the loaded head finished: the load has the commit (or the
    /// branch was rewritten, or git could not tell) -> reply, with a note unless the node
    /// shows; older -> judge the current load again when one came meanwhile, else wait.
    /// Example: head c1 older than commit c2, no newer load yet -> keeps waiting.
    pub(super) fn nmk_spec_reply_checked(&mut self, checked: LoadChecked) {
        let LoadChecked {
            workspace,
            waiter,
            commit,
            head,
            verdict,
        } = checked;
        let LoadWaiter::Reply(spec_id) = waiter else {
            return;
        };
        let Some(view) = self.nmk_view_mut(&workspace) else {
            return;
        };
        let Some(at) = view
            .spec_replies
            .iter()
            .position(|wait| wait.spec_id == spec_id && wait.commit == commit)
        else {
            return;
        };
        view.spec_replies[at].checking = false;
        let repo = view.spec_replies[at].repo.clone();
        let why = match verdict {
            Ok(LoadVerdict::Older) => {
                if view.facts.spec_heads.get(&repo) != Some(&head) {
                    self.nmk_release_spec_replies(&workspace);
                }
                return;
            }
            Ok(LoadVerdict::Has) => {
                format!(
                    "the latest load read {} at {head} without it",
                    repo.display()
                )
            }
            Ok(LoadVerdict::Rewritten) => format!(
                "the loaded head {head} of {} does not contain it (the branch was rewritten after the commit)",
                repo.display()
            ),
            Err(error) => {
                format!("could not tell whether the loaded head {head} contains it: {error}")
            }
        };
        let wait = view.spec_replies.remove(at);
        let shown = view.shows_spec(&wait.spec_id);
        send_held(&workspace, wait, (!shown).then_some(why));
    }

    /// Check the committed case declarations without blocking the workspace UI.
    pub(super) fn nmk_check_submission(
        &self,
        job: SubmitJob,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        let tx = self.app_event_tx.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let outcome = check_cases(&job.repo, &job.branch, &job.node)
                .await
                .map_err(|error| format!("{error:#}"));
            (tx)(RuntimeEvent::SubmitChecked(Box::new(SubmitChecked {
                job,
                outcome,
                reply,
            })));
        });
    }

    /// Complete a checked submission only while its authenticated N and workspace are active.
    pub(super) fn nmk_submit_checked(&mut self, checked: SubmitChecked) {
        use crate::nmk_model::NmkTaskKind;
        let SubmitChecked {
            job,
            outcome,
            reply,
        } = checked;
        let result = outcome.and_then(|()| {
            let index = match &job.agent {
                Some(agent) => self.spec_agent_authorize(&job.workspace, agent, &job.token)?,
                None => self.nmk_validate_caller(&job.workspace, &job.actor, &job.token)?,
            };
            if *self.workspace_store_paused.borrow()
                || self.slots[index].data.nmk.environment_pause.is_some()
            {
                return Err("NMK is paused".into());
            }
            match &job.agent {
                Some(_) => self.spec_agent_submit(index, &job.node, &job.text),
                None => self.nmk_submit(
                    index,
                    &job.actor,
                    NmkTaskKind::Development,
                    &job.text,
                    false,
                ),
            }
        });
        crate::nmk_journal::record(
            &job.workspace,
            crate::nmk_journal::NmkEvent::Cmd,
            json!({"agent": job.actor, "command": {"op": "submit", "kind": "development", "text": job.text},
                "ok": result.is_ok(), "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
    }
}

/// Send a held reply; `why` (the load does not show the node) becomes its note and a WARN.
/// Example: (w, add-task bftc, None) -> plain reply; Some("the latest load could not read …")
/// -> reply with `note` "orbit-api#cmyr/bftc is committed on main (…) but the latest load …".
fn send_held(path: &Path, mut wait: SpecReplyWait, why: Option<String>) {
    if let Some(why) = why {
        let note = unloaded_note(&wait.spec_id, &wait.value, &why);
        log::warn!("spec reply {}: {note}", path.display());
        wait.value["note"] = json!(note);
    }
    let _ = wait.reply.send(Ok(wait.value));
}
