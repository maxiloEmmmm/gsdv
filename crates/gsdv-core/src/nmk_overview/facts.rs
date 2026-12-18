//! 由台账摘要、需求投影与引用图算出的视图事实：节点状态、车道计数、在途变更与需要关注的条目。
use super::{Activity, Change, Snapshot, Stat};
use crate::nmk_block::BlockedAction;
use crate::nmk_model::LaneKey;
use crate::spec_graph::{Graph, NodeKind};
use crate::workspace::nmk::coord::Phase;
use std::collections::{BTreeMap, HashMap};

/// 节点状态（图里的颜色）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// 没有在途变更，也没有完成的工作。
    NotStarted,
    /// 有在途变更（待派工 / 开发中 / 已交付 / 合入中）或部分完成。
    InProgress,
    /// 有交付等待用户验收。
    Review,
    /// 在途变更有阻塞项。
    Blocked,
    /// 递归完成。
    Done,
}

impl Status {
    /// 图例与表格里的名字。例：`Review` -> `待验`。
    pub fn label(self) -> &'static str {
        match self {
            Self::NotStarted => "未开始",
            Self::InProgress => "进行中",
            Self::Review => "待验",
            Self::Blocked => "阻塞",
            Self::Done => "完成",
        }
    }

    /// 节点填充色。例：`Blocked` -> 红。
    pub fn color(self) -> &'static str {
        match self {
            Self::NotStarted => "#94a3b8",
            Self::InProgress => "#2563eb",
            Self::Review => "#7c3aed",
            Self::Blocked => "#dc2626",
            Self::Done => "#16a34a",
        }
    }

    /// combo（task / project / 仓库）的浅底色。例：`Done` -> 浅绿。
    pub fn tint(self) -> &'static str {
        match self {
            Self::NotStarted => "#f8fafc",
            Self::InProgress => "#eff6ff",
            Self::Review => "#f5f3ff",
            Self::Blocked => "#fef2f2",
            Self::Done => "#f0fdf4",
        }
    }
}

/// 阶段的中文名。例：`Working` -> `开发中`。
pub fn phase_label(phase: Phase) -> &'static str {
    match phase {
        Phase::Submitted => "待派工",
        Phase::Working => "开发中",
        Phase::Delivered => "已交付",
        Phase::Review => "待验",
        Phase::Landing => "合入中",
    }
}

/// 被挡动作的中文名。例：`Work{agent: "k3"}` -> `k3 的工作`。
pub fn action_label(action: &BlockedAction) -> String {
    match action {
        BlockedAction::Land => "合入".to_owned(),
        BlockedAction::Work { agent } => format!("{agent} 的工作"),
        BlockedAction::Ready { agent } => format!("{agent} 未连接"),
        BlockedAction::Route { anchor, .. } => format!("等意图（{anchor}）"),
    }
}

/// 一个图节点的事实。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NodeFact {
    /// 状态。
    pub status: Status,
    /// 有在途变更但前置未完成：未完成的前置节点 ID，例：`["orbit-common#…/7a95g2"]`。
    pub unready: Vec<String>,
}

/// 一个在途变更的行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChangeRow {
    /// 变更 ID。
    pub id: String,
    /// 类别名，例：`development`。
    pub kind: String,
    /// 需求路径，例：`orbit-web / web / board / 收藏删除按钮`；找不到时为 N 的 ID。
    pub path: String,
    /// 车道名，例：`orbit-web · main`。
    pub lane: String,
    /// 阶段。
    pub phase: Phase,
    /// 当前 K，例：`k2`。
    pub workers: String,
    /// 阻塞项数。
    pub blocks: usize,
    /// 阻塞项在等的变更 / 决策号（去重、按出现顺序），例：`["d28"]`。
    pub waits: Vec<String>,
    /// 前置未完成。
    pub unready: bool,
}

/// 一条车道的计数。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LaneRow {
    /// 车道名，例：`orbit-api · release/1.0`。
    pub lane: String,
    /// 在途（待派工 / 开发中 / 已交付）。
    pub open: usize,
    /// 待验。
    pub review: usize,
    /// 合入中（已验收、排队合入）。
    pub landing: usize,
    /// 已合入。
    pub landed: usize,
}

