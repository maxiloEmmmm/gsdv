//! NMK 全局视图：由台账、需求投影、引用图与 events.jsonl 计算出的一页总览（纯函数）。
//!
//! 内容：需求与引用关系图（G6）、车道与 K 活动（G2）、阻塞清单与在途变更表。
//! drain 只拷出 [`Snapshot`]（台账摘要 + 投影 + 图的 Arc），journal 读取与计算在后台完成；
//! CLI / 前端只负责投递 [`Overview`] 生成的面板事件或 Markdown。

mod charts;
mod facts;
mod graph;
pub mod journal;
mod render;
pub mod request;
mod tables;

pub use facts::{Facts, Status};
pub use journal::Activity;

use crate::nmk_block::{BlockedAction, NmkBlock};
use crate::nmk_model::{LaneKey, NmkRequirement, NmkState, NmkTaskKind};
use crate::workspace::nmk::SpecFacts;
use crate::workspace::nmk::coord::{self, Phase};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::PathBuf;

/// 面板默认 id。例：`gsdv nmk overview` 不带 `--panel` -> `nmk-overview`。
pub const DEFAULT_PANEL: &str = "nmk-overview";

/// K 活动时间线覆盖的时长（分钟）。例：120 -> 近 2 小时。
pub const ACTIVITY_WINDOW_MIN: u64 = 120;

/// 台账里一个变更的摘要（只拷视图要用的字段）。
#[derive(Debug, Clone, PartialEq)]
pub struct Change {
    /// 变更 ID，例：`c12`。
    pub id: String,
    /// 变更所属 N 的 ID（step N 或其上层 N）。
    pub target: String,
    /// 工作类别。
    pub kind: NmkTaskKind,
    /// 在途阶段；已结束（合入或无需合入）为 `None`。
    pub phase: Option<Phase>,
    /// 已合入目标分支。
    pub landed: bool,
    /// 当前 plan 上派到的 K，例：`["k2"]`。
    pub workers: Vec<String>,
    /// 切出时记下的车道；还没建 worktree 时为 `None`。
    pub base: Option<LaneKey>,
    /// 阻塞项。
    pub blocks: Vec<Block>,
}

/// 一个阻塞项的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    /// 被挡的动作，例：`Land`。
    pub action: BlockedAction,
    /// 原因首行，例：`前置未完成：orbit-common#…`。
    pub reason: String,
    /// 首次产生的时间（Unix 毫秒）。
    pub since: u64,
    /// 还没完成的变更或决策号（`depend` / M 的 `block --wait`，按台账算），例：`["c13"]`。
    pub waits: Vec<String>,
}

/// 还没送达的一条交接（工作区 N 交给某节点的 N，2.12）：它的 N 还没打开过（O-56）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Handoff {
    /// 接收的 N，例：`n-…-cmyr-6zrr`。
    pub node: String,
    /// 交接说明首行。
    pub text: String,
    /// 交接时间（Unix 毫秒）。
    pub at: u64,
}

/// 一个 K 的摘要。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Worker {
    /// K 的 ID，例：`k2`。
    pub id: String,
    /// 显示名，例：`search smoke`。
    pub label: String,
    /// 一轮结束没有任何协议命令、手上的派工还没交付时的变更（O-29），例：`Some("c7")`。
    /// 台账里没有这一项（运行时状态）：由拷出快照的一方补上。
    pub undelivered: Option<String>,
    /// 当前派工（队列里最早的未交付变更），例：`Some("c23")`。
    pub active: Option<String>,
    /// 在等什么：等空闲 worktree 时的排队位置、被 hold 时让出了 worktree（O-47），或 hold 写明在等的
    /// 变更 / 决策（O-53），例：`Some("等 worktree：前面 1 个")`、`Some("已让出 worktree · 等 c20")`、
    /// `Some("等 d24")`。运行时状态：由拷出快照的一方补上。
    pub waiting: Option<String>,
}

/// 台账摘要：变更与 K。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Ledger {
    /// 全部变更，按编号排序。
    pub changes: Vec<Change>,
    /// 全部 K，按 ID 排序。
    pub workers: Vec<Worker>,
    /// 还没送达的交接，按时间排序。
    pub handoffs: Vec<Handoff>,
    /// 本地目标分支落后远端的车道（O-64，最近一次只读 fetch 的结果）：（车道，提示），例：
    /// `("orbit-api · main", "本地 main 落后 origin/main 3 个提交，请先 pull（…）")`。
    /// 运行时状态：由拷出快照的一方补上。
    pub remotes: Vec<(String, String)>,
    /// gsdv 给单个 step 另设的目标分支（图 ID -> 分支）。
    pub step_branches: BTreeMap<String, String>,
}

/// drain 拷出的计算输入：台账摘要、需求投影与引用图（Arc，拷贝便宜）。
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    /// 工作区根目录（journal 位置由它决定）。
    pub workspace: PathBuf,
    /// 台账摘要。
    pub ledger: Ledger,
    /// 需求投影（N 节点）。
    pub requirements: Vec<NmkRequirement>,
    /// 仓库、引用图与规格分支。
    pub facts: SpecFacts,
}

