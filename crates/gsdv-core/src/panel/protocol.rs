//! Live Panel 事件协议：标记行、旁路 fd、`gsdv panel send` 与 hook 长连接共用。
//!
//! 每个事件是一个 JSON 对象，`op` 决定类型。解析只做校验和类型化，不持有任何 UI 状态；
//! CLI 用它提前报错，app 用它把线上 JSON 变成 [`PanelEvent`]。

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fmt;
use std::path::PathBuf;

/// 当前协议版本；事件可带 `"v": 1`，更高版本拒绝。
pub const PANEL_PROTOCOL_VERSION: u64 = 1;
/// 标记行前缀：stdout / stderr 中以它开头的整行是一个事件。
pub const MARKER_PREFIX: &str = "::gsdv ";
/// 容器嵌套上限，防止恶意或失控的输入撑爆递归。
const MAX_BLOCK_DEPTH: usize = 8;

/// 协议解析错误：带路径的人类可读信息。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolError(pub String);

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProtocolError {}

fn err<T>(message: impl Into<String>) -> Result<T, ProtocolError> {
    Err(ProtocolError(message.into()))
}

/// 面板位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PanelLayout {
    /// 宽屏右侧，窄屏底部。
    #[default]
    Auto,
    Right,
    Bottom,
    Modal,
}

impl PanelLayout {
    pub fn parse(text: &str) -> Result<Self, ProtocolError> {
        match text {
            "auto" => Ok(Self::Auto),
            "right" => Ok(Self::Right),
            "bottom" => Ok(Self::Bottom),
            "modal" => Ok(Self::Modal),
            other => err(format!(
                "unknown layout `{other}` (expected right, bottom, modal or auto)"
            )),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Right => "right",
            Self::Bottom => "bottom",
            Self::Modal => "modal",
        }
    }
}

/// `status` 事件的运行状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RunState {
    Running,
    Ok,
    Failed,
}

/// `steps` 块条目状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StepState {
    #[default]
    Todo,
    Doing,
    Done,
    Failed,
    Skipped,
}

/// `stat` 块色调。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tone {
    Good,
    Bad,
    #[default]
    Neutral,
}

/// 一个块：可选 id + 类型化内容 + 容器子块。
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    pub id: Option<String>,
    pub kind: BlockKind,
    /// 容器（row / col）子块；其他类型为空。
    pub children: Vec<Block>,
    /// 初始流式数据：chart `data` 行、table `rows`、log `text` 行。
    pub data: BlockData,
    /// 声明宽度（spec px，见 [`super::canvas`]）；`None` 时随父级自适应。
    pub width: Option<u32>,
    /// `autoFit`（G2 的同名语义）：块宽就是父级给的宽度，不因内容的固有宽度把画布向右延伸；放不下的内容
    /// 在块内压缩（表格按比例收窄列、省略号）或换行。容器的 `autoFit` 传给全部子块。
    pub fit: bool,
}

/// 块的流式数据部分（不参与 `set` 浅合并，由 model 的有界缓冲持有）。
#[derive(Debug, Clone, PartialEq, Default)]
pub enum BlockData {
    #[default]
    None,
    ChartRows(Vec<Value>),
    TableRows(Vec<Vec<String>>),
    LogLines(Vec<String>),
}

