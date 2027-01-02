//! Stable case names from a step's verification section.

use super::workflow::{is_step_heading, step_heading_id};
use anyhow::{Context, Result, bail};

/// Title of a step's verification section (`### 需要验证如下`).
pub const VERIFICATION_TITLE: &str = "需要验证如下";
/// Title suffix of every case.
const CASE_SUFFIX: &str = " case";
/// Heading of a step whose checkbox is open.
pub const STEP_OPEN: &str = "## [ ]";
/// Headings of a step whose checkbox is ticked.
const STEP_DONE: [&str; 2] = ["## [x]", "## [X]"];
/// Prefix of every step-heading-like line, valid or malformed, e.g. `## [ ]a1b2c3 上传`. New text
/// never carries one: only gsdv writes step headings.
const STEP_MARK: &str = "## [";

/// A case committed in the step document, e.g. `marjie/k3f9` "打开与重开 case". It has an ID
/// and a body, nothing else: how it is verified is said at delivery (`result --case`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Full name, e.g. `marjie/k3f9`.
    pub name: String,
    /// Stable case ID, e.g. `k3f9`.
    pub id: String,
    /// Title without its ID, e.g. "打开与重开 case".
    pub title: String,
    /// The lines under its heading up to the next heading, trimmed, e.g. "在 lab1 上打开页面：…".
    pub body: String,
}

/// End of a node's text in a task document: the first node boundary at or after byte `from` (a
/// line start), else the text end. The only boundaries are step headings (the workflow loader's
/// recognizer) and the task's trailing `## References`; every other heading, of any level, is
/// content of the node around it (design 0.1).
/// Example: ("引言\n## 验收范围\n段落\n## [ ]a1b2c3 上传\n", 0) -> the step heading's offset;
/// ("## [ ]a1b2c3 上传\n正文\n## 附录\n## References\n", 20) -> the `## References` offset.
fn node_end(text: &str, from: usize) -> usize {
    let references = references_offset(text).filter(|&at| at >= from);
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if offset >= from && (Some(offset) == references || is_step_heading(line)) {
            return offset;
        }
        offset += line.len();
    }
    text.len()
}

/// A step's body in a task document: after its heading, up to the next node boundary (see
/// [`node_end`]); plain headings like `## 附录` stay in the body.
/// Example: "## [ ]aaaaaa 标题\n正文\n## 附录\n## [x]bbbbbb 下一个" + "aaaaaa"
/// -> Some("正文\n## 附录\n").
pub fn step_body<'a>(text: &'a str, step: &str) -> Option<&'a str> {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        offset += line.len();
        if step_heading_id(line).as_deref() == Some(step) {
            return Some(&text[offset..node_end(text, offset)]);
        }
    }
    None
}

/// The task's own text in its document: the introduction before the first step (plain sections
/// like `## 验收范围` included) and the trailing `## References` section, e.g.
/// "引言\n## 验收范围\n段落\n## [ ]a1b2c3 上传\n正文\n## References\n[1] x\n"
/// -> ["引言\n## 验收范围\n段落\n", "## References\n[1] x\n"].
pub fn task_text(doc: &str) -> Vec<&str> {
    let intro = &doc[..node_end(doc, 0)];
    std::iter::once(intro)
        .chain(references_offset(doc).map(|at| &doc[at..]))
        .collect()
}

/// Whether two versions of a task document have the same node boundaries: the same step IDs in
/// the same order, and a trailing `## References` on both sides or on neither.
/// Example: ("## [ ]a1b2c3 x\n", "## [ ]a1b2c3 y\n") -> true; ("a\n## [ ]a1b2c3 x\n",
/// "a## [ ]a1b2c3 x\n") -> false (text glued onto the heading line).
pub(crate) fn same_boundaries(before: &str, after: &str) -> bool {
    let ids = |text: &str| text.lines().filter_map(step_heading_id).collect::<Vec<_>>();
    ids(before) == ids(after)
        && references_offset(before).is_some() == references_offset(after).is_some()
}

/// Whether a line closes a verification section and the case in it: a heading of level 1 to 3.
/// Example: "## 附录" -> true; "### 需要验证如下" -> true; "#### 重开 case" -> false.
fn closes_cases(line: &str) -> bool {
    let level = line.bytes().take_while(|&byte| byte == b'#').count();
    (1..=3).contains(&level)
        && matches!(
            line.as_bytes().get(level),
            None | Some(b' ' | b'\t' | b'\r' | b'\n')
        )
}

/// A case as its heading in a verification section reads, with or without an ID.
struct CaseText<'a> {
    /// Line of the heading in the text it was read from, from 1, e.g. 12.
    line: usize,
    /// ID in its heading; None when gsdv has not written one yet, e.g. Some("k3f9").
    id: Option<&'a str>,
    /// Title without its ID, e.g. "打开与重开 case".
    title: &'a str,
    /// The lines under its heading, e.g. "在 lab1 上打开页面：…\n".
    body: String,
}

/// The ` {#id}` marker at the end of a case heading split off, e.g. "导出 case {#k3f9}" ->
/// ("导出 case", Some("k3f9")); "导出 case" -> ("导出 case", None).
fn split_marker(heading: &str) -> (&str, Option<&str>) {
    let heading = heading.trim();
    heading
        .strip_suffix('}')
        .and_then(|rest| rest.rsplit_once(" {#"))
        .map_or((heading, None), |(title, id)| (title.trim(), Some(id)))
}

/// Whether `id` is a case ID as gsdv writes them, e.g. "k3f9" -> true; "K3F9", "k3" -> false.
fn is_case_id(id: &str) -> bool {
    id.len() == 4
        && id
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
}

