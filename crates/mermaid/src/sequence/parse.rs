//! sequenceDiagram 手写解析器。
//!
//! 先把正文切成语句（换行或 `;`，`%%` 之后是注释，`#59;` / `&amp;` 这类实体里的 `;` 不切；
//! `@{ … }` 与 `accDescr { … }` 可以跨行），再逐句识别。全程只用循环与显式栈，没有递归，
//! 超大或嵌套极深的输入在碰到上限时立刻返回错误。

use std::collections::HashMap;

use crate::source::{Prepared, line_col};
use diagram::diag::{Diagnostic, Error, Limits, WarningKind};
use diagram::geom::{LineKind, Marker};
use diagram::sequence::{
    Block, BlockKind, Event, Group, Message, Note, NotePlacement, Participant, ParticipantKind,
    Sequence,
};
use diagram::style::{Rgb, parse_color};
use diagram::text::{Label, parse_label};

/// 一条语句：去掉首尾空白后的文字与它在源码里的字节偏移。
struct Stmt {
    text: String,
    offset: usize,
}

/// `@{ … }` / `accDescr { … }` 最多跨的行数（防止没闭合的 `{` 吞掉整个文件）。
const MAX_BRACE_LINES: usize = 64;

/// 切语句。
fn split_statements(text: &str, start: usize) -> Vec<Stmt> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut cur_off: Option<usize> = None;
    let mut depth = 0usize;
    let mut brace_lines = 0usize;
    let flush = |cur: &mut String, cur_off: &mut Option<usize>, out: &mut Vec<Stmt>| {
        if let Some(offset) = cur_off.take() {
            let t = cur.trim_end();
            if !t.is_empty() {
                out.push(Stmt {
                    text: t.to_string(),
                    offset,
                });
            }
        }
        cur.clear();
    };
    let mut iter = text[start.min(text.len())..].char_indices().peekable();
    while let Some((rel, ch)) = iter.next() {
        let i = start + rel;
        if depth == 0 && ch == '%' && iter.peek().is_some_and(|&(_, c)| c == '%') {
            // 注释：跳到行尾（换行本身留给下一轮）。
            while iter.peek().is_some_and(|&(_, c)| c != '\n') {
                iter.next();
            }
            continue;
        }
        // `#` 注释（mermaid 的写法）：`# …`、`#;`、行尾的 `#`，或语句以 `#` 开头；
        // `#59;` 这类实体与 `#fff` 颜色不算。
        if depth == 0
            && ch == '#'
            && (cur_off.is_none()
                || iter
                    .peek()
                    .is_none_or(|&(_, c)| c.is_whitespace() || c == ';'))
        {
            while iter.peek().is_some_and(|&(_, c)| c != '\n') {
                iter.next();
            }
            continue;
        }
        match ch {
            '\n' if depth == 0 => flush(&mut cur, &mut cur_off, &mut out),
            '\n' => {
                brace_lines += 1;
                if brace_lines > MAX_BRACE_LINES {
                    depth = 0;
                    flush(&mut cur, &mut cur_off, &mut out);
                } else {
                    cur.push(' ');
                }
            }
            ';' if depth == 0 && !ends_with_entity_name(&cur) => {
                flush(&mut cur, &mut cur_off, &mut out)
            }
            _ => {
                if ch == '{' && (cur.ends_with('@') || cur.trim().eq_ignore_ascii_case("accdescr"))
                {
                    if depth == 0 {
                        brace_lines = 0;
                    }
                    depth += 1;
                } else if ch == '}' && depth > 0 {
                    depth -= 1;
                }
                if cur_off.is_none() {
                    if ch.is_whitespace() {
                        continue;
                    }
                    cur_off = Some(i);
                }
                cur.push(ch);
            }
        }
    }
    flush(&mut cur, &mut cur_off, &mut out);
    out
}

/// `cur` 是否以 `#name` / `&name` / `&#123` 结尾（后面的 `;` 属于实体，不是语句分隔）。
fn ends_with_entity_name(cur: &str) -> bool {
    let trimmed = cur.trim_end_matches(|c: char| c.is_ascii_alphanumeric());
    if trimmed.len() == cur.len() {
        return false;
    }
    trimmed.ends_with('#') || trimmed.ends_with('&')
}

/// 开头的单词（字母、数字、`_`）与其后的部分。
fn first_word(s: &str) -> (&str, &str) {
    let end = s
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(s.len());
    (&s[..end], &s[end..])
}

/// 箭头：写法、线型、起点、终点、是否是降级显示的半箭头。
struct Arrow {
    token: &'static str,
    line: LineKind,
    start: Marker,
    end: Marker,
}

