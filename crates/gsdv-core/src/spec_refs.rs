//! 规格文档的声明行与论文格式 References：解析与 lint（NMK 多仓库，设计 2.2 / 3.2）。
//!
//! 只处理文本，不解析目标是否存在（那是 `spec_graph::Graph::resolve` 的事）。
//! References 位置：step 正文尾 `### References`；task 文件尾、project / 仓库 `root.md` 尾 `## References`。

use crate::workflow::{NODE_ID_LEN, STEP_ID_LEN, is_stable_id, is_step_heading};

/// task / project / 仓库 root.md 的 References 标题。
pub const DOC_REFERENCES: &str = "## References";
/// step 正文里的 References 标题。
pub const STEP_REFERENCES: &str = "### References";
/// 声明行键：目标分支。
pub const KEY_TARGET_BRANCH: &str = "目标分支";
/// 声明行键：意图。
pub const KEY_INTENT: &str = "意图";
/// 前置子句的键。
const KEY_BEFORE: &str = "前置";
/// 条目说明的分隔符。
const NOTE_DASH: char = '—';
/// URL 目标的标记。
const URL_MARK: &str = "://";

/// 文档所在层级。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    /// 仓库 `gsdv-spec/<id>.root.md`。
    Repo,
    /// project `root.md`。
    Project,
    /// task 文件。
    Task,
    /// task 文件里的一个 step。
    Step,
}

/// 声明行的键。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeclKey {
    /// `目标分支：release/3.2`。
    TargetBranch,
    /// `意图：upload-retry`。
    Intent,
}

impl DeclKey {
    /// 文档里的写法。例：`Intent` -> `意图`。
    pub fn text(self) -> &'static str {
        match self {
            Self::TargetBranch => KEY_TARGET_BRANCH,
            Self::Intent => KEY_INTENT,
        }
    }
}

/// 一条声明行。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Decl {
    /// 键。
    pub key: DeclKey,
    /// 值，例：`release/3.2`。
    pub value: String,
    /// 在输入文本里的行号（从 1 开始）。
    pub line: usize,
}

/// 部分（project / task / step）在仓库内的路径。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PartPath {
    /// `名#pppp`。
    Project(String),
    /// `名#pppp/tttt`。
    Task(String, String),
    /// `名#pppp/tttt/ssssss`。
    Step(String, String, String),
    /// `名#ssssss`：仓库内按 step ID 查找，重复时歧义。
    StepId(String),
}

/// 引用目标的分类。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Target {
    /// 含 `://`。
    Url(String),
    /// 部分：仓库名 + 仓库内路径。
    Part {
        /// 仓库名，例：`zettos-build`。
        repo: String,
        /// 仓库内路径。
        path: PartPath,
    },
    /// 文档或代码：`名/路径`。
    Path {
        /// 仓库名。
        repo: String,
        /// 仓库内路径，例：`docs/artifact.md`。
        path: String,
    },
    /// 含 `./`、`../` 或以 `/` 开头。
    Relative,
    /// 认不出的写法。
    Invalid,
}

impl Target {
    /// 是否是部分。例：`zettos-build#c77e01` -> true。
    pub fn is_part(&self) -> bool {
        matches!(self, Self::Part { .. })
    }
}

/// References 里的一个条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// 编号 `n`。
    pub no: u32,
    /// 原样的目标文本，例：`zettos-task#k3f9aa`。
    pub text: String,
    /// 目标分类。
    pub target: Target,
    /// ` — ` 之后的说明。
    pub note: Option<String>,
    /// 前置条目编号。
    pub before: Vec<u32>,
    /// 在输入文本里的行号（从 1 开始）。
    pub line: usize,
}

/// 一份文档的解析结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refs {
    /// 正文里的声明行（文档顺序，含重复）。
    pub decls: Vec<Decl>,
    /// References 条目（文档顺序）。
    pub entries: Vec<Entry>,
    /// 正文里出现的 `[n]`（去重、升序）。
    pub cited: Vec<u32>,
    /// References 里写错格式的行号。
    pub malformed: Vec<usize>,
}

