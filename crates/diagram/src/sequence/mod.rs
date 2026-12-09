//! sequenceDiagram 的模型与布局（[`layout`]，不是图布局）。解析在前端（`mermaid` crate）。
//!
//! 布局先按标签宽度定参与者的列（相邻列之间的最小距离由消息标签、便签、自消息共同决定，
//! 取最长路径），再按事件顺序自上而下排行，输出 [`Geometry`]。

mod check;
mod layout;

pub use check::check_layout;

use crate::LayoutOptions;
use crate::diag::Error;
use crate::geom::{Geometry, LineKind, Marker};
use crate::metrics::LayoutMetrics;
use crate::style::Rgb;
use crate::text::Label;

/// 参与者的画法（`participant` / `actor` 与 `@{ "type": … }`）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ParticipantKind {
    /// 矩形框。
    #[default]
    Participant,
    /// 小人。
    Actor,
    /// boundary。
    Boundary,
    /// control。
    Control,
    /// entity。
    Entity,
    /// 数据库（圆柱）。
    Database,
    /// 集合（叠放的矩形）。
    Collections,
    /// 队列（横放的圆柱）。
    Queue,
}

/// 参与者。
#[derive(Debug, Clone, PartialEq)]
pub struct Participant {
    /// 源码里的名字（消息引用它）。
    pub id: String,
    /// 显示的文字（`as` 别名，没有时就是名字）。
    pub label: Label,
    /// 画法。
    pub kind: ParticipantKind,
    /// 所在的 `box` 分组。
    pub group: Option<usize>,
    /// `create` 语句：参与者框画在创建它的那一行，而不是顶部。
    pub created: bool,
    /// `destroy` 语句：生命线在销毁处结束并画 ×，底部不画镜像框。
    pub destroyed: bool,
    /// 第一次出现的行。
    pub line: usize,
}

/// `box` 分组。
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    /// 标题。
    pub title: Option<Label>,
    /// 背景色（`transparent` 或没写时为 `None`）。
    pub fill: Option<Rgb>,
    /// 成员（参与者下标，按声明顺序）。
    pub members: Vec<usize>,
}

/// 消息。
#[derive(Debug, Clone, PartialEq)]
pub struct Message {
    /// 发送方。
    pub from: usize,
    /// 接收方（与发送方相同时是自消息）。
    pub to: usize,
    /// 标签。
    pub label: Label,
    /// 线型（`--` 开头的箭头是点线）。
    pub line: LineKind,
    /// 起点标记（`<<->>` 两端都有箭头）。
    pub start: Marker,
    /// 终点标记。
    pub end: Marker,
    /// `+`：消息之后激活接收方。
    pub activate: bool,
    /// `-`：消息之后取消激活发送方。
    pub deactivate: bool,
    /// 自动编号（`autonumber` 打开时）。
    pub number: Option<String>,
    /// 行号。
    pub line_no: usize,
    /// 中心连接（`A()->>()B`）：起点 / 终点接在生命线中心并画小圆点。
    pub central: (bool, bool),
    /// 单条消息的折行开关：`wrap:` 前缀 -> `Some(true)`，`nowrap:` -> `Some(false)`，没写 -> `None`（跟随整图的 `sequence.wrap`）。
    pub wrap: Option<bool>,
}

/// 便签位置。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NotePlacement {
    /// `left of`。
    LeftOf,
    /// `right of`。
    RightOf,
    /// `over`（一个或两个参与者）。
    Over,
}

/// 便签。
#[derive(Debug, Clone, PartialEq)]
pub struct Note {
    /// 位置。
    pub placement: NotePlacement,
    /// 参与者（`over A,B` 时是 A）。
    pub a: usize,
    /// 第二个参与者（只有 `over A,B` 与 `a` 不同）。
    pub b: usize,
    /// 文字。
    pub label: Label,
    /// 行号。
    pub line_no: usize,
    /// 单个便签的折行开关（同 [`Message::wrap`]）。
    pub wrap: Option<bool>,
}

/// 片段种类。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BlockKind {
    /// `loop`。
    Loop,
    /// `alt` / `else`。
    Alt,
    /// `opt`。
    Opt,
    /// `par` / `and`。
    Par,
    /// `par_over` / `and`。
    ParOver,
    /// `critical` / `option`。
    Critical,
    /// `break`。
    Break,
    /// `rect <color>`：只是背景块。
    Rect,
}

impl BlockKind {
    /// 片段框左上角的关键字。
    pub fn keyword(self) -> &'static str {
        match self {
            BlockKind::Loop => "loop",
            BlockKind::Alt => "alt",
            BlockKind::Opt => "opt",
            BlockKind::Par | BlockKind::ParOver => "par",
            BlockKind::Critical => "critical",
            BlockKind::Break => "break",
            BlockKind::Rect => "rect",
        }
    }
}

/// 片段（`loop` / `alt` / … / `rect`）。
#[derive(Debug, Clone, PartialEq)]
pub struct Block {
    /// 种类。
    pub kind: BlockKind,
    /// 条件文字（`rect` 没有）。
    pub label: Label,
    /// `rect` 的背景色。
    pub color: Option<Rgb>,
    /// 后续分段（`else` / `and` / `option`）的条件。
    pub sections: Vec<Label>,
    /// 外层片段。
    pub parent: Option<usize>,
    /// 行号。
    pub line_no: usize,
}

/// 按源码顺序的事件；布局按它自上而下排。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// 消息（[`Sequence::messages`] 下标）。
    Message(usize),
    /// 便签（[`Sequence::notes`] 下标）。
    Note(usize),
    /// `activate X`。
    Activate(usize),
    /// `deactivate X`。
    Deactivate(usize),
    /// 片段开始（[`Sequence::blocks`] 下标）。
    BlockStart(usize),
    /// 片段的第 `section` 个后续分段（`else` 等，从 0 计）。
    BlockSection {
        /// 片段。
        block: usize,
        /// 分段。
        section: usize,
    },
    /// 片段结束。
    BlockEnd(usize),
    /// `create participant X`。
    Create(usize),
    /// `destroy X`。
    Destroy(usize),
}

/// 解析出的序列图。
#[derive(Debug, Clone, Default)]
pub struct Sequence {
    /// `title` 语句。
    pub title: Option<String>,
    /// 参与者（按第一次出现的顺序，即从左到右的列）。
    pub participants: Vec<Participant>,
    /// `box` 分组。
    pub groups: Vec<Group>,
    /// 消息。
    pub messages: Vec<Message>,
    /// 便签。
    pub notes: Vec<Note>,
    /// 片段。
    pub blocks: Vec<Block>,
    /// 事件。
    pub events: Vec<Event>,
    /// 过渡配置（前端填，mermaid 是 `Motion::mermaid_default()`）；布局原样放到 `Geometry::motion`。
    pub motion: Option<std::sync::Arc<vizshape::motion::Motion>>,
}

/// 布局。
pub fn layout(
    seq: &Sequence,
    metrics: &dyn LayoutMetrics,
    options: &LayoutOptions,
    config: &crate::config::Config,
) -> Result<Geometry, Error> {
    let mut geom = layout::layout(seq, metrics, options, config);
    geom.motion = seq.motion.clone();
    Ok(geom)
}
