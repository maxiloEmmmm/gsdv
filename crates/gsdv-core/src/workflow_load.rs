//! 工作区规格树加载（NMK 多仓库 3.1）：由仓库发现驱动，只把有规格的仓库放进树（G6=b）。
//!
//! 不论视图、不论 NMK 引擎是否运行，都从 gsdv 自管的规格检出读（`spec_source`，树里的路径是检出里的绝对
//! 路径）：仓库目录切在别的分支时树不变（O-19）。只有规格分支不可用（没有默认分支、分支上还没有规格）或没有
//! gsdv 存储目录时才读仓库目录。gsdv 不往仓库目录写任何运行文件（O-12）。
//! 顺序：git 同步（async）-> 读文件（`spawn_blocking`）。

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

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
    /// gsdv 设置的各仓库目标分支（台账 `TargetBranches::repos` 的副本），规格分支以它为准。
    /// 例：`{"svc/a": "release/1.0"}`。
    pub branches: BTreeMap<PathBuf, String>,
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
    /// 不致命的提示：顶层规格、退回读目录的原因、同步被挡住、读不到规格分支、子仓库加载失败。
    pub notices: Vec<String>,
    /// 这次没能从规格分支读到最新内容的仓库与原因（相对路径为键）：树里要么是检出停留的旧提交（带提示），
    /// 要么没有它。例：`{"svc/a": "规格检出同步失败：git rev-parse: …"}`。
    pub unread: BTreeMap<PathBuf, String>,
    /// 规格树；主树（工作区根）读不出来时 Err。
    pub tree: Result<WorkflowTree, String>,
}

/// 一个仓库在磁盘上的规格事实（读文件得到，阻塞）。
#[derive(Debug, Default)]
struct DiskFacts {
    /// 仓库目录里有规格。
    dir_spec: bool,
    /// 仓库目录 root.md 里还留着的旧 `目标分支：` 行（未提交也算；只在 gsdv 还没设置时用）。
    dir_decl: Option<String>,
}

/// 一个仓库这次从规格分支读到了什么。
#[derive(Debug)]
enum Read {
    /// 检出已在分支头：读它。
    Current {
        /// 规格分支，例：`main`。
        branch: String,
        /// 分支头（检出所在的提交）。
        head: String,
    },
    /// 检出里的未提交改动挡住了同步，检出留在旧提交上。
    Blocked {
        /// 规格分支。
        branch: String,
        /// 给人看的原因（挡住的路径）。
        reason: String,
    },
    /// 这次没读到分支头的规格：没有默认分支、分支不存在、分支上没有规格，或 git 出错。
    Unread {
        /// 规格分支；定不出时 None。
        branch: Option<String>,
        /// 给人看的原因。
        reason: String,
        /// git 没能回答（同步出错、读不了 origin/HEAD），而不是确定的「没有」。
        failed: bool,
    },
}

/// 同步一个仓库的规格检出到 `branch` 的头，并记下分支相对上一次装入的变化（O-64 / O-66）。
///
/// 适用场景：加载里每个能定出规格分支的仓库。例：`main` 前进了一个只改规格的提交 -> `Current`，没有 move；
/// git 同步出错 -> `Failed{reason: "规格检出同步失败：…"}`。
async fn sync_branch(
    repo: &workspace_repos::Repo,
    checkout: &Checkout,
    branch: String,
    nmk: &NmkLoad,
    moves: &mut Vec<SpecMove>,
) -> Read {
    // The head seen before: the last installed load's, else the checkout's own record.
    let before = match nmk.known_heads.get(&repo.rel) {
        Some((seen, head)) if *seen == branch => Some(head.clone()),
        // The spec branch itself changed (the user set another one in gsdv): nothing to compare.
        Some(_) => None,
        None => checkout.current().await,
    };
    let synced = spec_source::sync(&repo.path, checkout, &branch).await;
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
    match synced {
        Ok(Synced::Ready(head)) => Read::Current { branch, head },
        Ok(Synced::Blocked(paths)) => Read::Blocked {
            reason: format!(
                "规格检出 {} 里的未提交改动挡住了同步（{}）",
                checkout.work.display(),
                paths.join(", ")
            ),
            branch,
        },
        Ok(Synced::NoBranch) => Read::Unread {
            reason: format!("规格分支 {branch} 还不存在（仓库没有提交？）"),
            branch: Some(branch),
            failed: false,
        },
        Ok(Synced::NoSpec) => Read::Unread {
            reason: format!(
                "规格分支 {branch} 上还没有 gsdv-spec（提交到 {branch} 后 NMK 才看得见）"
            ),
            branch: Some(branch),
            failed: false,
        },
        Err(error) => Read::Unread {
            reason: format!("规格检出同步失败：{error:#}"),
            branch: Some(branch),
            failed: true,
        },
    }
}

