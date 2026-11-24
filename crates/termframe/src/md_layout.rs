//! Markdown 报告布局：Pandoc/MyST 风格的 fenced div（`:::: row` / `::: col 2` / `::: box 标题`）。
//!
//! 该模块与前端无关（只依赖 std）：把 Markdown 原文切成布局树，叶子是原样的 Markdown 片段，
//! 由各前端（GUI 的 pulldown-cmark 渲染器、TUI 的行渲染器）分别解析与绘制；
//! 列宽分配 [`allocate_widths`] 也在这里，保证两端的分栏与折叠（stack）规则一致。
//!
//! 语法要点：
//! - 开栏：行首（最多 3 个空格缩进）3 个以上冒号，后接名字或 `{...}` 属性；
//!   例如 `:::: row gap=2 align=center`、`::: col 2`、`::: {.col width=2 min=30}`、`::: box 标题`。
//! - 闭栏：只有冒号的行（3 个以上）。优先关闭最内层同长度的栏（其内部栏的冒号都更短时一并关闭）；
//!   否则长度不小于最内层开栏时关闭最内层；都不满足时按普通文本保留（stray closer）。
//! - 围栏代码块（```` ``` ```` / `~~~`）内的 `:::` 永远不是布局。
//! - 未闭合的栏在文档末尾自动闭合，并在栏内末尾追加一条 [`LayoutNode::Warning`]。
//! - 嵌套深度超过 [`MAX_DEPTH`] 的栏不再分栏，按普通容器（纵向）显示。
//!
//! 没有任何开栏行时 [`parse`] 返回唯一的 [`LayoutNode::Markdown`]，前端可以走原来的快路径。

/// 布局嵌套深度上限：更深的栏按 [`ContainerKind::Plain`] 显示。
pub const MAX_DEPTH: usize = 8;

/// TUI 中一列的最小宽度（单元格）：任何一列小于它时该行改为纵向堆叠。
pub const TUI_STACK_MIN_CELLS: u16 = 32;

/// GUI 中一列的最小宽度（逻辑像素）：任何一列小于它时该行改为纵向堆叠。
pub const GUI_STACK_MIN_PX: f32 = 260.0;

/// GUI 中一个“单元格”的像素数：`gap=` 与 `min=` 以单元格为单位，GUI 乘以该值。
pub const GUI_PX_PER_CELL: f32 = 8.0;

/// 行内列间距默认值（单元格）。
pub const DEFAULT_GAP_CELLS: u16 = 2;

/// 列权重默认值。
pub const DEFAULT_WEIGHT: f32 = 1.0;

/// 布局树节点。
#[derive(Debug, Clone, PartialEq)]
pub enum LayoutNode {
    /// 原样的 Markdown 片段（不含任何栏标记行）。
    Markdown {
        /// 片段原文（每行带 `\n`）。
        text: String,
        /// 片段第一行在原文中的行号（从 0 开始）。
        first_line: usize,
    },
    /// 一个栏。
    Container(Container),
    /// 结构问题提示（例如未闭合），前端以小号提示文字显示。
    Warning(String),
}

/// 行内垂直对齐。
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum VAlign {
    /// 顶部对齐（默认）。
    #[default]
    Top,
    /// 居中。
    Center,
    /// 底部对齐。
    Bottom,
}

/// 栏类型。
#[derive(Debug, Clone, PartialEq)]
pub enum ContainerKind {
    /// 水平容器；子节点见 [`row_columns`]。
    Row {
        /// 列间距（单元格）。
        gap: u16,
        /// 垂直对齐。
        align: VAlign,
    },
    /// 一列。
    Col {
        /// 宽度权重（大于 0）。
        weight: f32,
        /// 最小宽度（单元格），0 表示不限制。
        min: u16,
    },
    /// 带细边框与可选标题的卡片（`box` / `card`）。
    Box {
        /// 标题。
        title: Option<String>,
    },
    /// 普通纵向容器：未知名字、超深嵌套。
    Plain,
}

/// 一个栏及其子节点。
#[derive(Debug, Clone, PartialEq)]
pub struct Container {
    /// 类型与属性。
    pub kind: ContainerKind,
    /// 开栏写的名字（小写；`{.x}` 写法取第一个 class）。
    pub name: String,
    /// 开栏行号（从 0 开始）。
    pub line: usize,
    /// 子节点。
    pub children: Vec<LayoutNode>,
}

