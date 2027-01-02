//! Spec writes in the drain: which node a spec command names, the job it becomes
//! ([`super::spec_commit`] runs it off the drain), and what follows its commit: the document
//! change feed row, a fact's mail to the changes below its node, a drop's cancellations, and
//! the reply held until the load that has the commit ([`super::spec_reply`]); the load routes
//! the changed nodes to their M ([`super::doc_route`]).
use super::cmd::Later;
use super::spec_commit::Job;
use super::*;
use crate::data::WorkflowAgentTargetKind as Kind;
use crate::nmk_model::NmkRequirement;
use crate::nmk_spec::Edit;
use crate::spec_graph::RefError;
use crate::workspace_repos::RepoLookupError;
use serde_json::{Value, json};

/// What the drain keeps of a spec write while its commit runs, e.g. n1's add-step "导出按钮"
/// with its `--why`.
pub(super) struct SpecMeta {
    /// Who writes: a Main, an N, or a plain agent, e.g. "n1".
    pub editor: String,
    /// The `--why` (checked; None for a plain agent), e.g. Some("导出只保留 CSV").
    pub why: Option<String>,
    /// What the feed row names: the node's title, the new node's name or title, or the
    /// repository of `init`, e.g. "导出按钮".
    pub label: String,
    /// The node the edit is on, as a graph ID, e.g. Some("shop#p1/t1"); None for `init` and `docs`,
    /// which change no node.
    pub node: Option<String>,
    /// Open changes on a dropped node (or below it), cancelled once the drop committed.
    pub drops: Vec<String>,
    /// A fact's line, mailed to the open changes below its node once committed.
    pub fact: Option<String>,
    /// The keys of facts that no longer hold, told to the same changes, e.g. ["测试机"].
    pub dropped: Vec<String>,
}

/// A spec write that finished off the drain, with what the drain needs to follow it up.
pub struct SpecCommitted {
    /// Workspace of the edited repository.
    workspace: PathBuf,
    /// The drain's half of the write.
    meta: SpecMeta,
    /// The commit's reply (`commit`, `repo_rel`, `spec_id`, …), or why it failed.
    result: Result<Value, String>,
    /// The caller waiting for it.
    later: Later,
}

/// The node a step ID or graph reference names among the projected nodes, e.g. "a1b2c3" ->
/// the one step with that ID; several -> Err asking for the full reference.
fn bare_step<'a>(
    nodes: &'a [NmkRequirement],
    text: &str,
) -> Result<Option<&'a NmkRequirement>, String> {
    if text.contains('#') || text.contains('/') {
        return Ok(None);
    }
    let suffix = format!("-{text}");
    let steps: Vec<&NmkRequirement> = nodes
        .iter()
        .filter(|node| node.kind == Kind::Step && node.id.ends_with(&suffix))
        .collect();
    match steps.as_slice() {
        [one] => Ok(Some(one)),
        [_, _, ..] => Err(format!(
            "step {text} exists in several tasks; write 仓库名#项目ID/taskID/{text}"
        )),
        [] => Ok(None),
    }
}

impl WorkspaceRuntime {
    /// A node named by a command: `仓库名`, `仓库名#pppp`, `仓库名#pppp/tttt`, a step reference
    /// or a bare 6-character step ID that is unique in the workspace.
    /// Example: "shop#a1b2/c3d4" -> that task; "a1b2c3" -> that step; "nope" -> Err.
    pub(super) fn nmk_spec_target(
        &self,
        index: usize,
        text: &str,
    ) -> Result<NmkRequirement, String> {
        let nodes = self.slots[index]
            .nmk
            .as_ref()
            .map(|view| view.requirements.as_slice())
            .unwrap_or_default();
        if let Some(node) = bare_step(nodes, text)? {
            return Ok(node.clone());
        }
        let facts = self.nmk_facts(index);
        let spec_id = if text.contains('#') {
            match facts.graph.resolve(&facts.repos, text) {
                Ok(at) => facts.graph.nodes[at].id.clone(),
                Err(RefError::Repo(RepoLookupError::Unknown(name))) => {
                    return Err(format!("工作区里没有仓库 {name}"));
                }
                Err(error) => return Err(format!("{text}：{error}")),
            }
        } else {
            let repo = facts
                .repos
                .by_name(text)
                .map_err(|error| error.to_string())?;
            crate::spec_graph::repo_prefix(&facts.repos, &repo.name, &repo.rel)
        };
        nodes
            .iter()
            .find(|node| node.spec_id == spec_id)
            .cloned()
            .ok_or_else(|| format!("{text} 没有对应的节点（仓库还没有规格？）"))
    }

