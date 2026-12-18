//! 跨仓库规格关系图：节点、引用解析、递归完成 / 进度 / 等待集合 / 意图（NMK 多仓库，设计 2.3 / 3.2）。
//!
//! 只出图，不做语义判断：环不识别（遍历只带保护）、竞争（入度 > 1）只如实给出入度。

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use crate::nmk_fact::Standing;
use crate::spec_branch_line;
use crate::spec_refs::{self, DeclKey, Level, LintError, PartPath, Refs, Target};
use crate::workflow::{WorkflowStepNode, WorkflowTaskNode, WorkflowTree};
use crate::workspace_repos::{RepoLookupError, Repos};

/// 节点类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    /// project。
    Project,
    /// task。
    Task,
    /// step。
    Step,
}

impl NodeKind {
    /// 机器可读的名字。例：`Task` -> `task`。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Project => "project",
            Self::Task => "task",
            Self::Step => "step",
        }
    }
}

/// 边类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeKind {
    /// 层级：父 -> 子。
    Contains,
    /// 引用：文档所属节点 -> 被引用的部分。
    Ref,
    /// 前置：先完成的部分 -> 等它的部分。
    Before,
}

impl EdgeKind {
    /// 机器可读的名字。例：`Before` -> `before`。
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Contains => "contains",
            Self::Ref => "ref",
            Self::Before => "before",
        }
    }
}

/// 图里的一个 project / task / step。
#[derive(Debug, Clone)]
pub struct Node {
    /// 引用写法的 ID，例：`zettos-task#a1b2/c3d4`；仓库重名时前缀为 `名@相对路径`。
    pub id: String,
    /// 类型。
    pub kind: NodeKind,
    /// 所在仓库相对工作区的路径；根仓库为空。
    pub repo: PathBuf,
    /// 标题（project / task 的名字、step 标题）。
    pub title: String,
    /// step 是否已勾选；project / task 恒为 false（完成用 [`Graph::done`]）。
    pub checked: bool,
    /// 所在文档相对工作区的路径（step 为所在 task 文件）。
    pub document: PathBuf,
    /// 层级父节点。
    pub parent: Option<usize>,
    /// 自己正文里的 `## 测试环境` / `## 约定` 行（step 正文、task 引言、project root.md）。
    pub standing: Standing,
    /// `意图：` 声明。
    pub intent: Option<String>,
}

/// 一条边。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edge {
    /// 起点节点下标。
    pub from: usize,
    /// 终点节点下标。
    pub to: usize,
    /// 类型。
    pub kind: EdgeKind,
    /// `Ref` / `Before` 所在文档的节点下标。
    pub doc: Option<usize>,
    /// `Ref`：条目编号；`Before`：前置条目（先完成的那一条）的编号。
    pub no: Option<u32>,
}

/// 引用解析失败的原因。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefError {
    /// 目标不是部分（URL、路径或写错）。
    NotPart,
    /// 仓库名不存在或重名。
    Repo(RepoLookupError),
    /// 仓库里没有这个节点。
    NoNode(String),
    /// 仓库内多个 step 用同一个 ID：列出全路径，要求写全。
    AmbiguousStep(Vec<String>),
}

impl std::fmt::Display for RefError {
    /// 面向 N / agent 的说明。例：`NoNode("a#x1y2")` -> `没有节点 a#x1y2`。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NotPart => write!(f, "不是 step / task / project"),
            Self::Repo(error) => write!(f, "{error}"),
            Self::NoNode(id) => write!(f, "没有节点 {id}"),
            Self::AmbiguousStep(ids) => {
                write!(f, "step ID 在仓库内重复，写全路径：{}", ids.join("、"))
            }
        }
    }
}

/// 解析不了的部分条目（写入后目标消失的也在这里）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unresolved {
    /// 所在文档的节点下标。
    pub doc: usize,
    /// 条目编号。
    pub no: u32,
    /// 原样的目标文本。
    pub target: String,
    /// 原因。
    pub reason: RefError,
}

/// 文档 lint 的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocLint {
    /// 文档：节点 ID，仓库 root.md 为 `仓库前缀`。
    pub doc: String,
    /// 问题。
    pub error: LintError,
}

