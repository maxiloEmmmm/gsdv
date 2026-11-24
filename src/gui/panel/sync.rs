//! 前端无关的面板派生状态工具（TUI 与 GUI 共用）：块 key、文本哈希、行转换、
//! md 显示文本，以及图表块的后台构建（spec + 数据窗口 -> prepare 好的 `termchart::Chart`）。
//!
//! 两个前端的图表都用 [`build_panel_chart`] 构建：稳定颜色开启、窗口设好、已 prepare；
//! 换 spec / 整体换数据时前端用 `adopt_prepared` 换入原图表播放 update 动画（morph）。

use super::model::{ChartRows, PanelBlock};
use super::protocol::MdBlock;
use serde_json::Value;
use std::borrow::Cow;
use std::collections::VecDeque;
use std::sync::Arc;

/// 未声明 `window` 的图表保留的行数（与 [`super::model::PanelLimits`] 的默认一致）。
pub(crate) const DEFAULT_CHART_WINDOW: usize = 600;

/// 块的视图 key：有 id 用 id，没有 id 用块在树里的位置（`0`、`1.2`）。
pub(crate) fn block_key(scope: &str, panel: &str, block: &PanelBlock, path: &str) -> String {
    match block.id.as_deref() {
        Some(id) => format!("{scope}\u{1f}{panel}\u{1f}{id}"),
        None => format!("{scope}\u{1f}{panel}\u{1f}#{path}"),
    }
}

/// 深度优先列出块树及其位置路径（`0`、`0.1`）。
pub(crate) fn walk_blocks(blocks: &[PanelBlock]) -> Vec<(String, &PanelBlock)> {
    let mut out = Vec::new();
    let mut stack = blocks
        .iter()
        .enumerate()
        .rev()
        .map(|(index, block)| (index.to_string(), block))
        .collect::<Vec<_>>();
    while let Some((path, block)) = stack.pop() {
        stack.extend(
            block
                .children
                .iter()
                .enumerate()
                .rev()
                .map(|(index, child)| (format!("{path}.{index}"), child)),
        );
        out.push((path, block));
    }
    out
}

/// 文本哈希（缓存失效判断）。
pub(crate) fn hash_text(text: &str) -> u64 {
    xxhash_rust::xxh3::xxh3_64(text.as_bytes())
}

/// spec 的哈希：不序列化成字符串，直接按结构哈希（UI 线程上每次同步都会调用）。
pub(crate) fn hash_value(value: &Value) -> u64 {
    use std::hash::{Hash, Hasher};
    fn feed(value: &Value, hasher: &mut xxhash_rust::xxh3::Xxh3) {
        match value {
            Value::Null => 0_u8.hash(hasher),
            Value::Bool(flag) => (1_u8, flag).hash(hasher),
            Value::Number(number) => (2_u8, number.to_string()).hash(hasher),
            Value::String(text) => (3_u8, text).hash(hasher),
            Value::Array(items) => {
                (4_u8, items.len()).hash(hasher);
                items.iter().for_each(|item| feed(item, hasher));
            }
            Value::Object(map) => {
                (5_u8, map.len()).hash(hasher);
                for (key, item) in map {
                    key.hash(hasher);
                    feed(item, hasher);
                }
            }
        }
    }
    let mut hasher = xxhash_rust::xxh3::Xxh3::new();
    feed(value, &mut hasher);
    hasher.finish()
}

/// serde JSON 行 -> termchart 行。
pub(crate) fn chart_row(row: &Value) -> Vec<(String, termchart::Value)> {
    let Some(object) = row.as_object() else {
        return Vec::new();
    };
    object
        .iter()
        .map(|(key, value)| {
            let value = match value {
                Value::Null => termchart::Value::Null,
                Value::Bool(flag) => termchart::Value::Bool(*flag),
                Value::Number(number) => termchart::Value::Num(number.as_f64().unwrap_or(f64::NAN)),
                Value::String(text) => termchart::Value::from(text.as_str()),
                other => termchart::Value::from(other.to_string()),
            };
            (key.clone(), value)
        })
        .collect()
}

