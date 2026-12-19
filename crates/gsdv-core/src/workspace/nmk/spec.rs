//! Apply scoped requirement changes on each repository's spec branch (NMK multi-repo 3.3).
//!
//! A spec command writes the node's repository (`node.repo`) on its spec branch, never a
//! working tree: `commit_document` / `spec_source::commit_files` + `nmk_trunk::advance`, then the
//! repository's spec checkout follows and the workflow tree reloads.

use super::load_check::{self, LoadChecked, LoadVerdict, Loaded};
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
    /// Any N (the workspace N or an intent's N): every spec command on any node.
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
    /// Repository name used in messages, e.g. `zettos-task`.
    repo_name: String,
    /// The repository's reference prefix in the graph, e.g. `zettos-task`.
    prefix: String,
    /// The repository's spec branch, e.g. `main`.
    branch: String,
    /// The repository's spec checkout, synced after a commit when it exists.
    checkout: Option<spec_source::Checkout>,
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
    /// Changes of the edited node (or below it) in development, told to N with the commit:
    /// when their K reads the edit, and when an amend is due instead.
    in_development: Option<String>,
    /// Open changes on a dropped node (or below it), cancelled once the drop committed, e.g.
    /// ["c9"].
    drops: Vec<String>,
    /// Frontend requests: reload the tree after a commit, rescan on an unknown repository.
    present: Arc<dyn Fn(Presentation) + Send + Sync>,
    /// The N's `--why` for the document change feed, checked; None for a plain agent.
    why: Option<String>,
    /// What the feed row names: the edited node's title, the new node's name or title, or the
    /// repository of `init`, e.g. "导出按钮".
    label: String,
}

/// A spec edit that committed, handed to the drain: it records the N's feed row, and holds the
/// reply until a load has the commit (O-56).
pub struct SpecCommitted {
    /// Workspace holding the edited repository.
    pub(super) workspace: PathBuf,
    /// Graph ID of the node it created, e.g. `orbit-api#cmyr/bftc`; None for an edit.
    spec_id: Option<String>,
    /// The N that made it, e.g. "n-ws"; None for an ordinary agent.
    creator: Option<String>,
    /// The workspace N's commit, as what the intent's N that owns the node is told once the
    /// load has it ([`Takeover`]); empty for any other N.
    takeover: Vec<Takeover>,
    /// The commit's reply to its caller.
    value: serde_json::Value,
    /// The caller waiting for that reply.
    reply: tokio::sync::oneshot::Sender<Reply>,
    /// The N's row for the document change feed; None for a plain agent.
    row: Option<crate::nmk_doc_change::NewDocChange>,
    /// A fact written into a node, as (its N ID, the fact): the Ks working below it are told at
    /// once, e.g. ("n-shop-p1x2-t3k4", "测试机：lab-b").
    fact: Option<(String, String)>,
    /// Open changes of the dropped node, cancelled now.
    drops: Vec<String>,
}

/// A held reply of a spec edit: sent once the installed load has the commit (and shows the new
/// node of a creating edit), or once it could not read the repository (then with a note naming
/// why; [`load_check::loaded`] decides). Example: add-task bftc -> held until the reload that
/// has `orbit-api#cmyr/bftc`, so the next `add-step orbit-api#cmyr/bftc` finds it; a `spec
/// edit` -> held until the reload has its commit, so an `amend` right after snapshots it.
pub struct SpecReplyWait {
    /// Graph ID of the node it created; None for an edit.
    spec_id: Option<String>,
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
    /// What the intent's N that owns a node the workspace N wrote is told once the load has
    /// the commit (it knows the node's intent then).
    takeover: Vec<Takeover>,
}