/// 一条等待：`waits` 的结果项。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Wait {
    /// 要先完成的部分。
    pub from: usize,
    /// 写这条前置的文档节点。
    pub doc: usize,
    /// 前置条目的编号。
    pub no: u32,
}

/// 关系图。
#[derive(Debug, Clone, Default)]
pub struct Graph {
    /// 节点（按仓库、project、task、step 的加载顺序）。
    pub nodes: Vec<Node>,
    /// 边。
    pub edges: Vec<Edge>,
    /// 未解析的部分条目。
    pub unresolved: Vec<Unresolved>,
    /// 各文档的 lint 问题。
    pub lints: Vec<DocLint>,
    /// 仓库 root.md 里还留着的旧 `目标分支：` 行（只供 gsdv 导入台账，见 `spec_branch_line`），键为
    /// 仓库相对路径。例：`svc/a` -> `release/1.0`。
    pub legacy_repo_branches: BTreeMap<PathBuf, String>,
    /// step 正文里还留着的旧 `目标分支：` 行（只供导入），键为 step 的图 ID。
    pub legacy_step_branches: BTreeMap<String, String>,
    /// 文档里（任何层级）还有旧 `目标分支：` 行的仓库：gsdv 以一个规格提交删掉它们。
    pub legacy_repos: BTreeSet<PathBuf>,
    /// 仓库 root.md 自己的 `## 测试环境` / `## 约定` 行（旧文档；新的不再写在仓库根），键为仓库相对路径。
    pub repo_standing: BTreeMap<PathBuf, Standing>,
    /// 仓库 root.md 的 `意图：`（整个仓库的兜底意图，[`Graph::intent`] 的最后一级），键为仓库相对
    /// 路径。例：`svc/zettos-task` -> `misc-fix`。
    pub repo_intents: BTreeMap<PathBuf, String>,
    /// 不属于任何发现的仓库、因此没有进图的规格树（如非 git 顶层下的旧 `gsdv-spec`）。
    pub skipped: Vec<PathBuf>,
    /// 节点 ID -> 下标。
    index: HashMap<String, usize>,
    /// (仓库相对路径, step ID) -> step 下标（重复 ID 时多个）。
    step_ids: HashMap<(PathBuf, String), Vec<usize>>,
    /// 层级子节点。
    children: Vec<Vec<usize>>,
    /// 引用出边的终点。
    refs_out: Vec<Vec<usize>>,
    /// 引用入边的起点（文档节点）；长度即引用入度。
    refs_in: Vec<Vec<usize>>,
    /// 指向该节点的 `Before` 边下标。
    before_in: Vec<Vec<usize>>,
}

/// 待解析引用的一份文档：所属节点与解析结果。
struct Doc {
    /// 文档节点下标。
    node: usize,
    /// 解析结果。
    refs: Refs,
}

