//! K 画像：M 为 development 变更挑 K 时的全局信息（nmk-v2-design §5.3）。
//!
//! drain 里只拷贝台账（`Input`），git 和文件读取由 `nmk_profile_facts` 在后台完成，
//! 这里把两者拼成有界的 `Profiles`，再渲染成 M 读的几行文本。
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::PathBuf;

/// 画像最多列出的 K 行数，其余合成一行计数（E11）。
pub const MAX_ROWS: usize = 6;
/// 每个 K 参与统计的最近变更数（E11）。
pub const RECENT_CHANGES: usize = 10;
/// 相关文件按目录前几级聚合，例如 2 -> `src/telegram/`。
const GROUP_DEPTH: usize = 2;
/// 每行最多显示的目录组数。
const MAX_GROUPS: usize = 3;
/// 每行最多显示的同 step / 同 task 变更数。
const MAX_LISTED: usize = 3;
/// 最多列出的在途冲突，其余合成一行计数。
const MAX_CONFLICTS: usize = 4;
/// 数据未就绪（前置批次未上线、provider 格式不认识）时显示的值。
pub const UNKNOWN: &str = "未知";

/// 一次（变更, K）工作改过哪些文件的来源；路径都相对仓库根。
/// Example: 已合入 -> Listed(["src/a.rs"])；已交付 -> Commits{head}。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FileSource {
    /// 台账已记下的文件。
    Listed(Vec<String>),
    /// 主干与交付头的共同祖先到交付头之间的 diff。
    Commits {
        /// 终点提交。
        head: String,
    },
    /// K 的 worktree 相对起点的未交付改动（含未跟踪文件）。
    Tree {
        /// worktree 根目录。
        path: PathBuf,
    },
}

/// 一次（变更, K）工作及其文件来源。Example: (c84, k3, Listed([...]))。
#[derive(Debug, Clone)]
pub struct Work {
    /// 变更 ID。
    pub change: String,
    /// 做这份工作的 K。
    pub worker: String,
    /// 变更所在仓库的绝对路径，git 在这里跑。
    pub repo: PathBuf,
    /// 仓库相对工作区的路径；文件以它为前缀成为（仓库, 路径）键（设计 3.10），根仓库为空。
    pub prefix: PathBuf,
    /// 变更车道的分支 ref，交付从它与交付头的共同祖先算起，例如 "refs/heads/release/3.2"。
    pub trunk: String,
    /// 文件来源；None 表示还没有可读的改动。
    pub source: Option<FileSource>,
}

/// K 的进程状态。Example: 停放的 K -> Parked。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum WorkerStatus {
    /// 进程在跑且正在一轮里。
    Busy,
    /// 进程在跑或可直接启动，当前空闲。
    Idle,
    /// 进程启动后一直没有连接 gsdv（可能停在交互对话框），派工送不到。
    NotReady,
    /// provider 失败了它的上一轮（429、过载、并发上限），gsdv 正按退避重投。
    ProviderRetry,
    /// 已停放，派工会自动恢复。
    Parked,
    /// 被重复熔断停下，只有用户能恢复。
    Tripped,
    /// 用户从菜单停止。
    Stopped,
}

impl WorkerStatus {
    /// 显示文字，例如 Parked -> "停放"。
    fn label(self) -> &'static str {
        match self {
            Self::Busy => "忙",
            Self::Idle => "空闲",
            Self::NotReady => "未就绪（未连接，可能停在对话框）",
            Self::ProviderRetry => "provider 失败，gsdv 重试中",
            Self::Parked => "停放",
            Self::Tripped => "熔断",
            Self::Stopped => "用户停止",
        }
    }
}

/// K 活动变更所处阶段。Example: 结果在集成队列 -> Integrating。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    /// 正在开发。
    Developing,
    /// 结果正在进集成目录（门槛）。
    Integrating,
    /// 结果等 M 或用户裁定。
    AwaitingVerdict,
}

