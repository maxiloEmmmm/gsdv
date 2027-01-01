//! The compact Chinese text the read commands share: time spans, change states, one line per
//! change, the M row with its marks.
use super::view::View;
use crate::data::{AppLanguage, WorkspaceActivity};
use crate::nmk_progress::ChangeState;
use crate::nmk_read::{self, Flight, Live, MRow};

/// An N by ID, name and, for the N of a document, that document. Example: n1 -> "N n1「ui」"; n3 of
/// a task -> "N n3「导出」（文档 shop#p1/t1）".
pub(super) fn n_name(id: &str, agent: &crate::nmk_ledger::Agent) -> String {
    let about = agent.node.as_ref();
    let about = about.map_or_else(String::new, |node| format!("（文档 {node}）"));
    format!("N {id}「{}」{about}", agent.label)
}

/// Open changes listed under one M row in `status`; the rest are counted.
pub(super) const FLIGHTS_PER_M: usize = 12;

/// A duration in the words of the replies, e.g. 30 s -> "刚刚", 12 min -> "12 分钟",
/// 3 h -> "3 小时", 2 d -> "2 天".
pub(super) fn span(ms: u64) -> String {
    let minutes = ms / 60_000;
    match minutes {
        0 => "刚刚".to_owned(),
        1..=119 => format!("{minutes} 分钟"),
        120..=2879 => format!("{} 小时", minutes / 60),
        _ => format!("{} 天", minutes / 1440),
    }
}

/// How long ago `at` was at `now`, e.g. 12 minutes -> "12 分钟前"; under a minute -> "刚刚".
pub(super) fn ago(now: u64, at: u64) -> String {
    crate::ago::ago(AppLanguage::Chinese, now, at)
}

/// A change state in words, e.g. Waiting("d7") -> "等 d7", Queued -> "等派工".
pub(super) fn state(state: &ChangeState) -> String {
    state.text(AppLanguage::Chinese)
}

/// Where a question stands in words, e.g. Pending -> "待确认", Answered("只要 CSV") ->
/// "已答：只要 CSV", Withdrawn by m1:k13 -> "已撤回（m1:k13）：已解决".
pub(super) fn question_state(state: &crate::nmk_ledger::QState) -> String {
    use crate::nmk_ledger::QState;
    match state {
        QState::Pending => "待确认".to_owned(),
        QState::Answered { answer, .. } => format!("已答：{answer}"),
        QState::Rejected { reason, .. } => format!("已否决：{reason}"),
        QState::Withdrawn { reason, by, .. } => format!("已撤回（{by}）：{reason}"),
    }
}

/// A process in words, e.g. {running, Busy} -> "在跑·忙", {running, Waiting} -> "在跑·等用户",
/// a CLI that reports nothing -> "在跑", stopped by Main -> "未运行（已停）".
pub(super) fn process(live: Live, stopped_by_main: bool) -> &'static str {
    match (live.running, live.activity) {
        (true, WorkspaceActivity::Busy) => "在跑·忙",
        (true, WorkspaceActivity::Waiting) => "在跑·等用户",
        (true, WorkspaceActivity::Error) => "在跑·上一轮出错",
        (true, WorkspaceActivity::Idle) => "在跑·空闲",
        (true, WorkspaceActivity::Running | WorkspaceActivity::Unknown) => "在跑",
        (false, _) if stopped_by_main => "未运行（已停）",
        (false, _) => "未运行",
    }
}

/// One change on one line, e.g. "c34 m1/k13 开发中 · shop#p1/t1/a1「导出 CSV」· 未读 1";
/// an unclaimed one is marked, a stalled M's too.
pub(super) fn flight(view: &View, flight: &Flight, stalled: bool) -> String {
    let mut line = format!(
        "{} {}/{} {}",
        flight.change,
        flight.m,
        flight.k.as_deref().unwrap_or("—"),
        state(&flight.state)
    );
    if let Some(since) = flight.since {
        line.push_str(&format!(" {}", span(view.now.saturating_sub(since))));
    }
    if let Some(at) = view.marks.verifying.get(&flight.change) {
        line.push_str(&format!("（{at}）"));
    }
    line.push_str(&format!(" · {}", flight.node));
    let title = view.title(&flight.node);
    if !title.is_empty() {
        line.push_str(&format!("「{title}」"));
    }
    if flight.unread > 0 {
        line.push_str(&format!(" · 未读 {}", flight.unread));
    }
    // Every change of a stalled M is stuck; otherwise only an unclaimed one is marked.
    if stalled {
        line.push_str(" · ⚠停摆");
    } else if flight.unclaimed {
        line.push_str(" · ⚠无人认领");
    }
    line
}