impl Graph {
    /// 由各仓库的规格树建图。
    ///
    /// 适用场景：CLI `spec graph`、controller 加载完树之后。`trees` 里不属于 `repos` 的树记进 `skipped`。
    /// 例：两仓库，task `zettos-task#a1b2/c3d4` 的 References 列 `[1] zettos-build#c77e01` ->
    /// 一条 `Ref` 边，`in_refs(c77e01) == 1`。
    pub fn build<'a>(trees: impl IntoIterator<Item = &'a WorkflowTree>, repos: &Repos) -> Self {
        let mut graph = Self::default();
        let mut docs = Vec::new();
        for tree in trees {
            let Some(repo) = repos.by_rel(&tree.repo_path) else {
                graph.skipped.push(tree.repo_path.clone());
                continue;
            };
            let prefix = repo_prefix(repos, &repo.name, &repo.rel);
            let refs = spec_refs::parse(&tree.content, Level::Repo);
            graph.lint(&prefix, &refs, Level::Repo);
            if let Some(branch) = spec_branch_line::first(&tree.content) {
                graph.legacy_repo_branches.insert(repo.rel.clone(), branch);
            }
            let standing = Standing::of(&tree.content);
            if standing != Standing::default() {
                graph.repo_standing.insert(repo.rel.clone(), standing);
            }
            let legacy = spec_branch_line::count(&tree.content) > 0
                || tree.projects.iter().any(|project| {
                    spec_branch_line::count(&project.content) > 0
                        || project
                            .tasks
                            .iter()
                            .any(|task| spec_branch_line::count(&task.desc) > 0)
                });
            if legacy {
                graph.legacy_repos.insert(repo.rel.clone());
            }
            if let Some(intent) = refs.decl(DeclKey::Intent) {
                graph
                    .repo_intents
                    .insert(repo.rel.clone(), intent.to_owned());
            }
            for project in &tree.projects {
                let id = format!("{prefix}#{}", project.id);
                let refs = spec_refs::parse(&project.content, Level::Project);
                let p = graph.push(Node {
                    id,
                    kind: NodeKind::Project,
                    repo: repo.rel.clone(),
                    title: project.label.clone(),
                    checked: false,
                    document: project.root_path.clone(),
                    parent: None,
                    standing: Standing::of(&project.content),
                    intent: refs.decl(DeclKey::Intent).map(str::to_owned),
                });
                graph.lint(&graph.nodes[p].id.clone(), &refs, Level::Project);
                docs.push(Doc { node: p, refs });
                for task in &project.tasks {
                    let id = format!("{prefix}#{}/{}", project.id, task.id);
                    let refs = spec_refs::parse(&task_source(task), Level::Task);
                    let t = graph.push(Node {
                        id,
                        kind: NodeKind::Task,
                        repo: repo.rel.clone(),
                        title: task.label.clone(),
                        checked: false,
                        document: task.path.clone(),
                        parent: Some(p),
                        standing: Standing::of(&task.desc),
                        intent: refs.decl(DeclKey::Intent).map(str::to_owned),
                    });
                    graph.lint(&graph.nodes[t].id.clone(), &refs, Level::Task);
                    docs.push(Doc { node: t, refs });
                    let base = format!("{prefix}#{}/{}", project.id, task.id);
                    graph.push_steps(&base, &repo.rel, &task.path, t, &task.steps);
                }
            }
        }
        for doc in &docs {
            graph.link(doc, repos);
        }
        graph
    }

    /// 节点 ID -> 下标。例：`"zettos-task#a1b2/c3d4"` -> `Some(7)`。
    pub fn find(&self, id: &str) -> Option<usize> {
        self.index.get(id).copied()
    }

    /// 引用入度（只数 `Ref` 边）。例：被两个协同项引用的 step -> 2。
    pub fn in_refs(&self, node: usize) -> usize {
        self.refs_in[node].len()
    }

    /// 层级子节点。例：task -> 它的 step。
    pub fn children(&self, node: usize) -> &[usize] {
        &self.children[node]
    }

    /// 直接部分（引用出边的终点）。例：协同 task -> `[c77e01, k3f9aa]`。
    pub fn parts(&self, node: usize) -> &[usize] {
        &self.refs_out[node]
    }

    /// 引用方（引用入边的起点文档节点）。例：c77e01 -> `[协同 task]`。
    pub fn referrers(&self, node: usize) -> &[usize] {
        &self.refs_in[node]
    }

    /// 把 `仓库名#…` 解析成节点；歧义报错，不猜。
    ///
    /// 例：`zettos-build#c77e01` -> `Ok(下标)`；仓库内两个 task 都有 `c77e01` -> `AmbiguousStep`；
    /// 两个仓库都叫 `zettos-build` -> `Repo(Ambiguous)`。
    pub fn resolve(&self, repos: &Repos, text: &str) -> Result<usize, RefError> {
        let Target::Part { repo, path } = spec_refs::classify(text) else {
            return Err(RefError::NotPart);
        };
        let repo = repos.by_name(&repo).map_err(RefError::Repo)?;
        let prefix = repo_prefix(repos, &repo.name, &repo.rel);
        let id = match path {
            PartPath::Project(p) => format!("{prefix}#{p}"),
            PartPath::Task(p, t) => format!("{prefix}#{p}/{t}"),
            PartPath::Step(p, t, s) => format!("{prefix}#{p}/{t}/{s}"),
            PartPath::StepId(s) => {
                let found = self
                    .step_ids
                    .get(&(repo.rel.clone(), s.clone()))
                    .map(Vec::as_slice)
                    .unwrap_or_default();
                return match found {
                    [] => Err(RefError::NoNode(format!("{prefix}#{s}"))),
                    [one] => Ok(*one),
                    many => Err(RefError::AmbiguousStep(
                        many.iter().map(|i| self.nodes[*i].id.clone()).collect(),
                    )),
                };
            }
        };
        self.find(&id).ok_or(RefError::NoNode(id))
    }

    /// 递归完成：step = 已勾选；task / project = 有工作（子节点或直接部分），且它们全部完成。
    ///
    /// 遍历保护：沿当前路径再次遇到的节点视为未完成（只防死循环，不判断环）；菱形引用照常计算。
    /// 例：协同 task 的两个部分都勾选、自身没有 step -> true。
    pub fn done(&self, node: usize) -> bool {
        let mut walk = Walk {
            on_path: vec![false; self.nodes.len()],
            memo: vec![None; self.nodes.len()],
        };
        self.done_in(node, &mut walk).0
    }

    /// 子树里可达 step 的去重计数 `(已勾选, 总数)`（沿层级与引用，带 seen）。
    ///
    /// 例：协同 task 引用 2 个 step、其中 1 个勾选 -> `(1, 2)`。
    pub fn progress(&self, node: usize) -> (usize, usize) {
        let mut seen = vec![false; self.nodes.len()];
        let mut stack = vec![node];
        let (mut done, mut total) = (0, 0);
        while let Some(current) = stack.pop() {
            if std::mem::replace(&mut seen[current], true) {
                continue;
            }
            if self.nodes[current].kind == NodeKind::Step {
                total += 1;
                done += usize::from(self.nodes[current].checked);
            }
            stack.extend(self.children[current].iter().chain(&self.refs_out[current]));
        }
        (done, total)
    }

    /// 子树里可达的 step 下标（沿层级与引用，去重，带 seen），按遍历顺序。
    ///
    /// 例：协同 task 引用 2 个 step -> 这两个 step 的下标。
    pub fn reachable_steps(&self, node: usize) -> Vec<usize> {
        let mut seen = vec![false; self.nodes.len()];
        let mut stack = vec![node];
        let mut out = Vec::new();
        while let Some(current) = stack.pop() {
            if std::mem::replace(&mut seen[current], true) {
                continue;
            }
            if self.nodes[current].kind == NodeKind::Step {
                out.push(current);
            }
            stack.extend(self.children[current].iter().chain(&self.refs_out[current]));
        }
        out
    }

    /// 等待集合：从 `node` 沿层级父边与引用入边向上（含自身，带 seen），收集每个经过节点的前置入边。
    ///
    /// 不判断是否已完成，调用方用 [`Graph::done`] 过滤。
    /// 例：task T 列 `[1] a#c77e01`、`[2] b#k3f9aa（前置：[1]）` -> `waits(k3f9aa) = [(c77e01, T, 1)]`。
    pub fn waits(&self, node: usize) -> Vec<Wait> {
        let mut seen = vec![false; self.nodes.len()];
        let mut stack = vec![node];
        let mut out = Vec::new();
        while let Some(current) = stack.pop() {
            if std::mem::replace(&mut seen[current], true) {
                continue;
            }
            for &edge in &self.before_in[current] {
                let edge = &self.edges[edge];
                let wait = Wait {
                    from: edge.from,
                    doc: edge.doc.unwrap_or(edge.from),
                    no: edge.no.unwrap_or_default(),
                };
                if !out.contains(&wait) {
                    out.push(wait);
                }
            }
            stack.extend(self.nodes[current].parent);
            stack.extend(&self.refs_in[current]);
        }
        out
    }

    /// 意图 ID：依次查 step、它的唯一引用方链，task 及其链，project 及其链，最后是节点所在仓库
    /// root.md 的 `意图：`；第一个生效。
    ///
    /// 引用方链只在入度恰好为 1 时往上走；带 seen。
    /// 例：step 与 task 都没写，引用 task 的协同 project 写了 `意图：upload-retry` -> `Some("upload-retry")`；
    /// 都没写、仓库 root.md 写了 `意图：misc-fix` -> `Some("misc-fix")`。
    pub fn intent(&self, node: usize) -> Option<&str> {
        let mut seen = vec![false; self.nodes.len()];
        let mut level = Some(node);
        while let Some(start) = level {
            let mut current = start;
            while !std::mem::replace(&mut seen[current], true) {
                if let Some(intent) = &self.nodes[current].intent {
                    return Some(intent);
                }
                match self.refs_in[current].as_slice() {
                    [only] => current = *only,
                    _ => break,
                }
            }
            level = self.nodes[start].parent;
        }
        self.repo_intents
            .get(&self.nodes[node].repo)
            .map(String::as_str)
    }

    /// 意图的锚点：从 `node` 沿父边到顶层 project，再沿唯一引用方链（入度恰好为 1）到头，即
    /// [`Graph::intent`] 在 project 层走过的最后一个节点；写在这里的 `意图：` 覆盖它下面的全部节点。
    /// 例：`shop-web#p003/t002/d4e5f6`，p003 没有引用方 -> `shop-web#p003` 的下标；p003 唯一被协同
    /// task `hub#a1b2/c3d4` 引用 -> 该 task 的下标。
    pub fn intent_anchor(&self, node: usize) -> usize {
        let mut top = node;
        while let Some(parent) = self.nodes[top].parent {
            top = parent;
        }
        let mut seen = vec![false; self.nodes.len()];
        seen[top] = true;
        while let [only] = self.refs_in[top].as_slice() {
            if std::mem::replace(&mut seen[*only], true) {
                break;
            }
            top = *only;
        }
        top
    }

    /// 递归完成的实现：返回 `(完成, 是否被路径保护截断)`；未截断的结果可以缓存。
    ///
    /// 例：A 引用 B、B 引用 A，从 A 出发 -> B 的分支遇到 A 截断 -> `(false, true)`。
    fn done_in(&self, node: usize, walk: &mut Walk) -> (bool, bool) {
        if let Some(done) = walk.memo[node] {
            return (done, false);
        }
        if walk.on_path[node] {
            return (false, true);
        }
        if self.nodes[node].kind == NodeKind::Step {
            let done = self.nodes[node].checked;
            walk.memo[node] = Some(done);
            return (done, false);
        }
        walk.on_path[node] = true;
        let mut has_work = false;
        let mut done = true;
        let mut cut = false;
        for &next in self.children[node].iter().chain(&self.refs_out[node]) {
            has_work = true;
            let (next_done, next_cut) = self.done_in(next, walk);
            cut |= next_cut;
            if !next_done {
                done = false;
                break;
            }
        }
        walk.on_path[node] = false;
        let done = has_work && done;
        if !cut {
            walk.memo[node] = Some(done);
        }
        (done, cut)
    }

    /// 加一个节点并登记索引。例：push(step) -> 新下标。
    fn push(&mut self, node: Node) -> usize {
        let index = self.nodes.len();
        if let Some(parent) = node.parent {
            self.children[parent].push(index);
            self.edges.push(Edge {
                from: parent,
                to: index,
                kind: EdgeKind::Contains,
                doc: None,
                no: None,
            });
        }
        self.index.insert(node.id.clone(), index);
        self.nodes.push(node);
        self.children.push(Vec::new());
        self.refs_out.push(Vec::new());
        self.refs_in.push(Vec::new());
        self.before_in.push(Vec::new());
        index
    }

    /// 加入一组 step（含子 step），解析各自的声明、常设事实、旧 `目标分支：` 行与 lint。
    ///
    /// 例：`base = zettos-task#a1b2/c3d4`、step `k3f9aa` -> 节点 `zettos-task#a1b2/c3d4/k3f9aa`。
    fn push_steps(
        &mut self,
        base: &str,
        repo: &Path,
        document: &Path,
        parent: usize,
        steps: &[WorkflowStepNode],
    ) {
        for step in steps {
            let refs = spec_refs::parse(&step.desc, Level::Step);
            let id = format!("{base}/{}", step.id);
            let index = self.push(Node {
                id: id.clone(),
                kind: NodeKind::Step,
                repo: repo.to_path_buf(),
                title: step.title.clone(),
                checked: step.checked,
                document: document.to_path_buf(),
                parent: Some(parent),
                standing: Standing::of(&step.desc),
                intent: refs.decl(DeclKey::Intent).map(str::to_owned),
            });
            if let Some(branch) = spec_branch_line::first(&step.desc) {
                self.legacy_step_branches.insert(id.clone(), branch);
                self.legacy_repos.insert(repo.to_path_buf());
            }
            self.lint(&id, &refs, Level::Step);
            self.step_ids
                .entry((repo.to_path_buf(), step.id.clone()))
                .or_default()
                .push(index);
            self.push_steps(base, repo, document, index, &step.children);
        }
    }

    /// 记下一份文档的 lint 问题。例：step 列了部分 -> 一条 `StepListsPart`。
    fn lint(&mut self, doc: &str, refs: &Refs, level: Level) {
        self.lints.extend(
            spec_refs::lint(refs, level)
                .into_iter()
                .map(|error| DocLint {
                    doc: doc.to_owned(),
                    error,
                }),
        );
    }

    /// 解析一份 task / project 文档的部分条目，加 `Ref` 与 `Before` 边。
    ///
    /// 例：`[2] b#k3f9aa（前置：[1]）` 且 [1]、[2] 都解析 -> `Ref(T->k3f9aa)` 与 `Before(c77e01->k3f9aa, no 1)`。
    fn link(&mut self, doc: &Doc, repos: &Repos) {
        let mut resolved = HashMap::new();
        for entry in &doc.refs.entries {
            if !entry.target.is_part() {
                continue;
            }
            match self.resolve(repos, &entry.text) {
                Ok(to) => {
                    resolved.insert(entry.no, to);
                    self.edges.push(Edge {
                        from: doc.node,
                        to,
                        kind: EdgeKind::Ref,
                        doc: Some(doc.node),
                        no: Some(entry.no),
                    });
                    self.refs_out[doc.node].push(to);
                    self.refs_in[to].push(doc.node);
                }
                Err(reason) => self.unresolved.push(Unresolved {
                    doc: doc.node,
                    no: entry.no,
                    target: entry.text.clone(),
                    reason,
                }),
            }
        }
        for entry in &doc.refs.entries {
            let Some(&to) = resolved.get(&entry.no) else {
                continue;
            };
            for before in &entry.before {
                let Some(&from) = resolved.get(before) else {
                    continue;
                };
                self.before_in[to].push(self.edges.len());
                self.edges.push(Edge {
                    from,
                    to,
                    kind: EdgeKind::Before,
                    doc: Some(doc.node),
                    no: Some(*before),
                });
            }
        }
    }
}