/// One node the workspace N wrote: which, and its words for the owner it may have now.
/// Example: {spec_id: "shop#p1/t1/a1b2c3", text: "导出按钮（shop#p1/t1/a1b2c3）：导出只保留 CSV", created: true}.
#[derive(Debug, Clone)]
pub(super) struct Takeover {
    /// Graph ID of the node, e.g. "shop#p1/t1/a1b2c3".
    spec_id: String,
    /// The note: node label and graph ID, then the `--why`.
    text: String,
    /// The commit created the node.
    created: bool,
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
pub(super) async fn tree_paths(repo: &Path, commit: &str) -> anyhow::Result<BTreeSet<String>> {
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
    /// Files a creating edit writes (Init / AddProject / AddTask / Scaffold) or a drop removes.
    Files {
        /// (repository-relative path, bytes) of each new or rewritten file.
        files: nmk_spec::SpecFiles,
        /// Repository-relative files the edit deletes, e.g. a dropped task file.
        removed: Vec<String>,
        /// The new node's ID.
        node: String,
        /// Graph IDs below the repository prefix of every node a scaffold made, the step last,
        /// e.g. ["", "pppp", "pppp/tttt", "pppp/tttt/ssssss"] ("" is the repository itself).
        created: Vec<String>,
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
        /// A fact's old line with the same key, e.g. Some("测试机：lab-a").
        replaced: Option<String>,
        /// The lines a fact left in its section when it replaced none, e.g. ["测试机：lab-a"].
        kept: Vec<String>,
        /// Commit message.
        message: String,
    },
}

/// Text of `path` at `commit`, "" when it is not there, e.g. a file a scaffold creates.
pub(super) async fn blob(repo: &Path, commit: &str, path: &str) -> String {
    nmk_git::git_raw(repo, &["show", &format!("{commit}:{path}")], &[])
        .await
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
        .unwrap_or_default()
}

/// What a commit did to the documents: characters added (whitespace not counted) and step
/// headings added, over (old text, new text) pairs. Example: [("", "## [ ]a1b2c3 x\n正文")] ->
/// (13, 1).
fn growth(pairs: &[(String, String)]) -> (i64, i64) {
    use crate::nmk_doc_change::chars;
    let steps = |text: &str| {
        text.lines()
            .filter(|line| crate::workflow::is_step_heading(line))
            .count() as i64
    };
    pairs.iter().fold((0, 0), |(added, stepped), (old, new)| {
        (
            added + chars(new) - chars(old),
            stepped + steps(new) - steps(old),
        )
    })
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

/// Apply the job's edit to spec branch commit `old` in memory, with every check a commit
/// makes. Example: a Replace whose old text is not in the document -> Err; AddTask -> Files
/// with the new task file; Drop of a task -> Files removing it.
async fn compose(job: &Job, old: &str) -> anyhow::Result<Composed> {
    let paths = tree_paths(&job.repo, old).await?;
    if job.edit.creates() {
        let parent = job.node.as_ref().map(|node| node.repo_document.as_path());
        let (files, node) = nmk_spec::create(&job.edit, parent, &job.ids, &paths)?;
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
            removed: Vec::new(),
            node,
            created: Vec::new(),
            message,
        });
    }
    if let nmk_spec::Edit::Scaffold { name, title, .. } = &job.edit {
        // An existing scaffold task (an earlier step for the same coordination node) is read here.
        let suffix = format!(".task-{name}.md");
        let mut tasks = BTreeMap::new();
        for path in paths.iter().filter(|path| path.ends_with(&suffix)) {
            tasks.insert(path.clone(), blob(&job.repo, old, path).await);
        }
        let (files, step) =
            nmk_spec::scaffold(&job.edit, &paths, &job.ids, &job.repo_steps, |path| {
                tasks.get(path).cloned()
            })?;
        let created = scaffold_ids(&files, &paths, &step);
        let message = format!(
            "spec({step}): {}",
            title.trim().chars().take(100).collect::<String>()
        );
        return Ok(Composed::Files {
            files,
            removed: Vec::new(),
            node: step,
            created,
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
    let id = target
        .id
        .rsplit('-')
        .next()
        .unwrap_or(&target.id)
        .to_owned();
    // A task or project goes with its files; a step is cut out of its task below.
    if matches!(job.edit, nmk_spec::Edit::Drop)
        && target.kind != data::WorkflowAgentTargetKind::Step
    {
        let removed: Vec<String> = match target.kind {
            data::WorkflowAgentTargetKind::Task => vec![document_arg.to_owned()],
            _ => {
                let dir = document
                    .parent()
                    .and_then(Path::to_str)
                    .map(|dir| format!("{dir}/"))
                    .unwrap_or_default();
                paths
                    .iter()
                    .filter(|path| path.starts_with(&dir))
                    .cloned()
                    .collect()
            }
        };
        if removed.is_empty() {
            anyhow::bail!("{} is not on the spec branch", target.spec_id);
        }
        return Ok(Composed::Files {
            files: Vec::new(),
            removed,
            message: format!("spec({id}): drop {}", target.label.trim()),
            node: id,
            created: Vec::new(),
        });
    }
    let raw = nmk_git::git_raw(&job.repo, &["show", &format!("{old}:{document_arg}")], &[]).await?;
    let text = String::from_utf8(raw)?;
    let (next, node, unticked, replaced, kept) = match &job.edit {
        nmk_spec::Edit::Fact { line } => {
            let placed = nmk_spec::put_fact(&text, target, line, &job.ids, &paths)?;
            let own = nmk_spec::own_range(&text, target).unwrap_or(0..0);
            let kept = crate::nmk_fact::kept(&text, own, line);
            (placed.text, id, false, placed.replaced, kept)
        }
        edit => {
            let (next, node, unticked) =
                nmk_spec::edit(&text, target, edit, &job.ids, &paths, &job.repo_steps)?;
            (next, node, unticked, None, Vec::new())
        }
    };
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
        replaced,
        kept,
        message,
    })
}

/// Graph IDs (below the repository prefix) of the nodes a scaffold's `files` create that the
/// tree `paths` did not have, the step last. Example: a new root, project p1x2 and task t3k4 ->
/// ["", "p1x2", "p1x2/t3k4", "p1x2/t3k4/a1b2c3"]; the project and task already there ->
/// ["p1x2/t3k4/a1b2c3"].
fn scaffold_ids(files: &nmk_spec::SpecFiles, paths: &BTreeSet<String>, step: &str) -> Vec<String> {
    let mut ids = Vec::new();
    let mut task = String::new();
    for (path, _) in files {
        let parts: Vec<&str> = path.split('/').collect();
        // gsdv-spec/<root>.root.md | gsdv-spec/ps/<pppp.name>/root.md | …/<tttt.task-name>.md
        let id = match parts.as_slice() {
            [_, _root] => String::new(),
            [_, _, project, "root.md"] => project.split('.').next().unwrap_or_default().to_owned(),
            [_, _, project, file] => {
                let project = project.split('.').next().unwrap_or_default();
                task = format!("{project}/{}", file.split('.').next().unwrap_or_default());
                task.clone()
            }
            _ => continue,
        };
        if !paths.contains(path) {
            ids.push(id);
        }
    }
    ids.push(format!("{task}/{step}"));
    ids
}

/// One spec-branch write of this process at a time: an N's spec commit and gsdv's removal of
/// `目标分支：` lines would otherwise prepare two ref transactions on one branch at once, and the
/// later fails to lock it instead of retrying. Example: a task N's add-step right after gsdv
/// started removing the lines waits for that commit, then commits on top of it.
pub(super) static SPEC_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Update one document (or write and remove files) on the repository's spec branch, e.g. return
/// the commit and the generated step ID, and what the commit added (`growth`). The repository
/// directory may be on any branch.
async fn commit(job: Job) -> anyhow::Result<serde_json::Value> {
    let _writing = SPEC_WRITES.lock().await;
    for _ in 0..4 {
        let old = spec_head(&job).await?;
        let composed = compose(&job, &old).await?;
        let (new, node, unticked, touched, pairs, created, (replaced, kept)) = match composed {
            Composed::Unchanged { node } => return Ok(json!({"node": node, "changed": false})),
            Composed::Files {
                files,
                removed,
                node,
                created,
                message,
            } => {
                let mut pairs = Vec::new();
                for (path, text) in &files {
                    let text = String::from_utf8_lossy(text).into_owned();
                    pairs.push((blob(&job.repo, &old, path).await, text));
                }
                for path in &removed {
                    pairs.push((blob(&job.repo, &old, path).await, String::new()));
                }
                let touched = files
                    .iter()
                    .map(|(path, _)| path.clone())
                    .chain(removed.iter().cloned())
                    .collect::<Vec<_>>();
                let new =
                    spec_source::commit_files(&job.repo, &old, &files, &removed, &message).await?;
                (
                    new,
                    node,
                    false,
                    touched,
                    pairs,
                    created,
                    (None, Vec::new()),
                )
            }
            Composed::Document {
                document,
                text,
                node,
                unticked,
                replaced,
                kept,
                message,
            } => {
                let path = document.display().to_string();
                let pairs = vec![(blob(&job.repo, &old, &path).await, text.clone())];
                let new = nmk_trunk::commit_document(
                    &job.repo,
                    &old,
                    &document,
                    text.into_bytes(),
                    &message,
                )
                .await?;
                (
                    new,
                    node,
                    unticked,
                    vec![path],
                    pairs,
                    Vec::new(),
                    (replaced, kept),
                )
            }
        };
        match nmk_trunk::advance(&job.repo, &job.branch, &old, &new).await? {
            nmk_trunk::Advanced::Done => {
                // The checkout follows the spec branch; the next load creates it if it is new.
                if let Some(checkout) = &job.checkout
                    && checkout.current().await.is_some()
                    && let Err(error) = spec_source::sync(&job.repo, checkout, &job.branch).await
                {
                    log::warn!("spec checkout sync after {new} failed: {error:#}");
                }
                (job.present)(Presentation::Refresh(job.workspace.clone()));
                let (added, steps) = growth(&pairs);
                let mut reply = json!({
                    "node": node, "commit": new, "unticked": unticked,
                    "repo": job.repo_name, "repo_rel": job.rel, "branch": job.branch, "paths": touched,
                    "growth": {"added": added, "steps": steps},
                });
                if let Some(spec_id) = created_spec_id(&job, &node) {
                    reply["spec_id"] = json!(spec_id);
                }
                if !created.is_empty() {
                    let ids: Vec<String> = created
                        .iter()
                        .map(|id| match id.as_str() {
                            "" => job.prefix.clone(),
                            id => format!("{}#{id}", job.prefix),
                        })
                        .collect();
                    reply["spec_id"] = json!(ids.last());
                    reply["created"] = json!(ids);
                }
                if let Some(old_line) = replaced {
                    reply["replaces"] = json!(old_line);
                } else if !kept.is_empty() {
                    // Nothing superseded: show what stays, so a line meant to replace one names
                    // its key.
                    reply["kept"] = json!(kept);
                    reply["hint"] = json!(
                        "没有取代任何一行：这一段还有上面这些行。要取代其中一行，fact 用它冒号前的同样文字，例如 `测试机：lab-b`"
                    );
                }
                if let Some(note) = &job.in_development {
                    reply["note"] = json!(note);
                }
                return Ok(reply);
            }
            nmk_trunk::Advanced::Overlap { checkout, paths } => anyhow::bail!(
                "uncommitted edits in {} block this spec update: {}",
                checkout.display(),
                paths.join(", ")
            ),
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
    /// A node named by a spec command: its node ID, `仓库名`, `仓库名#pppp`, `仓库名#pppp/tttt`, a
    /// step reference or a bare 6-character step ID that is unique in the workspace. An unknown
    /// repository asks the frontend for one rescan (design 2.1).
    /// Example: "zettos-task#a1b2/c3d4" -> that task's requirement; "a1b2c3" -> that step.
    pub(super) fn nmk_spec_target(
        &self,
        index: usize,
        text: &str,
    ) -> Result<NmkRequirement, String> {
        let nodes = self.nmk_requirements(index);
        if let Some(node) = nodes.iter().find(|node| node.id == text) {
            return Ok(node.clone());
        }
        if !text.contains('#') && !text.contains('/') {
            let suffix = format!("-{text}");
            let steps: Vec<&NmkRequirement> = nodes
                .iter()
                .filter(|node| {
                    node.kind == data::WorkflowAgentTargetKind::Step && node.id.ends_with(&suffix)
                })
                .collect();
            match steps.as_slice() {
                [one] => return Ok((*one).clone()),
                [_, _, ..] => {
                    return Err(format!(
                        "step {text} exists in several tasks; write 仓库名#项目ID/taskID/{text}"
                    ));
                }
                [] => {}
            }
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

    /// Resolve the target and capture a background job: any N (the workspace N or an intent's
    /// N) may write any node (Replace any node, Init / AddProject / AddTask / AddStep in any
    /// repository); an ordinary agent only adds steps. An N's write needs its `--why`
    /// ([`crate::nmk_doc_change::check_why`]); an agent's has none.
    /// Example: (Node("n-ws"), "zettos-build", Init, Some("新建构建仓库规格")) -> a job on
    /// zettos-build's spec branch; (Node("n-i-x"), …, None) -> Err("--why TEXT is required …").
    pub(super) fn nmk_spec_job(
        &self,
        index: usize,
        actor: SpecActor<'_>,
        target: &str,
        edit: nmk_spec::Edit,
        why: Option<&str>,
    ) -> Result<Job, String> {
        use data::WorkflowAgentTargetKind::{Project, Repo, Task};
        use nmk_spec::Edit;
        let mut edit = edit;
        let why = match actor {
            SpecActor::Node(_) => Some(crate::nmk_doc_change::check_why(why)?),
            SpecActor::Agent => None,
        };
        let facts = self.nmk_facts(index);
        // A fact, a drop and a scaffold name their node their own way.
        let mut drops = Vec::new();
        let special = match (actor, &edit) {
            (SpecActor::Node(_), Edit::Fact { .. }) => Some(self.nmk_fact_target(index, target)?),
            (SpecActor::Node(_), Edit::Drop) => {
                let (node, changes) = self.nmk_drop_target(index, target)?;
                drops = changes;
                Some(node)
            }
            (SpecActor::Node(_), Edit::Scaffold { .. }) => {
                edit = self.nmk_scaffold_edit(index, edit)?;
                None
            }
            (SpecActor::Agent, Edit::Fact { .. } | Edit::Drop | Edit::Scaffold { .. }) => {
                return Err("an agent may only add steps".into());
            }
            _ => None,
        };
        // (node, repository relative path)
        let (node, rel): (Option<NmkRequirement>, PathBuf) = match (special, actor) {
            (Some(node), _) => {
                let rel = node.repo.clone();
                (Some(node), rel)
            }
            (None, _) if matches!(edit, Edit::Scaffold { .. }) => {
                let repo = facts
                    .repos
                    .by_name(target)
                    .map_err(|error| error.to_string())?;
                (None, repo.rel.clone())
            }
            (None, SpecActor::Node(_)) => match &edit {
                Edit::Replace { .. } => {
                    let node = self.nmk_spec_target(index, target)?;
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
                    let node = self.nmk_spec_target(index, target)?;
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
                Edit::Fact { .. } | Edit::Drop | Edit::Scaffold { .. } => {
                    unreachable!("resolved above")
                }
            },
            (None, SpecActor::Agent) => {
                if !matches!(edit, Edit::AddStep { .. }) {
                    return Err("an agent may only add steps".into());
                }
                let node = self.nmk_spec_target(index, target)?;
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
        // The spec branch is the repository's target branch gsdv owns: a local-only repository
        // (no origin/HEAD) gets one with `gsdv nmk branch` before anything is written there.
        let branch = self.nmk_spec_branch(index, &rel)?;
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
            .collect();
        // Only a Replace changes text a K may be working from (O-54).
        let in_development = match (&edit, node.as_ref()) {
            (Edit::Replace { .. }, Some(node)) => self.nmk_spec_edit_note(index, node),
            _ => None,
        };
        // The feed names what the commit is about in the user's words.
        let label = match (&edit, node.as_ref()) {
            (Edit::AddStep { title, .. } | Edit::Scaffold { title, .. }, _) => {
                title.trim().to_owned()
            }
            (Edit::AddTask { name, .. } | Edit::AddProject { name, .. }, _) => name.clone(),
            (Edit::Init { .. }, _) => repo.name.clone(),
            (Edit::Replace { .. } | Edit::Fact { .. } | Edit::Drop, Some(node)) => {
                node.label.clone()
            }
            (Edit::Replace { .. } | Edit::Fact { .. } | Edit::Drop, None) => target.to_owned(),
        };
        Ok(Job {
            in_development,
            drops,
            workspace: workspace.path.clone(),
            repo: self.nmk_repo_path(index, &rel),
            rel,
            repo_name: repo.name.clone(),
            prefix: crate::spec_graph::repo_prefix(&facts.repos, &repo.name, &repo.rel),
            branch,
            checkout: crate::nmk_worktree::workspace_dir(&workspace.path)
                .map(|dir| spec_source::Checkout::of(&dir, &repo)),
            node,
            ids,
            repo_steps,
            facts,
            edit,
            present: self.present.clone(),
            why,
            label,
        })
    }

    /// Commit a scoped edit in the background, journal it and hand the commit to the drain, which
    /// records it and answers the caller once a load has it ([`Self::nmk_spec_committed`]).
    /// Example: an edit that changes a ticked step's cases -> `cmd`, `spec` (with the `why`) and
    /// `spec_untick` rows.
    pub(super) fn nmk_execute_spec(
        &self,
        job: Job,
        journal: Option<(PathBuf, String, serde_json::Value)>,
        reply: tokio::sync::oneshot::Sender<Reply>,
    ) {
        use crate::nmk_journal::{NmkEvent, record};
        let tx = self.app_event_tx.clone();
        let workspace = job.workspace.clone();
        let (why, label, rel) = (job.why.clone(), job.label.clone(), job.rel.clone());
        // A fact goes to the Ks below its node, a drop cancels the node's changes (both once
        // the commit is in).
        let fact = match (&job.edit, &job.node) {
            (nmk_spec::Edit::Fact { line }, Some(node)) => Some((node.id.clone(), line.clone())),
            _ => None,
        };
        let drops = job.drops.clone();
        crate::task::spawn_on(&self.background_runtime, async move {
            let edited = job.node.as_ref().map(|node| node.spec_id.clone());
            let result = commit(job).await.map_err(|error| format!("{error:#}"));
            // The N that wrote it (none for an ordinary agent).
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
                    let row = json!({"agent": agent, "node": done["node"], "commit": done["commit"],
                        "why": why});
                    record(&path, NmkEvent::Spec, row.clone());
                    if done["unticked"] == true {
                        record(&path, NmkEvent::SpecUntick, row);
                    }
                }
            }
            // A commit: the reply waits in the drain until a load has it (O-56); the feed gets
            // the N's row there.
            match result {
                Ok(value) if value["commit"].is_string() => {
                    let spec_id = value["spec_id"].as_str().map(str::to_owned);
                    // The workspace N's words reach the intent's N of each node it wrote.
                    let takeover = match (&creator, &why) {
                        (Some(n), Some(why)) if n == WORKSPACE_N => {
                            takeovers(&value, spec_id.as_deref(), edited.as_deref(), &label, why)
                        }
                        _ => Vec::new(),
                    };
                    let row = creator.clone().zip(why).map(|(n, why)| {
                        crate::nmk_doc_change::NewDocChange {
                            n,
                            label,
                            repo: rel,
                            commit: value["commit"].as_str().unwrap_or_default().to_owned(),
                            paths: value["paths"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|path| path.as_str().map(str::to_owned))
                                .collect(),
                            why,
                            // What the user said is counted in the drain, which owns that record.
                            growth: crate::nmk_doc_change::Growth {
                                said: 0,
                                added: value["growth"]["added"].as_i64().unwrap_or_default(),
                                steps: value["growth"]["steps"].as_i64().unwrap_or_default(),
                            },
                        }
                    });
                    (tx)(RuntimeEvent::SpecCommitted(Box::new(SpecCommitted {
                        workspace,
                        spec_id,
                        creator,
                        takeover,
                        value,
                        reply,
                        row,
                        fact,
                        drops,
                    })));
                }
                result => {
                    let _ = reply.send(result);
                }
            }
        });
    }

    /// A spec edit committed (O-56): record the N's row in the document change feed, then hold
    /// the reply until the installed load has the commit ([`Self::nmk_release_spec_replies`],
    /// [`load_check::loaded`]). No polling and no load counting: loads are what wake it, and
    /// the commit's own refresh always brings one that read it.
    /// Example: n-ws add-task bftc at 00:17:11 -> reply sent with the reload that has bftc, so
    /// its add-step at 00:17:13 resolves `orbit-api#cmyr/bftc`; n-i-x's `spec edit` -> a feed
    /// row 「导出按钮：导出只保留 CSV」 and the reply once the reload has the commit.
    pub(super) fn nmk_spec_committed(&mut self, committed: SpecCommitted) {
        let SpecCommitted {
            workspace,
            spec_id,
            creator,
            takeover,
            mut value,
            reply,
            row,
            fact,
            drops,
        } = committed;
        let Some(index) = self.slot_index_by_path(&workspace) else {
            let _ = reply.send(Ok(value));
            return;
        };
        // The N that committed and its words, for a fact's delivery and a drop's cancellations.
        let by = creator.clone();
        let why = row.as_ref().map(|row| row.why.clone());
        if let Some(mut row) = row {
            // What the user typed to this N since its previous spec commit (`said`).
            row.growth.said = self.nmk_take_said(&workspace, &row.n);
            value["fidelity"] = json!(row.growth.text());
            let at = crate::file_sink::now_ms();
            self.slots[index].data.nmk.record_doc_change(row, at);
            self.mark_nmk_topology_dirty(index);
        }
        if let (Some((node, line)), Some(by)) = (fact, &by) {
            let replaced = value["replaces"].as_str().map(str::to_owned);
            let (delivered, overridden) =
                self.nmk_deliver_fact(index, by, &node, &line, replaced.as_deref());
            value["delivered_to"] = json!(delivered);
            if !overridden.is_empty() {
                // Their own narrower node states the key: that line holds for them.
                value["overridden"] = json!(overridden);
            }
            value["next"] =
                json!("gsdv 已写进文档并送到在做的 K（plan 不变）；不要再为它改 step 或 amend");
        }
        if let (false, Some(by), Some(why)) = (drops.is_empty(), &by, &why) {
            value["cancelled"] = json!(self.nmk_cancel_dropped(index, by, why, &drops));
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
            takeover,
        });
        self.nmk_release_spec_replies(&workspace);
    }

    /// Send the held replies the installed load answers: its new node shows, or an edit's commit
    /// is loaded -> plain reply; the load has the commit but not the new node, could not read
    /// the repository, or does not list it -> reply with a note naming why (and a WARN); an
    /// older head -> git tells ([`load_check`], answer in [`Self::nmk_spec_reply_checked`]); no
    /// spec yet -> wait.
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
        let mut takeovers = Vec::new();
        for mut wait in std::mem::take(&mut view.spec_replies) {
            let shown = wait
                .spec_id
                .as_deref()
                .is_some_and(|id| view.shows_spec(id));
            let why = if shown {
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
                            checks.push((wait.repo.clone(), wait.commit.clone(), head));
                        }
                        view.spec_replies.push(wait);
                        continue;
                    }
                    // An edit needs nothing but its commit loaded.
                    Loaded::Has if wait.spec_id.is_none() => None,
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
            takeovers.append(&mut wait.takeover);
            send_held(path, wait, why);
        }
        for (repo, commit, head) in checks {
            self.nmk_check_load(index, &repo, commit, head);
        }
        self.nmk_takeover(index, takeovers);
    }

    /// A held reply's git check of the loaded head finished: the load has the commit -> reply
    /// (with a note when a new node does not show); the branch was rewritten, or git could not
    /// tell -> reply with a note; older -> judge the current load again when one came
    /// meanwhile, else wait.
    /// Example: head c1 older than commit c2, no newer load yet -> keeps waiting.
    pub(super) fn nmk_spec_reply_checked(&mut self, checked: LoadChecked) {
        let LoadChecked {
            workspace,
            commit,
            head,
            verdict,
        } = checked;
        let Some(view) = self.nmk_view_mut(&workspace) else {
            return;
        };
        let Some(at) = view
            .spec_replies
            .iter()
            .position(|wait| wait.commit == commit && wait.checking)
        else {
            return;
        };
        view.spec_replies[at].checking = false;
        let repo = view.spec_replies[at].repo.clone();
        let edit = view.spec_replies[at].spec_id.is_none();
        let why = match verdict {
            Ok(LoadVerdict::Older) => {
                if view.facts.spec_heads.get(&repo) != Some(&head) {
                    self.nmk_release_spec_replies(&workspace);
                }
                return;
            }
            Ok(LoadVerdict::Has) if edit => {
                let mut wait = view.spec_replies.remove(at);
                let takeover = std::mem::take(&mut wait.takeover);
                send_held(&workspace, wait, None);
                if let Some(index) = self.slot_index_by_path(&workspace) {
                    self.nmk_takeover(index, takeover);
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
        let mut wait = view.spec_replies.remove(at);
        let shown = wait
            .spec_id
            .as_deref()
            .is_some_and(|id| view.shows_spec(id));
        let takeover = std::mem::take(&mut wait.takeover);
        send_held(&workspace, wait, (!shown).then_some(why));
        if let Some(index) = self.slot_index_by_path(&workspace) {
            self.nmk_takeover(index, takeover);
        }
    }

    /// Hand each node the workspace N wrote to the intent's N that owns it now (the load has
    /// the commit): one note per node in that N's inbox, which also starts it (prepare). A node
    /// still without an intent stays with the workspace N; one the load does not show is
    /// skipped, and so is a note that already waits or was read. Example: n-ws added step
    /// a1b2c3 under `意图：dark-mode` -> n-i-dark-mode gets
    /// "[接手 from n-ws] 导出按钮（shop#p1/t1/a1b2c3）：…", journal `handoff`.
    fn nmk_takeover(&mut self, index: usize, takeovers: Vec<Takeover>) {
        for takeover in takeovers {
            let Some(node) = self
                .nmk_requirements(index)
                .iter()
                .find(|node| node.spec_id == takeover.spec_id)
            else {
                continue;
            };
            let owner = self.nmk_owner(index, node);
            if owner == WORKSPACE_N {
                continue;
            }
            let handoff = crate::nmk_model::NmkHandoff {
                id: crate::nmk_model::handoff_id(),
                from: WORKSPACE_N.to_owned(),
                text: takeover.text,
                at: crate::file_sink::now_ms(),
                created: takeover.created,
            };
            let entry = crate::nmk_digest::handoff_entry(&handoff);
            // The same note waiting or already read is not written again.
            let state = &self.slots[index].data.nmk;
            let waiting = state.handoffs.get(&owner).is_some_and(|list| {
                list.iter()
                    .any(|old| crate::nmk_digest::handoff_entry(old).hash == entry.hash)
            });
            if waiting || state.was_delivered(&owner, entry.hash) {
                continue;
            }
            crate::nmk_journal::record(
                &self.slots[index].data.path,
                crate::nmk_journal::NmkEvent::Handoff,
                json!({"node": takeover.spec_id, "to": owner, "text": handoff.text}),
            );
            self.slots[index]
                .data
                .nmk
                .handoffs
                .entry(owner.clone())
                .or_default()
                .push(handoff);
            self.mark_workspace_store_dirty();
            self.nmk_notify(index, &owner, None, entry);
        }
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
                    &job.node,
                    NmkTaskKind::Development,
                    &job.text,
                ),
            }
        });
        crate::nmk_journal::record(
            &job.workspace,
            crate::nmk_journal::NmkEvent::Cmd,
            json!({"agent": job.actor, "command": {"op": "submit", "kind": "development", "node": job.node.spec_id, "text": job.text},
                "ok": result.is_ok(), "reply": result.as_ref().ok(), "error": result.as_ref().err()}),
        );
        let _ = reply.send(result);
    }
}

/// The nodes a workspace N commit wrote, each with its note for the intent's N that may own it:
/// the nodes it created (a scaffold makes several), else the edited one.
/// Example: (reply {created: ["shop#p1", "shop#p1/t1"]}, …, "导出", "新建导出") -> two notes,
/// "导出（shop#p1/t1）：新建导出" among them.
fn takeovers(
    value: &serde_json::Value,
    spec_id: Option<&str>,
    edited: Option<&str>,
    label: &str,
    why: &str,
) -> Vec<Takeover> {
    let created: Vec<String> = value["created"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_owned))
        .chain(spec_id.map(str::to_owned))
        .collect();
    let (ids, made) = if created.is_empty() {
        (edited.into_iter().map(str::to_owned).collect(), false)
    } else {
        let mut ids = created;
        ids.dedup();
        (ids, true)
    };
    ids.into_iter()
        .map(|spec_id| Takeover {
            text: format!("{label}（{spec_id}）：{why}"),
            spec_id,
            created: made,
        })
        .collect()
}

/// Send a held reply; `why` (the load does not show the node or the commit) becomes its note
/// and a WARN.
/// Example: (w, add-task bftc, None) -> plain reply; Some("the latest load could not read …")
/// -> reply with `note` "orbit-api#cmyr/bftc is committed on main (…) but the latest load …".
fn send_held(path: &Path, mut wait: SpecReplyWait, why: Option<String>) {
    if let Some(why) = why {
        let what = wait.spec_id.as_deref().unwrap_or("the edit");
        let note = unloaded_note(what, &wait.value, &why);
        log::warn!("spec reply {}: {note}", path.display());
        wait.value["note"] = json!(note);
    }
    let _ = wait.reply.send(Ok(wait.value));
}
