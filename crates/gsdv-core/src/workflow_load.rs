//! 工作区规格树加载（NMK 多仓库 3.1）：由仓库发现驱动，只把有规格的仓库放进树（G6=b）。
//!
//! 不论视图、不论 NMK 引擎是否运行，都从 gsdv 自管的规格检出读（`spec_source`，树里的路径是检出里的绝对
//! 路径）：仓库目录切在别的分支时树不变（O-19）。只有规格分支不可用（没有默认分支、分支上还没有规格）或没有
//! gsdv 存储目录时才读仓库目录。gsdv 不往仓库目录写任何运行文件（O-12）。
//! 顺序：git 同步（async）-> 读文件（`spawn_blocking`）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::spec_refs::{self, DeclKey, Level};
use crate::spec_source::{self, Checkout, Synced};
use crate::workflow::{self, SpecRead, WorkflowTree};
use crate::workspace_repos::{self, Repos};

/// 测试接缝：这个文件存在时，一次加载读完规格（分支头已定）后先停住、不交回结果，E2E 借此造出「加载读的是
/// 提交之前的分支头、提交之后才装入」的情形。例：`GSDV_WORKFLOW_LOAD_HOLD_FILE=/tmp/hold`。
const HOLD_ENV: &str = "GSDV_WORKFLOW_LOAD_HOLD_FILE";

/// 有 [`HOLD_ENV`] 的文件时等它被删（最多 60 秒），停住期间留一个 `<文件>.held` 标记让 E2E 知道有加载
/// 停在这里；没设或文件不存在时立即返回。例：文件存在 -> 写 `/tmp/hold.held`，等 `/tmp/hold` 被删后删掉标记。
async fn hold() {
    let Some(file) = std::env::var_os(HOLD_ENV) else {
        return;
    };
    let file = PathBuf::from(file);
    if !file.exists() {
        return;
    }
    let mut marker = file.clone().into_os_string();
    marker.push(".held");
    let _ = tokio::fs::write(&marker, b"").await;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while file.exists() && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    let _ = tokio::fs::remove_file(&marker).await;
}

/// 非 git 顶层下不属于任何仓库的旧规格的提示（设计第 4 节第 6 条）。
pub const TOP_LEVEL_NOTICE: &str = "顶层规格不参与 NMK：请交给工作区 N 移入某个仓库";

/// 一次加载的输入（请求时从 controller 状态与台账取出）。
#[derive(Debug, Clone)]
pub struct LoadRequest {
    /// 工作区根。
    pub workspace: PathBuf,
    /// 缓存的仓库清单；None 时先扫描（首次打开、用户重新扫描、遇到未知仓库名）。
    pub repos: Option<Arc<Repos>>,
    /// 规格检出的输入；None 表示读仓库目录（只有测试与没有存储目录时）。
    pub nmk: Option<NmkLoad>,
}

/// 加载规格检出所需的事实。
#[derive(Debug, Clone)]
pub struct NmkLoad {
    /// NMK 引擎在运行：只用来决定是否提示「顶层规格不参与 NMK」。
    pub engaged: bool,
    /// 工作区自管目录 `<store>/nmk/<ws-hash>`；没有（测试里没设 store）时退回读仓库目录。
    pub dir: Option<PathBuf>,
    /// 上一次装入的加载看到的（规格分支，分支头）（`SpecFacts::spec_branches` / `spec_heads`），用来识别
    /// 用户改写了分支（O-66）；还没有装入过时取检出记录的提交。例：`{"core/orbit-api": ("main", "2fec66c…")}`。
    pub known_heads: BTreeMap<PathBuf, (String, String)>,
}

