//! flowchart 手写解析器。
//!
//! 按字符扫描（标签里的 `;`、换行不会切断语句）。语句：节点链（`A & B --> C -->|x| D`）、
//! `subgraph … end`、`direction`、`classDef`、`class`、`style`、`linkStyle`、`click`（忽略）、
//! `accTitle` / `accDescr`（忽略）。不认识的写法给警告并跳过这一行；括号不闭合、超过上限是错误。

use std::collections::HashMap;

use super::{edge_id, flow, shapes};
use crate::source::Prepared;
use diagram::diag::{Diagnostic, Error, Limits, WarningKind};
use diagram::flowchart::{Cluster, Direction, Edge, EndRef, Flowchart, Node};
use diagram::geom::{Curve, LineKind, Marker, Symbol};
use diagram::style::StyleProps;
use diagram::text::{Label, parse_label};
use vizshape::motion::Flow;

/// 解析 `TB` / `TD` / `BT` / `LR` / `RL`（以及 mermaid 的 `v` `^` `>` `<` 简写）。
pub fn parse_direction(s: &str) -> Option<Direction> {
    Some(match s.trim().to_ascii_uppercase().as_str() {
        "TB" | "TD" | "V" => Direction::TB,
        "BT" | "^" => Direction::BT,
        "LR" | ">" => Direction::LR,
        "RL" | "<" => Direction::RL,
        _ => return None,
    })
}

/// 边长度变体的上限（`-------->` 再长也只按这么多层算）。
const MAX_EDGE_LENGTH: usize = 10;

/// 解析。
pub fn parse(
    prepared: &Prepared,
    limits: &Limits,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Flowchart, Error> {
    let mut p = Parser::new(&prepared.text, prepared.body_offset, limits, warnings);
    p.header()?;
    p.statements()?;
    p.finish()
}

#[derive(Debug, Clone)]
struct NodeBuild {
    id: String,
    label: Option<Label>,
    shape: Symbol,
    classes: Vec<String>,
    style: StyleProps,
    line: usize,
}

#[derive(Debug, Clone)]
struct ClusterBuild {
    id: String,
    title: Label,
    parent: Option<usize>,
    direction: Option<Direction>,
    classes: Vec<String>,
    style: StyleProps,
    line: usize,
    /// 子图里提到的节点（按出现顺序）。
    mentions: Vec<usize>,
}

#[derive(Debug, Clone)]
struct EdgeBuild {
    from: usize,
    to: usize,
    label: Option<Label>,
    kind: LineKind,
    start: Marker,
    end: Marker,
    length: usize,
    id: Option<String>,
    line: usize,
    /// `e1@{ animate: true }`（mermaid：没有 `animation` 时按 fast 流动）。
    animate: bool,
    /// `e1@{ animation: fast | slow }`：优先于 `animate`。
    animation: Option<Flow>,
}

/// 一个连线记号。
#[derive(Debug, Clone)]
struct Link {
    kind: LineKind,
    start: Marker,
    end: Marker,
    length: usize,
    label: Option<Label>,
    id: Option<String>,
}

struct Parser<'a> {
    text: &'a str,
    pos: usize,
    line_starts: Vec<usize>,
    limits: &'a Limits,
    warnings: &'a mut Vec<Diagnostic>,
    direction: Direction,
    nodes: Vec<NodeBuild>,
    node_index: HashMap<String, usize>,
    edges: Vec<EdgeBuild>,
    edge_ids: HashMap<String, usize>,
    clusters: Vec<ClusterBuild>,
    stack: Vec<usize>,
    node_cluster: Vec<Option<usize>>,
    class_defs: HashMap<String, StyleProps>,
    /// `style id …`（按出现顺序，最后合并）。
    styles: Vec<(String, StyleProps, usize)>,
    /// `class a,b name`。
    class_assign: Vec<(String, Vec<String>)>,
    link_styles: Vec<(Option<Vec<usize>>, StyleProps, usize)>,
    /// `linkStyle … interpolate X` 与 `e1@{ curve: X }` 给的曲线（`None` = 全部边）。
    edge_curves: Vec<(Option<usize>, Curve)>,
    /// 节点标签或形状是否显式写过（与子图同名时用来判断）。
    explicit: Vec<bool>,
}

fn is_id_char(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '$' || c == '\''
}