const fn arrow(token: &'static str, dotted: bool, start: Marker, end: Marker) -> Arrow {
    Arrow {
        token,
        line: if dotted {
            LineKind::Dotted
        } else {
            LineKind::Solid
        },
        start,
        end,
    }
}

/// 所有箭头，同一位置先试长的。
const ARROWS: &[Arrow] = &[
    arrow("<<-->>", true, Marker::Arrow, Marker::Arrow),
    arrow("<<->>", false, Marker::Arrow, Marker::Arrow),
    arrow("-->>", true, Marker::None, Marker::Arrow),
    arrow("--|\\", true, Marker::None, Marker::HalfArrow { top: true }),
    arrow("--|/", true, Marker::None, Marker::HalfArrow { top: false }),
    arrow(
        "--\\\\",
        true,
        Marker::None,
        Marker::HalfStick { top: true },
    ),
    arrow("--//", true, Marker::None, Marker::HalfStick { top: false }),
    arrow("/|--", true, Marker::HalfArrow { top: true }, Marker::None),
    arrow(
        "\\|--",
        true,
        Marker::HalfArrow { top: false },
        Marker::None,
    ),
    arrow("//--", true, Marker::HalfStick { top: true }, Marker::None),
    arrow(
        "\\\\--",
        true,
        Marker::HalfStick { top: false },
        Marker::None,
    ),
    arrow("->>", false, Marker::None, Marker::Arrow),
    arrow("-->", true, Marker::None, Marker::None),
    arrow("--x", true, Marker::None, Marker::Cross),
    arrow("--)", true, Marker::None, Marker::OpenArrow),
    arrow("-|\\", false, Marker::None, Marker::HalfArrow { top: true }),
    arrow("-|/", false, Marker::None, Marker::HalfArrow { top: false }),
    arrow(
        "-\\\\",
        false,
        Marker::None,
        Marker::HalfStick { top: true },
    ),
    arrow("-//", false, Marker::None, Marker::HalfStick { top: false }),
    arrow("/|-", false, Marker::HalfArrow { top: true }, Marker::None),
    arrow(
        "\\|-",
        false,
        Marker::HalfArrow { top: false },
        Marker::None,
    ),
    arrow("//-", false, Marker::HalfStick { top: true }, Marker::None),
    arrow(
        "\\\\-",
        false,
        Marker::HalfStick { top: false },
        Marker::None,
    ),
    arrow("->", false, Marker::None, Marker::None),
    arrow("-x", false, Marker::None, Marker::Cross),
    arrow("-)", false, Marker::None, Marker::OpenArrow),
];

fn arrow_at(s: &str) -> Option<&'static Arrow> {
    ARROWS.iter().find(|a| {
        s.len() >= a.token.len()
            && s.is_char_boundary(a.token.len())
            && s[..a.token.len()].eq_ignore_ascii_case(a.token)
    })
}

/// 找消息里的箭头：返回 (字节位置, 箭头)。`Web-xyz->>B` 里的 `-x` 后面还有别的箭头时跳过它
/// （名字里的连字符），只有 `A-xB` 这种唯一的才当叉箭头。
fn find_arrow(head: &str) -> Option<(usize, &'static Arrow)> {
    let mut found: Vec<(usize, &'static Arrow)> = Vec::new();
    let mut skip_to = 0;
    for (p, _) in head.char_indices() {
        if p < skip_to {
            continue;
        }
        if let Some(a) = arrow_at(&head[p..]) {
            found.push((p, a));
            skip_to = p + a.token.len();
            if found.len() >= 2 {
                break;
            }
        }
    }
    let first = *found.first()?;
    let is_x = first.1.end == Marker::Cross;
    let name_goes_on = head[first.0 + first.1.token.len()..]
        .chars()
        .next()
        .is_some_and(|c| c.is_alphanumeric() || c == '_');
    if is_x && name_goes_on && found.len() > 1 {
        return Some(found[1]);
    }
    Some(first)
}

/// 打开的块。
enum Open {
    Block(usize),
    Group(usize),
    /// 放错位置、被忽略的 `box`（仍要吃掉它的 `end`）。
    IgnoredGroup,
}

struct Parser<'a> {
    text: &'a str,
    /// 每行起点的字节偏移（行列换算用二分查找，避免每条语句从头数）。
    line_starts: Vec<usize>,
    limits: &'a Limits,
    warnings: &'a mut Vec<Diagnostic>,
    seq: Sequence,
    ids: HashMap<String, usize>,
    stack: Vec<Open>,
    active: Vec<usize>,
    statements: usize,
    number: f64,
    step: f64,
    numbering: bool,
    group_warned: bool,
}