/// 一次加载发现的规格分支变化（O-64 / O-66，同一处判断）：之前看到的分支头已不在分支上（用户 `git pull
/// --rebase`、reset 等改写），或分支在 `gsdv-spec/` 之外有了新内容（用户 pull 进别人的提交、gsdv 合入）。
/// 只有规格文档变了的前进（N 的 spec 提交）不报。
/// 例：`{repo: "core/orbit-api", branch: "main", old: "2fec66c…", new: "5415228…", rewritten: true, code: true}`。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecMove {
    /// 仓库相对工作区的路径，例：`core/orbit-api`。
    pub repo: PathBuf,
    /// 变化的规格分支，例：`main`。
    pub branch: String,
    /// 之前看到的分支头。
    pub old: String,
    /// 现在的分支头（检出已跟过去）。
    pub new: String,
    /// 旧头已不在分支上：历史被改写（O-66）。
    pub rewritten: bool,
    /// 新旧两头在 `gsdv-spec/` 之外的内容不同：试用目录基于旧头时要重新试用（O-64）。
    pub code: bool,
}

/// 一个仓库的规格读自哪里。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpecSource {
    /// 仓库目录（非 NMK、或规格分支不可用时的退回）。
    Directory,
    /// gsdv 自管的规格检出，跟随 `branch`。
    Checkout {
        /// 检出路径。
        checkout: Checkout,
        /// 它跟随的规格分支，例：`main`。
        branch: String,
    },
}

/// 一次加载的结果。
#[derive(Debug)]
pub struct Loaded {
    /// 本次用到的仓库清单（扫描得到或缓存）。
    pub repos: Arc<Repos>,
    /// 本次是否扫描了仓库。
    pub scanned: bool,
    /// 各仓库 `origin/HEAD` 指向的分支（相对路径为键，没设的不放）。
    pub origin_heads: BTreeMap<PathBuf, String>,
    /// 各仓库解析好的规格分支（只在 NMK 开启时计算；拿不到的不放）。
    pub spec_branches: BTreeMap<PathBuf, String>,
    /// 读自规格检出的仓库：检出这次加载时所在的提交（plan 的规格快照取它，O-54；读目录的不放）。
    pub spec_heads: BTreeMap<PathBuf, String>,
    /// 这次加载发现的规格分支变化（改写 O-66、外来内容 O-64），交给 NMK 记 journal 并通知在途的 K / N。
    pub moves: Vec<SpecMove>,
    /// 树里每个仓库的规格来源（相对路径为键）。
    pub sources: BTreeMap<PathBuf, SpecSource>,
    /// 不致命的提示：顶层规格、退回读目录的原因、同步被挡住、子仓库加载失败。
    pub notices: Vec<String>,
    /// 规格树；主树（工作区根）读不出来时 Err。
    pub tree: Result<WorkflowTree, String>,
}

/// 一个仓库在磁盘上的规格事实（读文件得到，阻塞）。
#[derive(Debug, Default)]
struct DiskFacts {
    /// 仓库目录里有规格。
    dir_spec: bool,
    /// 仓库目录 root.md 的 `目标分支：`（未提交也算）。
    dir_decl: Option<String>,
    /// 规格检出 root.md 的 `目标分支：`。
    checkout_decl: Option<String>,
}