impl Phase {
    /// 显示文字，例如 AwaitingVerdict -> "待验"。
    fn label(self) -> &'static str {
        match self {
            Self::Developing => "开发中",
            Self::Integrating => "集成中",
            Self::AwaitingVerdict => "待验",
        }
    }
}

/// K 在某个变更上的结论。Example: 用户验收通过 -> Accepted。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// 派了工还没交付。
    Open,
    /// 交付了，尚未送验。
    Delivered,
    /// 送验中。
    Pending,
    /// 验收通过。
    Accepted,
    /// 被退回。
    Returned,
    /// 被新 plan 作废。
    Superseded,
}

impl Verdict {
    /// 显示文字，例如 Returned -> "退回"。
    fn label(self) -> &'static str {
        match self {
            Self::Open => "进行中",
            Self::Delivered => "已交付",
            Self::Pending => "待验",
            Self::Accepted => "通过",
            Self::Returned => "退回",
            Self::Superseded => "作废",
        }
    }
}

/// 最近一轮上下文用量（第 3 批 `nmk_usage` 提供）。Example: 290k / 475k。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Usage {
    /// 最近一轮输入 token。
    pub used: u64,
    /// 模型上下文窗口。
    pub window: u64,
}

/// 本 step 的 case 在主干 Catalog 里的实现情况（第 2 批提供）。Example: 2 / 3。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CaseStatus {
    /// Catalog 里有 Suite 声明的 case 数。
    pub implemented: usize,
    /// 本 step 的 case 总数。
    pub total: usize,
}

/// 从台账拷出的一个 K。Example: k3，空闲，最近做过 c80、c78。
#[derive(Debug, Clone)]
pub struct WorkerInput {
    /// K 的 ID。
    pub id: String,
    /// 卡片名。
    pub label: String,
    /// Agent / 模型，例如 "codex/gpt-6.2-sol"。
    pub agent: String,
    /// 进程状态。
    pub status: WorkerStatus,
    /// 没有未完成的派工（可立即接活）。
    pub free: bool,
    /// 活动变更及阶段。
    pub active: Option<(String, Phase)>,
    /// 排在活动变更之后的变更。
    pub queued: Vec<String>,
    /// 做过本 step 的变更及结论，新的在前。
    pub same_step: Vec<(String, Verdict)>,
    /// 做过同 task 其他 step 的变更，新的在前。
    pub same_task: Vec<String>,
    /// 最近参与的变更，新的在前，最多 `RECENT_CHANGES` 个。
    pub recent: Vec<String>,
    /// worktree 根目录与它所在车道的分支 ref（算落后几个提交）；None 表示没有 worktree。
    pub tree: Option<(PathBuf, String)>,
    /// worktree 所在仓库（相对工作区），例如 "svc/a"；根仓库为空。
    pub repo: Option<PathBuf>,
}

/// 另一个在途变更：与本 step 相关文件重合时成为冲突行。Example: c3 · "shop-web · main" · [k1] ·
/// Some("m1")。
#[derive(Debug, Clone)]
pub struct OpenChange {
    /// 变更 ID，例如 "c3"。
    pub change: String,
    /// 它的车道显示名，例如 "svc/a · release/3.2"。
    pub lane: String,
    /// 它的 K，例如 ["k1"]。
    pub workers: Vec<String>,
    /// 它属于别的 M 时那个 M（K 不能派给它，合入按集成顺序等待），例如 Some("m1")；同一个 M 为 None。
    pub other_manager: Option<String>,
}