/// 解析（`prepared.kind` 必须是 `Sequence`）。示例：`"sequenceDiagram\nA->>B: hi"` -> 两个参与者、一条消息。
pub fn parse(
    prepared: &Prepared,
    limits: &Limits,
    warnings: &mut Vec<Diagnostic>,
) -> Result<Sequence, Error> {
    let stmts = split_statements(&prepared.text, prepared.body_offset);
    let mut line_starts = vec![0];
    line_starts.extend(prepared.text.match_indices('\n').map(|(i, _)| i + 1));
    let mut p = Parser {
        text: &prepared.text,
        line_starts,
        limits,
        warnings,
        seq: Sequence::default(),
        ids: HashMap::new(),
        stack: Vec::new(),
        active: Vec::new(),
        statements: 0,
        number: 1.0,
        step: 1.0,
        numbering: false,
        group_warned: false,
    };
    for st in &stmts {
        p.statement(&st.text, st.offset)?;
    }
    p.close_all();
    Ok(p.seq)
}

impl Parser<'_> {
    fn pos(&self, offset: usize) -> (usize, usize) {
        let offset = offset.min(self.text.len());
        let line = match self.line_starts.binary_search(&offset) {
            Ok(i) => i,
            Err(i) => i - 1,
        };
        let start = self.line_starts[line];
        let col = self
            .text
            .get(start..offset)
            .map(|s| s.chars().count())
            .unwrap_or_else(|| line_col(self.text, offset).1 - 1);
        (line + 1, col + 1)
    }

    fn warn(&mut self, kind: WarningKind, offset: usize, msg: impl Into<String>, hint: &str) {
        let (line, col) = self.pos(offset);
        let mut d = Diagnostic::warning(kind, line, col, msg);
        if !hint.is_empty() {
            d = d.hint(hint);
        }
        self.warnings.push(d);
    }

    fn count(&mut self, offset: usize) -> Result<(), Error> {
        self.statements += 1;
        if self.statements > self.limits.max_messages {
            let (line, col) = self.pos(offset);
            return Err(Error::at(
                line,
                col,
                format!(
                    "sequence diagram has more than {} statements",
                    self.limits.max_messages
                ),
            )
            .hint("split the diagram into smaller ones"));
        }
        Ok(())
    }

    /// 标签的折行前缀：`wrap:` -> `Some(true)`，`nowrap:` -> `Some(false)`，没有 -> `None`（mermaid 的
    /// `parseMessage`：前缀优先于整图的 `sequence.wrap`）。
    ///
    /// 示例：`" wrap: long text"` -> `Some(true)`；`"NOWRAP:x"` -> `Some(false)`；`"hi"` -> `None`。
    fn wrap_prefix(src: &str) -> Option<bool> {
        let s = src.trim();
        let has = |p: &str| {
            s.len() >= p.len()
                && s.is_char_boundary(p.len())
                && s[..p.len()].eq_ignore_ascii_case(p)
        };
        if has("wrap:") {
            Some(true)
        } else if has("nowrap:") {
            Some(false)
        } else {
            None
        }
    }

    /// 解析标签：去掉 `wrap:` / `nowrap:` 前缀，`` "`…`" `` 按 Markdown 处理。
    fn label(&mut self, src: &str, offset: usize) -> Label {
        let mut s = src.trim();
        for prefix in ["wrap:", "nowrap:"] {
            if s.len() >= prefix.len()
                && s.is_char_boundary(prefix.len())
                && s[..prefix.len()].eq_ignore_ascii_case(prefix)
            {
                s = s[prefix.len()..].trim();
            }
        }
        let (src, markdown) = match s.strip_prefix("\"`").and_then(|r| r.strip_suffix("`\"")) {
            Some(inner) => (inner, true),
            None => (s, false),
        };
        let (label, truncated) = parse_label(src, markdown, self.limits.max_label_chars);
        if truncated {
            self.warn(
                WarningKind::Degraded,
                offset,
                format!(
                    "label is longer than {} characters and was truncated",
                    self.limits.max_label_chars
                ),
                "shorten the text",
            );
        }
        label
    }

    /// 按名字找参与者，没有就隐式创建。
    fn participant(&mut self, name: &str, offset: usize) -> Result<usize, Error> {
        if let Some(&i) = self.ids.get(name) {
            return Ok(i);
        }
        if self.seq.participants.len() >= self.limits.max_participants {
            let (line, col) = self.pos(offset);
            return Err(Error::at(
                line,
                col,
                format!(
                    "sequence diagram has more than {} participants",
                    self.limits.max_participants
                ),
            )
            .hint("split the diagram into smaller ones"));
        }
        let i = self.seq.participants.len();
        let (line, _) = self.pos(offset);
        let label = self.label(name, offset);
        self.seq.participants.push(Participant {
            id: name.to_string(),
            label,
            kind: ParticipantKind::Participant,
            group: None,
            created: false,
            destroyed: false,
            line,
        });
        self.active.push(0);
        self.ids.insert(name.to_string(), i);
        Ok(i)
    }

    fn in_group(&self) -> Option<usize> {
        self.stack.iter().rev().find_map(|o| match o {
            Open::Group(g) => Some(*g),
            _ => None,
        })
    }

    fn statement(&mut self, s: &str, off: usize) -> Result<(), Error> {
        let (word, after) = first_word(s);
        let lw = word.to_ascii_lowercase();
        let next = after.chars().next();
        let boundary = next.is_none_or(char::is_whitespace);
        let rest = after.trim();
        let rest_off = off + (s.len() - after.trim_start().len());
        let is_decl = matches!(lw.as_str(), "participant" | "actor" | "create" | "destroy");
        if self.in_group().is_some()
            && !(boundary && (is_decl || lw == "end"))
            && !self.group_warned
        {
            self.group_warned = true;
            self.warn(
                WarningKind::Degraded,
                off,
                "only participant declarations belong inside `box`",
                "move messages and notes after the box's `end`",
            );
        }
        match lw.as_str() {
            "participant" | "actor" if boundary => {
                self.declare(&lw, rest, rest_off)?;
            }
            "create" if boundary => {
                let (w2, a2) = first_word(rest);
                let w2l = w2.to_ascii_lowercase();
                if (w2l == "participant" || w2l == "actor")
                    && a2.chars().next().is_some_and(char::is_whitespace)
                {
                    let r2 = a2.trim();
                    let r2_off = rest_off + (rest.len() - a2.trim_start().len());
                    let i = self.declare(&w2l, r2, r2_off)?;
                    if let Some(i) = i {
                        self.count(off)?;
                        self.seq.participants[i].created = true;
                        self.seq.events.push(Event::Create(i));
                    }
                } else {
                    self.warn(
                        WarningKind::Unknown,
                        rest_off,
                        "`create` must be followed by `participant` or `actor`",
                        "write `create participant Name`",
                    );
                }
            }
            "destroy" if boundary => {
                if rest.is_empty() {
                    self.warn(
                        WarningKind::Unknown,
                        off,
                        "`destroy` needs a participant",
                        "write `destroy Name`",
                    );
                } else {
                    self.count(off)?;
                    let i = self.participant(rest, rest_off)?;
                    self.seq.participants[i].destroyed = true;
                    self.seq.events.push(Event::Destroy(i));
                }
            }
            "activate" | "deactivate" if boundary => {
                if rest.is_empty() {
                    self.warn(
                        WarningKind::Unknown,
                        off,
                        format!("`{lw}` needs a participant"),
                        "write `activate Name`",
                    );
                    return Ok(());
                }
                self.count(off)?;
                let i = self.participant(rest, rest_off)?;
                if lw == "activate" {
                    if self.active[i] >= self.limits.max_depth {
                        self.warn(
                            WarningKind::Ignored,
                            off,
                            format!(
                                "`{rest}` is activated more than {} times at once",
                                self.limits.max_depth
                            ),
                            "deactivate before activating again",
                        );
                    } else {
                        self.active[i] += 1;
                        self.seq.events.push(Event::Activate(i));
                    }
                } else if self.active[i] == 0 {
                    self.warn(
                        WarningKind::Ignored,
                        off,
                        format!("`{rest}` is not active, `deactivate` ignored"),
                        "remove the `deactivate` or add a matching `activate`",
                    );
                } else {
                    self.active[i] -= 1;
                    self.seq.events.push(Event::Deactivate(i));
                }
            }
            "note" if boundary => self.note(rest, rest_off, off)?,
            "loop" | "opt" | "alt" | "par" | "par_over" | "critical" | "break" | "rect"
                if boundary =>
            {
                self.count(off)?;
                if self.stack.len() >= self.limits.max_depth {
                    let (line, col) = self.pos(off);
                    return Err(Error::at(
                        line,
                        col,
                        format!(
                            "blocks are nested more than {} levels deep",
                            self.limits.max_depth
                        ),
                    )
                    .hint("flatten the nesting or split the diagram"));
                }
                let kind = match lw.as_str() {
                    "loop" => BlockKind::Loop,
                    "opt" => BlockKind::Opt,
                    "alt" => BlockKind::Alt,
                    "par" => BlockKind::Par,
                    "par_over" => BlockKind::ParOver,
                    "critical" => BlockKind::Critical,
                    "break" => BlockKind::Break,
                    _ => BlockKind::Rect,
                };
                let (label, color) = if kind == BlockKind::Rect {
                    let color = parse_color(rest);
                    if color.is_none() && !rest.is_empty() && !is_transparent(rest) {
                        self.warn(
                            WarningKind::Degraded,
                            rest_off,
                            format!("unknown color `{rest}`, the block is drawn without a fill"),
                            "use a CSS color such as `rgb(200, 220, 255)` or `#eef`",
                        );
                    }
                    (Label::default(), color)
                } else {
                    (self.label(rest, rest_off), None)
                };
                let parent = self.stack.iter().rev().find_map(|o| match o {
                    Open::Block(b) => Some(*b),
                    _ => None,
                });
                let (line_no, _) = self.pos(off);
                let b = self.seq.blocks.len();
                self.seq.blocks.push(Block {
                    kind,
                    label,
                    color,
                    sections: Vec::new(),
                    parent,
                    line_no,
                });
                self.stack.push(Open::Block(b));
                self.seq.events.push(Event::BlockStart(b));
            }
            "else" | "and" | "option" if boundary => {
                let top = match self.stack.last() {
                    Some(Open::Block(b)) => Some(*b),
                    _ => None,
                };
                let fits = top.is_some_and(|b| {
                    matches!(
                        (lw.as_str(), self.seq.blocks[b].kind),
                        ("else", BlockKind::Alt)
                            | ("and", BlockKind::Par | BlockKind::ParOver)
                            | ("option", BlockKind::Critical)
                    )
                });
                match top {
                    Some(b) if fits => {
                        self.count(off)?;
                        let label = self.label(rest, rest_off);
                        let block = &mut self.seq.blocks[b];
                        block.sections.push(label);
                        let section = block.sections.len() - 1;
                        self.seq
                            .events
                            .push(Event::BlockSection { block: b, section });
                    }
                    _ => {
                        let owner = match lw.as_str() {
                            "else" => "alt",
                            "and" => "par",
                            _ => "critical",
                        };
                        self.warn(
                            WarningKind::Unknown,
                            off,
                            format!("`{lw}` outside `{owner}` is ignored"),
                            &format!("`{lw}` only separates the sections of an `{owner}` block"),
                        );
                    }
                }
            }
            "end" if boundary => match self.stack.pop() {
                Some(Open::Block(b)) => {
                    self.count(off)?;
                    self.seq.events.push(Event::BlockEnd(b));
                }
                Some(Open::Group(_)) | Some(Open::IgnoredGroup) => {}
                None => self.warn(
                    WarningKind::Unknown,
                    off,
                    "`end` without an open block is ignored",
                    "remove it, or check the block above",
                ),
            },
            "box" if boundary => {
                if !self.stack.is_empty() {
                    self.warn(
                        WarningKind::Ignored,
                        off,
                        "`box` inside another block is ignored",
                        "put `box … end` at the top level, before the messages",
                    );
                    self.stack.push(Open::IgnoredGroup);
                } else {
                    let (fill, title) = parse_box(rest);
                    let title = title
                        .map(|t| self.label(t, rest_off))
                        .filter(|l| !l.is_empty());
                    let g = self.seq.groups.len();
                    self.seq.groups.push(Group {
                        title,
                        fill,
                        members: Vec::new(),
                    });
                    self.stack.push(Open::Group(g));
                }
            }
            "autonumber" if boundary => {
                let mut nums = Vec::new();
                let mut off_kw = false;
                for tok in rest.split_whitespace() {
                    if tok.eq_ignore_ascii_case("off") {
                        off_kw = true;
                    } else if let Ok(v) = tok.parse::<f64>()
                        && v.is_finite()
                    {
                        nums.push(v);
                    } else {
                        self.warn(
                            WarningKind::Unknown,
                            rest_off,
                            format!("unexpected `{tok}` after `autonumber`"),
                            "write `autonumber`, `autonumber 10 5` or `autonumber off`",
                        );
                    }
                }
                if off_kw {
                    self.numbering = false;
                } else {
                    self.numbering = true;
                    if let Some(&start) = nums.first() {
                        self.number = start;
                    }
                    if let Some(&step) = nums.get(1) {
                        self.step = step;
                    }
                }
            }
            "title" if boundary || next == Some(':') => {
                let t = rest.strip_prefix(':').unwrap_or(rest).trim();
                if !t.is_empty() {
                    self.seq.title = Some(t.to_string());
                }
            }
            "acctitle" | "accdescr" if boundary || matches!(next, Some(':') | Some('{')) => {}
            "links" | "link" | "properties" | "details"
                if boundary && find_arrow(rest.split(':').next().unwrap_or("")).is_none() =>
            {
                self.warn(
                    WarningKind::Ignored,
                    off,
                    format!("`{lw}` (participant menus) is ignored"),
                    "interactive links are not available in this renderer",
                );
            }
            _ => self.message(s, off)?,
        }
        Ok(())
    }

    /// `participant` / `actor` 声明；返回参与者下标（声明无效时 `None`）。
    fn declare(&mut self, kw: &str, rest: &str, rest_off: usize) -> Result<Option<usize>, Error> {
        let mut kind = if kw == "actor" {
            ParticipantKind::Actor
        } else {
            ParticipantKind::Participant
        };
        let mut alias: Option<(String, usize)> = None;
        let id: &str;
        if let Some(at) = rest.find("@{") {
            id = rest[..at].trim();
            let body_start = at + 2;
            let close = rest[body_start..].find('}').map(|c| body_start + c);
            let body = &rest[body_start..close.unwrap_or(rest.len())];
            let tail = close.map(|c| rest[c + 1..].trim()).unwrap_or("");
            for (key, value) in config_pairs(body) {
                match key.as_str() {
                    "type" => match participant_type(&value) {
                        Some(k) => kind = k,
                        None => self.warn(
                            WarningKind::Degraded,
                            rest_off + at,
                            format!("unknown participant type `{value}`, drawn as a box"),
                            "types are participant, actor, boundary, control, entity, database, \
                             collections and queue",
                        ),
                    },
                    "alias" => alias = Some((value, rest_off + at)),
                    _ => {}
                }
            }
            if let Some(a) = strip_as(tail) {
                let a_off = rest_off + (rest.len() - a.len());
                alias = Some((a.to_string(), a_off));
            }
        } else if let Some((name, a)) = split_as(rest) {
            id = name;
            let a_off = rest_off + (rest.len() - a.len());
            alias = Some((a.to_string(), a_off));
        } else {
            id = rest;
        }
        if id.is_empty() {
            self.warn(
                WarningKind::Unknown,
                rest_off,
                format!("`{kw}` needs a name"),
                "write `participant Name` or `participant Name as Shown text`",
            );
            return Ok(None);
        }
        if id.contains([':', ',']) {
            self.warn(
                WarningKind::Unknown,
                rest_off,
                format!("invalid participant name `{id}`"),
                "names cannot contain `:` or `,`; use `participant Id as Any text`",
            );
            return Ok(None);
        }
        let existed = self.ids.contains_key(id);
        let i = self.participant(id, rest_off)?;
        let group = self.in_group();
        let p = &mut self.seq.participants[i];
        if !existed || alias.is_some() || kind != ParticipantKind::Participant {
            p.kind = kind;
        }
        if let Some((a, a_off)) = alias {
            let label = self.label(&a, a_off);
            self.seq.participants[i].label = label;
        }
        if let Some(g) = group
            && self.seq.participants[i].group.is_none()
        {
            self.seq.participants[i].group = Some(g);
            self.seq.groups[g].members.push(i);
        }
        Ok(Some(i))
    }

    fn note(&mut self, rest: &str, rest_off: usize, off: usize) -> Result<(), Error> {
        let (w1, a1) = first_word(rest);
        let w1l = w1.to_ascii_lowercase();
        let (placement, actors) = match w1l.as_str() {
            "left" | "right" => {
                let (w2, a2) = first_word(a1.trim_start());
                if !w2.eq_ignore_ascii_case("of") {
                    (None, a1)
                } else if w1l == "left" {
                    (Some(NotePlacement::LeftOf), a2)
                } else {
                    (Some(NotePlacement::RightOf), a2)
                }
            }
            "over" => (Some(NotePlacement::Over), a1),
            _ => (None, a1),
        };
        let Some(placement) = placement else {
            self.warn(
                WarningKind::Unknown,
                rest_off,
                "unrecognised note placement",
                "write `Note left of A: text`, `Note right of A: text` or `Note over A,B: text`",
            );
            return Ok(());
        };
        let (names, text, text_off) = match actors.find(':') {
            Some(c) => {
                let t = &actors[c + 1..];
                let t_off = rest_off + (rest.len() - t.len());
                (&actors[..c], t, t_off)
            }
            None => (actors, "", off),
        };
        let names_off = rest_off + (rest.len() - actors.len());
        let list: Vec<&str> = names.split(',').map(str::trim).collect();
        if list.iter().any(|n| n.is_empty()) {
            self.warn(
                WarningKind::Unknown,
                names_off,
                "note needs a participant",
                "write `Note over A: text` or `Note over A,B: text`",
            );
            return Ok(());
        }
        if list.len() > 2 || (list.len() > 1 && placement != NotePlacement::Over) {
            self.warn(
                WarningKind::Degraded,
                names_off,
                "a note is attached to one participant (or two with `over A,B`); extra names \
                 are ignored",
                "write `Note over A,B: text`",
            );
        }
        self.count(off)?;
        let a = self.participant(list[0], names_off)?;
        let b = if placement == NotePlacement::Over && list.len() > 1 {
            self.participant(list[1], names_off)?
        } else {
            a
        };
        let wrap = Self::wrap_prefix(text);
        let label = self.label(text, text_off);
        let (line_no, _) = self.pos(off);
        let n = self.seq.notes.len();
        self.seq.notes.push(Note {
            placement,
            a,
            b,
            label,
            line_no,
            wrap,
        });
        self.seq.events.push(Event::Note(n));
        Ok(())
    }

    fn message(&mut self, s: &str, off: usize) -> Result<(), Error> {
        let colon = s.find(':');
        let head = &s[..colon.unwrap_or(s.len())];
        let Some((p, arrow)) = find_arrow(head) else {
            self.warn(
                WarningKind::Unknown,
                off,
                format!("unrecognised statement `{}`", short(s)),
                "messages look like `A->>B: text`; see the mermaid sequenceDiagram syntax",
            );
            return Ok(());
        };
        let mut from = head[..p].trim();
        let mut after = head[p + arrow.token.len()..].trim_start();
        let mut activate = false;
        let mut deactivate = false;
        if let Some(r) = after.strip_prefix('+') {
            activate = true;
            after = r.trim_start();
        } else if let Some(r) = after.strip_prefix('-') {
            deactivate = true;
            after = r.trim_start();
        }
        let mut central = (false, false);
        if let Some(r) = after.strip_prefix("()") {
            central.1 = true;
            after = r.trim_start();
        }
        if let Some(r) = from.strip_suffix("()") {
            central.0 = true;
            from = r.trim_end();
        }
        let to = after.trim();
        if from.is_empty() || to.is_empty() {
            self.warn(
                WarningKind::Unknown,
                off,
                if from.is_empty() {
                    "message is missing its sender"
                } else {
                    "message is missing its receiver"
                },
                "messages look like `A->>B: text`",
            );
            return Ok(());
        }
        self.count(off)?;
        let from_i = self.participant(from, off)?;
        let to_off = off + (head.len() - after.len());
        let to_i = self.participant(to, to_off)?;
        if activate {
            if self.active[to_i] >= self.limits.max_depth {
                activate = false;
            } else {
                self.active[to_i] += 1;
            }
        }
        if deactivate {
            if self.active[from_i] == 0 {
                deactivate = false;
                self.warn(
                    WarningKind::Ignored,
                    off + p,
                    format!("`{from}` is not active, the `-` after the arrow is ignored"),
                    "remove the `-` or activate the sender first",
                );
            } else {
                self.active[from_i] -= 1;
            }
        }
        let wrap = colon.and_then(|c| Self::wrap_prefix(&s[c + 1..]));
        let label = match colon {
            Some(c) => self.label(&s[c + 1..], off + c + 1),
            None => Label::default(),
        };
        let number = self.numbering.then(|| format_number(self.number));
        self.number = ((self.number + self.step) * 100.0).round() / 100.0;
        let (line_no, _) = self.pos(off);
        let m = self.seq.messages.len();
        self.seq.messages.push(Message {
            from: from_i,
            to: to_i,
            label,
            line: arrow.line,
            start: arrow.start,
            end: arrow.end,
            activate,
            deactivate,
            number,
            line_no,
            central,
            wrap,
        });
        self.seq.events.push(Event::Message(m));
        Ok(())
    }

    /// 文件结束时关掉还开着的块。
    fn close_all(&mut self) {
        while let Some(open) = self.stack.pop() {
            match open {
                Open::Block(b) => {
                    let block = &self.seq.blocks[b];
                    let (line, kw) = (block.line_no, block.kind.keyword());
                    self.warnings.push(
                        Diagnostic::warning(
                            WarningKind::Degraded,
                            line,
                            1,
                            format!("`{kw}` is never closed; closed at the end of the diagram"),
                        )
                        .hint("add `end`"),
                    );
                    self.seq.events.push(Event::BlockEnd(b));
                }
                Open::Group(_) | Open::IgnoredGroup => {
                    self.warnings.push(
                        Diagnostic::warning(
                            WarningKind::Degraded,
                            0,
                            0,
                            "`box` is never closed; closed at the end of the diagram",
                        )
                        .hint("add `end` after the box's participants"),
                    );
                }
            }
        }
    }
}