impl<'a> Parser<'a> {
    fn new(
        text: &'a str,
        start: usize,
        limits: &'a Limits,
        warnings: &'a mut Vec<Diagnostic>,
    ) -> Parser<'a> {
        let mut line_starts = vec![0];
        line_starts.extend(text.match_indices('\n').map(|(i, _)| i + 1));
        Parser {
            text,
            pos: start,
            line_starts,
            limits,
            warnings,
            direction: Direction::TB,
            nodes: Vec::new(),
            node_index: HashMap::new(),
            edges: Vec::new(),
            edge_ids: HashMap::new(),
            clusters: Vec::new(),
            stack: Vec::new(),
            node_cluster: Vec::new(),
            class_defs: HashMap::new(),
            styles: Vec::new(),
            class_assign: Vec::new(),
            link_styles: Vec::new(),
            edge_curves: Vec::new(),
            explicit: Vec::new(),
        }
    }

    // ---- 位置与诊断 ----

    fn loc(&self, pos: usize) -> (usize, usize) {
        let line = match self.line_starts.binary_search(&pos) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        let end = pos.min(self.text.len());
        let col = self
            .text
            .get(start..end)
            .map(|s| s.chars().count())
            .unwrap_or(0);
        (line + 1, col + 1)
    }

    fn line(&self) -> usize {
        self.loc(self.pos).0
    }

    fn warn(&mut self, kind: WarningKind, pos: usize, msg: impl Into<String>, hint: Option<&str>) {
        let (l, c) = self.loc(pos);
        let mut d = Diagnostic::warning(kind, l, c, msg);
        if let Some(h) = hint {
            d = d.hint(h);
        }
        // 同一类警告太多时只留前面的，避免刷屏与内存增长。
        if self.warnings.len() < 200 {
            self.warnings.push(d);
        }
    }

    fn err(&self, pos: usize, msg: impl Into<String>) -> Error {
        let (l, c) = self.loc(pos);
        Error::at(l, c, msg)
    }

    // ---- 扫描 ----

    fn rest(&self) -> &'a str {
        &self.text[self.pos.min(self.text.len())..]
    }

    fn peek(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn peek2(&self) -> Option<char> {
        self.rest().chars().nth(1)
    }

    fn starts(&self, s: &str) -> bool {
        self.rest().starts_with(s)
    }

    fn bump(&mut self) -> Option<char> {
        let c = self.peek()?;
        self.pos += c.len_utf8();
        Some(c)
    }

    fn eat(&mut self, s: &str) -> bool {
        if self.starts(s) {
            self.pos += s.len();
            true
        } else {
            false
        }
    }

    fn skip_inline_ws(&mut self) {
        while let Some(c) = self.peek() {
            if c == ' ' || c == '\t' || c == '\r' {
                self.bump();
            } else {
                break;
            }
        }
    }

    /// 语句结束：换行、`;`、文件尾或注释。
    fn at_stmt_end(&self) -> bool {
        matches!(self.peek(), None | Some('\n') | Some(';')) || self.starts("%%")
    }

    fn skip_to_eol(&mut self) {
        match self.rest().find('\n') {
            Some(i) => self.pos += i,
            None => self.pos = self.text.len(),
        }
    }

    /// 跳过一条 `click` / `href` / `callback` 语句：到行尾，但引号里的换行不算（mermaid 的 tooltip
    /// 字符串可以跨行）。
    ///
    /// 为什么需要：以前按行跳过，`click A "/url" "AAA⏎6000"` 的第二行 `6000"` 被当成节点，图里多出
    /// 几个孤立的框（语料 flowchart/011、012）。引号不闭合时退回到行尾，不吞掉后面的语句。
    ///
    /// 示例：`click A "/u" "AA\n6000"\nB-->C` -> 停在 `B-->C` 前的换行；`click A "x\nB-->C` -> 停在第一行行尾。
    fn skip_click(&mut self) {
        let rest = self.rest();
        let eol = rest.find('\n').unwrap_or(rest.len());
        let mut quoted = false;
        let mut end = None;
        for (i, c) in rest.char_indices() {
            match c {
                '"' => quoted = !quoted,
                '\n' if !quoted => {
                    end = Some(i);
                    break;
                }
                _ => {}
            }
        }
        self.pos += match end {
            Some(i) => i,
            None if !quoted => rest.len(),
            None => eol,
        };
    }

    /// 读到语句结束（换行或 `;`），不含结束符。
    fn read_to_stmt_end(&mut self) -> &'a str {
        let rest = self.rest();
        let end = rest.find(['\n', ';']).unwrap_or(rest.len());
        let end = rest[..end].find("%%").unwrap_or(end);
        self.pos += end;
        &rest[..end]
    }

    /// 读一个标识符。`-` 只有后面紧跟字母数字时才算（`a-b`），避免吃掉 `-->`。
    fn read_id(&mut self) -> Option<String> {
        let start = self.pos;
        let mut out = String::new();
        while let Some(c) = self.peek() {
            let joiner = (c == '-' || c == '.')
                && !out.is_empty()
                && self
                    .peek2()
                    .is_some_and(|n| n.is_alphanumeric() || n == '_');
            if is_id_char(c) || joiner {
                out.push(c);
                self.bump();
            } else {
                break;
            }
        }
        if out.is_empty() {
            self.pos = start;
            None
        } else {
            Some(out)
        }
    }

    /// 读一个单词（关键字候选），不移动位置。
    fn peek_word(&self) -> &'a str {
        let rest = self.rest();
        let end = rest
            .find(|c: char| !(c.is_alphanumeric() || c == '_'))
            .unwrap_or(rest.len());
        &rest[..end]
    }

    // ---- 头部 ----

    fn header(&mut self) -> Result<(), Error> {
        self.skip_inline_ws();
        if self.at_stmt_end() {
            return Ok(());
        }
        let start = self.pos;
        let rest = self.rest();
        let end = rest
            .find(|c: char| c.is_whitespace() || c == ';')
            .unwrap_or(rest.len());
        let token = &rest[..end];
        if let Some(d) = parse_direction(token) {
            self.direction = d;
            self.pos += end;
        } else if token.chars().all(|c| c.is_ascii_alphabetic()) && token.len() <= 3 {
            self.pos += end;
            self.warn(
                WarningKind::Unknown,
                start,
                format!("unknown direction `{token}`, using TB"),
                Some("use TB, TD, BT, LR or RL"),
            );
        }
        Ok(())
    }

    // ---- 语句 ----

    fn statements(&mut self) -> Result<(), Error> {
        loop {
            // 跳过空白、换行与 `;`。
            while let Some(c) = self.peek() {
                if c.is_whitespace() || c == ';' {
                    self.bump();
                } else {
                    break;
                }
            }
            if self.peek().is_none() {
                break;
            }
            if self.starts("%%") {
                self.skip_to_eol();
                continue;
            }
            let before = self.pos;
            let word = self.peek_word();
            let after_word = self.text[self.pos + word.len()..].chars().next();
            let word_ends = after_word.is_none_or(|c| c.is_whitespace() || c == ';');
            match word {
                "subgraph" if word_ends => self.subgraph()?,
                "end" if word_ends && self.end_is_keyword(word.len()) => {
                    self.pos += 3;
                    self.end_subgraph(before);
                }
                "direction" if word_ends => self.direction_stmt(),
                "classDef" if word_ends => self.class_def(),
                "class" if word_ends => self.class_stmt(),
                "style" if word_ends => self.style_stmt(),
                "linkStyle" if word_ends => self.link_style(),
                "click" | "callback" | "href" if word_ends => {
                    self.warn(
                        WarningKind::Ignored,
                        before,
                        format!("`{word}` interactions are ignored"),
                        None,
                    );
                    self.skip_click();
                }
                "accTitle" | "accDescr" => self.acc(),
                _ => self.chain()?,
            }
            if self.pos == before {
                // 保证前进。
                self.bump();
            }
        }
        while let Some(&c) = self.stack.last() {
            let id = self.clusters[c].id.clone();
            let line = self.clusters[c].line;
            self.warnings.push(
                Diagnostic::warning(
                    WarningKind::Unknown,
                    line,
                    1,
                    format!("subgraph `{id}` is not closed; closing it at the end"),
                )
                .hint("add `end`"),
            );
            self.close_cluster();
        }
        Ok(())
    }

    /// `end` 后面只有空白 / `;` / 注释时才是关键字。
    fn end_is_keyword(&self, len: usize) -> bool {
        let rest = self.text[self.pos + len..].trim_start_matches([' ', '\t', '\r']);
        rest.is_empty() || rest.starts_with(['\n', ';']) || rest.starts_with("%%")
    }

    fn acc(&mut self) {
        // `accDescr { … }` 可以跨行。
        let rest = self.rest();
        let line_end = rest.find('\n').unwrap_or(rest.len());
        if rest[..line_end].contains('{') && !rest[..line_end].contains('}') {
            match rest.find('}') {
                Some(i) => self.pos += i + 1,
                None => self.pos = self.text.len(),
            }
        } else {
            self.skip_to_eol();
        }
    }

    fn subgraph(&mut self) -> Result<(), Error> {
        let start = self.pos;
        self.pos += "subgraph".len();
        if self.stack.len() >= self.limits.max_depth {
            return Err(self
                .err(
                    start,
                    format!("subgraphs nested deeper than {}", self.limits.max_depth),
                )
                .hint("flatten the subgraph nesting"));
        }
        self.skip_inline_ws();
        let line = self.line();
        let text_start = self.pos;
        let raw = self.read_to_stmt_end().trim().to_string();
        let (id, title_src, markdown) = split_subgraph_header(&raw);
        let id = if id.is_empty() {
            format!("subGraph{}", self.clusters.len())
        } else {
            id
        };
        let title = self.label(&title_src, markdown, text_start);
        if self.clusters.len() + self.nodes.len() >= self.limits.max_nodes {
            return Err(self.too_many_nodes(start));
        }
        let parent = self.stack.last().copied();
        if let Some(existing) = self.clusters.iter().position(|c| c.id == id) {
            // 同名子图再次出现：沿用（mermaid 也是合并）。
            self.stack.push(existing);
            return Ok(());
        }
        self.clusters.push(ClusterBuild {
            id,
            title,
            parent,
            direction: None,
            classes: Vec::new(),
            style: StyleProps::default(),
            line,
            mentions: Vec::new(),
        });
        self.stack.push(self.clusters.len() - 1);
        Ok(())
    }

    fn end_subgraph(&mut self, pos: usize) {
        if self.stack.is_empty() {
            self.warn(
                WarningKind::Unknown,
                pos,
                "`end` without an open subgraph",
                Some("remove it, or add the matching `subgraph`"),
            );
            return;
        }
        self.close_cluster();
    }

    /// 关闭最内层子图：它提到的、还没归属的节点归它（内层先关闭，所以内层优先）。
    fn close_cluster(&mut self) {
        let Some(c) = self.stack.pop() else { return };
        let mentions = std::mem::take(&mut self.clusters[c].mentions);
        for n in mentions {
            if self.node_cluster[n].is_none() {
                self.node_cluster[n] = Some(c);
            }
        }
    }

    fn direction_stmt(&mut self) {
        let start = self.pos;
        self.pos += "direction".len();
        self.skip_inline_ws();
        let tok = self.read_to_stmt_end().trim();
        match parse_direction(tok) {
            Some(d) => match self.stack.last() {
                Some(&c) => self.clusters[c].direction = Some(d),
                None => self.direction = d,
            },
            None => self.warn(
                WarningKind::Unknown,
                start,
                format!("unknown direction `{tok}`"),
                Some("use TB, TD, BT, LR or RL"),
            ),
        }
    }

    fn style_props(&mut self, decl: &str, pos: usize) -> StyleProps {
        let (props, unknown) = StyleProps::parse(decl);
        if !unknown.is_empty() {
            self.warn(
                WarningKind::Ignored,
                pos,
                format!("style properties ignored: {}", unknown.join(", ")),
                None,
            );
        }
        props
    }

    fn class_def(&mut self) {
        self.pos += "classDef".len();
        self.skip_inline_ws();
        let pos = self.pos;
        let rest = self.read_to_stmt_end().trim();
        let (names, decl) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let props = self.style_props(decl, pos);
        for name in names.split(',').map(str::trim).filter(|n| !n.is_empty()) {
            self.class_defs
                .entry(name.to_string())
                .or_default()
                .merge(&props);
        }
    }

    fn class_stmt(&mut self) {
        self.pos += "class".len();
        self.skip_inline_ws();
        let pos = self.pos;
        let rest = self.read_to_stmt_end().trim();
        let mut parts = rest.split_whitespace();
        let (Some(ids), Some(classes)) = (parts.next(), parts.next()) else {
            self.warn(
                WarningKind::Unknown,
                pos,
                "`class` needs node ids and a class name",
                Some("write `class a,b className`"),
            );
            return;
        };
        let classes: Vec<String> = classes
            .split(',')
            .map(str::trim)
            .filter(|c| !c.is_empty())
            .map(str::to_string)
            .collect();
        for id in ids.split(',').map(str::trim).filter(|i| !i.is_empty()) {
            self.class_assign.push((id.to_string(), classes.clone()));
        }
    }

    fn style_stmt(&mut self) {
        self.pos += "style".len();
        self.skip_inline_ws();
        let pos = self.pos;
        let rest = self.read_to_stmt_end().trim();
        let (id, decl) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        let props = self.style_props(decl, pos);
        let line = self.loc(pos).0;
        for id in id.split(',').filter(|i| !i.is_empty()) {
            self.styles.push((id.to_string(), props.clone(), line));
        }
    }

    fn link_style(&mut self) {
        self.pos += "linkStyle".len();
        self.skip_inline_ws();
        let pos = self.pos;
        let rest = self.read_to_stmt_end().trim();
        let (which, mut decl) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        decl = decl.trim();
        let mut interpolate = None;
        if let Some(after) = decl.strip_prefix("interpolate") {
            // `interpolate basis`：矢量后端按它画曲线，字符格仍是正交折线。
            let after = after.trim_start();
            let (name, d) = after.split_once(char::is_whitespace).unwrap_or((after, ""));
            interpolate = Curve::from_name(name.trim_end_matches(';'));
            decl = d;
        }
        let props = self.style_props(decl, pos);
        let indices = if which == "default" {
            None
        } else {
            let mut v = Vec::new();
            for part in which.split(',') {
                match part.trim().parse::<usize>() {
                    Ok(i) => v.push(i),
                    Err(_) => {
                        self.warn(
                            WarningKind::Unknown,
                            pos,
                            format!("`linkStyle` index `{part}` is not a number"),
                            Some("use 0-based edge numbers like `linkStyle 0,2 …` or `default`"),
                        );
                    }
                }
            }
            Some(v)
        };
        if let Some(curve) = interpolate {
            match &indices {
                None => self.edge_curves.push((None, curve)),
                Some(list) => self
                    .edge_curves
                    .extend(list.iter().map(|i| (Some(*i), curve))),
            }
        }
        self.link_styles.push((indices, props, pos));
    }

    // ---- 节点链 ----

    /// `e1@{ … }` 的属性：`curve`（矢量后端的曲线）、`animate: true | false`、`animation: fast | slow`
    /// （边流动，见 [`flow`]）；别的键与认不出的值给警告。同一条边可以写多次，后写的覆盖（mermaid 一样）。
    ///
    /// 示例：`animate: true, curve: linear` -> 边 0 流动（fast）、曲线 linear；`animation: medium` -> 警告。
    fn edge_props(&mut self, edge: usize, id: &str, body: &str, start: usize) {
        let mut ignored = Vec::new();
        for part in body.split(',') {
            let Some((k, v)) = part.split_once(':') else {
                continue;
            };
            let (k, v) = (k.trim(), v.trim().trim_matches(|c| c == '"' || c == '\''));
            match k {
                "curve" => match Curve::from_name(v) {
                    Some(c) => self.edge_curves.push((Some(edge), c)),
                    None => ignored.push(k.to_string()),
                },
                "animate" => match v {
                    "true" => self.edges[edge].animate = true,
                    "false" => self.edges[edge].animate = false,
                    _ => self.warn(
                        WarningKind::Degraded,
                        start,
                        format!("`animate: {v}` of `{id}` is not true / false; ignored"),
                        None,
                    ),
                },
                "animation" => match flow::preset(v) {
                    Some(f) => self.edges[edge].animation = Some(f),
                    None => self.warn(
                        WarningKind::Degraded,
                        start,
                        format!("edge animation `{v}` of `{id}` is unknown; ignored"),
                        Some("use `animation: fast` or `animation: slow`"),
                    ),
                },
                _ => ignored.push(k.to_string()),
            }
        }
        if !ignored.is_empty() {
            self.warn(
                WarningKind::Ignored,
                start,
                format!("edge properties of `{id}` ignored: {}", ignored.join(", ")),
                None,
            );
        }
    }

    fn chain(&mut self) -> Result<(), Error> {
        let start = self.pos;
        // `e1@{ animate: true, curve: linear }`：边的属性（流动动画、曲线）。
        if let Some(id) = self.read_id() {
            if let Some(&edge) = self.edge_ids.get(&id)
                && self.at_props()
            {
                let rest = self.rest();
                let body = match rest.find('}') {
                    Some(i) => {
                        self.pos += i + 1;
                        &rest[2.min(i)..i]
                    }
                    None => {
                        self.pos = self.text.len();
                        rest.get(2..).unwrap_or("")
                    }
                };
                self.edge_props(edge, &id, body, start);
                return Ok(());
            }
            self.pos = start;
        }
        let Some(mut prev) = self.node_group()? else {
            let bad: String = self
                .rest()
                .chars()
                .take_while(|&c| c != '\n')
                .take(40)
                .collect();
            self.warn(
                WarningKind::Unknown,
                start,
                format!("cannot parse `{}`, skipping the line", bad.trim()),
                Some("statements are node chains like `A --> B`, or a keyword such as `subgraph`, `style`, `classDef`"),
            );
            self.skip_to_eol();
            return Ok(());
        };
        loop {
            self.skip_inline_ws();
            let link = if self.peek() == Some('\n') {
                // 下一行以连线开头时接着这一条语句（`a\n  --> b`）。
                let save = self.pos;
                while self.peek().is_some_and(char::is_whitespace) {
                    self.bump();
                }
                match self.link()? {
                    Some(l) => Some(l),
                    None => {
                        self.pos = save;
                        None
                    }
                }
            } else if self.at_stmt_end() {
                None
            } else {
                self.link()?
            };
            let link_pos = self.pos;
            let Some(link) = link else {
                break;
            };
            self.skip_inline_ws();
            let Some(next) = self.node_group()? else {
                self.warn(
                    WarningKind::Unknown,
                    link_pos,
                    "edge has no target node, skipping the rest of the line",
                    Some("write the target after the arrow, like `A --> B`"),
                );
                self.skip_to_eol();
                return Ok(());
            };
            let line = self.loc(link_pos).0;
            for &a in &prev {
                for &b in &next {
                    if self.edges.len() >= self.limits.max_edges {
                        return Err(self
                            .err(
                                link_pos,
                                format!("more than {} edges", self.limits.max_edges),
                            )
                            .hint("split the diagram into smaller ones"));
                    }
                    // 同一个 id 写在多条边上时归第一条（mermaid：后面的边改用默认 id）。
                    if let Some(id) = &link.id {
                        self.edge_ids.entry(id.clone()).or_insert(self.edges.len());
                    }
                    self.edges.push(EdgeBuild {
                        from: a,
                        to: b,
                        label: link.label.clone(),
                        kind: link.kind,
                        start: link.start,
                        end: link.end,
                        length: link.length,
                        id: link.id.clone(),
                        line,
                        animate: false,
                        animation: None,
                    });
                }
            }
            prev = next;
        }
        self.skip_inline_ws();
        if !self.at_stmt_end() {
            let bad: String = self
                .rest()
                .chars()
                .take_while(|&c| c != '\n')
                .take(40)
                .collect();
            self.warn(
                WarningKind::Unknown,
                self.pos,
                format!("unexpected `{}`, skipping the rest of the line", bad.trim()),
                Some("separate statements with a newline or `;`"),
            );
            self.skip_to_eol();
        }
        Ok(())
    }

    /// `A & B:::c & C[text]`。
    fn node_group(&mut self) -> Result<Option<Vec<usize>>, Error> {
        let Some(first) = self.node()? else {
            return Ok(None);
        };
        let mut group = vec![first];
        loop {
            let save = self.pos;
            self.skip_inline_ws();
            if self.eat("&") {
                self.skip_inline_ws();
                match self.node()? {
                    Some(n) => group.push(n),
                    None => {
                        self.pos = save;
                        break;
                    }
                }
            } else {
                self.pos = save;
                break;
            }
        }
        Ok(Some(group))
    }

    fn too_many_nodes(&self, pos: usize) -> Error {
        self.err(pos, format!("more than {} nodes", self.limits.max_nodes))
            .hint("split the diagram into smaller ones")
    }

    fn node_idx(&mut self, id: &str, pos: usize) -> Result<usize, Error> {
        if let Some(&i) = self.node_index.get(id) {
            return Ok(i);
        }
        if self.nodes.len() + self.clusters.len() >= self.limits.max_nodes {
            return Err(self.too_many_nodes(pos));
        }
        let line = self.loc(pos).0;
        self.nodes.push(NodeBuild {
            id: id.to_string(),
            label: None,
            shape: Symbol::Rect,
            classes: Vec::new(),
            style: StyleProps::default(),
            line,
        });
        self.node_cluster.push(None);
        self.explicit.push(false);
        self.node_index.insert(id.to_string(), self.nodes.len() - 1);
        Ok(self.nodes.len() - 1)
    }

    /// 一个节点：`id`、`id[text]`、`id@{ shape: … }`，后面可跟 `:::class`。
    fn node(&mut self) -> Result<Option<usize>, Error> {
        let start = self.pos;
        let Some(id) = self.read_id() else {
            return Ok(None);
        };
        // `e1@-->`：这是边 id，不是节点。
        if self.starts("@") && !self.starts("@{") {
            self.pos = start;
            return Ok(None);
        }
        let idx = self.node_idx(&id, start)?;
        if let Some(&c) = self.stack.last() {
            self.clusters[c].mentions.push(idx);
        }
        if self.at_props() {
            self.node_props(idx)?;
        } else {
            // 允许 id 与括号之间有空格（mermaid 的部分写法）。
            let save = self.pos;
            self.skip_inline_ws();
            let is_shape = self.shape_opener().is_some()
                && !(self.pos > save && self.starts(">"))
                && !(self.pos > save && self.starts("("))
                && !(self.pos > save && self.starts("{"));
            if is_shape {
                self.shape(idx)?;
                if self.at_props() {
                    self.node_props(idx)?;
                }
            } else {
                self.pos = save;
            }
        }
        while self.eat(":::") {
            let c = self.read_class_name();
            if !c.is_empty() {
                self.nodes[idx].classes.push(c);
            }
        }
        Ok(Some(idx))
    }

    fn read_class_name(&mut self) -> String {
        let mut s = String::new();
        while let Some(c) = self.peek() {
            if c.is_alphanumeric() || c == '_' || c == '-' {
                s.push(c);
                self.bump();
            } else {
                break;
            }
        }
        s
    }

    /// 当前位置的形状开括号：(开括号, [(闭括号, 形状)])。
    fn shape_opener(&self) -> Option<(&'static str, &'static [(&'static str, Symbol)])> {
        use Symbol::*;
        const OPENERS: &[(&str, &[(&str, Symbol)])] = &[
            ("(((", &[(")))", DoubleCircle)]),
            ("((", &[("))", Circle)]),
            ("([", &[("])", Stadium)]),
            ("[[", &[("]]", Subroutine)]),
            ("[(", &[(")]", Cylinder)]),
            ("[/", &[("/]", LeanRight), ("\\]", Trapezoid)]),
            ("[\\", &[("\\]", LeanLeft), ("/]", TrapezoidTop)]),
            ("{{", &[("}}", Hexagon)]),
            ("{", &[("}", Diamond)]),
            ("(", &[(")", Round)]),
            ("[", &[("]", Rect)]),
            (">", &[("]", Asymmetric)]),
        ];
        OPENERS
            .iter()
            .find(|(o, _)| self.starts(o))
            .map(|(o, c)| (*o, *c))
    }

    fn shape(&mut self, idx: usize) -> Result<(), Error> {
        let open_pos = self.pos;
        let (opener, closers) = self.shape_opener().expect("调用方检查过");
        self.pos += opener.len();
        let text_pos = self.pos;
        let rest = self.rest();
        // 引号文字：`["…"]`，可以跨行；``"`…`"`` 是 Markdown 字符串。
        let trimmed = rest.trim_start_matches([' ', '\t']);
        let (text, markdown, shape) = if let Some(body) = trimmed.strip_prefix('"') {
            let lead = rest.len() - trimmed.len();
            let Some(close_q) = body.find('"') else {
                return Err(self
                    .err(
                        open_pos,
                        format!("unclosed quote in node `{}`", self.nodes[idx].id),
                    )
                    .hint("close the label with `\"`"));
            };
            let inner = &body[..close_q];
            self.pos += lead + 1 + close_q + 1;
            self.skip_inline_ws();
            let Some((close, shape)) = closers.iter().find(|(c, _)| self.starts(c)) else {
                let expected = closers[0].0;
                return Err(self
                    .err(
                        open_pos,
                        format!("expected `{expected}` after the quoted label"),
                    )
                    .hint(format!("close the node with `{expected}`")));
            };
            self.pos += close.len();
            let md = inner.len() >= 2 && inner.starts_with('`') && inner.ends_with('`');
            let inner = if md {
                &inner[1..inner.len() - 1]
            } else {
                inner
            };
            (inner.to_string(), md, *shape)
        } else {
            // 不带引号：读到第一个闭括号，不能跨行。
            let mut best: Option<(usize, &str, Symbol)> = None;
            for (c, s) in closers {
                if let Some(i) = rest.find(c)
                    && best.is_none_or(|(b, _, _)| i < b)
                {
                    best = Some((i, c, *s));
                }
            }
            let newline = rest.find('\n').unwrap_or(rest.len());
            match best {
                Some((i, c, s)) if i <= newline => {
                    self.pos += i + c.len();
                    (rest[..i].to_string(), false, s)
                }
                _ => {
                    let expected = closers[0].0;
                    return Err(self
                        .err(
                            open_pos,
                            format!(
                                "node `{}` opens `{opener}` but never closes it with `{expected}`",
                                self.nodes[idx].id
                            ),
                        )
                        .hint(format!(
                            "add `{expected}` on the same line, or quote multi-line text: `{}[\"…\"]`",
                            self.nodes[idx].id
                        )));
                }
            }
        };
        let label = self.label(&text, markdown, text_pos);
        let n = &mut self.nodes[idx];
        n.label = Some(label);
        n.shape = shape;
        self.explicit[idx] = true;
        Ok(())
    }

    /// 前面可以有空白（甚至换行）的 `@{`；是的话移到 `@{` 上。
    fn at_props(&mut self) -> bool {
        let rest = self.rest();
        let trimmed = rest.trim_start();
        if trimmed.starts_with("@{") {
            self.pos += rest.len() - trimmed.len();
            true
        } else {
            false
        }
    }

    /// `@{ shape: rect, label: "…" }`。
    fn node_props(&mut self, idx: usize) -> Result<(), Error> {
        let open = self.pos;
        self.pos += 2;
        let rest = self.rest();
        // 找配对的 `}`（引号里的不算）。
        let mut in_q: Option<char> = None;
        let mut end = None;
        for (i, c) in rest.char_indices() {
            match in_q {
                Some(q) if c == q => in_q = None,
                Some(_) => {}
                None if c == '"' || c == '\'' => in_q = Some(c),
                None if c == '}' => {
                    end = Some(i);
                    break;
                }
                None => {}
            }
        }
        let Some(end) = end else {
            return Err(self
                .err(open, "`@{` is never closed")
                .hint("close the node properties with `}`"));
        };
        let body = &rest[..end];
        self.pos += end + 1;
        let mut label_src: Option<(String, bool)> = None;
        for item in split_props(body) {
            let Some((k, v)) = item.split_once(':') else {
                continue;
            };
            let key = k.trim();
            let raw = v.trim();
            let (value, md) = unquote(raw);
            match key {
                "shape" => match shapes::by_name(&value) {
                    Some((shape, degraded)) => {
                        self.nodes[idx].shape = shape;
                        self.explicit[idx] = true;
                        if degraded {
                            self.warn(
                                WarningKind::Degraded,
                                open,
                                format!("shape `{value}` is drawn as a similar shape"),
                                None,
                            );
                        }
                    }
                    None => self.warn(
                        WarningKind::Degraded,
                        open,
                        format!("unknown shape `{value}`, drawing a rectangle"),
                        Some("see the mermaid shape list, e.g. rect, rounded, stadium, diam, cyl, circle"),
                    ),
                },
                "label" => label_src = Some((value, md)),
                "icon" | "img" | "form" | "pos" | "h" | "w" | "constraint" | "animate"
                | "animation" | "curve" | "assetWidth" | "assetHeight" => {
                    if matches!(key, "icon" | "img") {
                        self.warn(
                            WarningKind::Ignored,
                            open,
                            format!("node `{key}` is not drawn; only the label is shown"),
                            None,
                        );
                    }
                }
                other => self.warn(
                    WarningKind::Ignored,
                    open,
                    format!("node property `{other}` is ignored"),
                    None,
                ),
            }
        }
        if let Some((text, md)) = label_src {
            let label = self.label(&text, md, open);
            self.nodes[idx].label = Some(label);
            self.explicit[idx] = true;
        }
        Ok(())
    }

    fn label(&mut self, src: &str, markdown: bool, pos: usize) -> Label {
        let (label, truncated) = parse_label(src, markdown, self.limits.max_label_chars);
        if truncated {
            self.warn(
                WarningKind::Degraded,
                pos,
                format!(
                    "label longer than {} characters is cut",
                    self.limits.max_label_chars
                ),
                None,
            );
        }
        label
    }

    // ---- 连线 ----

    /// 尝试读一个连线记号（含 `|标签|` 与 `-- 标签 -->` 两种标签写法）。读不到时位置不变。
    fn link(&mut self) -> Result<Option<Link>, Error> {
        let start = self.pos;
        // 边 id：`e1@-->`。
        let mut id = None;
        if let Some(word) = self.read_id() {
            if self.starts("@") && !self.starts("@{") {
                self.pos += 1;
                id = Some(word);
            } else {
                self.pos = start;
            }
        }
        let Some(mut link) = self.link_token()? else {
            self.pos = start;
            return Ok(None);
        };
        link.id = id;
        // `-->|标签|`。
        let save = self.pos;
        self.skip_inline_ws();
        if self.starts("|") {
            let pipe = self.pos;
            self.pos += 1;
            let rest = self.rest();
            let line_end = rest.find('\n').unwrap_or(rest.len());
            match rest[..line_end].find('|') {
                Some(i) => {
                    let raw = rest[..i].trim();
                    let (text, md) = unquote(raw);
                    self.pos += i + 1;
                    link.label = Some(self.label(&text, md, pipe + 1));
                }
                None => {
                    return Err(self
                        .err(pipe, "edge label `|` is never closed")
                        .hint("write the label as `-->|text|`"));
                }
            }
        } else {
            self.pos = save;
        }
        Ok(Some(link))
    }

    /// 连线本体。
    fn link_token(&mut self) -> Result<Option<Link>, Error> {
        let start = self.pos;
        // 不可见边 `~~~`。
        let tildes = self.rest().chars().take_while(|&c| c == '~').count();
        if tildes >= 3 {
            self.pos += tildes;
            return Ok(Some(Link {
                kind: LineKind::Invisible,
                start: Marker::None,
                end: Marker::None,
                length: (tildes - 2).min(MAX_EDGE_LENGTH),
                label: None,
                id: None,
            }));
        }
        // 起点标记。
        let start_marker = match (self.peek(), self.peek2()) {
            (Some('<'), Some('-' | '=' | '.')) => {
                self.pos += 1;
                Marker::Arrow
            }
            (Some('o'), Some('-' | '=' | '.')) => {
                self.pos += 1;
                Marker::Circle
            }
            (Some('x'), Some('-' | '=' | '.')) => {
                self.pos += 1;
                Marker::Cross
            }
            _ => Marker::None,
        };
        let c = self.peek();
        let result = match c {
            Some('-') if self.peek2() == Some('-') => self.solid_or_thick('-', LineKind::Solid)?,
            Some('=') if self.peek2() == Some('=') => self.solid_or_thick('=', LineKind::Thick)?,
            Some('-') | Some('.') => self.dotted()?,
            _ => None,
        };
        match result {
            Some(mut l) => {
                l.start = start_marker;
                Ok(Some(l))
            }
            None => {
                self.pos = start;
                Ok(None)
            }
        }
    }

    fn end_marker(c: Option<char>) -> Option<Marker> {
        match c {
            Some('>') => Some(Marker::Arrow),
            Some('x') => Some(Marker::Cross),
            Some('o') => Some(Marker::Circle),
            _ => None,
        }
    }

    /// `-->` `---` `--x` `-- 标签 -->` 及 `=` 的粗线版本。
    fn solid_or_thick(&mut self, ch: char, kind: LineKind) -> Result<Option<Link>, Error> {
        let open_pos = self.pos;
        let run = self.rest().chars().take_while(|&c| c == ch).count();
        let after = self.rest().chars().nth(run);
        if let Some(m) = Self::end_marker(after) {
            self.pos += run + 1;
            return Ok(Some(Link {
                kind,
                start: Marker::None,
                end: m,
                length: run.saturating_sub(1).clamp(1, MAX_EDGE_LENGTH),
                label: None,
                id: None,
            }));
        }
        if run >= 3 {
            self.pos += run;
            return Ok(Some(Link {
                kind,
                start: Marker::None,
                end: Marker::None,
                length: (run - 2).clamp(1, MAX_EDGE_LENGTH),
                label: None,
                id: None,
            }));
        }
        // `-- 标签 -->`：找收尾的连线。
        self.pos += run;
        let text_start = self.pos;
        let rest = self.rest();
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let hay = &rest[..line_end];
        let pair: String = [ch, ch].iter().collect();
        let mut search = 0;
        while let Some(i) = hay[search..].find(&pair) {
            let at = search + i;
            let run2 = hay[at..].chars().take_while(|&c| c == ch).count();
            let after2 = hay[at + run2..].chars().next();
            let (m, consumed, length) = match Self::end_marker(after2) {
                Some(m) => (m, run2 + 1, run2.saturating_sub(1)),
                None if run2 >= 3 => (Marker::None, run2, run2 - 2),
                // `A-- 文字 --B`：两个短横收尾，当作无箭头的线。
                None if ch == '-'
                    && after2.is_some_and(|c| c.is_whitespace() || c.is_alphanumeric()) =>
                {
                    (Marker::None, run2, 1)
                }
                None => {
                    search = at + run2;
                    continue;
                }
            };
            // 收尾记号前可能有 `x` / `o` / `<` 起点写法（不处理），标签取中间。
            let text = hay[..at].trim();
            if text.is_empty() {
                search = at + run2;
                continue;
            }
            let (t, md) = unquote(text);
            self.pos = text_start + at + consumed;
            let label = self.label(&t, md, text_start);
            return Ok(Some(Link {
                kind,
                start: Marker::None,
                end: m,
                length: length.clamp(1, MAX_EDGE_LENGTH),
                label: Some(label),
                id: None,
            }));
        }
        self.pos = open_pos;
        Ok(None)
    }

    /// `-.-` `-.->` `-..->` `-. 标签 .->`。
    fn dotted(&mut self) -> Result<Option<Link>, Error> {
        let open_pos = self.pos;
        let mut p = 0;
        let chars: Vec<char> = self.rest().chars().take(64).collect();
        if chars.first() == Some(&'-') {
            p = 1;
        }
        let dots = chars[p..].iter().take_while(|&&c| c == '.').count();
        if dots == 0 {
            return Ok(None);
        }
        p += dots;
        if chars.get(p) == Some(&'-') {
            p += 1;
            let m = Self::end_marker(chars.get(p).copied());
            if m.is_some() {
                p += 1;
            }
            self.pos += chars[..p].iter().map(|c| c.len_utf8()).sum::<usize>();
            return Ok(Some(Link {
                kind: LineKind::Dotted,
                start: Marker::None,
                end: m.unwrap_or(Marker::None),
                length: dots.clamp(1, MAX_EDGE_LENGTH),
                label: None,
                id: None,
            }));
        }
        // `-. 标签 .->`：只有 `-.` 开头才是标签写法。
        if chars.first() != Some(&'-') || dots != 1 {
            return Ok(None);
        }
        self.pos += 2;
        let text_start = self.pos;
        let rest = self.rest();
        let line_end = rest.find('\n').unwrap_or(rest.len());
        let hay = &rest[..line_end];
        if let Some(i) = hay.find(".-") {
            let mut consumed = 2;
            let m = Self::end_marker(hay[i + 2..].chars().next());
            if m.is_some() {
                consumed += 1;
            }
            let text = hay[..i].trim();
            let (t, md) = unquote(text);
            self.pos = text_start + i + consumed;
            let label = self.label(&t, md, text_start);
            return Ok(Some(Link {
                kind: LineKind::Dotted,
                start: Marker::None,
                end: m.unwrap_or(Marker::None),
                length: 1,
                label: Some(label),
                id: None,
            }));
        }
        self.pos = open_pos;
        Ok(None)
    }

    // ---- 收尾 ----

    fn finish(mut self) -> Result<Flowchart, Error> {
        // 与子图同名的节点：边改接到子图上，节点去掉。
        let cluster_ids: HashMap<String, usize> = self
            .clusters
            .iter()
            .enumerate()
            .map(|(i, c)| (c.id.clone(), i))
            .collect();
        // 一个顶层子图的 id 在另一个子图里被提到（`subgraph A … B --> X … end`）时，与 mermaid 一样成为
        // 那个子图的子图（取最内层；不形成环）。
        for (i, n) in self.nodes.iter().enumerate() {
            let Some(&c) = cluster_ids.get(&n.id) else {
                continue;
            };
            // 认领了这个"节点"的子图（最内层，见 `close_cluster`）。
            let Some(x) = self.node_cluster[i] else {
                continue;
            };
            if self.clusters[c].parent.is_some() || x == c {
                continue;
            }
            // x 不能在 c 里面（否则成环）。
            let mut y = Some(x);
            let mut inside = false;
            let mut guard = 0;
            while let Some(z) = y {
                if z == c || guard > self.clusters.len() {
                    inside = true;
                    break;
                }
                y = self.clusters[z].parent;
                guard += 1;
            }
            if !inside {
                self.clusters[c].parent = Some(x);
            }
        }
        let mut remap: Vec<Option<EndRef>> = Vec::with_capacity(self.nodes.len());
        let mut kept: Vec<usize> = Vec::new();
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(&c) = cluster_ids.get(&n.id) {
                remap.push(Some(EndRef::Cluster(c)));
            } else {
                remap.push(Some(EndRef::Node(kept.len())));
                kept.push(i);
            }
        }
        // 样式：classDef default → 各类 → style。
        let default = self.class_defs.get("default").cloned().unwrap_or_default();
        for (id, classes) in std::mem::take(&mut self.class_assign) {
            if let Some(&i) = self.node_index.get(&id) {
                self.nodes[i].classes.extend(classes);
            } else if let Some(&c) = cluster_ids.get(&id) {
                self.clusters[c].classes.extend(classes);
            }
        }
        let resolve =
            |classes: &[String], defs: &HashMap<String, StyleProps>, base: &StyleProps| {
                let mut s = base.clone();
                for c in classes {
                    if let Some(p) = defs.get(c) {
                        s.merge(p);
                    }
                }
                s
            };
        for n in &mut self.nodes {
            n.style = resolve(&n.classes, &self.class_defs, &default);
        }
        for c in &mut self.clusters {
            c.style = resolve(&c.classes, &self.class_defs, &StyleProps::default());
        }
        for (id, props, line) in std::mem::take(&mut self.styles) {
            if let Some(&i) = self.node_index.get(&id)
                && !cluster_ids.contains_key(&id)
            {
                self.nodes[i].style.merge(&props);
            } else if let Some(&c) = cluster_ids.get(&id) {
                self.clusters[c].style.merge(&props);
            } else if self.edge_ids.contains_key(&id) {
                // 边 id 的样式。
                let e = self.edge_ids[&id];
                self.link_styles.push((Some(vec![e]), props, 0));
            } else if self.nodes.len() + self.clusters.len() < self.limits.max_nodes {
                // mermaid 的 `style` 会顺带建出这个节点。
                let _ = line;
                let idx = self.nodes.len();
                self.nodes.push(NodeBuild {
                    id: id.clone(),
                    label: None,
                    shape: Symbol::Rect,
                    classes: Vec::new(),
                    style: default.clone(),
                    line,
                });
                self.nodes[idx].style.merge(&props);
                self.node_cluster.push(None);
                self.explicit.push(false);
                self.node_index.insert(id, idx);
                remap.push(Some(EndRef::Node(kept.len())));
                kept.push(idx);
            }
        }
        let nodes: Vec<Node> = kept
            .iter()
            .map(|&i| {
                let n = &self.nodes[i];
                Node {
                    id: n.id.clone(),
                    label: n.label.clone().unwrap_or_else(|| Label::plain(&n.id)),
                    shape: n.shape,
                    classes: n.classes.clone(),
                    style: n.style.clone(),
                    line: n.line,
                }
            })
            .collect();
        let node_cluster: Vec<Option<usize>> = kept.iter().map(|&i| self.node_cluster[i]).collect();
        // 边 id 按源码里的端点名（接到子图上的边也是写下的名字），与 mermaid 一致。
        let edge_ids = edge_id::assign(self.edges.iter().map(|e| {
            (
                self.nodes[e.from].id.as_str(),
                self.nodes[e.to].id.as_str(),
                e.id.as_deref(),
            )
        }));
        let mut edges: Vec<Edge> = Vec::with_capacity(self.edges.len());
        let mut flows: Vec<(usize, Flow)> = Vec::new();
        for (e, id) in self.edges.iter().zip(edge_ids) {
            let (Some(from), Some(to)) = (remap[e.from], remap[e.to]) else {
                continue;
            };
            // mermaid：`animation` 优先，否则 `animate: true` 是 fast。
            if let Some(f) = e.animation.or(e.animate.then_some(flow::FAST)) {
                flows.push((edges.len(), f));
            }
            edges.push(Edge {
                from,
                to,
                label: e.label.clone().filter(|l| !l.is_empty()),
                kind: e.kind,
                start: e.start,
                end: e.end,
                length: e.length,
                style: StyleProps::default(),
                id,
                line: e.line,
            });
        }
        let edge_count = edges.len();
        for (which, props, pos) in std::mem::take(&mut self.link_styles) {
            match which {
                None => {
                    for e in &mut edges {
                        let mut s = props.clone();
                        s.merge(&e.style);
                        e.style = s;
                    }
                }
                Some(list) => {
                    for i in list {
                        match edges.get_mut(i) {
                            Some(e) => e.style.merge(&props),
                            None => {
                                let (l, c) = if pos > 0 { self.loc(pos) } else { (0, 0) };
                                self.warnings.push(
                                    Diagnostic::warning(
                                        WarningKind::Unknown,
                                        l,
                                        c,
                                        format!(
                                            "`linkStyle {i}` but there are only {edge_count} edges"
                                        ),
                                    )
                                    .hint("edges are numbered from 0 in the order they appear"),
                                );
                            }
                        }
                    }
                }
            }
        }
        let clusters = self
            .clusters
            .iter()
            .map(|c| Cluster {
                id: c.id.clone(),
                title: c.title.clone(),
                parent: c.parent,
                direction: c.direction,
                style: c.style.clone(),
                classes: c.classes.clone(),
                line: c.line,
            })
            .collect();
        let mut edge_curves = Vec::new();
        for (which, curve) in std::mem::take(&mut self.edge_curves) {
            match which {
                None => {
                    edge_curves.clear();
                    edge_curves.extend((0..edges.len()).map(|i| (i, curve)));
                }
                Some(i) if i < edges.len() => {
                    edge_curves.retain(|(e, _)| *e != i);
                    edge_curves.push((i, curve));
                }
                Some(_) => {}
            }
        }
        Ok(Flowchart {
            direction: self.direction,
            nodes,
            node_cluster,
            edges,
            clusters,
            edge_curves,
            flows,
            motion: None,
        })
    }
}

