//! The background half of a spec write: compose the edit on top of the repository's spec
//! branch head (scope, IDs, references checked), commit it without touching any working tree
//! (`commit_document` / `spec_source::commit_files`), advance the branch with
//! `nmk_trunk::advance` (a killed gsdv leaves no `<branch>.lock`: the child is not killed on
//! drop) and let the spec checkout follow (read without the user's sparse-checkout).
use super::*;
use crate::nmk_model::NmkRequirement;
use crate::spec_graph::RefError;
use crate::spec_refs::{self, Level};
use crate::workspace_repos::RepoLookupError;
use crate::{nmk_git, nmk_spec, nmk_trunk, spec_source};
use serde_json::json;
use std::collections::BTreeSet;

/// Inputs captured in the drain before a spec edit runs in the background, e.g. n1's add-step
/// into shop#p1/t1 on shop's spec branch main.
pub struct Job {
    /// Absolute path of the node's repository, e.g. /w/svc/a.
    pub(super) repo: PathBuf,
    /// The same repository, workspace-relative, e.g. svc/a.
    pub(super) rel: PathBuf,
    /// Repository name used in messages, e.g. `shop`.
    pub(super) repo_name: String,
    /// The repository's reference prefix in the graph, e.g. `shop`.
    pub(super) prefix: String,
    /// The repository's spec branch, e.g. `main`.
    pub(super) branch: String,
    /// The repository's spec checkout, synced after a commit when it exists.
    pub(super) checkout: Option<spec_source::Checkout>,
    /// The node the edit is on (the parent of a created node); None for `Init`.
    pub(super) node: Option<NmkRequirement>,
    /// Ledger IDs a new node ID must not take, e.g. {"c3", "d7", "m1"}.
    pub(super) ids: BTreeSet<String>,
    /// Step IDs already used in the repository (a new step ID is unique there).
    pub(super) repo_steps: BTreeSet<String>,
    /// Repositories and reference graph of the latest load (lint resolves part entries).
    pub(super) facts: SpecFacts,
    /// The document operation.
    pub(super) edit: nmk_spec::Edit,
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

/// Graph ID of the node a creating edit made, e.g. AddTask `c3d4` under `shop#a1b2` ->
/// `shop#a1b2/c3d4`; Init -> the repository prefix; None for a Replace.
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
/// latest graph. Example: a task listing `[1] build#c77e01` that exists -> Ok.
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
    use crate::data::WorkflowAgentTargetKind::{Project, Repo, Step, Task};
    let node = job.node.as_ref()?;
    match (&job.edit, node.kind) {
        (nmk_spec::Edit::AddStep { .. }, _) | (nmk_spec::Edit::Replace { .. }, Step) => {
            Some((nmk_spec::step_body(next, node_id)?, Level::Step))
        }
        (nmk_spec::Edit::Replace { .. }, Task) => Some((next, Level::Task)),
        (nmk_spec::Edit::Replace { .. }, Project) => Some((next, Level::Project)),
        (nmk_spec::Edit::Replace { .. }, Repo) => Some((next, Level::Repo)),
        _ => None,
    }
}