fn short(s: &str) -> String {
    if s.chars().count() > 40 {
        let mut t: String = s.chars().take(40).collect();
        t.push('…');
        t
    } else {
        s.to_string()
    }
}

fn is_transparent(s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    l == "transparent" || l == "none"
}

/// `Name as Alias`（`as` 前后都要有空白，不分大小写）。
fn split_as(s: &str) -> Option<(&str, &str)> {
    let lower = s.to_ascii_lowercase();
    let mut from = 0;
    while let Some(p) = lower[from..].find(" as ") {
        let p = from + p;
        let name = s[..p].trim();
        let alias = s[p + 4..].trim();
        if !name.is_empty() && !name.contains(char::is_whitespace) && !alias.is_empty() {
            return Some((name, alias));
        }
        from = p + 1;
    }
    // 制表符等其他空白。
    let mut words = s.splitn(2, char::is_whitespace);
    let name = words.next()?;
    let rest = words.next()?.trim_start();
    strip_as(rest).map(|a| (name, a))
}

/// `as Alias` → `Alias`。
fn strip_as(s: &str) -> Option<&str> {
    let (w, rest) = first_word(s);
    if w.eq_ignore_ascii_case("as") && rest.starts_with(char::is_whitespace) {
        let a = rest.trim();
        (!a.is_empty()).then_some(a)
    } else {
        None
    }
}