/// 需要关注的一条：阻塞项，或前置未完成的在途变更。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AttentionRow {
    /// 变更 ID。
    pub change: String,
    /// 需求路径。
    pub path: String,
    /// 被挡的动作，例：`合入`；未就绪为 `未就绪`。
    pub action: String,
    /// 原因。
    pub reason: String,
    /// 产生时间（Unix 毫秒）；未就绪为 `None`。
    pub since: Option<u64>,
}

/// 视图事实。
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    /// 每个图节点的事实（下标同 `Graph::nodes`）。
    pub nodes: Vec<NodeFact>,
    /// 在途变更，按编号排序。
    pub changes: Vec<ChangeRow>,
    /// 车道，按名字排序。
    pub lanes: Vec<LaneRow>,
    /// 需要关注的条目，一个变更一行：有阻塞项的在前，其次未就绪，再次 K 未交付 / 等 worktree；
    /// 最后是本地目标分支落后远端的车道（O-64）。
    pub attention: Vec<AttentionRow>,
}

impl Facts {
    /// 计算视图事实。适用场景：后台，O(节点数 × combo 数)。
    ///
    /// 例：step 的在途变更有 Land 阻塞项 -> 该 step `Blocked`，它的 task 也 `Blocked`。
    pub fn compute(snapshot: &Snapshot) -> Self {
        let graph = snapshot.facts.graph.as_ref();
        let by_n: HashMap<&str, _> = snapshot
            .requirements
            .iter()
            .map(|node| (node.id.as_str(), node))
            .collect();
        // 每个图节点上的在途变更（变更所属 N 的节点）。
        let mut own: Vec<Vec<&Change>> = vec![Vec::new(); graph.nodes.len()];
        let mut rows = Vec::new();
        let mut lanes: BTreeMap<String, LaneRow> = BTreeMap::new();
        let mut attention = Vec::new();
        let mut unready_rows = Vec::new();
        for change in &snapshot.ledger.changes {
            let node = by_n.get(change.target.as_str());
            let at = node.and_then(|node| graph.find(&node.spec_id));
            let lane = lane_of(snapshot, change, at);
            let row = lanes.entry(lane.clone()).or_insert_with(|| LaneRow {
                lane: lane.clone(),
                ..LaneRow::default()
            });
            let Some(phase) = change.phase else {
                row.landed += usize::from(change.landed);
                continue;
            };
            match phase {
                Phase::Review => row.review += 1,
                Phase::Landing => row.landing += 1,
                Phase::Submitted | Phase::Working | Phase::Delivered => row.open += 1,
            }
            let path = node.map_or_else(|| change.target.clone(), |node| node.path.clone());
            let waits = at.map(|at| undone_waits(graph, at)).unwrap_or_default();
            for block in &change.blocks {
                attention.push(AttentionRow {
                    change: change.id.clone(),
                    path: path.clone(),
                    action: action_label(&block.action),
                    reason: block.reason.clone(),
                    since: Some(block.since),
                });
            }
            // 前置未完成、但还没有阻塞项的：提前标出（有阻塞项时那一行已经在清单里，O-39）。
            if !waits.is_empty() && change.blocks.is_empty() {
                unready_rows.push(AttentionRow {
                    change: change.id.clone(),
                    path: path.clone(),
                    action: "未就绪".to_owned(),
                    reason: format!("前置未完成：{}", waits.join("、")),
                    since: None,
                });
            }
            rows.push(ChangeRow {
                id: change.id.clone(),
                kind: change.kind.to_string(),
                path,
                lane,
                phase,
                workers: change.workers.join(", "),
                blocks: change.blocks.len(),
                waits: change.blocks.iter().flat_map(|block| &block.waits).fold(
                    Vec::new(),
                    |mut ids, id| {
                        if !ids.contains(id) {
                            ids.push(id.clone());
                        }
                        ids
                    },
                ),
                unready: !waits.is_empty(),
            });
            if let Some(at) = at {
                own[at].push(change);
            }
        }
        attention.extend(unready_rows);
        let path_of = |change: &str| {
            snapshot
                .ledger
                .changes
                .iter()
                .find(|row| row.id == change)
                .and_then(|row| by_n.get(row.target.as_str()))
                .map_or_else(String::new, |node| node.path.clone())
        };
        for worker in &snapshot.ledger.workers {
            // K 空闲但手上的派工没交付（O-29）：一轮结束没有任何协议命令。
            if let Some(change) = worker.undelivered.as_deref() {
                attention.push(AttentionRow {
                    change: change.to_owned(),
                    path: path_of(change),
                    action: format!("{} 的工作", worker.id),
                    reason: format!(
                        "{} {}：一轮结束没有任何 gsdv 命令",
                        worker.id,
                        crate::workspace::nmk::UNDELIVERED
                    ),
                    since: None,
                });
            }
            // K 在等空闲 worktree、被 hold 时让出了 worktree（O-47），或 hold 在等某个变更 / 决策（O-53）。
            if let (Some(status), Some(change)) = (&worker.waiting, worker.active.as_deref()) {
                attention.push(AttentionRow {
                    change: change.to_owned(),
                    path: path_of(change),
                    action: format!("{} 的工作", worker.id),
                    reason: status.clone(),
                    since: None,
                });
            }
        }
        let mut attention = one_row_per_change(attention);
        // 本地目标分支落后远端（O-64）：一条车道一行，排在变更之后。
        attention.extend(
            snapshot
                .ledger
                .remotes
                .iter()
                .map(|(lane, hint)| AttentionRow {
                    change: "—".to_owned(),
                    path: lane.clone(),
                    action: "pull".to_owned(),
                    reason: hint.clone(),
                    since: None,
                }),
        );
        let nodes = (0..graph.nodes.len())
            .map(|at| node_fact(graph, &own, at))
            .collect();
        Self {
            nodes,
            changes: rows,
            lanes: lanes
                .into_values()
                .filter(|row| row.open + row.review + row.landing + row.landed > 0)
                .collect(),
            attention,
        }
    }