/// The cases of a step's `body` in document order. A malformed section is refused with the line
/// and what to write there; `before` lines of the document come before the body.
/// Example: ("### 需要验证如下\n#### 导出 case\n得到文件。\n", 4) -> [line 6, no ID, "导出 case"];
/// the same ID on two headings -> Err("line 9: case ID k3f9 is already on line 6: …").
fn read_cases(body: &str, before: usize) -> Result<Vec<CaseText<'_>>> {
    let mut verification = false;
    // Line of the verification section.
    let mut section = None;
    let mut all: Vec<CaseText<'_>> = Vec::new();
    // The next plain lines belong to the last case.
    let mut open = false;
    for (at, line) in body.lines().enumerate() {
        let at = before + at + 1;
        if closes_cases(line) {
            open = false;
            verification = line
                .strip_prefix("### ")
                .is_some_and(|title| title.trim() == VERIFICATION_TITLE);
            if verification && let Some(first) = section.replace(at) {
                bail!(
                    "line {at}: a second `### {VERIFICATION_TITLE}` section, the first is on line {first}: a step has one, move these cases there and delete this heading"
                );
            }
        }
        let Some(heading) = line.strip_prefix("#### ") else {
            if let Some(case) = all.last_mut().filter(|_| open) {
                case.body.push_str(line);
                case.body.push('\n');
            }
            continue;
        };
        open = verification;
        if !verification {
            continue;
        }
        let (title, id) = split_marker(heading);
        if let Some(id) = id.filter(|id| !is_case_id(id)) {
            bail!(
                "line {at}: `{{#{id}}}` is not a case ID: delete it, gsdv writes the ID of a new case"
            );
        }
        if title.contains("{#") {
            bail!(
                "line {at}: broken case ID marker in `#### {title}`: write `#### 标题 case` without it, gsdv writes the ID"
            );
        }
        if !title.ends_with(CASE_SUFFIX) {
            bail!("line {at}: invalid case heading `#### {title}`: write `#### 标题 case`");
        }
        if let Some(id) = id
            && let Some(first) = all.iter().find(|case| case.id == Some(id))
        {
            bail!(
                "line {at}: case ID {id} is already on line {}: delete ` {{#{id}}}` on the newer of the two cases, gsdv writes it a new one",
                first.line
            );
        }
        all.push(CaseText {
            line: at,
            id,
            title,
            body: String::new(),
        });
    }
    Ok(all)
}

/// Whether a step's `body` has no acceptance case yet; a malformed section is not that, it is
/// refused where its cases are read ([`read_cases`]). Example: "导出。\n" -> true;
/// "### 需要验证如下\n#### 导出 case\n" -> false.
pub fn lacks_case(body: &str) -> bool {
    read_cases(body, 0).is_ok_and(|cases| cases.is_empty())
}

/// How the title of a case starts that is tried with every part of the feature in place.
pub const JOINT_CASE: &str = "联合验收";

/// Whether a case with this title is one of the joint acceptance. Example: "联合验收：一起解压 case"
/// -> true; "导出 case" -> false.
pub fn is_joint_case(title: &str) -> bool {
    title.trim_start().starts_with(JOINT_CASE)
}

/// Whether a step's `body` has a case of the joint acceptance ([`is_joint_case`]).
pub fn has_joint_case(body: &str) -> bool {
    read_cases(body, 0).is_ok_and(|cases| cases.iter().any(|case| is_joint_case(case.title)))
}

/// Where a step's body is in its document, and how many lines come before it. Example:
/// ("引言\n## [ ]a1b2c3 x\n正文\n", "a1b2c3") -> (the range of "正文\n", 2).
fn step_place(doc: &str, step: &str) -> Result<(std::ops::Range<usize>, usize)> {
    let body = step_body(doc, step).with_context(|| format!("step {step} is not in it"))?;
    let start = body.as_ptr() as usize - doc.as_ptr() as usize;
    Ok((start..start + body.len(), doc[..start].lines().count()))
}

/// The document with an ID on every case of `step`: missing ones are added, nothing else
/// changes (a ticked step stays ticked). A malformed section is refused ([`read_cases`]).
/// Example: "## [ ]a1b2c3 x\n### 需要验证如下\n#### 导出 case\n" -> "…#### 导出 case {#k3f9}\n".
pub fn number_cases(doc: &str, step: &str) -> Result<String> {
    let (range, before) = step_place(doc, step)?;
    let body = &doc[range.clone()];
    if read_cases(body, before)?
        .iter()
        .all(|case| case.id.is_some())
    {
        return Ok(doc.to_owned());
    }
    Ok(put_step_body(doc, range, body, None)?.0)
}

/// The text of a step without the IDs of its cases: gsdv's own bookkeeping, not part of what the
/// document says. Example: "### 需要验证如下\n#### 导出 case {#k3f9}\n" -> "…#### 导出 case\n";
/// a marker outside the verification section stays.
pub fn without_case_ids(body: &str) -> String {
    let mut verification = false;
    let mut text = String::with_capacity(body.len());
    for line in body.split_inclusive('\n') {
        if closes_cases(line) {
            verification = line
                .strip_prefix("### ")
                .is_some_and(|title| title.trim() == VERIFICATION_TITLE);
        }
        let shown = line.trim_end();
        let marker = shown
            .strip_prefix("#### ")
            .filter(|_| verification)
            .and_then(|heading| split_marker(heading).1)
            .filter(|id| is_case_id(id))
            .map_or(0, |id| " {#}".len() + id.len());
        text.push_str(&shown[..shown.len() - marker]);
        text.push_str(&line[shown.len()..]);
    }
    text
}

/// The step text `body` with the IDs its cases have in `current`, found by title, on the headings
/// that lack them; a malformed section stays as it is. Example: "…#### 导出 case\n#### 新 case\n"
/// with "…#### 导出 case {#k3f9}\n" -> "…#### 导出 case {#k3f9}\n#### 新 case\n".
pub(crate) fn keep_case_ids(body: &str, current: &str) -> String {
    let (Ok(cases), Ok(known)) = (read_cases(body, 0), read_cases(current, 0)) else {
        return body.to_owned();
    };
    // An ID `body` still shows belongs to that heading, also when its title changed.
    let shown: Vec<&str> = cases.iter().filter_map(|case| case.id).collect();
    let mut free: Vec<(&str, &str)> = known
        .iter()
        .filter_map(|case| Some((case.title, case.id?)))
        .filter(|(_, id)| !shown.contains(id))
        .collect();
    // ID to write by line, e.g. {2: "k3f9"}.
    let mut ids = std::collections::BTreeMap::new();
    for case in cases.iter().filter(|case| case.id.is_none()) {
        if let Some(at) = free.iter().position(|(title, _)| *title == case.title) {
            ids.insert(case.line, free.remove(at).1);
        }
    }
    body.split_inclusive('\n')
        .enumerate()
        .map(|(at, line)| match ids.get(&(at + 1)) {
            None => line.to_owned(),
            Some(id) => with_marker(line, id),
        })
        .collect()
}