/// `@{ "type": "database", alias: "X" }` 里的键值对（宽松：引号可有可无，逗号或换行分隔）。
fn config_pairs(body: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut rest = body;
    while !rest.is_empty() {
        rest = rest.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        if rest.is_empty() {
            break;
        }
        let (key, r) = take_scalar(rest, ':');
        let r = r.trim_start();
        let Some(r) = r.strip_prefix(':') else {
            break;
        };
        let (value, r) = take_scalar(r.trim_start(), ',');
        out.push((key.to_ascii_lowercase(), value));
        rest = r;
    }
    out
}

/// 取一个标量：带引号时到配对的引号，否则到 `stop` 为止。
fn take_scalar(s: &str, stop: char) -> (String, &str) {
    if let Some(q) = s.chars().next().filter(|c| *c == '"' || *c == '\'') {
        let inner = &s[1..];
        match inner.find(q) {
            Some(e) => (inner[..e].to_string(), &inner[e + 1..]),
            None => (inner.trim().to_string(), ""),
        }
    } else {
        let end = s.find(stop).unwrap_or(s.len());
        let end = if stop == ',' {
            end
        } else {
            end.min(s.find(',').unwrap_or(s.len()))
        };
        (s[..end].trim().to_string(), &s[end..])
    }
}