/// drain 里拷出的画像输入，后台任务只读它。Example: c84 / step marjie / k3、k5。
#[derive(Debug, Clone)]
pub struct Input {
    /// 待派的变更。
    pub change: String,
    /// step 的显示名。
    pub step: String,
    /// workspace 根目录（store 目录由它决定）。
    pub workspace: PathBuf,
    /// step 所在仓库的绝对路径（step 正文里的路径相对它）；None 表示找不到 step。
    pub repo: Option<PathBuf>,
    /// step 所在仓库相对工作区的路径，相关文件以它为前缀。
    pub prefix: PathBuf,
    /// step 车道的分支 ref，例如 "refs/heads/main"（case 状态读它的 Catalog）。
    pub trunk: String,
    /// step 所在仓库的规格分支，step 文档从这里读，例如 "main"。
    pub spec_branch: String,
    /// step 所在文档（相对仓库根）与 step 的 6 位 ID。
    pub step_doc: Option<(PathBuf, String)>,
    /// 同 step、同 task 的历史变更（不含本变更）。
    pub history: Vec<String>,
    /// 其他在途变更（不论哪个 M）。
    pub open: Vec<OpenChange>,
    /// 需要读文件集的（变更, K）工作。
    pub works: Vec<Work>,
    /// 该 M 的全部 K。
    pub workers: Vec<WorkerInput>,
    /// 各 K 最近读到的上下文用量；第 3 批之前为空。
    pub usage: BTreeMap<String, Usage>,
    /// case 实现情况；第 2 批之前为 None。
    pub cases: Option<CaseStatus>,
    /// gsdv 按 smoke 规则会选的 K；None 表示会新建。
    pub hint: Option<String>,
}

/// 后台读出的事实。Example: (c80, k3) -> {src/a.rs}；step 正文提到 src/b.rs。
#[derive(Debug, Default)]
pub struct Facts {
    /// 每份（变更, K）工作改过的文件。
    pub files: BTreeMap<(String, String), BTreeSet<String>>,
    /// step 正文里提到、且在仓库里存在的路径。
    pub step_paths: BTreeSet<String>,
    /// 每个 K 的 worktree：可取得的落后主干提交数。
    pub trees: BTreeMap<String, u64>,
}

/// worktree 情况。Example: 落后 2 个提交。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TreeState {
    /// 没有 worktree（停放或从未派工）。
    Missing,
    /// 有 worktree。
    Present {
        /// 落后主干的提交数；None 为算不出。
        behind: Option<u64>,
    },
}

/// 一个 K 的画像行。Example: k3 · 空闲 · 本 step c80 通过 · src/telegram/ 14。
#[derive(Debug, Clone, Serialize)]
pub struct Row {
    /// K 的 ID。
    pub id: String,
    /// 卡片名。
    pub label: String,
    /// Agent / 模型。
    pub agent: String,
    /// 进程状态。
    pub status: WorkerStatus,
    /// 没有未完成的派工。
    pub free: bool,
    /// 活动变更及阶段。
    pub active: Option<(String, Phase)>,
    /// 队列。
    pub queued: Vec<String>,
    /// 做过本 step 的变更及结论。
    pub same_step: Vec<(String, Verdict)>,
    /// 做过同 task 其他 step 的变更。
    pub same_task: Vec<String>,
    /// 与本 step 相关文件的重合，按目录聚合，多的在前。
    pub overlap: Vec<(String, usize)>,
    /// worktree 情况。
    pub tree: TreeState,
    /// worktree 所在仓库的显示名（根仓库为 "."）；None 表示没有 worktree。
    pub repo: Option<String>,
    /// 上下文用量；None 显示“未知”。
    pub context: Option<Usage>,
}

/// 一个在途变更与本 step 相关文件的重合。Example: c85（k5）src/telegram/ 3。
#[derive(Debug, Clone, Serialize)]
pub struct Conflict {
    /// 在途变更。
    pub change: String,
    /// 它的车道（仓库 · 目标分支），例如 "svc/a · release/3.2"。
    pub lane: String,
    /// 持有它的 K。
    pub workers: Vec<String>,
    /// 它属于别的 M 时那个 M，例如 Some("m1")；同一个 M 为 None。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub manager: Option<String>,
    /// 重合路径，按目录聚合。
    pub overlap: Vec<(String, usize)>,
}