    /// 顶部统计：在途、待验、阻塞、K 忙。
    ///
    /// 例：3 个在途、1 个待验、1 个阻塞、k1 正忙（共 2 个 K）-> `3`、`1`、`1`、`1/2`。
    pub fn stats(&self, activity: &[Activity], workers: usize) -> Vec<Stat> {
        let review = self
            .changes
            .iter()
            .filter(|row| row.phase == Phase::Review)
            .count();
        // 阻塞清单一个变更一行：数字与清单的行数一致。
        let blocked = self.attention.len();
        let busy = activity
            .iter()
            .filter(|item| item.end.is_none())
            .map(|item| item.agent.as_str())
            .collect::<std::collections::BTreeSet<_>>()
            .len();
        let tone = |bad: bool| if bad { "bad" } else { "neutral" };
        vec![
            Stat {
                id: "ov-open",
                label: "在途变更",
                value: self.changes.len().to_string(),
                tone: "neutral",
            },
            Stat {
                id: "ov-review",
                label: "待验",
                value: review.to_string(),
                tone: tone(review > 0),
            },
            Stat {
                id: "ov-blocked",
                label: "阻塞 / 未就绪",
                value: blocked.to_string(),
                tone: tone(blocked > 0),
            },
            Stat {
                id: "ov-busy",
                label: "K 忙 / 总数",
                value: format!("{busy}/{workers}"),
                tone: "neutral",
            },
        ]
    }
}

/// 把同一变更的多条关注合成一行（按首次出现的顺序）：被挡的动作与原因各自去重后用「；」连接，开始
/// 时间取最早的（O-39：3 个阻塞项曾显示成 5 行，窄栏里截断后看不出两行的差别）。
///
/// 例：c20 的「k4 的工作 / 等 c24 合入」与「k4 的工作 / k4 空闲 · 未交付…」->
/// 一行 `c20 · k4 的工作 · 等 c24 合入；k4 空闲 · 未交付…`。K 卡片的「等 d28」已被阻塞项的
/// 「等 d28 答复」说到，不再重复（O-60）。
fn one_row_per_change(rows: Vec<AttentionRow>) -> Vec<AttentionRow> {
    // 已有的一段说到了 text：相同，或以 text 加空格 / 「：」开头（「等 c2」不算说到「等 c20 合入」）。
    let covers = |part: &str, text: &str| {
        part.strip_prefix(text)
            .is_some_and(|rest| rest.is_empty() || rest.starts_with([' ', '：']))
    };
    let mut out: Vec<AttentionRow> = Vec::new();
    for row in rows {
        let Some(kept) = out.iter_mut().find(|kept| kept.change == row.change) else {
            out.push(row);
            continue;
        };
        for (field, text) in [
            (&mut kept.action, row.action),
            (&mut kept.reason, row.reason),
        ] {
            if !field.split('；').any(|part| covers(part, &text)) {
                field.push('；');
                field.push_str(&text);
            }
        }
        if kept.path.is_empty() {
            kept.path = row.path;
        }
        kept.since = match (kept.since, row.since) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }
    out
}

