//! 把 [`Overview`] 排成 Live Panel 事件（首次 `layout`，之后只对变了的块 `set`）或 Markdown。
//!
//! 版面（gsdv-panel 规则）：统计一行；车道、K 活动、关系图、阻塞清单、在途变更从上到下各占一行。
//! 面板常在右侧窄栏（约 70 列，O-39）：并排的块会被挤出可视区，所以每块都随面板宽度，并且都带
//! `autoFit`（G2 的同名语义）：块宽就是面板宽度——两张表（需求路径、原因列让固有宽度到 140 多列）
//! 在块内按比例收窄列，统计行在块内分宽，不再把画布向右撑出横向滚动（否则滚去看表时车道 / K 忙闲图的
//! 轴被截在视口外）。关系图
//! 也不声明宽度：按 G6 语义画布宽度就是容器宽度，图自带 `autoFit`（开始时适应画布），放不下的部分
//! 在图里平移浏览——面板不再为它横向延伸（否则面板横向滚动与图内平移两套视口管同一张图）。
use super::{Chart, Overview, Table};
use serde_json::{Value, json};
/// 关系图块 id。
const GRAPH_ID: &str = "ov-graph";
/// 车道图块 id。
const LANES_ID: &str = "ov-lanes";
/// K 活动块 id。
const ACTIVITY_ID: &str = "ov-activity";
/// 阻塞清单块 id。
const ATTENTION_ID: &str = "ov-attention";
/// 在途变更表块 id。
const CHANGES_ID: &str = "ov-changes";
/// 待打开的交接表块 id。
const HANDOFFS_ID: &str = "ov-handoffs";
/// 关系图上方的说明。
const GRAPH_HEADING: &str = "#### 需求与引用\n颜色是状态，呼吸的 step 需要关注（红：阻塞；琥珀：前置未完成）。窄面板里先折叠到仓库，双击仓库框展开；双击仓库 / project / task 框折叠，再双击展开。";

impl Overview {
    /// 打开（或整体替换）面板的 `layout` 事件。
    ///
    /// 例：首次打开 -> `{"op": "layout", "title": "NMK 全局视图 · orbit", "blocks": [统计行, 车道, K 活动, 关系图, 阻塞清单, 在途变更, 待打开的交接]}`。
    pub fn layout_event(&self) -> Value {
        let stats = self
            .stats
            .iter()
            .map(|stat| {
                json!({"id": stat.id, "type": "stat", "label": stat.label,
                       "value": stat.value, "tone": stat.tone})
            })
            .collect::<Vec<_>>();
        let mut blocks = vec![
            json!({"id": "ov-stats", "type": "row", "children": stats}),
            // 数字在上：车道与 K 活动各占一行，窄栏里不用横向滚动就能看到。
            chart_block(LANES_ID, &self.lanes),
            chart_block(ACTIVITY_ID, &self.activity),
            json!({"id": GRAPH_ID, "type": "md", "text": self.graph_text()}),
            json!({"id": "ov-attention-title", "type": "md", "text": "#### 阻塞清单"}),
            table_block(ATTENTION_ID, &self.attention),
            json!({"id": "ov-changes-title", "type": "md", "text": "#### 在途变更"}),
            table_block(CHANGES_ID, &self.changes),
            json!({"id": "ov-handoffs-title", "type": "md", "text": "#### 待打开的交接"}),
            table_block(HANDOFFS_ID, &self.handoffs),
        ];
        // 每块都按面板宽度排（`set` 不带 `autoFit` 时保留）。
        for block in &mut blocks {
            block["autoFit"] = json!(true);
        }
        json!({
            "op": "layout",
            "title": self.title,
            "layout": "right",
            "blocks": blocks,
        })
    }