/// 一次画像结果。Example: c84 的 6 行 K + 1 个冲突。
#[derive(Debug, Clone, Serialize)]
pub struct Profiles {
    /// 待派的变更。
    pub change: String,
    /// step 的显示名。
    pub step: String,
    /// 本 step 相关文件数。
    pub related: usize,
    /// 排好序的 K 行，最多 `MAX_ROWS`。
    pub rows: Vec<Row>,
    /// 未列出的 K 数。
    pub hidden: usize,
    /// 在途冲突，最多 `MAX_CONFLICTS`。
    pub conflicts: Vec<Conflict>,
    /// 未列出的在途冲突数。
    pub hidden_conflicts: usize,
    /// case 实现情况；None 显示“未知”。
    pub cases: Option<CaseStatus>,
    /// gsdv 按 smoke 规则会选的 K（仅供参考）；None 表示会新建。
    pub hint: Option<String>,
}

/// 相关文件按目录前 `GROUP_DEPTH` 级聚合计数，多的在前，最多 `MAX_GROUPS` 组。
/// Example: [src/t/a.rs, src/t/b.rs, Makefile] -> [("src/t/", 2), ("Makefile", 1)]。
fn group(files: &BTreeSet<&str>) -> Vec<(String, usize)> {
    let mut counts = BTreeMap::<String, usize>::new();
    for file in files {
        let parts: Vec<&str> = file.split('/').collect();
        // 根目录下的文件本身就是一组；更深的取前两级目录。
        let key = if parts.len() == 1 {
            (*file).to_owned()
        } else {
            let depth = GROUP_DEPTH.min(parts.len() - 1);
            format!("{}/", parts[..depth].join("/"))
        };
        *counts.entry(key).or_default() += 1;
    }
    let mut groups: Vec<(String, usize)> = counts.into_iter().collect();
    groups.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    groups.truncate(MAX_GROUPS);
    groups
}

/// 组内文件总数，用于排序。Example: [("src/", 3), ("a", 1)] -> 4。
fn weight(groups: &[(String, usize)]) -> usize {
    groups.iter().map(|(_, n)| n).sum()
}