/// 一个 G2 图：不含数据的规格与行（面板更新时只换行，标记按 key 过渡）。
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    /// 规格（不含 `data`）。
    pub spec: Value,
    /// 数据行。
    pub data: Vec<Value>,
}

/// 一张表：列名与行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// 列名。
    pub columns: Vec<String>,
    /// 行（与列等长）。
    pub rows: Vec<Vec<String>>,
}

/// 一个统计数字。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stat {
    /// 块 id，例：`ov-open`。
    pub id: &'static str,
    /// 标签，例：`在途`。
    pub label: &'static str,
    /// 数值文本，例：`3`、`1/2`。
    pub value: String,
    /// 需要关注时为 `bad`，否则 `neutral`。
    pub tone: &'static str,
}

/// 计算结果：一页总览的全部内容。
#[derive(Debug, Clone, PartialEq)]
pub struct Overview {
    /// 面板标题，例：`NMK 全局视图 · orbit`。
    pub title: String,
    /// 顶部统计。
    pub stats: Vec<Stat>,
    /// 需求与引用关系图（G6 options）。
    pub graph: Value,
    /// 车道（在途 / 待验 / 合入中）。
    pub lanes: Chart,
    /// K 忙闲时间线。
    pub activity: Chart,
    /// 阻塞清单（阻塞项与未就绪的在途变更）。
    pub attention: Table,
    /// 在途变更表。
    pub changes: Table,
    /// 还没送达的交接（等用户打开那个节点）。
    pub handoffs: Table,
}

impl Ledger {
    /// 从台账拷出摘要。适用场景：drain 内，O(变更数)。
    ///
    /// 例：c4 已验收且在合入队列 -> `Change{phase: Some(Landing), landed: false, …}`。
    pub fn from_state(state: &NmkState) -> Self {
        let mut changes: Vec<Change> = state
            .changes
            .iter()
            .map(|(id, change)| Change {
                id: id.clone(),
                target: change.target().to_owned(),
                kind: change.kind,
                phase: coord::open_change(state, id, change).then(|| coord::phase(change)),
                landed: change.landed_at.is_some(),
                workers: change
                    .current_workers()
                    .into_iter()
                    .map(str::to_owned)
                    .collect(),
                base: change.base.clone(),
                blocks: change
                    .blocks
                    .iter()
                    .map(|item| block(item, state))
                    .collect(),
            })
            .collect();
        changes.sort_by_key(|change| crate::nmk_scheduler::serial(&change.id));
        let workers = state
            .workers
            .iter()
            .map(|(id, worker)| Worker {
                id: id.clone(),
                label: worker.label.clone(),
                undelivered: None,
                active: state.active_assignment(id).map(str::to_owned),
                waiting: None,
            })
            .collect();
        let mut handoffs: Vec<Handoff> = state
            .handoffs
            .iter()
            .flat_map(|(node, notes)| {
                notes.iter().map(move |note| Handoff {
                    node: node.clone(),
                    text: note.text.lines().next().unwrap_or_default().to_owned(),
                    at: note.at,
                })
            })
            .collect();
        handoffs.sort_by_key(|handoff| handoff.at);
        Self {
            changes,
            workers,
            handoffs,
            remotes: Vec::new(),
            step_branches: state.branches.steps.clone(),
        }
    }
}

/// 一个阻塞项的摘要；在等变更 / 决策的以「等 X」开头（O-60）。
/// 例：Land "前置未完成：a\n…" -> `Block{action: Land, reason: "前置未完成：a", waits: []}`；
/// `depend d28` -> `reason: "等 d28 答复", waits: ["d28"]`（`waits` 是还没完成的目标）。
fn block(item: &NmkBlock, state: &NmkState) -> Block {
    Block {
        action: item.action.clone(),
        reason: item.reason_line(state),
        since: item.since,
        waits: item
            .left(state)
            .iter()
            .map(|target| target.id().to_owned())
            .collect(),
    }
}

/// 计算一页总览。适用场景：后台任务，`activity` 来自 [`journal::read_tail`]。
///
/// 例：两条车道、c12 前置未完成 -> 关系图里 c12 的 step 呼吸，阻塞清单有一行「未就绪」。
pub fn build(snapshot: &Snapshot, activity: &[Activity], now_ms: u64) -> Overview {
    let facts = Facts::compute(snapshot);
    let name = snapshot
        .workspace
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    Overview {
        title: format!("NMK 全局视图 · {name}"),
        stats: facts.stats(activity, snapshot.ledger.workers.len()),
        graph: graph::spec(snapshot, &facts),
        lanes: charts::lanes(&facts),
        activity: charts::activity(&snapshot.ledger.workers, activity, now_ms),
        attention: tables::attention(&facts, now_ms),
        changes: tables::changes(&facts),
        handoffs: tables::handoffs(snapshot, now_ms),
    }
}
