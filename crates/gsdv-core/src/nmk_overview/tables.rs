//! 阻塞清单与在途变更表。
use super::facts::{Facts, phase_label};
use super::{Snapshot, Table};

/// 阻塞清单：进度板（与 GUI / TUI 的「进度」同一份 [`crate::nmk_board::board`]）一行一个变更，
/// 卡住的按倒置的等待树缩进；再加本地目标分支落后远端的车道（O-64）。
///
/// 例：c24 卡住、c14 等它 -> `["卡住", ".69 环境准备 c24", "k14 闲着", "…/环境准备 闲着", "挡住 1 个"]`、
/// `["卡住", "└ 任务中心去掉下载 c14", "k13 等它", "…", ""]`。
pub fn attention(snapshot: &Snapshot) -> Table {
    let zh = crate::data::AppLanguage::Chinese;
    let mut rows: Vec<Vec<String>> = snapshot
        .ledger
        .board
        .iter()
        .map(|row| {
            vec![
                row.section.title(zh).to_owned(),
                format!("{}{}", row.indent(), row.head()),
                row.who(zh),
                row.owner_text(zh),
                row.blocking(zh).unwrap_or_default(),
            ]
        })
        .collect();
    rows.extend(snapshot.ledger.remotes.iter().map(|(lane, hint)| {
        vec![
            "pull".to_owned(),
            lane.clone(),
            hint.clone(),
            String::new(),
            String::new(),
        ]
    }));
    Table {
        columns: ["区", "变更", "谁在做", "N", "挡住"]
            .map(str::to_owned)
            .to_vec(),
        rows,
    }
}

/// 在途变更表。
///
/// 例：c13 待验 -> `["c13", "development", "orbit-api / … / 任务标签接口", "orbit-api · main", "待验", "k2", ""]`。
pub fn changes(facts: &Facts) -> Table {
    Table {
        columns: ["变更", "类别", "需求", "车道", "阶段", "K", "关注"]
            .map(str::to_owned)
            .to_vec(),
        rows: facts
            .changes
            .iter()
            .map(|row| {
                // 「等 d28」在前：窄栏截断后仍看得到在等谁（O-60）。
                let mut flags: Vec<String> =
                    row.waits.iter().map(|id| format!("等 {id}")).collect();
                if row.blocks > 0 {
                    flags.push(format!("阻塞 {}", row.blocks));
                }
                if row.unready {
                    flags.push("前置未完成".to_owned());
                }
                vec![
                    row.id.clone(),
                    row.kind.clone(),
                    row.path.clone(),
                    row.lane.clone(),
                    phase_label(row.phase).to_owned(),
                    row.workers.clone(),
                    flags.join("，"),
                ]
            })
            .collect(),
    }
}

/// 待打开的交接：工作区 N 交给某节点、那个 N 还没打开过（O-56：树上只有一个「交接」词）。
///
/// 例：6zrr 第三轮的交接 -> `["orbit-api / api / version-info", "背景：…", "5 小时前"]`。
pub fn handoffs(snapshot: &Snapshot, now_ms: u64) -> Table {
    Table {
        columns: ["需求", "交接说明", "交接于"].map(str::to_owned).to_vec(),
        rows: snapshot
            .ledger
            .handoffs
            .iter()
            .map(|handoff| {
                let path = snapshot
                    .requirements
                    .iter()
                    .find(|node| node.id == handoff.node)
                    .map_or_else(|| handoff.node.clone(), |node| node.path.clone());
                vec![path, handoff.text.clone(), ago(now_ms, handoff.at)]
            })
            .collect(),
    }
}

/// 距今的粗略时长。例：(now, now - 90 s) -> `1 分钟前`；3 小时 -> `3 小时前`。
fn ago(now_ms: u64, at: u64) -> String {
    let minutes = now_ms.saturating_sub(at) / 60_000;
    match minutes {
        0 => "刚刚".to_owned(),
        1..=59 => format!("{minutes} 分钟前"),
        60..=2879 => format!("{} 小时前", minutes / 60),
        _ => format!("{} 天前", minutes / 1440),
    }
}