impl Refs {
    /// 某个键第一次出现的值（之后的重复由 lint 报错）。例：`Intent` -> `Some("upload-retry")`。
    pub fn decl(&self, key: DeclKey) -> Option<&str> {
        self.decls
            .iter()
            .find(|decl| decl.key == key)
            .map(|decl| decl.value.as_str())
    }

    /// 按编号取条目。例：`2` -> `[2]` 那一条。
    pub fn entry(&self, no: u32) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.no == no)
    }
}

/// lint 发现的问题。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LintError {
    /// References 里某行不是 `[n] 目标` 格式。
    Malformed(usize),
    /// 编号不是从 1 开始连续：第几个条目应为 `expected`，实际 `found`。
    Numbering { expected: u32, found: u32 },
    /// 正文引用了不存在的条目。
    CitedMissing(u32),
    /// 条目 `no` 的前置 `before` 不存在。
    BeforeMissing { no: u32, before: u32 },
    /// 条目 `no` 的前置 `before` 不是部分。
    BeforeNotPart { no: u32, before: u32 },
    /// 非部分条目写了前置。
    BeforeOnNonPart(u32),
    /// step 的 References 列了部分（self first）。
    StepListsPart(u32),
    /// 仓库 root.md 的 References 列了部分。
    RepoListsPart(u32),
    /// `目标分支：` 写在 task / project 里。
    TargetBranchMisplaced(usize),
    /// `意图：` 写在仓库 root.md 里。
    IntentMisplaced(usize),
    /// 意图 ID 含 `[a-z0-9._-]` 以外的字符。
    IntentCharset(String),
    /// 同一个声明键重复出现（行号是重复的那行）。
    DuplicateDecl(DeclKey, usize),
    /// 目标用了相对路径或绝对路径。
    RelativeTarget(u32),
    /// 认不出的目标。
    InvalidTarget(u32, String),
}

impl std::fmt::Display for LintError {
    /// 面向 N / agent 的说明。例：`StepListsPart(2)` -> `[2]：step 不引用其他部分，…`。
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Malformed(line) => write!(
                f,
                "第 {line} 行：References 条目写作 `[n] 目标`，可选 ` — 说明` 与 `（前置：[a]，[b]）`"
            ),
            Self::Numbering { expected, found } => {
                write!(f, "[{found}]：编号从 1 开始连续，这里应为 [{expected}]")
            }
            Self::CitedMissing(no) => write!(f, "正文引用了 [{no}]，References 里没有这一条"),
            Self::BeforeMissing { no, before } => {
                write!(f, "[{no}]：前置 [{before}] 不在 References 里")
            }
            Self::BeforeNotPart { no, before } => {
                write!(
                    f,
                    "[{no}]：前置 [{before}] 不是部分（step / task / project）"
                )
            }
            Self::BeforeOnNonPart(no) => write!(f, "[{no}]：只有部分条目能写前置"),
            Self::StepListsPart(no) => write!(
                f,
                "[{no}]：step 不引用其他部分，协同写在 task 或 project 里"
            ),
            Self::RepoListsPart(no) => write!(
                f,
                "[{no}]：仓库 root.md 不引用部分，协同写在 task 或 project 里"
            ),
            Self::TargetBranchMisplaced(line) => {
                write!(f, "第 {line} 行：目标分支只写在 step 或仓库 root.md 里")
            }
            Self::IntentMisplaced(line) => {
                write!(f, "第 {line} 行：意图只写在 step、task 或 project 里")
            }
            Self::IntentCharset(value) => write!(f, "意图 ID `{value}` 只用小写字母、数字、. _ -"),
            Self::DuplicateDecl(key, line) => {
                write!(
                    f,
                    "第 {line} 行：`{}：` 重复，只有第一次出现的有效",
                    key.text()
                )
            }
            Self::RelativeTarget(no) => {
                write!(f, "[{no}]：不用相对路径或绝对路径：写 仓库名/仓库内路径")
            }
            Self::InvalidTarget(no, text) => write!(
                f,
                "[{no}]：认不出目标 `{text}`：写 URL、仓库名#id 或 仓库名/仓库内路径"
            ),
        }
    }
}