fn participant_type(v: &str) -> Option<ParticipantKind> {
    Some(match v.trim().to_ascii_lowercase().as_str() {
        "participant" => ParticipantKind::Participant,
        "actor" => ParticipantKind::Actor,
        "boundary" => ParticipantKind::Boundary,
        "control" => ParticipantKind::Control,
        "entity" => ParticipantKind::Entity,
        "database" => ParticipantKind::Database,
        "collections" => ParticipantKind::Collections,
        "queue" => ParticipantKind::Queue,
        _ => return None,
    })
}

/// `box` 后面：先是颜色（可省略），其余是标题。颜色不认识时整段都当标题。
fn parse_box(rest: &str) -> (Option<Rgb>, Option<&str>) {
    let rest = rest.trim();
    if rest.is_empty() {
        return (None, None);
    }
    let lower = rest.to_ascii_lowercase();
    let func = ["rgba", "rgb", "hsla", "hsl"]
        .iter()
        .any(|f| lower.starts_with(f) && lower[f.len()..].trim_start().starts_with('('));
    let color_end = if func {
        rest.find(')').map(|p| p + 1).unwrap_or(rest.len())
    } else {
        rest.find(char::is_whitespace).unwrap_or(rest.len())
    };
    let color_src = &rest[..color_end];
    let title = rest[color_end..].trim();
    let title = (!title.is_empty()).then_some(title);
    if is_transparent(color_src) {
        return (None, title);
    }
    match parse_color(color_src) {
        Some(c) => (Some(c), title),
        None => (None, Some(rest)),
    }
}

/// 编号：整数不带小数点，否则最多两位小数。
fn format_number(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 {
        format!("{}", v.round() as i64)
    } else {
        let s = format!("{v:.2}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}