/// md 块显示文本：绑定文件优先；文件还没读到时显示占位。
pub(crate) fn markdown_text<'a>(md: &'a MdBlock, block: &'a PanelBlock) -> Cow<'a, str> {
    match (&md.file, &block.file_text) {
        (Some(_), Some(text)) => Cow::Borrowed(text),
        (Some(path), None) => Cow::Owned(format!("_loading {}…_", path.display())),
        (None, _) => Cow::Borrowed(&md.text),
    }
}

/// 图表块的后台构建输入：spec 与数据窗口都是共享引用，UI 线程不复制、不序列化行。
#[derive(Debug, Clone)]
pub(crate) struct PanelChartInput {
    pub spec: Arc<Value>,
    pub rows: Arc<VecDeque<Value>>,
    pub window: usize,
}

impl PanelChartInput {
    pub(crate) fn new(spec: &Value, rows: &ChartRows, window: Option<usize>) -> Self {
        Self {
            spec: Arc::new(spec.clone()),
            rows: rows.rows.clone(),
            window: window.unwrap_or(DEFAULT_CHART_WINDOW).max(1),
        }
    }

    /// 完整 spec JSON（后台调用）：数据窗口写进 `data`。
    pub(crate) fn source(&self) -> String {
        spec_with_rows(&self.spec, self.rows.iter().cloned()).to_string()
    }
}

/// 把行写进 spec 的 `data`：对象形式（`{"type":"inline","value":[…],"transform":[…]}`）
/// 只替换 `value`，保留 `transform` 等其余字段；数组 / 缺省时整体设为行数组。
/// `value` 不是行数组（层级 / 图数据：`{"value": {"name":…,"children":[…]}}`、
/// `{"value": {"nodes":[…],"links":[…]}}`）时原样保留：这类数据不进行缓冲。
pub(crate) fn spec_with_rows(spec: &Value, rows: impl Iterator<Item = Value>) -> Value {
    let mut source = spec.clone();
    let rows = Value::Array(rows.collect());
    if let Some(object) = source.as_object_mut() {
        match object.get_mut("data") {
            Some(Value::Object(data)) => {
                if !data.get("value").is_some_and(Value::is_object) {
                    data.insert("value".into(), rows);
                }
            }
            _ => {
                object.insert("data".into(), rows);
            }
        }
    }
    source
}

/// spec 的 `data.value` 是对象（层级 `{"name","children"}` / 图 `{"nodes","links"}`），不是行数组。
fn has_structured_value(spec: &Value) -> bool {
    spec.get("data")
        .and_then(|data| data.get("value"))
        .is_some_and(Value::is_object)
}

/// 后台构建面板图表：稳定颜色、行窗口、prepare（两个前端共用，结果可直接 `adopt_prepared`）。
pub(crate) fn build_panel_chart(
    input: &PanelChartInput,
    background: Option<&str>,
) -> Result<termchart::Chart, String> {
    let spec = crate::gui::chart_block::parse_chart_spec(&input.source(), background)?;
    let mut chart = termchart::Chart::new(spec);
    chart.set_window(Some(input.window));
    chart.set_stable_colors(true);
    // 数据转成列式表（`Arc` 共享）：之后每次追加复制核心副本都是 O(1)。层级 / 图数据不是行，
    // 转表会把它清空（tree / forceGraph / chord 画成空图），保持原样。
    if !has_structured_value(&input.spec) {
        chart.push_rows(std::iter::empty::<Vec<(&str, termchart::Value)>>());
    }
    chart.prepare().map_err(|error| error.to_string())?;
    Ok(chart)
}

/// 换入后台构建好的图表：已有可用图表时在原图表上换入（播放 update 动画），否则返回新图表。
///
/// 返回 `Some(chart)` 表示调用方需要把它作为新图表装上（首次 / 之前出错）。
pub(crate) fn adopt_or_new(
    current: Option<&mut termchart::Chart>,
    mut built: termchart::Chart,
    window: usize,
) -> Option<termchart::Chart> {
    if built.window() != Some(window) {
        built.set_window(Some(window));
    }
    match current {
        Some(current) => {
            current.adopt_prepared(built);
            if current.window() != Some(window) {
                current.set_window(Some(window));
            }
            None
        }
        None => Some(built),
    }
}

#[cfg(test)]
#[path = "sync_test.rs"]
mod tests;