/// A references problem as the command's error. Example: Lint("[2] 未编号") -> "References
/// lint: [2] 未编号".
fn refs_error(problem: RefsProblem) -> anyhow::Error {
    match problem {
        RefsProblem::Lint(text) => anyhow::anyhow!("References lint: {text}"),
        RefsProblem::Resolve(text) => anyhow::anyhow!("引用解析失败：{text}"),
        RefsProblem::UnknownRepo(name) => anyhow::anyhow!("{}", RepoLookupError::Unknown(name)),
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

/// What an edit writes on top of one spec branch commit: checked, not written yet.
pub(super) enum Composed {
    /// The new text equals the document (or `docs/` has nothing uncommitted): nothing to write.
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
    /// One document's new text (Replace / AddStep / Fact / a step's Drop).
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
    /// A commit made already, on top of the spec branch: files of a `docs/` folder
    /// ([`super::spec_docs`]).
    Commit {
        /// The commit, e.g. "3f2a…".
        commit: String,
        /// Repository-relative files it writes or removes.
        touched: Vec<String>,
        /// The ID of the repository or project whose folder it is.
        node: String,
    },
}

/// Text of `path` at `commit`, "" when it is not there, e.g. a file a scaffold creates.
async fn blob(repo: &Path, commit: &str, path: &str) -> String {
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
    if matches!(job.edit, nmk_spec::Edit::Docs) {
        return super::spec_docs::compose(job, old).await;
    }
    let paths = tree_paths(&job.repo, old).await?;
    if job.edit.creates() {
        let parent = job.node.as_ref().map(|node| node.repo_document.as_path());
        let (files, node) = nmk_spec::create(&job.edit, parent, &job.ids, &paths)?;
        let (body, level) = match &job.edit {
            nmk_spec::Edit::Init { body } => (body.as_str(), Level::Repo),
            nmk_spec::Edit::AddProject { body, .. } => (body.as_str(), Level::Project),
            nmk_spec::Edit::AddTask { body, .. } => (body.as_str(), Level::Task),
            _ => ("", Level::Task),
        };
        check_refs(body, level, &job.facts).map_err(refs_error)?;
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
        && target.kind != crate::data::WorkflowAgentTargetKind::Step
    {
        let removed: Vec<String> = match target.kind {
            crate::data::WorkflowAgentTargetKind::Task => vec![document_arg.to_owned()],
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
    if let Some((scope, level)) = refs_scope(job, &next, &node) {
        check_refs(scope, level, &job.facts).map_err(refs_error)?;
    }
    // The commit names the node by its title; a new step by its own title, not its task's.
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

/// One spec-branch write of this process at a time: two writes on one branch would otherwise
/// prepare two ref transactions at once and the later would fail to lock it.
pub(super) static SPEC_WRITES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// Update one document (or write and remove files) on the repository's spec branch and return
/// the reply: node, commit, repository, paths, growth, the created graph IDs. The repository
/// directory may be on any branch. Example: add-step into shop#p1/t1 -> {"node": "a1b2c3",
/// "spec_id": "shop#p1/t1/a1b2c3", "commit": "3f2a…", …}; nothing changed -> {"changed": false};
/// files of a `docs/` folder -> `docs` names the folder.
pub(super) async fn commit(job: Job) -> anyhow::Result<serde_json::Value> {
    let docs = match job.edit {
        nmk_spec::Edit::Docs => Some(super::spec_docs::folder(&job)?),
        _ => None,
    };
    let _writing = SPEC_WRITES.lock().await;
    for _ in 0..4 {
        let old = spec_head(&job).await?;
        let composed = compose(&job, &old).await?;
        let (new, node, unticked, touched, pairs, created, (replaced, kept)) = match composed {
            Composed::Unchanged { node } => {
                return Ok(json!({"node": node, "changed": false, "docs": docs}));
            }
            Composed::Commit {
                commit,
                touched,
                node,
            } => {
                let mut pairs = Vec::new();
                // The feed counts words: only of the texts among the files.
                for path in touched.iter().filter(|path| path.ends_with(".md")) {
                    let (before, after) = (
                        blob(&job.repo, &old, path).await,
                        blob(&job.repo, &commit, path).await,
                    );
                    pairs.push((before, after));
                }
                let fact = (None, Vec::new());
                (commit, node, false, touched, pairs, Vec::new(), fact)
            }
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
                let fact = (None, Vec::new());
                (new, node, false, touched, pairs, created, fact)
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
                let fact = (replaced, kept);
                (new, node, unticked, vec![path], pairs, Vec::new(), fact)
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
                let (added, steps) = growth(&pairs);
                let mut reply = json!({
                    "node": node, "commit": new, "unticked": unticked,
                    "repo": job.repo_name, "repo_rel": job.rel, "branch": job.branch,
                    "paths": touched, "growth": {"added": added, "steps": steps},
                });
                if let Some(docs) = &docs {
                    reply["docs"] = json!(docs);
                }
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