/// 行的一列：权重、最小宽度与内容。
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ColumnSpec {
    /// 宽度权重。
    pub weight: f32,
    /// 最小宽度（与 `total` 同单位）。
    pub min: f32,
}

/// 文档是否用到了布局语法（廉价预检）。
pub fn has_layout(markdown: &str) -> bool {
    markdown.contains(":::") && markdown.lines().any(|line| fence_line(line).is_some())
}

/// 把 Markdown 切成布局树。
pub fn parse(markdown: &str) -> Vec<LayoutNode> {
    if !has_layout(markdown) {
        return vec![LayoutNode::Markdown {
            text: markdown.to_string(),
            first_line: 0,
        }];
    }
    let mut parser = TreeParser::default();
    let mut code: Option<(u8, usize)> = None;
    for (index, line) in markdown.split_inclusive('\n').enumerate() {
        if let Some((ch, len)) = code {
            if code_fence(line).is_some_and(|(c, l, info)| c == ch && l >= len && info.is_empty()) {
                code = None;
            }
            parser.text(line, index);
            continue;
        }
        if let Some((ch, len, _)) = code_fence(line) {
            code = Some((ch, len));
            parser.text(line, index);
            continue;
        }
        match fence_line(line) {
            Some(Fence::Open { colons, spec }) => parser.open(colons, spec, index),
            Some(Fence::Close { colons }) => {
                if !parser.close(colons) {
                    parser.text(line, index);
                }
            }
            None => parser.text(line, index),
        }
    }
    parser.finish()
}

/// 行容器的列：`col` 子节点按原样返回；其余非空子节点各自作为权重 1 的隐式列。
pub fn row_columns(row: &Container) -> Vec<(ColumnSpec, &[LayoutNode])> {
    row.children
        .iter()
        .filter(|child| !is_blank(child))
        .map(|child| match child {
            LayoutNode::Container(Container {
                kind: ContainerKind::Col { weight, min },
                children,
                ..
            }) => (
                ColumnSpec {
                    weight: *weight,
                    min: f32::from(*min),
                },
                children.as_slice(),
            ),
            other => (
                ColumnSpec {
                    weight: DEFAULT_WEIGHT,
                    min: 0.0,
                },
                std::slice::from_ref(other),
            ),
        })
        .collect()
}