/// 变更的车道名：切出时记下的，否则按它的节点现在解析（gsdv 给 step 另设的 > 仓库默认分支）。
///
/// 例：base 为 (apps/orbit-web, main) -> `orbit-web · main`；没有默认分支 -> `orbit-worker · ?`。
fn lane_of(snapshot: &Snapshot, change: &Change, at: Option<usize>) -> String {
    let facts = &snapshot.facts;
    let key = change.base.clone().or_else(|| {
        let node = &facts.graph.nodes[at?];
        let branch = snapshot
            .ledger
            .step_branches
            .get(&node.id)
            .cloned()
            .or_else(|| facts.spec_branches.get(&node.repo).cloned())
            .unwrap_or_else(|| "?".to_owned());
        Some(LaneKey::new(node.repo.clone(), branch))
    });
    let Some(key) = key else {
        return "?".to_owned();
    };
    let repo = facts
        .repos
        .by_rel(&key.repo)
        .map(|repo| repo.name.clone())
        .unwrap_or_else(|| key.repo.display().to_string());
    let repo = if repo.is_empty() {
        ".".to_owned()
    } else {
        repo
    };
    format!("{repo} · {}", key.branch)
}

/// 节点等待的前置里还没完成的那些（去重，按出现顺序）。
///
/// 例：`[3]（前置：[1]，[2]）`，[1] 完成、[2] 没完成 -> `[[2] 的节点 ID]`。
fn undone_waits(graph: &Graph, at: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for wait in graph.waits(at) {
        let id = &graph.nodes[wait.from].id;
        if !graph.done(wait.from) && !out.contains(id) {
            out.push(id.clone());
        }
    }
    out
}

/// 一组在途变更的状态：阻塞 > 待验 > 进行中（`Status` 的顺序）；没有变更时 `None`。
///
/// 例：[开发中, 待验] -> `Review`；[开发中（有阻塞项）] -> `Blocked`。
fn status_of<'a>(changes: impl IntoIterator<Item = &'a Change>) -> Option<Status> {
    changes
        .into_iter()
        .map(|change| {
            if !change.blocks.is_empty() {
                Status::Blocked
            } else if change.phase == Some(Phase::Review) {
                Status::Review
            } else {
                Status::InProgress
            }
        })
        .max()
}

/// 一个节点的事实：step 看自己的变更与勾选；task / project 汇总子树与直接部分（2.7）。
///
/// 例：协同 task 的一个部分完成、另一个没有在途变更 -> `InProgress`。
fn node_fact(graph: &Graph, own: &[Vec<&Change>], at: usize) -> NodeFact {
    let unready = if own[at].is_empty() {
        Vec::new()
    } else {
        undone_waits(graph, at)
    };
    let status = if graph.nodes[at].kind == NodeKind::Step {
        status_of(own[at].iter().copied()).unwrap_or(if graph.nodes[at].checked {
            Status::Done
        } else {
            Status::NotStarted
        })
    } else {
        let reach = reachable(graph, at);
        let changes = reach.iter().flat_map(|node| own[*node].iter().copied());
        status_of(changes).unwrap_or_else(|| {
            if graph.done(at) {
                Status::Done
            } else if reach
                .iter()
                .any(|node| graph.nodes[*node].kind == NodeKind::Step && graph.nodes[*node].checked)
            {
                Status::InProgress
            } else {
                Status::NotStarted
            }
        })
    };
    NodeFact { status, unready }
}

/// 子树里可达的节点（含自身，沿层级与引用，去重，带 seen）。
///
/// 例：协同 task 引用 2 个 step -> `[task, step1, step2]`（顺序不定）。
fn reachable(graph: &Graph, at: usize) -> Vec<usize> {
    let mut seen = vec![false; graph.nodes.len()];
    let mut stack = vec![at];
    let mut out = Vec::new();
    while let Some(current) = stack.pop() {
        if std::mem::replace(&mut seen[current], true) {
            continue;
        }
        out.push(current);
        stack.extend(graph.children(current));
        stack.extend(graph.parts(current));
    }
    out
}