/// 把输入和后台事实拼成画像：相关文件 = 同 step / 同 task 历史改过的 ∪ step 正文提到的；
/// 每个 K 看最近 `RECENT_CHANGES` 个变更的文件与之重合；排序为（做过本 step、相关度、空闲）。
/// Example: k3 做过本 step、k5 只碰过同目录 -> k3 在前。
pub fn assemble(input: &Input, facts: &Facts) -> Profiles {
    let files_of = |change: &str| -> BTreeSet<&str> {
        facts
            .files
            .iter()
            .filter(|((c, _), _)| c == change)
            .flat_map(|(_, files)| files.iter().map(String::as_str))
            .collect()
    };
    // step 正文提到的目录以 `/` 结尾，匹配其下所有文件；其余按文件精确匹配。
    let dirs: Vec<&str> = facts
        .step_paths
        .iter()
        .map(String::as_str)
        .filter(|path| path.ends_with('/'))
        .collect();
    let mut related: BTreeSet<&str> = facts
        .step_paths
        .iter()
        .map(String::as_str)
        .filter(|path| !path.ends_with('/'))
        .collect();
    for change in &input.history {
        related.extend(files_of(change));
    }
    let is_related =
        |file: &str| related.contains(file) || dirs.iter().any(|dir| file.starts_with(dir));
    let mut rows: Vec<Row> = input
        .workers
        .iter()
        .map(|worker| {
            let touched: BTreeSet<&str> = worker
                .recent
                .iter()
                .filter_map(|change| facts.files.get(&(change.clone(), worker.id.clone())))
                .flat_map(|files| files.iter().map(String::as_str))
                .filter(|file| is_related(file))
                .collect();
            let tree = match &worker.tree {
                Some(_) => TreeState::Present {
                    behind: facts.trees.get(&worker.id).copied(),
                },
                None => TreeState::Missing,
            };
            Row {
                id: worker.id.clone(),
                label: worker.label.clone(),
                agent: worker.agent.clone(),
                status: worker.status,
                free: worker.free,
                active: worker.active.clone(),
                queued: worker.queued.clone(),
                same_step: worker.same_step.clone(),
                same_task: worker.same_task.clone(),
                overlap: group(&touched),
                tree,
                repo: worker.repo.as_ref().map(|repo| {
                    if repo.as_os_str().is_empty() {
                        ".".to_owned()
                    } else {
                        repo.display().to_string()
                    }
                }),
                context: input.usage.get(&worker.id).copied(),
            }
        })
        .collect();
    rows.sort_by_key(|row| {
        (
            std::cmp::Reverse(row.same_step.len()),
            std::cmp::Reverse(weight(&row.overlap)),
            !row.free,
            super::nmk_scheduler::serial(&row.id),
        )
    });
    let hidden = rows.len().saturating_sub(MAX_ROWS);
    rows.truncate(MAX_ROWS);
    let mut conflicts: Vec<Conflict> = input
        .open
        .iter()
        .filter_map(|open| {
            // 只列真正改到相关文件的 K，例如 c85 的 k5 碰了、k6 没碰 -> 只列 k5。
            let mut overlap = BTreeSet::<&str>::new();
            let mut holders = Vec::new();
            for worker in &open.workers {
                let Some(files) = facts.files.get(&(open.change.clone(), worker.clone())) else {
                    continue;
                };
                let mut touched = files
                    .iter()
                    .map(String::as_str)
                    .filter(|f| is_related(f))
                    .peekable();
                if touched.peek().is_some() {
                    holders.push(worker.clone());
                }
                overlap.extend(touched);
            }
            (!overlap.is_empty()).then(|| Conflict {
                change: open.change.clone(),
                lane: open.lane.clone(),
                workers: holders,
                manager: open.other_manager.clone(),
                overlap: group(&overlap),
            })
        })
        .collect();
    conflicts.sort_by_key(|c| std::cmp::Reverse(weight(&c.overlap)));
    let hidden_conflicts = conflicts.len().saturating_sub(MAX_CONFLICTS);
    conflicts.truncate(MAX_CONFLICTS);
    Profiles {
        change: input.change.clone(),
        step: input.step.clone(),
        related: related.len() + dirs.len(),
        rows,
        hidden,
        conflicts,
        hidden_conflicts,
        cases: input.cases,
        hint: input.hint.clone(),
    }
}

/// 目录组的显示文字。Example: [("src/t/", 2), ("Makefile", 1)] -> "src/t/ 2 · Makefile 1"。
fn groups_text(groups: &[(String, usize)]) -> String {
    groups
        .iter()
        .map(|(dir, n)| format!("{dir} {n}"))
        .collect::<Vec<_>>()
        .join(" · ")
}