    /// 相对上一次投递的原地更新：只对变了的块发 `set`（图按 id 过渡，图表按 key 过渡）。
    ///
    /// 例：只有 c12 多了阻塞项 -> `set ov-blocked`、`set ov-graph`、`set ov-attention`、`set ov-changes`。
    pub fn set_events(&self, previous: &Overview) -> Vec<Value> {
        let mut out = Vec::new();
        if self.title != previous.title {
            out.push(json!({"op": "layout", "title": self.title}));
        }
        for (stat, old) in self.stats.iter().zip(&previous.stats) {
            if stat != old {
                out.push(
                    json!({"op": "set", "id": stat.id, "value": stat.value, "tone": stat.tone}),
                );
            }
        }
        if self.graph != previous.graph {
            out.push(json!({"op": "set", "id": GRAPH_ID, "text": self.graph_text()}));
        }
        for (id, chart, old) in [
            (LANES_ID, &self.lanes, &previous.lanes),
            (ACTIVITY_ID, &self.activity, &previous.activity),
        ] {
            if chart.spec != old.spec {
                out.push(json!({"op": "set", "id": id, "spec": chart.spec,
                                "data": chart.data, "height": chart_height(chart)}));
            } else if chart.data != old.data {
                out.push(json!({"op": "set", "id": id, "data": chart.data}));
            }
        }
        for (id, table, old) in [
            (ATTENTION_ID, &self.attention, &previous.attention),
            (CHANGES_ID, &self.changes, &previous.changes),
            (HANDOFFS_ID, &self.handoffs, &previous.handoffs),
        ] {
            if table != old {
                out.push(json!({"op": "set", "id": id, "rows": table.rows}));
            }
        }
        out
    }

    /// 同样内容的 Markdown（`gsdv nmk overview --markdown`）：图块可直接用 `chart-check` 校验。
    ///
    /// 例：`# NMK 全局视图 · orbit` + 统计行 + ```g6 + 两个 ```chart + 两张表。
    pub fn markdown(&self) -> String {
        let stats = self
            .stats
            .iter()
            .map(|stat| format!("{} **{}**", stat.label, stat.value))
            .collect::<Vec<_>>()
            .join(" · ");
        let mut out = format!("# {}\n\n{stats}\n\n{}\n\n", self.title, self.graph_text());
        for chart in [&self.lanes, &self.activity] {
            let mut spec = chart.spec.clone();
            spec["data"] = Value::Array(chart.data.clone());
            out.push_str(&format!("```chart\n{}\n```\n\n", pretty(&spec)));
        }
        for (title, table) in [
            ("阻塞清单", &self.attention),
            ("在途变更", &self.changes),
            ("待打开的交接", &self.handoffs),
        ] {
            out.push_str(&format!("#### {title}\n\n{}\n", markdown_table(table)));
        }
        out
    }

    /// 关系图块的 Markdown：说明 + ```g6。例：`#### 需求与引用\n…\n\n```g6\n{…}\n```"。
    fn graph_text(&self) -> String {
        format!("{GRAPH_HEADING}\n\n```g6\n{}\n```", pretty(&self.graph))
    }
}

/// 图表块。例：`chart_block("ov-lanes", &lanes)` -> `{"type": "chart", "spec": …, "data": […]}`。
fn chart_block(id: &str, chart: &Chart) -> Value {
    json!({"id": id, "type": "chart", "spec": chart.spec,
           "data": chart.data, "height": chart_height(chart)})
}

/// 图表块的高度（px，> 40 按 px 计）：取规格里的 `height`。例：`{"height": 144}` -> 144。
fn chart_height(chart: &Chart) -> u64 {
    chart.spec["height"].as_u64().unwrap_or(192)
}

/// 表格块。例：`table_block("ov-changes", &table)` -> `{"type": "table", "columns": […], "rows": […]}`。
fn table_block(id: &str, table: &Table) -> Value {
    json!({"id": id, "type": "table", "columns": table.columns, "rows": table.rows})
}

/// 缩进的 JSON 文本（失败时退回紧凑写法）。例：`{"a":1}` -> `{\n  "a": 1\n}`。
fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string())
}

/// Markdown 表格；没有行时为 `_无_`。单元格里的 `|` 与换行转义。
///
/// 例：列 [a, b]、行 [[1, x|y]] -> `| a | b |\n|---|---|\n| 1 | x\|y |\n`。
fn markdown_table(table: &Table) -> String {
    if table.rows.is_empty() {
        return "_无_\n".to_owned();
    }
    let cell = |text: &str| text.replace('|', "\\|").replace('\n', " ");
    let mut out = format!(
        "| {} |\n|{}|\n",
        table.columns.join(" | "),
        vec!["---"; table.columns.len()].join("|")
    );
    for row in &table.rows {
        let cells = row.iter().map(|text| cell(text)).collect::<Vec<_>>();
        out.push_str(&format!("| {} |\n", cells.join(" | ")));
    }
    out
}