/// 解析一份文档的声明行、References 条目与正文里的 `[n]`。
///
/// `text` 按层级给：仓库 / project 是 root.md 全文；task 是 task 文件全文（只有首个 step 之前的引言算
/// task 正文，References 取文件里最后一个 `## References`）；step 是该 step 的正文（不含标题行，遇到
/// task 尾部的 `## References` 即结束）。声明行与 `[n]` 只在代码块外的正文里认。
/// 例：`"意图：upload-retry\n见 [1]\n## References\n[1] zettos-build#c77e01 — 产物"`, Task
/// -> decls `[意图=upload-retry]`、entries `[1 -> Part(StepId c77e01)]`、cited `[1]`。
pub fn parse(text: &str, level: Level) -> Refs {
    let lines = text.lines().collect::<Vec<_>>();
    let fenced = fence_mask(&lines);
    let heading = match level {
        Level::Step => STEP_REFERENCES,
        _ => DOC_REFERENCES,
    };
    let is_heading = |i: usize| !fenced[i] && lines[i].trim_end() == heading;
    // task 的 References 在文件尾：取最后一个；其他层级取第一个。
    let section_start = if level == Level::Task {
        (0..lines.len()).rev().find(|&i| is_heading(i))
    } else {
        (0..lines.len()).find(|&i| is_heading(i))
    };
    let section_end = section_start.map(|start| {
        (start + 1..lines.len())
            .find(|&i| !fenced[i] && is_markdown_heading(lines[i]))
            .unwrap_or(lines.len())
    });
    // 正文结束处：task 到首个 step 标题，step 到 task 尾部的 `## References`。
    let body_end = (0..lines.len())
        .find(|&i| {
            !fenced[i]
                && match level {
                    Level::Task => is_step_heading(lines[i]),
                    Level::Step => lines[i].trim_end() == DOC_REFERENCES,
                    Level::Repo | Level::Project => false,
                }
        })
        .unwrap_or(lines.len());
    let mut refs = Refs::default();
    let mut cited = Vec::new();
    for (i, line) in lines.iter().enumerate().take(body_end) {
        let in_section =
            section_start.is_some_and(|start| i >= start) && section_end.is_some_and(|end| i < end);
        if fenced[i] || in_section {
            continue;
        }
        if let Some((key, value)) = parse_decl(line) {
            refs.decls.push(Decl {
                key,
                value,
                line: i + 1,
            });
        }
        collect_citations(line, &mut cited);
    }
    if let (Some(start), Some(end)) = (section_start, section_end) {
        for (i, line) in lines.iter().enumerate().take(end).skip(start + 1) {
            if line.trim().is_empty() {
                continue;
            }
            match parse_entry(line, i + 1) {
                Some(entry) => refs.entries.push(entry),
                None => refs.malformed.push(i + 1),
            }
        }
    }
    cited.sort_unstable();
    cited.dedup();
    refs.cited = cited;
    refs
}

/// 检查解析结果。返回空表示通过。
///
/// 检查：条目格式、编号连续、正文 `[n]` 都有条目、前置只在部分上且只指向部分、step / 仓库 root.md
/// 不列部分、目标分支只在 step / 仓库 root.md、意图不在仓库 root.md 且字符集合法、声明不重复、不用相对 /
/// 绝对路径。例：step 里 `[1] zettos-task#k3f9aa` -> `[StepListsPart(1)]`。
pub fn lint(refs: &Refs, level: Level) -> Vec<LintError> {
    let mut errors = refs
        .malformed
        .iter()
        .map(|line| LintError::Malformed(*line))
        .collect::<Vec<_>>();
    for (index, entry) in refs.entries.iter().enumerate() {
        let expected = index as u32 + 1;
        if entry.no != expected {
            errors.push(LintError::Numbering {
                expected,
                found: entry.no,
            });
        }
        match &entry.target {
            Target::Relative => errors.push(LintError::RelativeTarget(entry.no)),
            Target::Invalid => errors.push(LintError::InvalidTarget(entry.no, entry.text.clone())),
            Target::Part { .. } if level == Level::Step => {
                errors.push(LintError::StepListsPart(entry.no));
            }
            Target::Part { .. } if level == Level::Repo => {
                errors.push(LintError::RepoListsPart(entry.no));
            }
            _ => {}
        }
        if !entry.before.is_empty() && !entry.target.is_part() {
            errors.push(LintError::BeforeOnNonPart(entry.no));
        }
        for &before in &entry.before {
            match refs.entry(before) {
                None => errors.push(LintError::BeforeMissing {
                    no: entry.no,
                    before,
                }),
                Some(other) if !other.target.is_part() => errors.push(LintError::BeforeNotPart {
                    no: entry.no,
                    before,
                }),
                Some(_) => {}
            }
        }
    }
    for &no in &refs.cited {
        if refs.entry(no).is_none() {
            errors.push(LintError::CitedMissing(no));
        }
    }
    let mut seen = Vec::new();
    for decl in &refs.decls {
        if seen.contains(&decl.key) {
            errors.push(LintError::DuplicateDecl(decl.key, decl.line));
            continue;
        }
        seen.push(decl.key);
        match decl.key {
            DeclKey::TargetBranch if matches!(level, Level::Task | Level::Project) => {
                errors.push(LintError::TargetBranchMisplaced(decl.line));
            }
            DeclKey::Intent if level == Level::Repo => {
                errors.push(LintError::IntentMisplaced(decl.line));
            }
            DeclKey::Intent if !is_intent_id(&decl.value) => {
                errors.push(LintError::IntentCharset(decl.value.clone()));
            }
            _ => {}
        }
    }
    errors
}