/// An M row: head line, its open changes (at most [`FLIGHTS_PER_M`]) and its marks, each line
/// indented by `indent`. Example: "M m1「billing」在跑·空闲 · K k13(c34) · 未读 0 · 在途 2\n
///   c34 …\n  ⚠ 有在途变更没人做：c35（m1 空闲、没有未读）".
pub(super) fn m_row(view: &View, row: &MRow, indent: &str) -> String {
    let ks = if row.ks.is_empty() {
        "K 0".to_owned()
    } else {
        let ks: Vec<String> = row
            .ks
            .iter()
            .map(|(k, changes)| {
                let changes: Vec<&str> = changes.iter().map(String::as_str).collect();
                format!("{k}({})", changes.join(","))
            })
            .collect();
        format!("K {}", ks.join(" "))
    };
    let mut text = format!(
        "{indent}M {}「{}」{} · {ks} · 未读 {} · 在途 {}",
        row.id,
        row.label,
        process(row.live, row.stopped_by_main),
        row.unread,
        row.flights.len()
    );
    for one in row.flights.iter().take(FLIGHTS_PER_M) {
        text.push_str(&format!("\n{indent}  {}", flight(view, one, row.stall)));
    }
    if row.flights.len() > FLIGHTS_PER_M {
        text.push_str(&format!(
            "\n{indent}  … 另 {} 个（`changes --m {}`）",
            row.flights.len() - FLIGHTS_PER_M,
            row.id
        ));
    }
    for mark in marks(row) {
        text.push_str(&format!("\n{indent}  {mark}"));
    }
    text
}

/// The 没连上 mark of an agent, e.g. n1 (Claude) at a login dialog -> Some("⚠ 没连上：…打开 n1
/// 的终端处理"); a registered one -> None.
pub(super) fn unconnected(live: Live, id: &str) -> Option<String> {
    nmk_read::unconnected_note(live, id).map(|note| format!("⚠ {note}"))
}

/// The marks of an M row in words, e.g. stall -> ["⚠ 停摆：c35、c36 在途，m1 不在跑（它的 K
/// 随它停）→ 主对话 `m start m1`"].
pub(super) fn marks(row: &MRow) -> Vec<String> {
    let unclaimed = row.unclaimed().join("、");
    let mut marks = Vec::new();
    if row.stall {
        let open: Vec<&str> = row.flights.iter().map(|f| f.change.as_str()).collect();
        // Without a git identity `m start` is refused; the next mark says what to do.
        let next = if row.no_identity.is_some() {
            String::new()
        } else {
            format!("→ 主对话 `m start {}`", row.id)
        };
        marks.push(format!(
            "⚠ 停摆：{} 在途，{} 不在跑（它的 K 随它停）{next}",
            open.join("、"),
            row.id
        ));
    }
    if let Some(reason) = &row.no_identity {
        marks.push(format!("⚠ {}", nmk_read::identity_note(reason)));
    }
    marks.extend(unconnected(row.live, &row.id));
    if row.idle_unclaimed {
        marks.push(format!(
            "⚠ 有在途变更没人做：{unclaimed}（{} 空闲、没有未读；`declare kNN C` 派 K）",
            row.id
        ));
    }
    if row.live.spinning {
        marks.push("⚠ 疑似空转：连续几轮没有新输入也没有新动作（只标记，不停进程）".to_owned());
    }
    for one in &row.behind {
        marks.push(format!("⚠ {}", one.note()));
    }
    marks
}