/// 按文档顺序列出全部 Markdown 片段（深度优先）。
pub fn markdown_leaves(nodes: &[LayoutNode]) -> Vec<&str> {
    fn walk<'a>(nodes: &'a [LayoutNode], out: &mut Vec<&'a str>) {
        for node in nodes {
            match node {
                LayoutNode::Markdown { text, .. } => out.push(text),
                LayoutNode::Container(container) => walk(&container.children, out),
                LayoutNode::Warning(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(nodes, &mut out);
    out
}

/// 节点是否是空白片段。
pub fn is_blank(node: &LayoutNode) -> bool {
    matches!(node, LayoutNode::Markdown { text, .. } if text.trim().is_empty())
}

/// 按权重分配列宽。`total` 是行宽，`gap` 是列间距，`stack_min` 是任何一列的下限。
///
/// 每列下限取 `max(col.min, stack_min)`；放不下时返回 `None`（该行改为纵向堆叠）。
/// 低于下限的列先取下限，剩余宽度再按权重分给其他列。单列总是占满整行。
pub fn allocate_widths(
    total: f32,
    gap: f32,
    columns: &[ColumnSpec],
    stack_min: f32,
) -> Option<Vec<f32>> {
    match columns.len() {
        0 => return Some(Vec::new()),
        1 => return Some(vec![total.max(0.0)]),
        _ => {}
    }
    let inner = total - gap * (columns.len() - 1) as f32;
    let mins: Vec<f32> = columns.iter().map(|c| c.min.max(stack_min)).collect();
    if mins.iter().sum::<f32>() > inner + 1e-3 {
        return None;
    }
    let weights: Vec<f32> = columns
        .iter()
        .map(|c| {
            if c.weight.is_finite() && c.weight > 0.0 {
                c.weight
            } else {
                DEFAULT_WEIGHT
            }
        })
        .collect();
    let mut fixed = vec![false; columns.len()];
    let mut widths = vec![0.0; columns.len()];
    loop {
        let free: f32 = inner
            - widths
                .iter()
                .zip(&fixed)
                .filter(|(_, f)| **f)
                .map(|(w, _)| *w)
                .sum::<f32>();
        let weight_sum: f32 = weights
            .iter()
            .zip(&fixed)
            .filter(|(_, f)| !**f)
            .map(|(w, _)| *w)
            .sum();
        let mut changed = false;
        for index in 0..columns.len() {
            if fixed[index] {
                continue;
            }
            let share = free * weights[index] / weight_sum;
            if share < mins[index] {
                widths[index] = mins[index];
                fixed[index] = true;
                changed = true;
            } else {
                widths[index] = share;
            }
        }
        if !changed || fixed.iter().all(|f| *f) {
            break;
        }
    }
    Some(widths)
}

/// 同 [`allocate_widths`]，按整数单元格分配（最大余数法，总和恰好等于可用宽度）。
pub fn allocate_cells(
    total: u16,
    gap: u16,
    columns: &[ColumnSpec],
    stack_min: u16,
) -> Option<Vec<u16>> {
    let widths = allocate_widths(
        f32::from(total),
        f32::from(gap),
        columns,
        f32::from(stack_min),
    )?;
    if widths.len() <= 1 {
        return Some(widths.iter().map(|w| *w as u16).collect());
    }
    let inner = usize::from(total).saturating_sub(usize::from(gap) * (widths.len() - 1));
    let mut cells: Vec<usize> = widths.iter().map(|w| w.floor() as usize).collect();
    let mut rest = inner.saturating_sub(cells.iter().sum());
    let mut order: Vec<usize> = (0..widths.len()).collect();
    order.sort_by(|a, b| {
        let fa = widths[*a] - widths[*a].floor();
        let fb = widths[*b] - widths[*b].floor();
        fb.total_cmp(&fa).then(a.cmp(b))
    });
    for index in order {
        if rest == 0 {
            break;
        }
        cells[index] += 1;
        rest -= 1;
    }
    Some(cells.into_iter().map(|c| c as u16).collect())
}

enum Fence<'a> {
    Open { colons: usize, spec: &'a str },
    Close { colons: usize },
}

/// 识别栏标记行。
fn fence_line(line: &str) -> Option<Fence<'_>> {
    let line = line.trim_end_matches(['\n', '\r']);
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let colons = rest.bytes().take_while(|b| *b == b':').count();
    if colons < 3 {
        return None;
    }
    // 允许 Pandoc 的尾部冒号：`::: col :::`。
    let spec = rest[colons..].trim().trim_end_matches(':').trim();
    if spec.is_empty() {
        return Some(Fence::Close { colons });
    }
    Some(Fence::Open { colons, spec })
}

/// 识别围栏代码块标记行：返回（字符、长度、info）。
fn code_fence(line: &str) -> Option<(u8, usize, &str)> {
    let line = line.trim_end_matches(['\n', '\r']);
    let indent = line.len() - line.trim_start_matches(' ').len();
    if indent > 3 {
        return None;
    }
    let rest = &line[indent..];
    let ch = *rest.as_bytes().first()?;
    if ch != b'`' && ch != b'~' {
        return None;
    }
    let len = rest.bytes().take_while(|b| *b == ch).count();
    if len < 3 {
        return None;
    }
    let info = rest[len..].trim();
    if ch == b'`' && info.contains('`') {
        return None;
    }
    Some((ch, len, info))
}

struct Open {
    colons: usize,
    container: Container,
}

#[derive(Default)]
struct TreeParser {
    root: Vec<LayoutNode>,
    stack: Vec<Open>,
}

impl TreeParser {
    fn children(&mut self) -> &mut Vec<LayoutNode> {
        match self.stack.last_mut() {
            Some(open) => &mut open.container.children,
            None => &mut self.root,
        }
    }

    fn text(&mut self, line: &str, index: usize) {
        let children = self.children();
        if let Some(LayoutNode::Markdown { text, .. }) = children.last_mut() {
            text.push_str(line);
        } else {
            children.push(LayoutNode::Markdown {
                text: line.to_string(),
                first_line: index,
            });
        }
    }

    fn open(&mut self, colons: usize, spec: &str, line: usize) {
        let (name, kind) = container_kind(spec);
        let kind = if self.stack.len() >= MAX_DEPTH {
            ContainerKind::Plain
        } else {
            kind
        };
        self.stack.push(Open {
            colons,
            container: Container {
                kind,
                name,
                line,
                children: Vec::new(),
            },
        });
    }

    /// 关闭一个栏；返回 false 表示这一行是 stray closer。
    fn close(&mut self, colons: usize) -> bool {
        let Some(innermost) = self.stack.last() else {
            return false;
        };
        // 最内层同长度、且其内部栏都更短：一并关闭（作者漏写了内层闭栏）。
        let exact = self
            .stack
            .iter()
            .rposition(|open| open.colons == colons)
            .filter(|index| self.stack[index + 1..].iter().all(|o| o.colons < colons));
        let target = match exact {
            Some(index) => index,
            None if innermost.colons <= colons => self.stack.len() - 1,
            None => return false,
        };
        while self.stack.len() > target {
            self.pop();
        }
        true
    }

    fn pop(&mut self) {
        if let Some(open) = self.stack.pop() {
            let node = LayoutNode::Container(open.container);
            self.children().push(node);
        }
    }

    fn finish(mut self) -> Vec<LayoutNode> {
        while let Some(open) = self.stack.last_mut() {
            let message = format!(
                "unclosed `{} {}` (line {}): closed at end of document",
                ":".repeat(open.colons),
                open.container.name,
                open.container.line + 1
            );
            // 行的直接子节点都会成为列：行的提示放在行后面，其他栏放在栏内末尾。
            if matches!(open.container.kind, ContainerKind::Row { .. }) {
                self.pop();
                self.children().push(LayoutNode::Warning(message));
            } else {
                open.container.children.push(LayoutNode::Warning(message));
                self.pop();
            }
        }
        self.root
    }
}

/// 解析开栏说明：`row gap=2`、`col 2`、`{.col width=2}`、`box 标题`、`{.columns}`。
fn container_kind(spec: &str) -> (String, ContainerKind) {
    let mut name = String::new();
    let mut words: Vec<String> = Vec::new();
    let mut attrs: Vec<(String, String)> = Vec::new();
    let (head, braces) = match (spec.find('{'), spec.rfind('}')) {
        (Some(start), Some(end)) if end > start => (
            format!("{} {}", &spec[..start], &spec[end + 1..]),
            Some(&spec[start + 1..end]),
        ),
        _ => (spec.to_string(), None),
    };
    for token in tokens(&head)
        .into_iter()
        .chain(braces.map(tokens).unwrap_or_default())
    {
        if let Some(class) = token.strip_prefix('.') {
            if name.is_empty() {
                name = class.to_ascii_lowercase();
            }
        } else if token.starts_with('#') {
        } else if let Some((key, value)) = token.split_once('=') {
            attrs.push((key.to_ascii_lowercase(), value.to_string()));
        } else if name.is_empty() {
            name = token.to_ascii_lowercase();
        } else {
            words.push(token);
        }
    }
    let attr = |key: &str| {
        attrs
            .iter()
            .rev()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v.as_str())
    };
    let kind = match name.as_str() {
        "row" | "columns" => ContainerKind::Row {
            gap: attr("gap")
                .and_then(|v| v.trim().parse::<u16>().ok())
                .unwrap_or(DEFAULT_GAP_CELLS)
                .min(16),
            align: match attr("align").map(str::to_ascii_lowercase).as_deref() {
                Some("center" | "middle") => VAlign::Center,
                Some("bottom" | "end") => VAlign::Bottom,
                _ => VAlign::Top,
            },
        },
        "col" | "column" => ContainerKind::Col {
            weight: attr("width")
                .or(attr("weight"))
                .or(words.first().map(String::as_str))
                .and_then(parse_weight)
                .unwrap_or(DEFAULT_WEIGHT),
            min: attr("min")
                .and_then(|v| v.trim().trim_end_matches("px").parse::<u16>().ok())
                .unwrap_or(0),
        },
        "box" | "card" => ContainerKind::Box {
            title: attr("title")
                .map(str::to_string)
                .or_else(|| (!words.is_empty()).then(|| words.join(" "))),
        },
        _ => ContainerKind::Plain,
    };
    (name, kind)
}

/// 权重：`2`、`1.5`、`40%`（Quarto 写法，按百分数作权重）。
fn parse_weight(value: &str) -> Option<f32> {
    let value = value.trim();
    let number = value.strip_suffix('%').unwrap_or(value);
    number
        .parse::<f32>()
        .ok()
        .filter(|w| w.is_finite() && *w > 0.0)
        .map(|w| w.min(1000.0))
}

/// 按空白切分，支持双引号包裹的值（`title="Q3 report"`）。
fn tokens(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    for ch in text.chars() {
        match ch {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !current.is_empty() {
                    out.push(std::mem::take(&mut current));
                }
            }
            c => current.push(c),
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

#[cfg(test)]
#[path = "md_layout_test.rs"]
mod tests;