/// 加载工作区的规格树。
///
/// 例：`/w`（非 git）下 `core/a`、`svc/b` 各有规格，NMK 关闭 -> 虚拟根 + 2 棵读目录的子树，`sources` 全是 Directory。
pub async fn load(request: LoadRequest) -> Loaded {
    let LoadRequest {
        workspace,
        repos,
        nmk,
    } = request;
    let (repos, scanned) = match repos {
        Some(repos) => (repos, false),
        None => {
            let root = workspace.clone();
            let found = crate::task::spawn_blocking(move || workspace_repos::discover(&root))
                .await
                .unwrap_or_default();
            (Arc::new(found), true)
        }
    };
    // 各仓库 `origin/HEAD`（只读本地引用，G12）。
    let mut origin_heads = BTreeMap::new();
    for repo in &repos.list {
        if let Ok(Some(branch)) = crate::nmk_target::origin_head(&repo.path).await {
            origin_heads.insert(repo.rel.clone(), branch);
        }
    }
    let dir = nmk.as_ref().and_then(|nmk| nmk.dir.clone());
    let (top_spec, disk) = {
        let workspace = workspace.clone();
        let repos = repos.clone();
        let dir = dir.clone();
        crate::task::spawn_blocking(move || disk_facts(&workspace, &repos, dir.as_deref()))
            .await
            .unwrap_or_default()
    };
    let mut plan = Vec::new();
    let mut sources = BTreeMap::new();
    let mut spec_branches = BTreeMap::new();
    let mut spec_heads = BTreeMap::new();
    let mut moves = Vec::new();
    let mut notices = Vec::new();
    if top_spec {
        // 非 git 顶层的旧规格：照旧显示在树里，但不进 NMK（投影与图都跳过不属于仓库的树）。
        plan.push(SpecRead {
            rel: PathBuf::new(),
            root: workspace.clone(),
            migrate: true,
        });
        sources.insert(PathBuf::new(), SpecSource::Directory);
        if nmk.as_ref().is_some_and(|nmk| nmk.engaged) {
            notices.push(TOP_LEVEL_NOTICE.to_owned());
        }
    }
    for (repo, facts) in repos.list.iter().zip(disk) {
        let directory = SpecRead {
            rel: repo.rel.clone(),
            root: repo.path.clone(),
            migrate: true,
        };
        let (Some(nmk), Some(dir)) = (nmk.as_ref(), dir.as_deref()) else {
            // 规格分支与 NMK 开关无关（普通 agent 的 add-step 也写它）：只解析，不建检出。
            if let Ok(branch) = crate::nmk_target::pick_default(
                facts.dir_decl.as_deref(),
                origin_heads.get(&repo.rel).map(String::as_str),
            ) {
                spec_branches.insert(repo.rel.clone(), branch);
            }
            if facts.dir_spec {
                if nmk.is_some() {
                    notices.push(format!("{}：没有 gsdv 存储目录，读仓库目录", repo.name));
                }
                plan.push(directory);
                sources.insert(repo.rel.clone(), SpecSource::Directory);
            }
            continue;
        };
        let checkout = Checkout::of(dir, repo);
        // 声明稳定读取：检出里有声明用它，否则读仓库目录里的 root.md（未提交也算，用来引导没有 origin 的仓库）。
        let decl = facts.checkout_decl.clone().or(facts.dir_decl.clone());
        let branch = match crate::nmk_target::pick_default(
            decl.as_deref(),
            origin_heads.get(&repo.rel).map(String::as_str),
        ) {
            Ok(branch) => branch,
            Err(error) => {
                if facts.dir_spec {
                    notices.push(format!("{}：{error}；暂读仓库目录", repo.name));
                    plan.push(directory);
                    sources.insert(repo.rel.clone(), SpecSource::Directory);
                }
                continue;
            }
        };
        spec_branches.insert(repo.rel.clone(), branch.clone());
        // The head seen before: the last installed load's, else the checkout's own record.
        let before = match nmk.known_heads.get(&repo.rel) {
            Some((seen, head)) if *seen == branch => Some(head.clone()),
            // The spec branch itself changed (a new `目标分支：`): nothing to compare.
            Some(_) => None,
            None => checkout.current().await,
        };
        let synced = spec_source::sync(&repo.path, &checkout, &branch).await;
        if let (Some(old), Ok(Synced::Ready(new))) = (before, &synced)
            && old != *new
        {
            let rewritten = crate::nmk_trunk::left_branch(&repo.path, &old, new).await;
            let code = crate::nmk_trunk::code_moved(&repo.path, &old, new).await;
            if rewritten || code {
                moves.push(SpecMove {
                    repo: repo.rel.clone(),
                    branch: branch.clone(),
                    old,
                    new: new.clone(),
                    rewritten,
                    code,
                });
            }
        }
        // The commit the tree is read from: the branch head, or the old commit a blocked sync
        // left the checkout on.
        let head = match &synced {
            Ok(Synced::Ready(head)) => Some(head.clone()),
            Ok(Synced::Blocked(_)) => checkout.current().await,
            _ => None,
        };
        let fallback = match synced {
            Ok(Synced::Ready(_)) => None,
            Ok(Synced::Blocked(paths)) => {
                notices.push(format!(
                    "{}：规格检出 {} 里的未提交改动挡住了同步（{}），显示的是旧提交的内容",
                    repo.name,
                    checkout.work.display(),
                    paths.join(", ")
                ));
                None
            }
            Ok(Synced::NoBranch) => Some(format!(
                "{}：规格分支 {branch} 还不存在（仓库没有提交？），暂读仓库目录",
                repo.name
            )),
            Ok(Synced::NoSpec) => Some(format!(
                "{}：规格分支 {branch} 上还没有 gsdv-spec，暂读仓库目录（提交到 {branch} 后 NMK 才看得见）",
                repo.name
            )),
            Err(error) => Some(format!(
                "{}：规格检出同步失败：{error:#}；暂读仓库目录",
                repo.name
            )),
        };
        match fallback {
            None => {
                plan.push(SpecRead {
                    rel: repo.rel.clone(),
                    root: checkout.root.clone(),
                    migrate: false,
                });
                if let Some(head) = head {
                    spec_heads.insert(repo.rel.clone(), head);
                }
                sources.insert(repo.rel.clone(), SpecSource::Checkout { checkout, branch });
            }
            Some(reason) if facts.dir_spec => {
                notices.push(reason);
                plan.push(directory);
                sources.insert(repo.rel.clone(), SpecSource::Directory);
            }
            // 仓库目录也没有规格：这个仓库不进树（G6=b），留给工作区 N `spec init`。
            Some(_) => {}
        }
    }
    let loaded = {
        let workspace = workspace.clone();
        crate::task::spawn_blocking(move || workflow::load_workspace_workflow(&workspace, &plan))
            .await
            .unwrap_or_else(|error| Err(error.to_string()))
    };
    let tree = loaded.map(|(tree, errors)| {
        notices.extend(
            errors
                .into_iter()
                .map(|(rel, error)| format!("{}：{error}", rel.display())),
        );
        tree
    });
    hold().await;
    Loaded {
        repos,
        scanned,
        origin_heads,
        spec_branches,
        spec_heads,
        moves,
        sources,
        notices,
        tree,
    }
}