    /// The repository or project whose `docs/` folder a node's material is in: a task's and a step's
    /// is their project's. Example: "shop#p1/t1" -> project shop#p1; "shop" -> shop.
    fn nmk_docs_level(&self, index: usize, target: &str) -> Result<NmkRequirement, String> {
        let node = self.nmk_spec_target(index, target)?;
        let project = match (node.kind, node.spec_id.split_once('/')) {
            (Kind::Task | Kind::Step, Some((project, _))) => project.to_owned(),
            _ => return Ok(node),
        };
        self.nmk_spec_target(index, &project)
    }

    /// Resolve a spec write into its background job and the drain's half: the node it is on,
    /// the repository and spec branch, the IDs a new node must avoid. A Main's or N's write
    /// needs its `--why` ([`crate::nmk_doc_change::check_why`]); a plain agent only adds steps.
    /// Example: ("n1", "shop#p1/t1", AddStep {…}, Some("新增导出")) -> a job on shop's spec
    /// branch; (…, None) -> Err("--why TEXT is required …").
    pub(super) fn nmk_spec_job(
        &self,
        index: usize,
        editor: &str,
        plain: bool,
        target: &str,
        edit: Edit,
        why: Option<&str>,
    ) -> Result<(Job, SpecMeta), String> {
        let why = match plain {
            false => Some(crate::nmk_doc_change::check_why(why)?),
            true => None,
        };
        if plain && !matches!(edit, Edit::AddStep { .. }) {
            return Err("an agent may only add steps".into());
        }
        let facts = self.nmk_facts(index);
        let mut edit = edit;
        let mut drops = Vec::new();
        let (node, rel): (Option<NmkRequirement>, PathBuf) = match &edit {
            Edit::Fact { .. } | Edit::DropFacts { .. } => {
                let node = self.nmk_fact_target(index, target)?;
                let rel = node.repo.clone();
                (Some(node), rel)
            }
            Edit::Drop => {
                let (node, changes) = self.nmk_drop_target(index, target)?;
                drops = changes;
                let rel = node.repo.clone();
                (Some(node), rel)
            }
            Edit::Docs => {
                let node = self.nmk_docs_level(index, target)?;
                let rel = node.repo.clone();
                (Some(node), rel)
            }
            Edit::Scaffold { .. } => {
                edit = self.nmk_scaffold_edit(index, edit)?;
                let repo = facts
                    .repos
                    .by_name(target)
                    .map_err(|error| error.to_string())?;
                (None, repo.rel.clone())
            }
            Edit::Init { .. } => {
                let repo = facts
                    .repos
                    .by_name(target)
                    .map_err(|error| error.to_string())?;
                (None, repo.rel.clone())
            }
            Edit::Replace { .. } => {
                let node = self.nmk_spec_target(index, target)?;
                let rel = node.repo.clone();
                (Some(node), rel)
            }
            Edit::AddProject { .. } | Edit::AddTask { .. } | Edit::AddStep { .. } => {
                let node = self.nmk_spec_target(index, target)?;
                let wanted = match &edit {
                    Edit::AddProject { .. } => Kind::Repo,
                    Edit::AddTask { .. } => Kind::Project,
                    _ => Kind::Task,
                };
                if node.kind != wanted {
                    return Err(format!("{target} 不是 {wanted:?}：检查目标写法"));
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
        // The spec branch is the repository's target branch gsdv owns.
        let branch = self.nmk_spec_branch(index, &rel)?;
        let ledger = self.nmk_ledger(index)?;
        let ids = ledger
            .changes
            .keys()
            .chain(ledger.questions.keys())
            .chain(ledger.agents.keys())
            .cloned()
            .collect();
        let repo_steps = facts
            .graph
            .nodes
            .iter()
            .filter(|node| node.kind == crate::spec_graph::NodeKind::Step && node.repo == rel)
            .filter_map(|node| node.id.rsplit('/').next().map(str::to_owned))
            .collect();
        let label = match (&edit, node.as_ref()) {
            (Edit::AddStep { title, .. } | Edit::Scaffold { title, .. }, _) => {
                title.trim().to_owned()
            }
            (Edit::AddTask { name, .. } | Edit::AddProject { name, .. }, _) => name.clone(),
            (Edit::Init { .. }, _) => repo.name.clone(),
            (Edit::Docs, Some(node)) => format!("{} docs/", node.label.trim()),
            (_, Some(node)) => node.label.clone(),
            (_, None) => target.to_owned(),
        };
        let fact = match &edit {
            Edit::Fact { line } => Some(line.clone()),
            _ => None,
        };
        let dropped = match &edit {
            Edit::DropFacts { keys } => keys.clone(),
            _ => Vec::new(),
        };
        let workspace = &self.slots[index].data.path;
        let meta = SpecMeta {
            editor: editor.to_owned(),
            why,
            label,
            node: node
                .as_ref()
                .filter(|_| !matches!(edit, Edit::Docs))
                .map(|node| node.spec_id.clone()),
            drops,
            fact,
            dropped,
        };
        let job = Job {
            repo: self.nmk_repo_path(index, &rel),
            rel,
            repo_name: repo.name.clone(),
            prefix: crate::spec_graph::repo_prefix(&facts.repos, &repo.name, &repo.rel),
            branch,
            checkout: crate::nmk_worktree::workspace_dir(workspace)
                .map(|dir| crate::spec_source::Checkout::of(&dir, &repo)),
            node,
            ids,
            repo_steps,
            facts,
            edit,
        };
        Ok((job, meta))
    }

    /// Run a spec write off the drain; its outcome comes back as
    /// [`super::spec_event::SpecEvent::Committed`]. Example: n1's add-step -> committed on
    /// shop's spec branch, then [`Self::nmk_spec_committed`].
    pub(super) fn nmk_spec_run(&self, job: Job, meta: SpecMeta, later: Later) {
        let tx = self.app_event_tx.clone();
        let workspace = later.path().to_path_buf();
        crate::task::spawn_on(&self.background_runtime, async move {
            let result = super::spec_commit::commit(job)
                .await
                .map_err(|error| format!("{error:#}"));
            (tx)(RuntimeEvent::Spec(super::spec_event::SpecEvent::Committed(
                Box::new(SpecCommitted {
                    workspace,
                    meta,
                    result,
                    later,
                }),
            )));
        });
    }

    /// A spec write finished. Refused or unchanged -> answered now. Committed -> the feed row,
    /// a fact's mail, a drop's cancellations, then the reply waits for the load that has the
    /// commit (the reload starts here, after the reply is held, so the load's routing knows
    /// who wrote it). Example: n1 drops step s1 with c9 open -> c9 cancelled, reply held.
    pub(super) fn nmk_spec_committed(&mut self, committed: SpecCommitted) {
        let SpecCommitted {
            workspace,
            meta,
            result,
            later,
        } = committed;
        let index = self.slot_index_by_path(&workspace);
        let (Some(index), Ok(mut value)) = (index, result.clone()) else {
            let handled = result
                .map(|value| spec_out(&value))
                .map_err(super::cmd::refuse);
            return self.nmk_finish(later, handled);
        };
        if value.get("commit").is_none() {
            return self.nmk_finish(later, Ok(spec_out(&value)));
        }
        let at = crate::file_sink::now_ms();
        if let Some(why) = &meta.why {
            let row = crate::nmk_doc_change::NewDocChange {
                n: meta.editor.clone(),
                label: meta.label.clone(),
                repo: PathBuf::from(value["repo_rel"].as_str().unwrap_or_default()),
                commit: value["commit"].as_str().unwrap_or_default().to_owned(),
                paths: value["paths"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|path| path.as_str().map(str::to_owned))
                    .collect(),
                why: why.clone(),
                growth: crate::nmk_doc_change::Growth {
                    said: self.nmk_take_said(&workspace, &meta.editor),
                    added: value["growth"]["added"].as_i64().unwrap_or_default(),
                    steps: value["growth"]["steps"].as_i64().unwrap_or_default(),
                },
            };
            if let Ok(ledger) = self.nmk_ledger_mut(index) {
                ledger.record_doc_change(row, at);
            }
        }
        if let (Some(line), Some(node)) = (&meta.fact, &meta.node) {
            let replaced = value["replaces"].as_str().map(str::to_owned);
            let (told, overridden) =
                self.nmk_deliver_fact(index, &meta.editor, node, line, replaced.as_deref());
            value["told"] = json!(told);
            if !overridden.is_empty() {
                value["overridden"] = json!(overridden);
            }
        }
        if let (false, Some(node)) = (meta.dropped.is_empty(), &meta.node) {
            let why = meta.why.as_deref().unwrap_or_default();
            value["told"] = json!(self.nmk_deliver_dropped(index, node, &meta.dropped, why));
        }
        if !meta.drops.is_empty() {
            let why = meta.why.clone().unwrap_or_default();
            value["cancelled"] =
                json!(self.nmk_cancel_dropped(index, &meta.editor, &why, &meta.drops));
            // Holds that waited for a dropped change are released.
            self.nmk_release_waits(index);
        }
        self.nmk_hold_spec_reply(index, meta, value, later);
        (self.present)(Presentation::Refresh(workspace));
    }
}

/// Where the changed nodes of a spec write went: a line per node with an M; for those without one
/// what to ask the user now ([`crate::nmk_ledger::WhichM::hint`], a main dialogue's or N's write)
/// or the 待确认 it raised (a plain agent's). Example: [{"node": s1, "m": "m1"}] and without_m
/// ["导出 有 2 个 step 还没有 M。…"] -> ["文档变更 s1 → m1", "导出 有 2 个 step 还没有 M。…"].
fn routed_lines(value: &Value) -> Vec<String> {
    let list = |key: &str| value[key].as_array().into_iter().flatten();
    let mut lines: Vec<String> = list("routed")
        .filter_map(|routed| {
            let (node, m) = (routed["node"].as_str()?, routed["m"].as_str()?);
            Some(match routed["change"].as_str() {
                Some(change) => format!("文档变更 {node} → {m}（挂在 {change} 上）"),
                None => format!("文档变更 {node} → {m}"),
            })
        })
        .collect();
    lines.extend(list("without_m").filter_map(|one| Some(one["hint"].as_str()?.to_owned())));
    if let Some(node) = value["inactive"].as_str() {
        lines.push(format!(
            "{node} 未激活：M 看得到，不会开工。用户说开始做，再 `activate {node}`（或它上面的 task、project）"
        ));
    }
    for node in list("no_case").filter_map(|node| node.as_str()) {
        lines.push(format!(
            "{node} 还没有验收 case：不会开工，也没有告诉 M；写上 case 就自动开始"
        ));
    }
    for node in list("no_joint_case").filter_map(|node| node.as_str()) {
        lines.push(format!(
            "{node} 负责联合验收，还没有「联合验收」开头的 case：不会开工，也没有告诉 M；写上就自动开始"
        ));
    }
    if let Some(question) = value["asked"]["question"].as_str() {
        let node = value["asked"]["node"].as_str().unwrap_or_default();
        lines.push(format!(
            "没有 M 负责 {node}：已进待确认 {question}，由用户在主对话里定交给哪个 M"
        ));
    }
    lines
}

/// The reply of a spec write as text and JSON: what was written where and what became of
/// it. Example: {"node": "a1b2c3", "spec_id": "shop#p1/t1/a1b2c3", "commit": "3f2a…",
/// "branch": "main", "routed": [{"node": …, "m": "m1"}]} -> "已写入 shop#p1/t1/a1b2c3（main
/// @3f2a1b0c）\n文档变更 → m1"; {"docs": "gsdv-spec/docs", "paths": ["gsdv-spec/docs/a.md"], …} ->
/// "已提交 gsdv-spec/docs/ 的 1 个文件（shop 的规格分支 main @3f2a1b0c）：a.md".
pub(super) fn spec_out(value: &Value) -> super::cmd::Out {
    let mut lines = Vec::new();
    let commit: String = value["commit"]
        .as_str()
        .unwrap_or_default()
        .chars()
        .take(8)
        .collect();
    if let Some(docs) = value["docs"].as_str() {
        let folder = format!("{docs}/");
        let files: Vec<String> = value["paths"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|path| path.as_str())
            .map(|path| path.strip_prefix(&folder).unwrap_or(path).to_owned())
            .collect();
        lines.push(match value["changed"] == false {
            true => format!("{folder} 没有要提交的改动"),
            false => format!(
                "已提交 {folder} 的 {} 个文件（{} 的规格分支 {} @{commit}）：{}",
                files.len(),
                value["repo"].as_str().unwrap_or_default(),
                value["branch"].as_str().unwrap_or_default(),
                crate::nmk_branch::sample(&files)
            ),
        });
    } else if value["changed"] == false {
        lines.push(format!(
            "{} 没有变化：文档已经是这样，没有提交",
            value["node"].as_str().unwrap_or_default()
        ));
    } else {
        let what = value["spec_id"]
            .as_str()
            .or_else(|| value["node"].as_str())
            .unwrap_or_default();
        lines.push(format!(
            "已写入 {what}（{} 的规格分支 {} @{commit}）",
            value["repo"].as_str().unwrap_or_default(),
            value["branch"].as_str().unwrap_or_default()
        ));
    }
    lines.extend(routed_lines(value));
    for cancelled in value["cancelled"].as_array().into_iter().flatten() {
        match cancelled["error"].as_str() {
            Some(error) => lines.push(format!(
                "{} 没能取消：{error}",
                cancelled["change"].as_str().unwrap_or_default()
            )),
            None => lines.push(format!(
                "已取消 {}（节点已删除）",
                cancelled["change"].as_str().unwrap_or_default()
            )),
        }
    }
    if let Some(told) = value["told"].as_array().filter(|told| !told.is_empty()) {
        let told: Vec<&str> = told.iter().filter_map(Value::as_str).collect();
        lines.push(format!("已发给在做的变更：{}", told.join("、")));
    }
    if let Some(old) = value["replaces"].as_str() {
        lines.push(format!("取代了：{old}"));
    } else if let Some(hint) = value["hint"].as_str() {
        lines.push(hint.to_owned());
    }
    if let Some(note) = value["note"].as_str() {
        lines.push(format!("注意：{note}"));
    }
    super::cmd::Out {
        text: lines.join("\n"),
        json: value.clone(),
    }
}