/// `done` 的遍历状态。
struct Walk {
    /// 当前递归路径上的节点。
    on_path: Vec<bool>,
    /// 不受路径影响的已算结果。
    memo: Vec<Option<bool>>,
}

/// 节点 ID 的仓库前缀：名字唯一时为名字，重名时为 `名@相对路径`（根仓库写 `.`）。
///
/// 例：`zettos-build` 唯一 -> `zettos-build`；重名的 `old/zettos-build` -> `zettos-build@old/zettos-build`。
pub fn repo_prefix(repos: &Repos, name: &str, rel: &Path) -> String {
    if repos.collisions.contains_key(name) {
        let rel = if rel.as_os_str().is_empty() {
            ".".to_owned()
        } else {
            rel.display().to_string()
        };
        format!("{name}@{rel}")
    } else {
        name.to_owned()
    }
}

/// 由树里的 task 还原出可供 [`spec_refs::parse`] 解析的 task 文件文本（引言 + step 标题与正文 + 文件尾 References）。
///
/// 例：desc `意图：x`、step `k3f9aa 上传`、references `## References\n[1] …` ->
/// `"意图：x\n## [ ]k3f9aa 上传\n…\n## References\n[1] …"`。
fn task_source(task: &WorkflowTaskNode) -> String {
    let mut out = task.desc.clone();
    for step in &task.steps {
        let checkbox = if step.checked { "[x]" } else { "[ ]" };
        out.push_str(&format!(
            "\n## {checkbox}{} {}\n{}",
            step.id, step.title, step.desc
        ));
    }
    if !task.references.is_empty() {
        out.push('\n');
        out.push_str(&task.references);
    }
    out
}

#[cfg(test)]
#[path = "spec_graph_test.rs"]
mod tests;