/// 目录下规格根文件的 `目标分支：` 声明（未提交也算）；没有规格或没写时 None。
///
/// 适用场景：解析规格分支（加载、`gsdv spec graph`）。例：`/r`（root.md 写 `目标分支：main`）-> `Some("main")`。
pub fn root_decl(root: &Path) -> Option<String> {
    workflow::workflow_root_content(root).and_then(|text| {
        spec_refs::parse(&text, Level::Repo)
            .decl(DeclKey::TargetBranch)
            .map(str::to_owned)
    })
}

/// 读磁盘上的规格事实：顶层是否有不属于仓库的规格，以及每个仓库（与 `repos.list` 同序）的目录 / 检出声明。
///
/// 例：`/w`（非 git）有 `gsdv-spec/`、`svc/b` 有规格 -> `(true, [DiskFacts{dir_spec: true, ..}])`。
fn disk_facts(workspace: &Path, repos: &Repos, dir: Option<&Path>) -> (bool, Vec<DiskFacts>) {
    let top_spec = repos.by_rel(Path::new("")).is_none() && workflow::has_workflow_spec(workspace);
    let decl = root_decl;
    let facts = repos
        .list
        .iter()
        .map(|repo| DiskFacts {
            dir_spec: workflow::has_workflow_spec(&repo.path),
            dir_decl: decl(&repo.path),
            checkout_decl: dir.and_then(|dir| decl(&Checkout::of(dir, repo).root)),
        })
        .collect();
    (top_spec, facts)
}

/// NMK 看到的树：去掉不属于任何仓库的主树（非 git 顶层的旧规格），子仓库不变。
///
/// 适用场景：投影 `nmk_requirements` 前。例：非 git 顶层有旧规格 -> 虚拟根 + 原子树；根是仓库 -> 原样（借用）。
pub fn nmk_tree<'a>(tree: &'a WorkflowTree, repos: &Repos) -> std::borrow::Cow<'a, WorkflowTree> {
    if tree.is_virtual() || repos.by_rel(&tree.repo_path).is_some() {
        return std::borrow::Cow::Borrowed(tree);
    }
    std::borrow::Cow::Owned(WorkflowTree {
        sub_workflows: tree.sub_workflows.clone(),
        ..WorkflowTree::default()
    })
}