/// A case heading with its ID; what ends the line (spaces, CRLF) stays as it is.
/// Example: ("#### 导出 case\r\n", "k3f9") -> "#### 导出 case {#k3f9}\r\n".
fn with_marker(line: &str, id: &str) -> String {
    let shown = line.trim_end();
    format!("{shown} {{#{id}}}{}", &line[shown.len()..])
}

/// Read the declared cases from committed Markdown, by ID, e.g. heading `打开 case {#k3f9}` in
/// step `marjie` -> case `marjie/k3f9`. A case's body is every line under its heading up to the
/// next heading of level 1 to 4; a heading of level 1 to 3 (e.g. `## 附录` in the step) ends the
/// verification section. A case without an ID is an error: [`number_cases`] comes first.
pub fn cases(text: &str, step: &str) -> Result<Vec<Case>> {
    let (range, before) = step_place(text, step)?;
    let mut all = read_cases(&text[range], before)?
        .into_iter()
        .map(|case| {
            let id = case
                .id
                .with_context(|| format!("line {}: the case has no ID yet", case.line))?;
            Ok(Case {
                name: format!("{step}/{id}"),
                id: id.to_owned(),
                title: case.title.to_owned(),
                body: case.body.trim().to_owned(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    all.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(all)
}

/// The case titles of a step's verification section, `{#id}` dropped, also when a heading has
/// no ID yet (a document written by hand); an `amend` names its cases from these.
/// Example: "## [ ]a1b2c3 x\n### 需要验证如下\n#### 导入 case\n#### 实测 重开 case {#op01}\n" with
/// "a1b2c3" -> ["导入 case", "实测 重开 case"]; another step -> Err.
pub fn case_titles(text: &str, step: &str) -> Result<Vec<String>> {
    let body = step_body(text, step).context("step not found")?;
    let mut verification = false;
    let mut titles = Vec::new();
    for line in body.lines() {
        if closes_cases(line) {
            verification = line
                .strip_prefix("### ")
                .is_some_and(|title| title.trim() == VERIFICATION_TITLE);
        }
        if let Some(heading) = line.strip_prefix("#### ").filter(|_| verification) {
            titles.push(split_marker(heading).0.to_owned());
        }
    }
    Ok(titles)
}

/// The case `wanted` names: its title (with or without ` {#id}`), its ID or its full name.
/// Example: ([marjie/k3f9 "实测 导出 case"], "实测 导出 case") -> Some; "k3f9" -> Some;
/// "marjie/k3f9" -> Some; "导出" -> None.
pub fn find_case<'a>(cases: &'a [Case], wanted: &str) -> Option<&'a Case> {
    let wanted = wanted.trim();
    let title = wanted
        .rsplit_once(" {#")
        .map_or(wanted, |(title, _)| title)
        .trim();
    cases.iter().find(|case| {
        case.title == title || case.name == wanted || case.name.rsplit('/').next() == Some(wanted)
    })
}

/// A scoped request to update a committed requirement document.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub enum Edit {
    /// Replace one unambiguous fragment within the named node.
    Replace {
        /// Existing text, including any significant whitespace.
        old: String,
        /// Replacement text.
        new: String,
    },
    /// Create a sibling step inside an authorized task.
    AddStep {
        /// User-facing heading.
        title: String,
        /// New step body.
        body: String,
    },
    /// Write the first root.md of a repository without a spec (N or a main dialogue).
    Init {
        /// root.md body.
        body: String,
    },
    /// Create a project in a repository's spec (N or a main dialogue).
    AddProject {
        /// Project name, e.g. `upload`.
        name: String,
        /// Project root.md body.
        body: String,
    },
    /// Create a task in a project (N or a main dialogue).
    AddTask {
        /// Task name, e.g. `retry`.
        name: String,
        /// Task file body (intro and an optional `## References` tail; no steps).
        body: String,
    },
    /// gsdv writes one standing fact into the node's `## 测试环境` / `## 约定` ([`nmk_fact`]).
    ///
    /// [`nmk_fact`]: super::nmk_fact
    Fact {
        /// The fact in the user's words, e.g. "测试机：lab-b".
        line: String,
    },
    /// gsdv takes the standing facts with these keys out of the node's own text.
    DropFacts {
        /// Their text before the first colon, e.g. ["测试机"].
        keys: Vec<String>,
    },
    /// Delete the node: a step from its task, a task file, a project directory.
    Drop,
    /// Commit the uncommitted files of the node's `docs/` folder in the user's checkout (N or a main
    /// dialogue); the documents stay as they are.
    Docs,
    /// A step in a repository for a coordination node (N or a main dialogue): gsdv writes the root,
    /// project and task it needs; the task cites the coordination node in its References.
    Scaffold {
        /// New step title.
        title: String,
        /// New step body.
        body: String,
        /// The coordination node, as named and then resolved, e.g. "ledger-core#2w35/tzqw".
        see: String,
        /// The task's References entry citing it (a document reference, not a part: the
        /// coordination node already lists the steps), e.g. "ledger-core/gsdv-spec/ps/
        /// 2w35.core/tzqw.task-reconcile.md — 对账"; filled when `see` is resolved.
        cite: String,
        /// Project and task name, the coordination node's own, e.g. "reconcile".
        name: String,
    },
}

impl Edit {
    /// One-line summary for the commit message, e.g. AddStep { title: "上传" } -> "上传".
    pub fn summary(&self) -> &str {
        let text = match self {
            Self::Replace { new, .. } => new
                .lines()
                .find(|line| !line.trim().is_empty())
                .unwrap_or("update requirements"),
            Self::AddStep { title, .. } | Self::Scaffold { title, .. } => title,
            Self::Init { .. } => "init spec",
            Self::AddProject { name, .. } | Self::AddTask { name, .. } => name,
            Self::Fact { line } => line,
            Self::DropFacts { .. } => "drop facts",
            Self::Drop => "drop",
            Self::Docs => "docs",
        };
        text.trim()
    }

    /// Whether this edit creates files instead of changing one document, e.g. Init -> true.
    pub fn creates(&self) -> bool {
        matches!(
            self,
            Self::Init { .. } | Self::AddProject { .. } | Self::AddTask { .. }
        )
    }
}

/// A node's own text in its document, where its standing sections live: a step's body up to
/// its `### References`, a task's introduction (up to its first step or `## References`), a
/// root file up to its trailing `## References`; None for a step not in the document.
/// Example: ("引言\n## [ ]a1b2c3 x\n", task) -> 0..7; (…, step a1b2c3) -> 21..21.
pub fn own_range(
    doc: &str,
    node: &super::nmk_model::NmkRequirement,
) -> Option<std::ops::Range<usize>> {
    use super::data::WorkflowAgentTargetKind::{Step, Task};
    match node.kind {
        Task => Some(0..node_end(doc, 0)),
        Step => {
            let id = node.id.rsplit('-').next().unwrap_or(&node.id);
            let body = step_body(doc, id)?;
            let start = body.as_ptr() as usize - doc.as_ptr() as usize;
            let mut end = start;
            for line in body.split_inclusive('\n') {
                if line.trim_end() == super::spec_refs::STEP_REFERENCES {
                    return Some(start..end);
                }
                end += line.len();
            }
            Some(start..end)
        }
        _ => Some(0..references_offset(doc).unwrap_or(doc.len())),
    }
}

/// Write one standing fact into a step, task, project or (older) repository document (see
/// [`super::nmk_fact::place`]), the line checked like any section text; a step's section
/// heading is `###`. Example: a task intro without `## 测试环境` + "测试机：lab-b" -> the section
/// appended to the intro with "- 测试机：lab-b"; "见 c84" -> Err (ledger ID).
pub fn put_fact(
    doc: &str,
    node: &super::nmk_model::NmkRequirement,
    line: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<super::nmk_fact::Placed> {
    if line.trim().is_empty() || line.contains('\n') {
        bail!("a fact is one line");
    }
    lint(line, ledger, paths, Lint::Section)?;
    let own = own_range(doc, node).context("the step is not in its document")?;
    let level = match node.kind {
        super::data::WorkflowAgentTargetKind::Step => "###",
        _ => "##",
    };
    Ok(super::nmk_fact::place(doc, own, line, level))
}

/// Refuse a standing section in text an N writes: only `gsdv nmk fact` writes them.
/// Example: "## 测试环境\n- lab-a" -> Err; "## 背景" -> Ok.
fn no_standing(text: &str) -> Result<()> {
    if super::nmk_fact::has_standing_heading(text) {
        bail!("{STANDING_REFUSAL}");
    }
    Ok(())
}

/// What an N is told when it writes `## 测试环境` / `## 约定` itself.
const STANDING_REFUSAL: &str = "`## 测试环境` / `## 约定` 只由 gsdv 写：一条事实一行，用 `gsdv nmk fact \"键：原话\" --scope NODE`（它覆盖的最窄的 step、task 或 project），gsdv 写进那一级并立即告诉在做的 K";

/// Refuse a `目标分支：` line an N adds: gsdv owns the target branch (`gsdv nmk branch`).
/// Example: (old "", new "目标分支：main") -> Err; (old "目标分支：a\nx", new "目标分支：a\ny") -> Ok.
fn no_branch_line(old: &str, new: &str) -> Result<()> {
    if super::spec_branch_line::count(new) > super::spec_branch_line::count(old) {
        bail!(
            "目标分支不写在文档里：由 gsdv 设置，用户要改时运行 `gsdv nmk branch 仓库名 分支`（单个 step 用 `仓库名#stepid`）"
        );
    }
    Ok(())
}

/// A new step block appended to a task document: a fresh ID unique in the document and the
/// repository, case IDs filled in. Example: ("# T\n", "导出", "正文") -> ("# T\n\n## [ ]a1b2c3
/// 导出\n正文\n", "a1b2c3").
fn append_step(
    doc: &str,
    title: &str,
    body: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
    repo_steps: &std::collections::BTreeSet<String>,
) -> Result<(String, String)> {
    if title.trim().is_empty() || title.lines().count() != 1 {
        bail!("add-step requires a one-line title");
    }
    lint(title, ledger, paths, Lint::Section)?;
    lint(body, ledger, paths, Lint::Section)?;
    no_standing(body)?;
    no_branch_line("", body)?;
    let step = loop {
        let candidate = format!("{:06x}", rand::random::<u32>() & 0x00ff_ffff);
        if !doc.contains(&candidate) && !repo_steps.contains(&candidate) {
            break candidate;
        }
    };
    let body = assign_cases(body, "", Some((ledger, paths)))?;
    let block = format!("{STEP_OPEN}{step} {}\n{}\n", title.trim(), body.trim_end());
    // The new step goes before the task's trailing `## References` (or at the end).
    let next = match references_start(doc) {
        Some(line) => {
            let at = line_offset(doc, line);
            let head = doc[..at].trim_end();
            let separator = if head.is_empty() { "" } else { "\n\n" };
            format!("{head}{separator}{block}\n{}", &doc[at..])
        }
        None => format!("{}\n\n{block}", doc.trim_end()),
    };
    Ok((next, step))
}

/// The task document without step `step` (its heading and body). Example: ("引言\n\n## [ ]a1b2c3
/// x\n正文\n## [ ]d4e5f6 y\n", "a1b2c3") -> "引言\n\n## [ ]d4e5f6 y\n".
pub fn drop_step(doc: &str, step: &str) -> Result<String> {
    let body = step_body(doc, step).context("step not found")?;
    let body_start = body.as_ptr() as usize - doc.as_ptr() as usize;
    let body_end = body_start + body.len();
    let header_start = doc[..body_start]
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let head = doc[..header_start].trim_end();
    let rest = &doc[body_end..];
    Ok(match (head.is_empty(), rest.is_empty()) {
        (_, true) => format!("{head}\n"),
        (true, false) => rest.to_owned(),
        (false, false) => format!("{head}\n\n{rest}"),
    })
}

/// The files a [`Edit::Scaffold`] writes over spec tree `paths`, and the new step's ID: the
/// repository's root file when it has none and the project named `name` when missing, both
/// empty (the format needs no text there); the task named `name` when missing, holding only
/// `意图：` and a `## References` entry citing the coordination node; the step appended to that
/// task. `task_text` gives the current text of an existing task file. Example: an empty tree,
/// cite "core/gsdv-spec/ps/2w35.core/tzqw.task-reconcile.md — 对账", name "reconcile" ->
/// [root "", ps/xxxx.reconcile/root.md "", ps/xxxx.reconcile/yyyy.task-reconcile.md "意图：…\n\n
/// ## [ ]a1b2c3 …\n\n## References\n[1] core/gsdv-spec/…"], "a1b2c3".
#[allow(clippy::too_many_arguments)]
pub fn scaffold(
    edit: &Edit,
    paths: &std::collections::BTreeSet<String>,
    ledger: &std::collections::BTreeSet<String>,
    repo_steps: &std::collections::BTreeSet<String>,
    task_text: impl Fn(&str) -> Option<String>,
) -> Result<(SpecFiles, String)> {
    use super::workflow::{GSDV_SPEC_DIR, WORKFLOW_PROJECTS_DIR, is_repo_root_path};
    let Edit::Scaffold {
        title,
        body,
        cite,
        name,
        ..
    } = edit
    else {
        bail!("not a scaffold edit");
    };
    let spec = format!("{GSDV_SPEC_DIR}/");
    let mut files = SpecFiles::new();
    let rooted = paths.iter().any(|path| {
        path.strip_prefix(&spec).is_some_and(|rest| {
            !rest.contains('/')
                && (rest == "root.md" || is_repo_root_path(std::path::Path::new(rest)))
        })
    });
    if !rooted {
        let (root, _) = create(
            &Edit::Init {
                body: String::new(),
            },
            None,
            ledger,
            paths,
        )?;
        files.extend(root);
    }
    // The project named `name`, reused when it is there.
    let projects = format!("{spec}{WORKFLOW_PROJECTS_DIR}/");
    let project = paths
        .iter()
        .filter_map(|path| path.strip_prefix(&projects)?.strip_suffix("/root.md"))
        .find(|dir| !dir.contains('/') && dir.split_once('.').map(|(_, key)| key) == Some(name))
        .map(|dir| format!("{projects}{dir}/root.md"));
    let project = match project {
        Some(root) => root,
        None => {
            let add = Edit::AddProject {
                name: name.clone(),
                body: String::new(),
            };
            let (created, _) = create(&add, None, ledger, paths)?;
            let root = created[0].0.clone();
            files.extend(created);
            root
        }
    };
    let dir = project.trim_end_matches("root.md");
    let task = paths
        .iter()
        .filter_map(|path| path.strip_prefix(dir).map(|rest| (path, rest)))
        .find(|(_, rest)| {
            !rest.contains('/')
                && rest
                    .split_once('.')
                    .is_some_and(|(_, file)| file == format!("task-{name}.md"))
        })
        .map(|(path, _)| path.clone());
    let (task, text) = match task {
        Some(path) => {
            let text = task_text(&path).context("read the scaffold task")?;
            (path, text)
        }
        None => {
            let add = Edit::AddTask {
                name: name.clone(),
                body: format!("{DOC_REFERENCES}\n1. {cite}\n"),
            };
            let (created, _) = create(&add, Some(std::path::Path::new(&project)), ledger, paths)?;
            created
                .into_iter()
                .next()
                .map(|(path, bytes)| (path, String::from_utf8_lossy(&bytes).into_owned()))
                .context("no task file")?
        }
    };
    let (text, step) = append_step(&text, title, body, ledger, paths, repo_steps)?;
    files.push((task, text.into_bytes()));
    Ok((files, step))
}

/// The heading line of a task's trailing reference list.
const DOC_REFERENCES: &str = super::spec_refs::DOC_REFERENCES;

/// Line where a task file's trailing `## References` starts, e.g. after the last step.
fn references_start(doc: &str) -> Option<usize> {
    let lines = doc.lines().map(str::to_owned).collect::<Vec<_>>();
    super::workflow::task_references_line(&lines)
}

/// Byte offset of the task's trailing `## References` line, e.g.
/// "## [ ]a1b2c3 上传\n## References\n" -> Some(20); no reference list -> None.
fn references_offset(doc: &str) -> Option<usize> {
    references_start(doc).map(|line| line_offset(doc, line))
}

/// Byte offset of a line start, e.g. ("a\nb\n", 1) -> 2; past the end -> text length.
fn line_offset(text: &str, line: usize) -> usize {
    text.split_inclusive('\n').take(line).map(str::len).sum()
}

/// Files a create edit writes: (repository-relative path, bytes), e.g. one new task file.
pub type SpecFiles = Vec<(String, Vec<u8>)>;

/// Files to create for a new repository spec, project or task, and the new node's ID.
///
/// `paths` are the spec branch's files (repository-relative); `parent` is the repository-relative
/// document of the target node: none for Init, the repository root.md for AddProject, the project
/// root.md for AddTask. Example: AddTask { name: "retry" } under `gsdv-spec/ps/a1b2.p/root.md`
/// -> ([("gsdv-spec/ps/a1b2.p/c3d4.task-retry.md", body)], "c3d4").
pub fn create(
    change: &Edit,
    parent: Option<&std::path::Path>,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<(SpecFiles, String)> {
    use super::workflow::{
        GSDV_SPEC_DIR, WORKFLOW_PROJECTS_DIR, is_repo_root_path, new_workflow_project_dir,
        new_workflow_root_file, new_workflow_task_file,
    };
    let spec = format!("{GSDV_SPEC_DIR}/");
    match change {
        Edit::Init { body } => {
            let rooted = paths.iter().any(|path| {
                path.strip_prefix(&spec).is_some_and(|name| {
                    !name.contains('/')
                        && (name == "root.md" || is_repo_root_path(std::path::Path::new(name)))
                })
            });
            if rooted {
                bail!("this repository already has a spec root; edit it through its N");
            }
            lint(body, ledger, paths, Lint::Document)?;
            no_standing(body)?;
            no_branch_line("", body)?;
            let root = new_workflow_root_file();
            let id = root.trim_end_matches(".root.md").to_owned();
            Ok((
                vec![(format!("{spec}{root}"), body.clone().into_bytes())],
                id,
            ))
        }
        Edit::AddProject { name, body } => {
            let projects = format!("{spec}{WORKFLOW_PROJECTS_DIR}/");
            let existing = paths
                .iter()
                .filter_map(|path| path.strip_prefix(&projects)?.strip_suffix("/root.md"))
                .filter(|dir| !dir.contains('/'))
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let dir = new_workflow_project_dir(&existing, name).map_err(anyhow::Error::msg)?;
            lint(body, ledger, paths, Lint::Document)?;
            no_standing(body)?;
            no_branch_line("", body)?;
            let id = dir.split('.').next().unwrap_or_default().to_owned();
            Ok((
                vec![(
                    format!("{projects}{dir}/root.md"),
                    body.clone().into_bytes(),
                )],
                id,
            ))
        }
        Edit::AddTask { name, body } => {
            let project = parent
                .and_then(std::path::Path::parent)
                .and_then(std::path::Path::to_str)
                .context("add-task needs a project")?;
            let prefix = format!("{project}/");
            let existing = paths
                .iter()
                .filter_map(|path| path.strip_prefix(&prefix))
                .filter(|name| !name.contains('/') && name.ends_with(".md") && *name != "root.md")
                .map(str::to_owned)
                .collect::<Vec<_>>();
            let file = new_workflow_task_file(&existing, name).map_err(anyhow::Error::msg)?;
            // A task body has no steps yet: step IDs are generated by add-step.
            lint(body, ledger, paths, Lint::Document)?;
            no_standing(body)?;
            no_branch_line("", body)?;
            let id = file.split('.').next().unwrap_or_default().to_owned();
            Ok((
                vec![(format!("{prefix}{file}"), body.clone().into_bytes())],
                id,
            ))
        }
        Edit::Replace { .. }
        | Edit::AddStep { .. }
        | Edit::Fact { .. }
        | Edit::DropFacts { .. }
        | Edit::Drop
        | Edit::Docs
        | Edit::Scaffold { .. } => bail!("not a create edit"),
    }
}

/// Apply a complete scoped edit, e.g. step `marjie` replaces one sentence in its body.
/// `repo_steps` are the step IDs already used anywhere in the node's repository: a new step's
/// ID is unique in the repository (design 0.2).
/// Example: AddStep "导出" into task t001 -> the task text with `## [ ]a1b2c3 导出`, "a1b2c3".
pub fn edit(
    doc: &str,
    node: &super::nmk_model::NmkRequirement,
    change: &Edit,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
    repo_steps: &std::collections::BTreeSet<String>,
) -> Result<(String, String, bool)> {
    use super::data::WorkflowAgentTargetKind::{Step, Task};
    let id = node.id.rsplit('-').next().unwrap_or(&node.id);
    match change {
        Edit::AddStep { title, body } => {
            if node.kind != Task {
                bail!("add-step requires a task and a one-line title");
            }
            let (next, step) = append_step(doc, title, body, ledger, paths, repo_steps)?;
            Ok((next, step, false))
        }
        Edit::Drop if node.kind == Step => Ok((drop_step(doc, id)?, id.to_owned(), false)),
        Edit::Fact { line } => Ok((
            put_fact(doc, node, line, ledger, paths)?.text,
            id.to_owned(),
            false,
        )),
        Edit::DropFacts { keys } => {
            let own = own_range(doc, node).context("the step is not in its document")?;
            let next = super::nmk_fact::without(doc, own, keys).map_err(anyhow::Error::msg)?;
            Ok((next, id.to_owned(), false))
        }
        Edit::Init { .. }
        | Edit::AddProject { .. }
        | Edit::AddTask { .. }
        | Edit::Drop
        | Edit::Docs
        | Edit::Scaffold { .. } => {
            bail!("this edit writes files; it does not change one document")
        }
        Edit::Replace { old, new } => {
            let (next, id, unticked) = replace(doc, node, id, old, new, ledger, paths)?;
            // Standing facts have one writer, gsdv (`gsdv nmk fact`).
            if super::nmk_fact::standing_lines(doc) != super::nmk_fact::standing_lines(&next) {
                bail!("{STANDING_REFUSAL}");
            }
            // The target branch has one owner too, gsdv (`gsdv nmk branch`).
            no_branch_line(doc, &next)?;
            Ok((next, id, unticked))
        }
    }
}

/// A Replace of [`edit`] on node `id`: the fragment found once in the node's own text, checked
/// and swapped. Example: step `marjie` replaces one sentence of its body.
fn replace(
    doc: &str,
    node: &super::nmk_model::NmkRequirement,
    id: &str,
    old: &str,
    new: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<(String, String, bool)> {
    use super::data::WorkflowAgentTargetKind::{Step, Task};
    // A step N renames its own step (O-36): the fragment starts with the heading line.
    if node.kind == Step && old.starts_with(STEP_MARK) {
        return rename_step(doc, id, old, new, ledger, paths);
    }
    if old.is_empty() {
        if doc.is_empty() && node.kind == super::data::WorkflowAgentTargetKind::Repo {
            lint(new, ledger, paths, Lint::Document)?;
            return Ok((new.to_owned(), id.to_owned(), false));
        }
        // A task without a reference list gets one appended at the end of its file.
        if node.kind == Task
            && references_start(doc).is_none()
            && new.lines().next().map(str::trim_end) == Some(super::spec_refs::DOC_REFERENCES)
        {
            let (_, entries) = new.split_once('\n').unwrap_or((new, ""));
            lint(entries, ledger, paths, Lint::Section)?;
            let next = format!("{}\n\n{}\n", doc.trim_end(), new.trim_end());
            return Ok((next, id.to_owned(), false));
        }
        bail!("the old fragment must contain text");
    }
    // A task owns its introduction and its trailing `## References`, a step its body; only
    // step headings and that `## References` bound them (design 0.1, see `node_end`).
    let candidates = match node.kind {
        Step => vec![step_body(doc, id).context("step not found")?],
        Task => task_text(doc),
        _ => vec![doc],
    };
    let found = candidates
        .iter()
        .map(|scope| scope.match_indices(old).count())
        .sum::<usize>();
    if found != 1 {
        // A node boundary is never inside a node's text: say which one instead of a bare
        // count (O-36). Plain headings like `## 验收范围` are text and get no hint.
        if found == 0
            && old
                .lines()
                .any(|line| line.trim_start().starts_with(STEP_MARK))
        {
            bail!(
                "fragment appears 0 times in this node: step 标题行（`## [ ]<id> 标题`）是节点边界，不属于本节点的正文。正确写法：old 与 new 都去掉 step 标题行，只写正文片段（普通标题如 `## 验收范围` 属于所在节点，可以带上）；step 的标题由那个 step 的 N 改，old 与 new 的第一行都是完整的标题行"
            );
        }
        let references = old
            .lines()
            .skip(usize::from(node.kind == Task))
            .any(|line| line.trim_end() == DOC_REFERENCES);
        if found == 0 && references {
            bail!(
                "fragment appears 0 times in this node: `{DOC_REFERENCES}` 是 task 文件尾引用列表的标题行，只归 task 的 N：片段要么 old 与 new 都以它开头，要么都不带（只改引用条目）"
            );
        }
        bail!("fragment appears {found} times in this node; expected exactly once");
    }
    let scope = candidates
        .into_iter()
        .find(|scope| scope.contains(old))
        .expect("exactly one match");
    let matches = scope.match_indices(old).collect::<Vec<_>>();
    let at = matches[0].0;
    // A new node boundary in a step or task would cut the node short. A task fragment may
    // keep its `## References` heading on both sides (O-28): it stays the first line of
    // the trailing list, only the entries below it change.
    let rules = match node.kind {
        Step | Task => Lint::Section,
        _ => Lint::Document,
    };
    let heading = |text: &str| text.lines().next().map(str::trim_end) == Some(DOC_REFERENCES);
    let mut checked = new;
    if node.kind == Task && (heading(old) || heading(new)) {
        if heading(old) != heading(new) {
            bail!(
                "task 的 `{DOC_REFERENCES}` 标题行要么 old 与 new 都以它开头，要么都不带（只替换引用条目）"
            );
        }
        checked = new.split_once('\n').map_or("", |(_, rest)| rest);
    }
    lint(checked, ledger, paths, rules)?;
    let replaced = format!("{}{}{}", &scope[..at], new, &scope[at + old.len()..]);
    let start = scope.as_ptr() as usize - doc.as_ptr() as usize;
    let range = start..start + scope.len();
    let (next, unticked) = if node.kind == Step {
        put_step_body(doc, range, &replaced, Some((ledger, paths)))?
    } else {
        let (before, after) = (&doc[..range.start], &doc[range.end..]);
        (format!("{before}{replaced}{after}"), false)
    };
    if matches!(node.kind, Step | Task) && !same_boundaries(doc, &next) {
        bail!(
            "the edit would remove or create a node boundary (a step heading or the task's `{DOC_REFERENCES}`): keep the line break before the next heading"
        );
    }
    Ok((next, id.to_owned(), unticked))
}

/// The ledger IDs and repository paths an agent's text must not name (see [`lint`]).
type AgentRules<'a> = (
    &'a std::collections::BTreeSet<String>,
    &'a std::collections::BTreeSet<String>,
);

/// Put `next` in place of the step body at `range` of `doc`: new cases get their IDs, and a
/// ticked step whose cases `next` changed is unticked (it has to be verified again). The one
/// way a step's body is written, by `spec edit` and by the user's editor (`rules` None: the
/// user's text is not linted). Example: "## [x]a1b2c3 x\n…\n#### 导出 case\n" with
/// "#### 导入 case" added -> ("## [ ]a1b2c3 x\n…#### 导入 case {#k3f9}…", true); only the
/// prose changed -> (…, false), still ticked.
pub(crate) fn put_step_body(
    doc: &str,
    range: std::ops::Range<usize>,
    next: &str,
    rules: Option<AgentRules<'_>>,
) -> Result<(String, bool)> {
    let previous = &doc[range.clone()];
    let body = assign_cases(next, previous, rules)?;
    let (before, after) = (&doc[..range.start], &doc[range.end..]);
    let mut text = format!("{before}{body}{after}");
    let header = before
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(0, |at| at + 1);
    let unticked = verification_body(previous) != verification_body(next)
        && STEP_DONE
            .iter()
            .any(|mark| text[header..].starts_with(mark));
    if unticked {
        text.replace_range(header + 4..header + 5, " ");
    }
    Ok((text, unticked))
}

/// Replace a fragment of a step that starts with the step's heading line: the step N changes
/// its title (and optionally the body right below it). The `## [ ]id` mark is gsdv's: id and
/// checkbox stay as they are (O-36).
/// Example: old "## [ ]b1fdd2 配置" -> new "## [ ]b1fdd2 配置与版本" renames step b1fdd2.
fn rename_step(
    doc: &str,
    id: &str,
    old: &str,
    new: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<(String, String, bool)> {
    let body = step_body(doc, id).context("step not found")?;
    let body_start = body.as_ptr() as usize - doc.as_ptr() as usize;
    let body_end = body_start + body.len();
    let header_start = doc[..body_start]
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(0, |at| at + 1);
    // "## [ ]b1fdd2": checkbox and ID, then a space and the title.
    let mark = &doc[header_start..header_start + STEP_OPEN.len() + id.len()];
    let keeps_mark = |text: &str| {
        text.strip_prefix(mark)
            .and_then(|rest| rest.strip_prefix(' '))
            .is_some_and(|rest| !rest.lines().next().unwrap_or_default().trim().is_empty())
    };
    if !keeps_mark(old) || !keeps_mark(new) {
        bail!(
            "step {id} 的标题行在 old 与 new 里都必须以 `{mark} ` 开头、后面跟标题：只改标题文字（ID 与勾选框归 gsdv）。只改正文时片段不带标题行"
        );
    }
    let scope = &doc[header_start..body_end];
    let found = scope.matches(old).count();
    if found != 1 {
        bail!(
            "fragment appears {found} times in step {id} (heading included): 标题行要和文档里一字不差"
        );
    }
    let replaced = scope.replacen(old, new, 1);
    let title_end = replaced.find('\n').map_or(replaced.len(), |at| at + 1);
    let (title, rest) = replaced.split_at(title_end);
    lint(&title[mark.len()..], ledger, paths, Lint::Section)?;
    let added = new.split_once('\n').map_or("", |(_, rest)| rest);
    lint(added, ledger, paths, Lint::Section)?;
    let titled = format!("{}{title}{}", &doc[..header_start], &doc[body_start..]);
    let start = header_start + title.len();
    let range = start..start + body.len();
    let (next, unticked) = put_step_body(&titled, range, rest, Some((ledger, paths)))?;
    if !same_boundaries(doc, &next) {
        bail!(
            "the edit would remove or create a node boundary (a step heading or the task's `{DOC_REFERENCES}`): keep the line break before the next heading"
        );
    }
    Ok((next, id.to_owned(), unticked))
}

/// Which rules a new fragment must follow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lint {
    /// A whole document: no generated step headings.
    Document,
    /// A step or task body: no node boundary (step heading or `## References`); other headings
    /// are fine.
    Section,
    /// A line of a verification section: also no test implementation detail (repository paths).
    Verification,
}

/// Check new text for active ledger IDs, node boundaries, and test implementation detail.
/// Example: "see c84." -> rejected; "## [ ]a1b2c3 x" -> rejected; "## References" in a step
/// -> rejected; "## 背景" in a step -> fine (a plain section of that step).
fn lint(
    fragment: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
    rules: Lint,
) -> Result<()> {
    let verification = rules == Lint::Verification;
    for (line_no, line) in fragment.lines().enumerate() {
        let line = line.trim_start();
        if line.starts_with(STEP_MARK)
            || (rules != Lint::Document && line.trim_end() == DOC_REFERENCES)
        {
            bail!(
                "line {} adds or changes a node boundary (a step heading or the task's `{DOC_REFERENCES}`); other headings are body text",
                line_no + 1
            );
        }
        // IDs like c84 or k3 count as words even next to `.`, `/` or `-`.
        let words = line.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'));
        if let Some(term) = words
            .filter(|term| !term.is_empty())
            .find(|term| ledger.contains(*term))
        {
            bail!("line {} contains NMK ledger ID {term}", line_no + 1);
        }
        // Paths keep their punctuation, e.g. `src/a.rs`.
        let tokens = line
            .split(|ch: char| ch.is_whitespace() || "`'\"()[]<>,;:（），、：；".contains(ch))
            .map(|token| token.trim_end_matches(['.', '。']));
        if verification
            && tokens
                .filter(|token| !token.is_empty())
                .any(|token| paths.contains(token))
        {
            bail!(
                "line {} names a repository path: a case says what is observed, not how it is tested",
                line_no + 1
            );
        }
        if verification && (line.starts_with("```") || line.starts_with("~~~")) {
            bail!(
                "line {} contains a code fence in the verification section",
                line_no + 1
            );
        }
    }
    Ok(())
}

/// An existing verification section without its heading, e.g. the case descriptions; it ends at
/// the next heading of level 1 to 3. Example: "### 需要验证如下\n#### a case\n## 附录\nx"
/// -> ["#### a case"].
fn verification_body(body: &str) -> Vec<&str> {
    body.lines()
        .skip_while(|line| {
            line.strip_prefix("### ")
                .is_none_or(|title| title.trim() != VERIFICATION_TITLE)
        })
        .skip(1)
        .take_while(|line| !closes_cases(line))
        .collect()
}

/// Fill generated IDs on new case headings and preserve IDs already present in the old body;
/// with `rules` new verification lines are linted as an agent's. A malformed section is refused
/// ([`read_cases`], lines counted in `body`). Example: "#### 导出 case" -> "#### 导出 case
/// {#k3f9}".
fn assign_cases(body: &str, previous: &str, rules: Option<AgentRules<'_>>) -> Result<String> {
    let mut current = false;
    let mut added = String::new();
    let mut used = std::collections::BTreeSet::new();
    // Lines already in the old section are not linted again; only new text must comply.
    let old_lines = verification_body(previous);
    for line in body.split_inclusive('\n') {
        if closes_cases(line) {
            current = line
                .strip_prefix("### ")
                .is_some_and(|title| title.trim() == VERIFICATION_TITLE);
        }
        if !current {
            added.push_str(line);
            continue;
        }
        if let Some((ledger, paths)) = rules
            && !old_lines.contains(&line.trim_end_matches(['\n', '\r']))
        {
            lint(line, ledger, paths, Lint::Verification)?;
        }
        let Some(title) = line.trim_end().strip_prefix("#### ") else {
            added.push_str(line);
            continue;
        };
        if let Some(id) = title
            .rsplit_once(" {#")
            .and_then(|(_, id)| id.strip_suffix('}'))
        {
            if !previous.contains(&format!("{{#{id}}}")) || !used.insert(id.to_owned()) {
                bail!("case IDs are assigned by gsdv");
            }
            added.push_str(line);
            continue;
        }
        let id = loop {
            let id = format!("{:04x}", rand::random::<u16>());
            if !previous.contains(&format!("{{#{id}}}")) && used.insert(id.clone()) {
                break id;
            }
        };
        added.push_str(&with_marker(line, &id));
    }
    read_cases(&added, 0)?;
    Ok(added)
}

/// Toggle the step heading's generated checkbox, e.g. `## [ ]marjie` becomes checked.
pub fn tick(text: &str, step: &str) -> Option<String> {
    let body = step_body(text, step)?;
    let body_start = body.as_ptr() as usize - text.as_ptr() as usize;
    let header_start = text[..body_start]
        .trim_end_matches('\n')
        .rfind('\n')
        .map_or(0, |at| at + 1);
    if !text[header_start..body_start].starts_with(STEP_OPEN) {
        return None;
    }
    let mut next = text.to_owned();
    next.replace_range(header_start + 4..header_start + 5, "x");
    Some(next)
}