/// 意图 ID 是否只含 `[a-z0-9._-]`。例：`upload-retry` -> true；`Upload` -> false。
pub fn is_intent_id(value: &str) -> bool {
    !value.is_empty()
        && value
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"._-".contains(&b))
}

/// 给引用目标分类。
///
/// 例：`https://x` -> Url；`a#c77e01` -> Part(StepId)；`a#p1q2/t3t4` -> Part(Task)；
/// `a/docs/x.md` -> Path；`../a/x.md` -> Relative；`a` -> Invalid。
pub fn classify(text: &str) -> Target {
    if text.contains(URL_MARK) {
        return Target::Url(text.to_owned());
    }
    if text.starts_with('/') || text.split(['/', '#']).any(|seg| seg == "." || seg == "..") {
        return Target::Relative;
    }
    if let Some((repo, rest)) = text.split_once('#') {
        if repo.is_empty() || repo.contains('/') {
            return Target::Invalid;
        }
        let ids = rest.split('/').collect::<Vec<_>>();
        let path = match ids.as_slice() {
            [p] if is_stable_id(p, NODE_ID_LEN) => PartPath::Project((*p).to_owned()),
            [s] if is_stable_id(s, STEP_ID_LEN) => PartPath::StepId((*s).to_owned()),
            [p, t] if is_stable_id(p, NODE_ID_LEN) && is_stable_id(t, NODE_ID_LEN) => {
                PartPath::Task((*p).to_owned(), (*t).to_owned())
            }
            [p, t, s]
                if is_stable_id(p, NODE_ID_LEN)
                    && is_stable_id(t, NODE_ID_LEN)
                    && is_stable_id(s, STEP_ID_LEN) =>
            {
                PartPath::Step((*p).to_owned(), (*t).to_owned(), (*s).to_owned())
            }
            _ => return Target::Invalid,
        };
        return Target::Part {
            repo: repo.to_owned(),
            path,
        };
    }
    match text.split_once('/') {
        Some((repo, path)) if !repo.is_empty() && !path.is_empty() => Target::Path {
            repo: repo.to_owned(),
            path: path.to_owned(),
        },
        _ => Target::Invalid,
    }
}

/// 每行是否在代码块里（围栏行本身也算在内）。
///
/// 例：`["a", "```", "b", "```", "c"]` -> `[false, true, true, true, false]`。
fn fence_mask(lines: &[&str]) -> Vec<bool> {
    let mut open: Option<char> = None;
    lines
        .iter()
        .map(|line| {
            let trimmed = line.trim_start();
            let fence = ['`', '~']
                .into_iter()
                .find(|c| trimmed.starts_with(&c.to_string().repeat(3)));
            match (open, fence) {
                (None, Some(c)) => {
                    open = Some(c);
                    true
                }
                (Some(o), Some(c)) if o == c => {
                    open = None;
                    true
                }
                (Some(_), _) => true,
                (None, None) => false,
            }
        })
        .collect()
}