/// 块类型与属性。
#[derive(Debug, Clone, PartialEq)]
pub enum BlockKind {
    Md(MdBlock),
    Chart(ChartBlock),
    Progress(ProgressBlock),
    Stat(StatBlock),
    Log(LogBlock),
    Table(TableBlock),
    Steps(StepsBlock),
    Image(ImageBlock),
    Row(ContainerBlock),
    Col(ContainerBlock),
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MdBlock {
    pub text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub file: Option<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ChartBlock {
    /// G2 spec（与 ```chart 相同）；`data` 字段由 model 的窗口缓冲接管。
    pub spec: Value,
    /// 保留最近 N 行。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub window: Option<usize>,
    /// 期望高度（行）；TUI 按格子换算，GUI 按像素。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProgressBlock {
    /// `None` 为不定进度。
    pub value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl ProgressBlock {
    /// 0..=1 的完成比例；不定进度返回 `None`。
    pub fn fraction(&self) -> Option<f64> {
        let value = self.value?;
        let max = self.max.filter(|max| *max > 0.0).unwrap_or(1.0);
        let fraction = value / max;
        fraction.is_finite().then(|| fraction.clamp(0.0, 1.0))
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StatBlock {
    #[serde(deserialize_with = "display_string")]
    pub value: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(
        skip_serializing_if = "Option::is_none",
        deserialize_with = "optional_display_string"
    )]
    pub delta: Option<String>,
    pub tone: Tone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LogBlock {
    /// 保留行数。
    pub lines: usize,
}

impl Default for LogBlock {
    fn default() -> Self {
        Self { lines: 200 }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TableBlock {
    pub columns: Vec<String>,
    pub max_rows: usize,
}

impl Default for TableBlock {
    fn default() -> Self {
        Self {
            columns: Vec::new(),
            max_rows: 200,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StepsBlock {
    pub items: Vec<StepItem>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct StepItem {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    pub text: String,
    pub state: StepState,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ImageBlock {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub path: Option<PathBuf>,
    /// `data:image/png;base64,...`。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    /// 期望高度（行）。
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ContainerBlock {
    pub weights: Vec<f32>,
}

impl BlockKind {
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Md(_) => "md",
            Self::Chart(_) => "chart",
            Self::Progress(_) => "progress",
            Self::Stat(_) => "stat",
            Self::Log(_) => "log",
            Self::Table(_) => "table",
            Self::Steps(_) => "steps",
            Self::Image(_) => "image",
            Self::Row(_) => "row",
            Self::Col(_) => "col",
        }
    }

    pub fn is_container(&self) -> bool {
        matches!(self, Self::Row(_) | Self::Col(_))
    }

    /// 属性序列化成 JSON 对象（不含 type / id / children / 流式数据），供 `set` 浅合并。
    pub fn props(&self) -> Map<String, Value> {
        let value = match self {
            Self::Md(block) => serde_json::to_value(block),
            Self::Chart(block) => serde_json::to_value(block),
            Self::Progress(block) => serde_json::to_value(block),
            Self::Stat(block) => serde_json::to_value(block),
            Self::Log(block) => serde_json::to_value(block),
            Self::Table(block) => serde_json::to_value(block),
            Self::Steps(block) => serde_json::to_value(block),
            Self::Image(block) => serde_json::to_value(block),
            Self::Row(block) | Self::Col(block) => serde_json::to_value(block),
        };
        match value {
            Ok(Value::Object(map)) => map,
            _ => Map::new(),
        }
    }

    /// 按类型名把属性对象解析成块类型。
    pub fn from_props(
        type_name: &str,
        props: &Map<String, Value>,
        at: &str,
    ) -> Result<Self, ProtocolError> {
        fn typed<T: serde::de::DeserializeOwned>(
            props: &Map<String, Value>,
            at: &str,
            type_name: &str,
        ) -> Result<T, ProtocolError> {
            serde_json::from_value(Value::Object(props.clone()))
                .map_err(|error| ProtocolError(format!("{at}: invalid {type_name} block: {error}")))
        }
        Ok(match type_name {
            "md" => Self::Md(typed(props, at, type_name)?),
            "chart" => {
                let block: ChartBlock = typed(props, at, type_name)?;
                if !block.spec.is_object() {
                    return err(format!("{at}: chart block needs a `spec` object (G2 spec)"));
                }
                Self::Chart(block)
            }
            "progress" => Self::Progress(typed(props, at, type_name)?),
            "stat" => Self::Stat(typed(props, at, type_name)?),
            "log" => Self::Log(typed(props, at, type_name)?),
            "table" => Self::Table(typed(props, at, type_name)?),
            "steps" => Self::Steps(typed(props, at, type_name)?),
            "image" => Self::Image(typed(props, at, type_name)?),
            "row" => Self::Row(typed(props, at, type_name)?),
            "col" => Self::Col(typed(props, at, type_name)?),
            other => {
                return err(format!(
                    "{at}: unknown block type `{other}` (expected md, chart, progress, stat, log, table, steps, image, row or col)"
                ));
            }
        })
    }
}

/// 一个事件：目标面板 + 操作。
#[derive(Debug, Clone, PartialEq)]
pub struct PanelEvent {
    /// 面板 id；缺省由连接的默认面板决定。
    pub panel: Option<String>,
    pub op: PanelOp,
}

/// 事件操作。
#[derive(Debug, Clone, PartialEq)]
pub enum PanelOp {
    /// 打开 / 重排面板。`blocks: None` 只更新标题和位置。
    Layout {
        title: Option<String>,
        layout: Option<PanelLayout>,
        blocks: Option<Vec<Block>>,
    },
    /// 浅合并字段；`replace` 时整块替换。
    Set {
        id: String,
        fields: Map<String, Value>,
        replace: bool,
    },
    /// 追加流式数据。
    Append {
        id: String,
        data: AppendData,
    },
    /// 插入块：`after` / `before` 定位兄弟块，`parent` 追加到容器末尾，都缺省时追加到根。
    Insert {
        anchor: InsertAnchor,
        block: Block,
    },
    Remove {
        id: String,
    },
    Status {
        state: RunState,
        text: Option<String>,
    },
    /// 把正文滚到顶层块 `block` 的顶端（前端各自应用一次）。
    /// 示例：`{"op":"scroll","block":"d-7"}` -> 第 7 号草稿在视口顶端。
    Scroll {
        block: String,
    },
    Close,
    /// Keep the panel as it is now for documents that refer to it, as `panel:<uuid>`.
    Save {
        /// The reference's UUID; one used before is overwritten.
        uuid: String,
        /// Repository whose `gsdv-spec` gets it, e.g. "app"; None is the only one with documents.
        repo: Option<String>,
    },
    /// 回传（§6.4）预留：v1 解析但不处理。
    Action(Value),
}

impl PanelOp {
    /// 协议里的 op 名（错误消息用）。
    pub fn name(&self) -> &'static str {
        match self {
            Self::Layout { .. } => "layout",
            Self::Set { .. } => "set",
            Self::Append { .. } => "append",
            Self::Insert { .. } => "insert",
            Self::Remove { .. } => "remove",
            Self::Status { .. } => "status",
            Self::Scroll { .. } => "scroll",
            Self::Close => "close",
            Self::Save { .. } => "save",
            Self::Action(_) => "action",
        }
    }

    /// 操作引用的已有块 id（`insert` 是锚点）。
    pub fn target_block(&self) -> Option<&str> {
        match self {
            Self::Set { id, .. } | Self::Append { id, .. } | Self::Remove { id } => Some(id),
            Self::Scroll { block } => Some(block),
            Self::Insert { anchor, .. } => match anchor {
                InsertAnchor::After(id) | InsertAnchor::Before(id) | InsertAnchor::Parent(id) => {
                    Some(id)
                }
                InsertAnchor::End => None,
            },
            _ => None,
        }
    }
}

/// 插入位置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InsertAnchor {
    After(String),
    Before(String),
    Parent(String),
    End,
}

/// `append` 的数据。
#[derive(Debug, Clone, PartialEq, Default)]
pub struct AppendData {
    /// chart / table 行。
    pub rows: Vec<Value>,
    /// log 行。
    pub lines: Vec<String>,
    /// steps 条目。
    pub items: Vec<StepItem>,
}

/// 解析标记行：`::gsdv {json}`（允许行尾 `\r`）；不是标记行返回 `None`。
pub fn parse_marker_line(line: &str) -> Option<Result<Value, ProtocolError>> {
    let rest = line.strip_prefix(MARKER_PREFIX)?;
    let rest = rest.trim_end_matches(['\r', '\n']);
    Some(
        serde_json::from_str::<Value>(rest)
            .map_err(|error| ProtocolError(format!("invalid panel event JSON: {error}"))),
    )
}

/// 解析一个或多个事件：对象或对象数组。
pub fn parse_events(value: &Value) -> Result<Vec<PanelEvent>, ProtocolError> {
    match value {
        Value::Array(items) => items
            .iter()
            .enumerate()
            .map(|(index, item)| {
                parse_event(item).map_err(|error| ProtocolError(format!("event[{index}]: {error}")))
            })
            .collect(),
        _ => Ok(vec![parse_event(value)?]),
    }
}

/// 解析一个事件对象。
pub fn parse_event(value: &Value) -> Result<PanelEvent, ProtocolError> {
    let Some(object) = value.as_object() else {
        return err("panel event must be a JSON object");
    };
    if let Some(version) = object.get("v") {
        match version.as_u64() {
            Some(v) if v <= PANEL_PROTOCOL_VERSION => {}
            Some(v) => {
                return err(format!(
                    "unsupported panel protocol version {v} (this gsdv speaks v{PANEL_PROTOCOL_VERSION})"
                ));
            }
            None => return err("`v` must be a positive integer"),
        }
    }
    let panel = optional_string(object, "panel")?;
    let Some(op) = object.get("op") else {
        return err("panel event is missing `op`");
    };
    let Some(op) = op.as_str() else {
        return err("`op` must be a string");
    };
    let op = match op {
        "layout" | "open" => PanelOp::Layout {
            title: optional_string(object, "title")?,
            layout: optional_string(object, "layout")?
                .map(|text| PanelLayout::parse(&text))
                .transpose()?,
            blocks: match object.get("blocks") {
                None | Some(Value::Null) => None,
                Some(Value::Array(items)) => Some(parse_blocks(items, "blocks", 0)?),
                Some(_) => return err("`blocks` must be an array"),
            },
        },
        "set" => {
            let id = required_id(object, "set")?;
            let replace = object
                .get("replace")
                .map(|value| value.as_bool().unwrap_or(false))
                .unwrap_or(false);
            let fields = object
                .iter()
                .filter(|(key, _)| !matches!(key.as_str(), "op" | "id" | "panel" | "v" | "replace"))
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect::<Map<_, _>>();
            if fields.is_empty() {
                return err(format!("set `{id}`: no fields to set"));
            }
            PanelOp::Set {
                id,
                fields,
                replace,
            }
        }
        "append" => {
            let id = required_id(object, "append")?;
            let data = parse_append(object, &id)?;
            PanelOp::Append { id, data }
        }
        "insert" => {
            let anchor = if let Some(after) = optional_string(object, "after")? {
                InsertAnchor::After(after)
            } else if let Some(before) = optional_string(object, "before")? {
                InsertAnchor::Before(before)
            } else if let Some(parent) = optional_string(object, "parent")? {
                InsertAnchor::Parent(parent)
            } else {
                InsertAnchor::End
            };
            let Some(block) = object.get("block") else {
                return err("insert: missing `block`");
            };
            PanelOp::Insert {
                anchor,
                block: parse_block(block, "block", 0)?,
            }
        }
        "remove" => PanelOp::Remove {
            id: required_id(object, "remove")?,
        },
        "status" => {
            let state = match object.get("state").and_then(Value::as_str) {
                Some("running") => RunState::Running,
                Some("ok") | Some("done") | Some("success") => RunState::Ok,
                Some("failed") | Some("error") => RunState::Failed,
                Some(other) => {
                    return err(format!(
                        "status: unknown state `{other}` (expected running, ok or failed)"
                    ));
                }
                None => return err("status: missing `state`"),
            };
            PanelOp::Status {
                state,
                text: optional_string(object, "text")?,
            }
        }
        "close" => PanelOp::Close,
        "save" => match object.get("uuid").and_then(Value::as_str) {
            Some(uuid) if super::refs::is_uuid(uuid) => PanelOp::Save {
                uuid: uuid.to_owned(),
                repo: optional_string(object, "repo")?,
            },
            _ => return err("save: `uuid` must be a lower-case UUID"),
        },
        "scroll" => match object.get("block") {
            Some(Value::String(block)) if !block.is_empty() => PanelOp::Scroll {
                block: block.clone(),
            },
            _ => return err("scroll: missing `block` (a top-level block id)"),
        },
        "action" => PanelOp::Action(value.clone()),
        other => {
            return err(format!(
                "unknown op `{other}` (expected layout, set, append, insert, remove, status, scroll or close)"
            ));
        }
    };
    Ok(PanelEvent { panel, op })
}

fn required_id(object: &Map<String, Value>, op: &str) -> Result<String, ProtocolError> {
    match object.get("id") {
        Some(Value::String(id)) if !id.is_empty() => Ok(id.clone()),
        Some(Value::Number(number)) => Ok(number.to_string()),
        Some(_) => err(format!("{op}: `id` must be a non-empty string")),
        None => err(format!("{op}: missing block `id`")),
    }
}

fn optional_string(
    object: &Map<String, Value>,
    key: &str,
) -> Result<Option<String>, ProtocolError> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(Value::Number(number)) => Ok(Some(number.to_string())),
        Some(_) => err(format!("`{key}` must be a string")),
    }
}

fn parse_append(object: &Map<String, Value>, id: &str) -> Result<AppendData, ProtocolError> {
    let mut data = AppendData::default();
    match object.get("rows") {
        None | Some(Value::Null) => {}
        Some(Value::Array(rows)) => data.rows = rows.clone(),
        Some(row @ Value::Object(_)) => data.rows.push(row.clone()),
        Some(_) => return err(format!("append `{id}`: `rows` must be an array")),
    }
    match object.get("lines") {
        None | Some(Value::Null) => {}
        Some(Value::Array(lines)) => {
            data.lines = lines.iter().map(display_text).collect();
        }
        Some(Value::String(text)) => data.lines.extend(split_lines(text)),
        Some(_) => {
            return err(format!(
                "append `{id}`: `lines` must be an array of strings"
            ));
        }
    }
    if let Some(text) = object.get("text") {
        match text {
            Value::String(text) => data.lines.extend(split_lines(text)),
            _ => return err(format!("append `{id}`: `text` must be a string")),
        }
    }
    match object.get("items") {
        None | Some(Value::Null) => {}
        Some(items @ Value::Array(_)) => {
            data.items = serde_json::from_value(items.clone()).map_err(|error| {
                ProtocolError(format!("append `{id}`: invalid `items`: {error}"))
            })?;
        }
        Some(_) => return err(format!("append `{id}`: `items` must be an array")),
    }
    if data.rows.is_empty() && data.lines.is_empty() && data.items.is_empty() {
        return err(format!(
            "append `{id}`: nothing to append (use `rows`, `lines`, `text` or `items`)"
        ));
    }
    Ok(data)
}

/// 文本按行切分（去掉行尾 `\r`）；末尾换行不产生空行。
pub fn split_lines(text: &str) -> Vec<String> {
    let text = text.strip_suffix('\n').unwrap_or(text);
    text.split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line).to_string())
        .collect()
}

/// JSON 标量显示成文本：字符串原样，其他按 JSON。
pub fn display_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn parse_blocks(items: &[Value], at: &str, depth: usize) -> Result<Vec<Block>, ProtocolError> {
    items
        .iter()
        .enumerate()
        .map(|(index, item)| parse_block(item, &format!("{at}[{index}]"), depth))
        .collect()
}

/// 解析一个块（含子块）。
pub fn parse_block(value: &Value, at: &str, depth: usize) -> Result<Block, ProtocolError> {
    if depth > MAX_BLOCK_DEPTH {
        return err(format!(
            "{at}: containers nested deeper than {MAX_BLOCK_DEPTH}"
        ));
    }
    let Some(object) = value.as_object() else {
        return err(format!("{at}: block must be a JSON object"));
    };
    let id = match object.get("id") {
        None | Some(Value::Null) => None,
        Some(Value::String(id)) if !id.is_empty() => Some(id.clone()),
        Some(Value::Number(number)) => Some(number.to_string()),
        Some(_) => return err(format!("{at}: `id` must be a non-empty string")),
    };
    let at = match &id {
        Some(id) => format!("{at} (`{id}`)"),
        None => at.to_string(),
    };
    let Some(type_name) = object.get("type").and_then(Value::as_str) else {
        return err(format!("{at}: block is missing `type`"));
    };
    let (props, data) = split_block_object(type_name, object, &at)?;
    let kind = BlockKind::from_props(type_name, &props, &at)?;
    let width = parse_width(object.get("width"), &at)?;
    let fit = parse_fit(object.get("autoFit"), &at)?.unwrap_or(false);
    let children = if kind.is_container() {
        match object.get("children") {
            None | Some(Value::Null) => Vec::new(),
            Some(Value::Array(items)) => parse_blocks(items, &format!("{at}.children"), depth + 1)?,
            Some(_) => return err(format!("{at}: `children` must be an array")),
        }
    } else {
        Vec::new()
    };
    Ok(Block {
        id,
        kind,
        children,
        data,
        width,
        fit,
    })
}

/// 解析块的 `autoFit`（布尔）；缺省或 `null` 为未声明（`None`）。
///
/// 适用场景：`layout` / `insert` 的块与 `set` 的字段。示例：`true` -> `Some(true)`，`"yes"` -> 错误。
pub fn parse_fit(value: Option<&Value>, at: &str) -> Result<Option<bool>, ProtocolError> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(fit)) => Ok(Some(*fit)),
        Some(_) => err(format!(
            "{at}: `autoFit` must be true (the block takes the panel width and compresses its content) or false"
        )),
    }
}

/// 解析块的 `width`（spec px，整数）；缺省或 `null` 为未声明。
///
/// 适用场景：`layout` / `insert` 的块与 `set` 的字段。示例：`640` -> `Some(640)`，`"wide"` -> 错误。
pub fn parse_width(value: Option<&Value>, at: &str) -> Result<Option<u32>, ProtocolError> {
    use super::canvas::{MAX_BLOCK_WIDTH_PX, MIN_BLOCK_WIDTH_PX};
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) => match number.as_f64() {
            Some(px) if px.is_finite() && px >= 1.0 => Ok(Some(
                (px.round() as u32).clamp(MIN_BLOCK_WIDTH_PX, MAX_BLOCK_WIDTH_PX),
            )),
            _ => err(format!("{at}: `width` must be a positive number of px")),
        },
        Some(_) => err(format!(
            "{at}: `width` must be a number of px (8 px = 1 terminal column), or null to fit the panel"
        )),
    }
}