/// 一个 K 的一行。Example: "- k3「store」codex/gpt · 空闲 · 手上：无 · 本 step：c80 通过 · …"。
fn row_line(row: &Row) -> String {
    let mut line = format!("- {}", row.id);
    // 默认卡片名就是大写 ID（k3 -> K3），不重复显示。
    if !row.label.is_empty() && !row.label.eq_ignore_ascii_case(&row.id) {
        let _ = write!(line, "「{}」", row.label);
    }
    let _ = write!(line, " {} · {}", row.agent, row.status.label());
    let work = match &row.active {
        Some((change, phase)) => format!("{change} {}", phase.label()),
        None => "无".to_owned(),
    };
    let _ = write!(line, " · 手上：{work}");
    if !row.queued.is_empty() {
        let _ = write!(line, "，队列 {}", row.queued.join(" "));
    }
    if !row.same_step.is_empty() {
        let listed: Vec<String> = row
            .same_step
            .iter()
            .take(MAX_LISTED)
            .map(|(change, verdict)| format!("{change} {}", verdict.label()))
            .collect();
        let _ = write!(line, " · 本 step：{}", listed.join("，"));
    }
    if !row.same_task.is_empty() {
        let listed: Vec<&str> = row
            .same_task
            .iter()
            .take(MAX_LISTED)
            .map(String::as_str)
            .collect();
        let _ = write!(line, " · 同 task：{}", listed.join(" "));
    }
    let overlap = if row.overlap.is_empty() {
        "无".to_owned()
    } else {
        groups_text(&row.overlap)
    };
    let _ = write!(line, " · 相关：{overlap}");
    let tree = match row.tree {
        TreeState::Missing => "无".to_owned(),
        TreeState::Present { behind } => {
            let behind = behind.map_or_else(|| format!("落后{UNKNOWN}"), |n| format!("落后 {n}"));
            match &row.repo {
                Some(repo) => format!("{repo} {behind}"),
                None => behind,
            }
        }
    };
    let _ = write!(line, " · worktree：{tree}");
    let context = match row.context {
        Some(usage) if usage.window > 0 => format!(
            "{}% 已用（{}k/{}k）",
            usage.used * 100 / usage.window,
            usage.used / 1000,
            usage.window / 1000
        ),
        _ => UNKNOWN.to_owned(),
    };
    let _ = write!(line, " · 上下文：{context}");
    line
}

/// 渲染给 M 的画像文本，行数有界：标题 + ≤6 个 K + 计数 + ≤4 个冲突 + 计数 + case + 参考。
/// Example: "K 画像（c84 · step 批量下载 · 相关文件 12）\n- k3 …\n在途冲突：无\n…"；别的 M 的冲突行带
/// "c3 · shop-web · main · k1（属 m1：不能派给它的 K，合入按集成顺序等待）：src/settings/ 3"。
pub fn render(profiles: &Profiles) -> String {
    let mut text = format!(
        "K 画像（{} · step {} · 相关文件 {} · 各 K 按最近 {RECENT_CHANGES} 个变更统计）",
        profiles.change, profiles.step, profiles.related
    );
    if profiles.rows.is_empty() {
        text.push_str("\n- 还没有 K");
    }
    for row in &profiles.rows {
        text.push('\n');
        text.push_str(&row_line(row));
    }
    if profiles.hidden > 0 {
        let _ = write!(
            text,
            "\n- 另有 {} 个 K 未列出（相关度更低）",
            profiles.hidden
        );
    }
    if profiles.conflicts.is_empty() {
        text.push_str("\n在途冲突：无");
    } else {
        text.push_str("\n在途冲突：");
        for conflict in &profiles.conflicts {
            // Another M's change: its K is not yours, its landing comes in integration order.
            let owner = conflict
                .manager
                .as_deref()
                .map(|manager| format!("（属 {manager}：不能派给它的 K，合入按集成顺序等待）"))
                .unwrap_or_default();
            let _ = write!(
                text,
                "\n- {} · {} · {}{owner}：{}",
                conflict.change,
                conflict.lane,
                conflict.workers.join(" "),
                groups_text(&conflict.overlap)
            );
        }
        if profiles.hidden_conflicts > 0 {
            let _ = write!(text, "\n- 另有 {} 个", profiles.hidden_conflicts);
        }
    }
    let cases = profiles.cases.map_or_else(
        || UNKNOWN.to_owned(),
        |c| format!("{}/{} 已实现", c.implemented, c.total),
    );
    let _ = write!(text, "\ncase 状态：{cases}");
    let hint = profiles.hint.as_deref().unwrap_or("新建");
    let _ = write!(text, "\ngsdv 按 smoke 规则会选：{hint}（仅供参考）");
    text
}