/// 是否是 Markdown ATX 标题行。例：`## [ ]a1b2c3 x` -> true；`#tag` -> false。
fn is_markdown_heading(line: &str) -> bool {
    let hashes = line.bytes().take_while(|b| *b == b'#').count();
    (1..=6).contains(&hashes) && line[hashes..].starts_with([' ', '\t'])
}

/// 解析声明行 `^(目标分支|意图)[:：]\s*(\S+)\s*$`。例：`意图： upload-retry` -> `(Intent, "upload-retry")`。
fn parse_decl(line: &str) -> Option<(DeclKey, String)> {
    let (key, rest) = [DeclKey::TargetBranch, DeclKey::Intent]
        .into_iter()
        .find_map(|key| Some((key, line.strip_prefix(key.text())?)))?;
    let value = rest.strip_prefix([':', '：'])?.trim();
    (!value.is_empty() && !value.contains(char::is_whitespace)).then(|| (key, value.to_owned()))
}

/// 收集一行正文里的 `[n]`，跳过行内代码与 `[n](…)` 链接、`[n]:` 定义。例：`见 [1]、[2]` -> `[1, 2]`。
fn collect_citations(line: &str, out: &mut Vec<u32>) {
    let mut in_code = false;
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'`' => in_code = !in_code,
            b'[' if !in_code => {
                let digits = bytes[i + 1..]
                    .iter()
                    .take_while(|b| b.is_ascii_digit())
                    .count();
                let close = i + 1 + digits;
                if digits > 0
                    && bytes.get(close) == Some(&b']')
                    && !matches!(bytes.get(close + 1), Some(b'(' | b':'))
                    && let Ok(no) = line[i + 1..close].parse()
                {
                    out.push(no);
                    i = close;
                }
            }
            _ => {}
        }
        i += 1;
    }
}

/// 解析一个条目行；格式不对返回 None。
///
/// 例：`[2] zettos-task#k3f9aa — 读取（前置：[1]，[3]）` -> no 2、目标 StepId、说明「读取」、前置 [1, 3]。
fn parse_entry(line: &str, line_no: usize) -> Option<Entry> {
    let rest = line.trim().strip_prefix('[')?;
    let (no, rest) = rest.split_once(']')?;
    let no = no.parse::<u32>().ok()?;
    if !rest.starts_with(char::is_whitespace) {
        return None;
    }
    let (rest, before) = split_before(rest.trim())?;
    let (text, note) = match rest.split_once(char::is_whitespace) {
        Some((text, note)) => {
            let note = note.trim().strip_prefix(NOTE_DASH)?.trim();
            (text, (!note.is_empty()).then(|| note.to_owned()))
        }
        None => (rest, None),
    };
    if text.is_empty() {
        return None;
    }
    Some(Entry {
        no,
        text: text.to_owned(),
        target: classify(text),
        note,
        before,
        line: line_no,
    })
}

/// 拆出行尾的 `（前置：[a]，[b]）`（半角括号、冒号、逗号也认）。前置子句写错返回 None；没有时前置为空。
///
/// 例：`a#c77e01（前置：[1]）` -> `("a#c77e01", [1])`；`a/x.md — 说明` -> 原样、`[]`。
fn split_before(text: &str) -> Option<(&str, Vec<u32>)> {
    let Some(inner_end) = text.strip_suffix([')', '）']) else {
        return Some((text, Vec::new()));
    };
    let Some(open) = inner_end.rfind(['(', '（']) else {
        return Some((text, Vec::new()));
    };
    let open_len = inner_end[open..].chars().next().map_or(1, char::len_utf8);
    let inner = &inner_end[open + open_len..];
    let Some(list) = inner.trim().strip_prefix(KEY_BEFORE) else {
        // 说明里普通的括号。
        return Some((text, Vec::new()));
    };
    let list = list.trim_start().strip_prefix([':', '：'])?;
    let mut before = Vec::new();
    for item in list.split([',', '，']) {
        let no = item
            .trim()
            .strip_prefix('[')?
            .strip_suffix(']')?
            .parse::<u32>()
            .ok()?;
        before.push(no);
    }
    Some((inner_end[..open].trim_end(), before))
}

#[cfg(test)]
#[path = "spec_refs_test.rs"]
mod tests;