/// 把块对象拆成属性（参与浅合并）和流式数据。
pub fn split_block_object(
    type_name: &str,
    object: &Map<String, Value>,
    at: &str,
) -> Result<(Map<String, Value>, BlockData), ProtocolError> {
    let mut props = object
        .iter()
        .filter(|(key, _)| {
            !matches!(
                key.as_str(),
                "id" | "type"
                    | "children"
                    | "actions"
                    | "op"
                    | "panel"
                    | "v"
                    | "replace"
                    | "width"
                    | "autoFit"
            )
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Map<_, _>>();
    let data = match type_name {
        "chart" => {
            // 顶层 `data` 与 spec 内 `data` 都作为初始行。
            let mut rows = match props.remove("data") {
                Some(Value::Array(rows)) => rows,
                None | Some(Value::Null) => Vec::new(),
                Some(_) => return err(format!("{at}: chart `data` must be an array of rows")),
            };
            // spec 内的行搬进缓冲（之后流式追加）：数组形式整体搬走；对象形式
            // （`{"type":"inline","value":[…],"transform":[…]}`）只搬 `value`，其余字段留在 spec，
            // 构建时再把窗口里的行写回 `value`。其他对象（无 `value`）原样保留。
            if let Some(Value::Object(spec)) = props.get_mut("spec") {
                let spec_rows = match spec.get_mut("data") {
                    Some(Value::Array(_)) => match spec.remove("data") {
                        Some(Value::Array(spec_rows)) => spec_rows,
                        _ => Vec::new(),
                    },
                    Some(Value::Object(data)) => match data.get_mut("value") {
                        Some(Value::Array(value)) => std::mem::take(value),
                        _ => Vec::new(),
                    },
                    _ => Vec::new(),
                };
                if rows.is_empty() {
                    rows = spec_rows;
                }
            }
            if rows.is_empty() {
                BlockData::None
            } else {
                BlockData::ChartRows(rows)
            }
        }
        "table" => match props.remove("rows") {
            None | Some(Value::Null) => BlockData::None,
            Some(Value::Array(rows)) => {
                let columns = props
                    .get("columns")
                    .and_then(Value::as_array)
                    .map(|columns| columns.iter().map(display_text).collect::<Vec<_>>())
                    .unwrap_or_default();
                BlockData::TableRows(rows.iter().map(|row| table_row(row, &columns)).collect())
            }
            Some(_) => return err(format!("{at}: table `rows` must be an array")),
        },
        "log" => {
            let mut lines = Vec::new();
            match props.remove("text") {
                None | Some(Value::Null) => {}
                Some(Value::String(text)) => lines.extend(split_lines(&text)),
                Some(Value::Array(items)) => lines.extend(items.iter().map(display_text)),
                Some(_) => return err(format!("{at}: log `text` must be a string")),
            }
            // `lines` 是保留行数；数组形式视为初始内容。
            if let Some(Value::Array(items)) = props.get("lines") {
                lines.extend(items.iter().map(display_text));
                props.remove("lines");
            }
            if lines.is_empty() {
                BlockData::None
            } else {
                BlockData::LogLines(lines)
            }
        }
        _ => BlockData::None,
    };
    Ok((props, data))
}

/// 表格行：数组按列序，对象按 `columns` 取值（没有 columns 时按对象字段顺序）。
pub fn table_row(row: &Value, columns: &[String]) -> Vec<String> {
    match row {
        Value::Array(cells) => cells.iter().map(display_text).collect(),
        Value::Object(map) if columns.is_empty() => map.values().map(display_text).collect(),
        Value::Object(map) => columns
            .iter()
            .map(|column| map.get(column).map(display_text).unwrap_or_default())
            .collect(),
        other => vec![display_text(other)],
    }
}

fn display_string<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(display_text(&Value::deserialize(deserializer)?))
}

fn optional_display_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok((!value.is_null()).then(|| display_text(&value)))
}

#[cfg(test)]
#[path = "protocol_test.rs"]
mod tests;