/// `"…"` / `` "`…`" `` 去引号，返回 (文字, 是否 Markdown)。
fn unquote(s: &str) -> (String, bool) {
    let s = s.trim();
    if s.len() >= 2 && s.starts_with('"') && s.ends_with('"') {
        let inner = &s[1..s.len() - 1];
        if inner.len() >= 2 && inner.starts_with('`') && inner.ends_with('`') {
            return (inner[1..inner.len() - 1].to_string(), true);
        }
        return (inner.to_string(), false);
    }
    if s.len() >= 2 && s.starts_with('\'') && s.ends_with('\'') {
        return (s[1..s.len() - 1].to_string(), false);
    }
    (s.to_string(), false)
}

/// `@{ … }` 里按逗号 / 换行切分（引号里的不算）。
fn split_props(body: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let mut in_q: Option<char> = None;
    for (i, c) in body.char_indices() {
        match in_q {
            Some(q) if c == q => in_q = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => in_q = Some(c),
            None if c == ',' || c == '\n' => {
                out.push(&body[start..i]);
                start = i + 1;
            }
            None => {}
        }
    }
    out.push(&body[start..]);
    out
}

/// `subgraph` 后面的写法：`id[标题]`、`id ["标题"]`、`"标题"`、`标题文字`。返回 (id, 标题源码, 是否 Markdown)。
fn split_subgraph_header(raw: &str) -> (String, String, bool) {
    let raw = raw.trim();
    if raw.is_empty() {
        return (String::new(), String::new(), false);
    }
    if raw.starts_with('"') {
        let (t, md) = unquote(raw);
        return (t.clone(), t, md);
    }
    if let Some(open) = raw.find('[')
        && raw.ends_with(']')
    {
        let id = raw[..open].trim();
        if !id.is_empty() && !id.contains(char::is_whitespace) {
            let inner = raw[open + 1..raw.len() - 1].trim();
            let (t, md) = unquote(inner);
            return (id.to_string(), t, md);
        }
    }
    (raw.to_string(), raw.to_string(), false)
}