/// 提交的短名（前 12 位）。例：`"3f2a9c0d1e2b4a5c…"` -> `"3f2a9c0d1e2b"`。
fn short(commit: &str) -> &str {
    commit.get(..12).unwrap_or(commit)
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
    // 各仓库 `origin/HEAD`（只读本地引用，G12）；git 读失败的原因留给「读不到规格分支」的提示。
    let mut origin_heads = BTreeMap::new();
    let mut origin_errors = BTreeMap::new();
    for repo in &repos.list {
        match crate::nmk_target::origin_head(&repo.path).await {
            Ok(Some(branch)) => {
                origin_heads.insert(repo.rel.clone(), branch);
            }
            Ok(None) => {}
            Err(error) => {
                origin_errors.insert(repo.rel.clone(), error.to_string());
            }
        }
    }
    let dir = nmk.as_ref().and_then(|nmk| nmk.dir.clone());
    let (top_spec, disk) = {
        let workspace = workspace.clone();
        let repos = repos.clone();
        crate::task::spawn_blocking(move || disk_facts(&workspace, &repos))
            .await
            .unwrap_or_default()
    };
    let mut plan = Vec::new();
    let mut sources = BTreeMap::new();
    let mut spec_branches = BTreeMap::new();
    let mut spec_heads = BTreeMap::new();
    let mut moves = Vec::new();
    let mut notices = Vec::new();
    let mut unread = BTreeMap::new();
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
        let setting = nmk.as_ref().and_then(|nmk| nmk.branches.get(&repo.rel));
        let (Some(nmk), Some(dir)) = (nmk.as_ref(), dir.as_deref()) else {
            // 规格分支与 NMK 开关无关（普通 agent 的 add-step 也写它）：只解析，不建检出。
            if let Ok(branch) = crate::nmk_target::pick_default(
                setting.or(facts.dir_decl.as_ref()).map(String::as_str),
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
        // gsdv 的设置优先；还没设（文档里的旧行尚未导入）时读旧行：检出里有用它，否则读仓库目录里的
        // root.md（未提交也算）。先读检出记录、再读它的 root.md：记录在文件之后写（`spec_source::sync`），
        // 有记录就有文件；同一份记录也决定下面「读到过它」，两者不会因为加载中途别的同步建好了检出而不一致。
        let recorded = checkout.current().await;
        let checkout_decl = match recorded {
            Some(_) if setting.is_none() => {
                let root = checkout.root.clone();
                crate::task::spawn_blocking(move || root_decl(&root))
                    .await
                    .unwrap_or_default()
            }
            _ => None,
        };
        let decl = setting
            .cloned()
            .or(checkout_decl)
            .or(facts.dir_decl.clone());
        let read = match crate::nmk_target::pick_default(
            decl.as_deref(),
            origin_heads.get(&repo.rel).map(String::as_str),
        ) {
            Ok(branch) => {
                spec_branches.insert(repo.rel.clone(), branch.clone());
                sync_branch(repo, &checkout, branch, nmk, &mut moves).await
            }
            // git could not read origin/HEAD: the branch is unknown this time, not absent.
            Err(error) => match origin_errors.get(&repo.rel) {
                Some(git) => Read::Unread {
                    branch: None,
                    reason: format!("{error}（读 origin/HEAD 失败：{git}）"),
                    failed: true,
                },
                None => Read::Unread {
                    branch: None,
                    reason: error.to_string(),
                    failed: false,
                },
            },
        };
        // (branch if known, reason, git failed rather than answered)
        let (branch, reason, failed) = match read {
            Read::Current { branch, head } => {
                plan.push(SpecRead {
                    rel: repo.rel.clone(),
                    root: checkout.root.clone(),
                    migrate: false,
                });
                spec_heads.insert(repo.rel.clone(), head);
                sources.insert(repo.rel.clone(), SpecSource::Checkout { checkout, branch });
                continue;
            }
            // Edits in the checkout hold it on its commit: never read from the directory.
            Read::Blocked { branch, reason } => (Some(branch), reason, true),
            Read::Unread {
                branch,
                reason,
                failed,
            } if !facts.dir_spec => (branch, reason, failed),
            Read::Unread { reason, .. } => {
                notices.push(format!("{}：{reason}；暂读仓库目录", repo.name));
                plan.push(directory);
                sources.insert(repo.rel.clone(), SpecSource::Directory);
                continue;
            }
        };
        // Not read from the branch head this time. A repository read from its spec branch
        // before keeps the checkout's last synced content, marked as such (its nodes and their
        // N stay; dropping them would stop the N); one git failed on says so; only one that
        // never had a spec stays out quietly (G6=b, left to the workspace N's `spec init`). The
        // record is the one read before the branch was chosen; a sync that ran since (Blocked
        // keeps it) only moves it to the commit the checkout now holds.
        let recorded = match recorded {
            Some(_) => checkout.current().await,
            None => None,
        };
        let branch = branch.or_else(|| {
            nmk.known_heads
                .get(&repo.rel)
                .map(|(branch, _)| branch.clone())
        });
        match (recorded, branch) {
            (Some(at), Some(branch)) => {
                notices.push(format!(
                    "{}：{reason}；显示的是规格检出停留的 {} 的内容，不是 {branch} 的最新提交",
                    repo.name,
                    short(&at)
                ));
                plan.push(SpecRead {
                    rel: repo.rel.clone(),
                    root: checkout.root.clone(),
                    migrate: false,
                });
                spec_heads.insert(repo.rel.clone(), at);
                sources.insert(repo.rel.clone(), SpecSource::Checkout { checkout, branch });
                unread.insert(repo.rel.clone(), reason);
            }
            (recorded, _) if recorded.is_some() || failed => {
                notices.push(format!("{}：{reason}；这次加载不含它", repo.name));
                unread.insert(repo.rel.clone(), reason);
            }
            _ => {}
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
        unread,
        tree,
    }
}

/// 目录下规格根文件里还留着的旧 `目标分支：` 行（未提交也算）；没有规格或没有这行时 None。
///
/// 适用场景：gsdv 还没设置时解析规格分支（加载、`gsdv spec graph`），之后由导入接手。例：`/r`（root.md 写
/// `目标分支：main`）-> `Some("main")`。
pub fn root_decl(root: &Path) -> Option<String> {
    workflow::workflow_root_content(root).and_then(|text| crate::spec_branch_line::first(&text))
}

/// 读磁盘上的规格事实：顶层是否有不属于仓库的规格，以及每个仓库（与 `repos.list` 同序）目录里的规格与声明
/// （检出的声明在每个仓库自己那一步、读过检出记录之后读）。
///
/// 例：`/w`（非 git）有 `gsdv-spec/`、`svc/b` 有规格 -> `(true, [DiskFacts{dir_spec: true, ..}])`。
fn disk_facts(workspace: &Path, repos: &Repos) -> (bool, Vec<DiskFacts>) {
    let top_spec = repos.by_rel(Path::new("")).is_none() && workflow::has_workflow_spec(workspace);
    let decl = root_decl;
    let facts = repos
        .list
        .iter()
        .map(|repo| DiskFacts {
            dir_spec: workflow::has_workflow_spec(&repo.path),
            dir_decl: decl(&repo.path),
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
