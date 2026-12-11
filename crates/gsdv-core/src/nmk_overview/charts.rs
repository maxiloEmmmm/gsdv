//! 车道与 K 活动（G2）：每条车道的在途 / 待验 / 合入中堆叠条，K 忙碌区间的时间线。
use super::facts::Facts;
use super::{ACTIVITY_WINDOW_MIN, Activity, Chart, Worker};
use serde_json::{Value, json};

/// 车道图的阶段，固定顺序与颜色（状态变化时条形按 key 过渡）。
const LANE_STAGES: [(&str, &str); 3] = [
    ("在途", "#2563eb"),
    ("待验", "#7c3aed"),
    ("合入中", "#16a34a"),
];
/// K 忙碌的颜色。
const COLOR_BUSY: &str = "#2563eb";
/// 一毫秒对应的分钟数。
const MS_PER_MIN: f64 = 60_000.0;

/// 车道图：x 为车道（仓库名去掉各车道共有的前缀、带分支），y 为变更数，按阶段堆叠；已合入数在 tooltip
/// 标题里。窄栏里轴标签只剩十几格（终端分类轴标签最多约绘图宽度的 1/4）：轴标签只放车道名，去掉共有前缀后
/// `api · main` 与 `api · release/1.0`、`cli · main` 都分得开，约 70 列的面板里不被截断。
///
/// 例：`orbit-web · main` 与 `orbit-api · main`，web 有 1 个合入中、已合入 2 ->
/// `[{lane: "web · main", tip: "web · main · 已合入 2", stage: "合入中", n: 1}, …]`。
pub fn lanes(facts: &Facts) -> Chart {
    let prefix = shared_prefix(facts.lanes.iter().map(|row| row.lane.as_str()));
    let mut data = Vec::new();
    for row in &facts.lanes {
        let lane = row.lane.strip_prefix(prefix).unwrap_or(&row.lane);
        let tip = format!("{lane} · 已合入 {}", row.landed);
        for ((stage, _), n) in LANE_STAGES.iter().zip([row.open, row.review, row.landing]) {
            data.push(json!({"lane": lane, "tip": tip, "stage": stage, "n": n,
                             "key": format!("{}:{stage}", row.lane)}));
        }
    }
    let height = 64 + 40 * facts.lanes.len().max(1);
    let spec = json!({
        "type": "interval",
        "title": "车道：在途 / 待验 / 合入中",
        "height": height,
        "encode": {"x": "lane", "y": "n", "color": "stage", "key": "key"},
        "transform": [{"type": "stackY"}],
        "coordinate": {"transform": [{"type": "transpose"}]},
        "scale": {
            "color": {
                "domain": LANE_STAGES.iter().map(|(stage, _)| *stage).collect::<Vec<_>>(),
                "range": LANE_STAGES.iter().map(|(_, color)| *color).collect::<Vec<_>>(),
            },
            // 变更数从 0 起（G2 的 `zero`）：全部合入后各段都是 0，轴为 0…1，不对称扩成 -1…1（O-55）。
            "y": {"nice": true, "zero": true},
        },
        "axis": {"x": {"title": false}, "y": {"title": "变更数", "labelFormatter": ",.0f", "tickFilter": "d % 1 === 0"}},
        "legend": {"color": {"position": "top"}},
        "tooltip": {"title": "tip"},
        "animate": {"update": {"duration": 600}},
    });
    Chart { spec, data }
}

/// K 时间线：每个 K 一行，忙碌区间画成横条，横轴为距今分钟（近 [`ACTIVITY_WINDOW_MIN`] 分钟）。
///
/// 例：k1 在 30 分钟前到 10 分钟前忙 ->
/// `{k: "k1 · search", start: -30.0, end: -10.0, key: "k1:…"}`。
pub fn activity(workers: &[Worker], activity: &[Activity], now_ms: u64) -> Chart {
    let window_ms = ACTIVITY_WINDOW_MIN * 60_000;
    let from = now_ms.saturating_sub(window_ms);
    let name = |agent: &str| {
        workers
            .iter()
            .find(|worker| worker.id == agent && !worker.label.is_empty() && worker.label != agent)
            .map_or_else(
                || agent.to_owned(),
                |worker| format!("{agent} · {}", worker.label),
            )
    };
    let minutes = |at: u64| -((now_ms.saturating_sub(at)) as f64 / MS_PER_MIN);
    let data: Vec<Value> = activity
        .iter()
        .filter(|item| item.end.is_none_or(|end| end >= from))
        .map(|item| {
            let start = item.start.max(from);
            let end = item.end.unwrap_or(now_ms).max(start);
            json!({
                "k": name(&item.agent),
                "start": round(minutes(start)),
                "end": round(minutes(end)),
                "state": if item.end.is_none() { "忙（进行中）" } else { "忙" },
                "key": format!("{}:{}", item.agent, item.start),
            })
        })
        .collect();
    let rows = data
        .iter()
        .filter_map(|row| row["k"].as_str())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let spec = json!({
        "type": "interval",
        "title": format!("K 忙闲（近 {} 小时，横轴为距今分钟）", ACTIVITY_WINDOW_MIN / 60),
        "height": 64 + 32 * rows.max(1),
        "encode": {"x": "k", "y": "start", "y1": "end", "color": "state", "key": "key"},
        "coordinate": {"transform": [{"type": "transpose"}]},
        "scale": {
            "y": {"domain": [-(ACTIVITY_WINDOW_MIN as f64), 0.0]},
            "color": {"domain": ["忙", "忙（进行中）"], "range": [COLOR_BUSY, "#60a5fa"]},
        },
        "axis": {"x": {"title": false}, "y": {"title": "距今（分钟）", "labelFormatter": ",.0f"}},
        "legend": {"color": {"position": "top"}},
        "animate": {"update": {"duration": 600}},
    });
    Chart { spec, data }
}

/// 各车道名共有的前缀，截到最后一个 `-`、`_`、`.` 或 `/` 之后；只有一条车道或没有共有部分时为空。
///
/// 例：["orbit-api · main", "orbit-web · main"] -> "orbit-"；["api · main"] -> ""。
fn shared_prefix<'a>(mut lanes: impl Iterator<Item = &'a str>) -> &'a str {
    let Some(first) = lanes.next() else {
        return "";
    };
    let mut common = first.len();
    let mut many = false;
    for lane in lanes {
        many = true;
        common = first
            .char_indices()
            .zip(lane.chars())
            .take_while(|((at, a), b)| *at < common && a == b)
            .last()
            .map_or(0, |((at, a), _)| at + a.len_utf8());
    }
    if !many {
        return "";
    }
    first[..common]
        .rfind(['-', '_', '.', '/'])
        .map_or("", |at| &first[..at + 1])
}

/// 保留一位小数，数据小、过渡稳定。例：`-12.345` -> `-12.3`。
fn round(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}
