//! Stable case names from a step's verification section.

use super::workflow::{is_step_heading, step_heading_id};
use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

/// Title of a step's verification section (`### 需要验证如下`).
pub const VERIFICATION_TITLE: &str = "需要验证如下";
/// Title prefix of a benchmark case, e.g. `benchmark 启动 case 需要达到 200ms`.
const BENCHMARK_PREFIX: &str = "benchmark ";
/// Title prefix of a 实测 case: no Suite script, the K verifies it by operating the running
/// system and reports the verdict, e.g. `实测 打开与重开 case`. A separator follows it.
const REPORTED_PREFIX: &str = "实测";
/// Separators after [`REPORTED_PREFIX`]: an ASCII or a full-width space, so `实测数据统计 case`
/// stays an ordinary case.
const REPORTED_SEPARATORS: [char; 2] = [' ', '\u{3000}'];
/// Separator between a benchmark case and its target.
const TARGET_SEPARATOR: &str = " 需要达到 ";
/// Title suffix of every case.
const CASE_SUFFIX: &str = " case";
/// Heading of a step whose checkbox is open.
pub const STEP_OPEN: &str = "## [ ]";
/// Headings of a step whose checkbox is ticked.
const STEP_DONE: [&str; 2] = ["## [x]", "## [X]"];
/// Prefix of every step-heading-like line, valid or malformed, e.g. `## [ ]a1b2c3 上传`. New text
/// never carries one: only gsdv writes step headings.
const STEP_MARK: &str = "## [";
/// Prefix of the Suite contract's make targets, e.g. `nmk-run`; cases never name them.
const TARGET_PREFIX: &str = "nmk-";

/// A case committed in the step document, e.g. `marjie/k3f9`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Catalog case name, e.g. `marjie/k3f9`.
    pub name: String,
    /// Heading title without its ID, e.g. `实测 导出 case`.
    pub title: String,
    /// Verbatim performance target when this is a benchmark.
    pub target: Option<String>,
    /// A 实测 case: the verdict the K reports with `result --case` judges it, not a Suite.
    pub reported: bool,
    /// SHA-256 (hex) of the case's title and body as committed; a K's verdict records it, so a
    /// case edited after the K verified it is told apart, e.g. "9f2c…".
    pub fingerprint: String,
}

/// Whether a case title (without its ID) names a 实测 case: `实测`, then an ASCII or a
/// full-width space. Example: "实测 重开 case" -> true; "实测\u{3000}重开 case" -> true;
/// "实测数据统计 case" -> false.
pub fn reported_title(title: &str) -> bool {
    title
        .strip_prefix(REPORTED_PREFIX)
        .and_then(|rest| rest.chars().next())
        .is_some_and(|separator| REPORTED_SEPARATORS.contains(&separator))
}

/// Fingerprint of one case: SHA-256 (hex) of its title and its trimmed body lines.
/// Example: ("实测 重开 case", ["关闭后再次打开。"]) -> 64 hex digits; another body -> others.
fn fingerprint(title: &str, body: &[&str]) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(title.as_bytes());
    hasher.update(b"\n");
    hasher.update(body.join("\n").trim().as_bytes());
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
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
fn task_text(doc: &str) -> Vec<&str> {
    let intro = &doc[..node_end(doc, 0)];
    std::iter::once(intro)
        .chain(references_offset(doc).map(|at| &doc[at..]))
        .collect()
}

/// Whether two versions of a task document have the same node boundaries: the same step IDs in
/// the same order, and a trailing `## References` on both sides or on neither.
/// Example: ("## [ ]a1b2c3 x\n", "## [ ]a1b2c3 y\n") -> true; ("a\n## [ ]a1b2c3 x\n",
/// "a## [ ]a1b2c3 x\n") -> false (text glued onto the heading line).
fn same_boundaries(before: &str, after: &str) -> bool {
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

/// Read the declared cases from committed Markdown, e.g. heading `case {#k3f9}`
/// in step `marjie` -> case `marjie/k3f9`; `实测 重开 case {#op01}` -> a reported case.
/// A case's body is every line under its heading up to the next heading of level 1 to 4; a heading
/// of level 1 to 3 (e.g. `## 附录` in the step) ends the verification section.
pub fn cases(text: &str, step: &str) -> Result<Vec<Case>> {
    let body = step_body(text, step).context("step not found")?;
    let mut verification = false;
    let mut seen = false;
    let mut all = BTreeMap::new();
    // Each case's title and body lines by ID, for its fingerprint.
    let mut texts: BTreeMap<&str, (&str, Vec<&str>)> = BTreeMap::new();
    // The case the next plain line belongs to.
    let mut current = None;
    for line in body.lines() {
        if closes_cases(line) {
            current = None;
            verification = line
                .strip_prefix("### ")
                .is_some_and(|title| title.trim() == VERIFICATION_TITLE);
            if verification && std::mem::replace(&mut seen, true) {
                bail!("step {step} has more than one verification section");
            }
        }
        if verification && let Some(title) = line.strip_prefix("#### ") {
            let (title, id) = title
                .trim()
                .strip_suffix('}')
                .and_then(|heading| heading.rsplit_once(" {#"))
                .context("case heading needs a stable case ID")?;
            if id.len() != 4
                || !id
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
            {
                bail!("invalid case ID {id}");
            }
            let target = if title.starts_with(BENCHMARK_PREFIX) {
                let (title, target) = title
                    .split_once(TARGET_SEPARATOR)
                    .context("benchmark needs a target")?;
                if !title.ends_with(CASE_SUFFIX) || target.trim().is_empty() {
                    bail!("invalid benchmark case title: {title}");
                }
                Some(target.to_owned())
            } else if title.ends_with(CASE_SUFFIX) {
                None
            } else {
                bail!("invalid case title: {title}");
            };
            let name = format!("{step}/{id}");
            let reported = reported_title(title);
            if all
                .insert(
                    id,
                    Case {
                        name,
                        title: title.trim().to_owned(),
                        target,
                        reported,
                        fingerprint: String::new(),
                    },
                )
                .is_some()
            {
                bail!("duplicate case ID {id}");
            }
            texts.insert(id, (title, Vec::new()));
            current = Some(id);
        } else if let Some(id) = current
            && let Some((_, lines)) = texts.get_mut(id)
        {
            lines.push(line);
        }
    }
    for (id, case) in &mut all {
        if let Some((title, lines)) = texts.get(id) {
            case.fingerprint = fingerprint(title, lines);
        }
    }
    Ok(all.into_values().collect())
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
            let heading = heading.trim();
            let title = heading
                .strip_suffix('}')
                .and_then(|rest| rest.rsplit_once(" {#"))
                .map_or(heading, |(title, _)| title);
            titles.push(title.trim().to_owned());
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
    /// Replace one unambiguous fragment within an N's own node.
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
    /// Write the first root.md of a repository without a spec (workspace N).
    Init {
        /// root.md body.
        body: String,
    },
    /// Create a project in a repository's spec (workspace N).
    AddProject {
        /// Project name, e.g. `upload`.
        name: String,
        /// Project root.md body.
        body: String,
    },
    /// Create a task in a project (workspace N).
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
    /// Delete the node: a step from its task, a task file, a project directory.
    Drop,
    /// A step in a repository for a coordination node (workspace N): gsdv writes the root,
    /// project and task it needs, one line each pointing at the coordination node.
    Scaffold {
        /// New step title.
        title: String,
        /// New step body.
        body: String,
        /// The coordination node every scaffold line points at, e.g. "ledger-core#2w35/tzqw".
        see: String,
        /// Project and task name, the coordination node's own, e.g. "reconcile".
        name: String,
        /// The coordination node's intent, copied into the task, e.g. Some("core-move").
        intent: Option<String>,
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
            Self::Drop => "drop",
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

/// End of a node's own text in its document, where its standing sections live: a task's
/// introduction (up to its first step or `## References`), a root file up to its trailing
/// `## References`. Example: ("引言\n## [ ]a1b2c3 x\n", Task) -> 7.
pub fn own_end(doc: &str, kind: super::data::WorkflowAgentTargetKind) -> usize {
    match kind {
        super::data::WorkflowAgentTargetKind::Task => node_end(doc, 0),
        _ => references_offset(doc).unwrap_or(doc.len()),
    }
}

/// Write one standing fact into a task, project or repository document (see
/// [`super::nmk_fact::place`]), the line checked like any section text.
/// Example: a task intro without `## 测试环境` + "测试机：lab-b" -> the section appended to the
/// intro with "- 测试机：lab-b"; "见 c84" -> Err (ledger ID).
pub fn put_fact(
    doc: &str,
    node: &super::nmk_model::NmkRequirement,
    line: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<super::nmk_fact::Placed> {
    if node.kind == super::data::WorkflowAgentTargetKind::Step {
        bail!("a standing fact belongs to a task, project or repository");
    }
    if line.trim().is_empty() || line.contains('\n') {
        bail!("a fact is one line");
    }
    lint(line, ledger, paths, Lint::Section)?;
    Ok(super::nmk_fact::place(doc, own_end(doc, node.kind), line))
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
const STANDING_REFUSAL: &str = "`## 测试环境` / `## 约定` 只由 gsdv 写：一条事实一行，用 `gsdv nmk fact \"用户的原话\" --scope task|project|repo`，gsdv 写进那一级并立即告诉在做的 K";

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
    let step = loop {
        let candidate = format!("{:06x}", rand::random::<u32>() & 0x00ff_ffff);
        if !doc.contains(&candidate) && !repo_steps.contains(&candidate) {
            break candidate;
        }
    };
    let body = assign_cases(body, "", ledger, paths)?;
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
/// repository's root file when it has none, the project and task named `name` when missing
/// (one line `见 <see>。` each, the task also `意图：`), and the step appended to that task.
/// `read` gives the current text of an existing task file. Example: an empty tree, see
/// "core#2w35/tzqw", name "reconcile" -> [root.md "见 core#2w35/tzqw。", ps/xxxx.reconcile/root.md,
/// ps/xxxx.reconcile/yyyy.task-reconcile.md with the step], "a1b2c3".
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
        see,
        name,
        intent,
    } = edit
    else {
        bail!("not a scaffold edit");
    };
    let line = format!("见 {see}。\n");
    let spec = format!("{GSDV_SPEC_DIR}/");
    let mut files = SpecFiles::new();
    let rooted = paths.iter().any(|path| {
        path.strip_prefix(&spec).is_some_and(|rest| {
            !rest.contains('/')
                && (rest == "root.md" || is_repo_root_path(std::path::Path::new(rest)))
        })
    });
    if !rooted {
        let (root, _) = create(&Edit::Init { body: line.clone() }, None, ledger, paths)?;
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
                body: line.clone(),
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
            let intent = intent
                .as_ref()
                .map(|intent| format!("意图：{intent}\n"))
                .unwrap_or_default();
            let add = Edit::AddTask {
                name: name.clone(),
                body: format!("{line}{intent}"),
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
            let id = file.split('.').next().unwrap_or_default().to_owned();
            Ok((
                vec![(format!("{prefix}{file}"), body.clone().into_bytes())],
                id,
            ))
        }
        Edit::Replace { .. }
        | Edit::AddStep { .. }
        | Edit::Fact { .. }
        | Edit::Drop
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
        Edit::Init { .. }
        | Edit::AddProject { .. }
        | Edit::AddTask { .. }
        | Edit::Drop
        | Edit::Scaffold { .. } => {
            bail!("this edit writes files; it does not change one document")
        }
        Edit::Replace { old, new } => {
            let (next, id, unticked) = replace(doc, node, id, old, new, ledger, paths)?;
            // Standing facts have one writer, gsdv (`gsdv nmk fact`).
            if super::nmk_fact::standing_lines(doc) != super::nmk_fact::standing_lines(&next) {
                bail!("{STANDING_REFUSAL}");
            }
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
    let replacement = if node.kind == Step {
        assign_cases(&replaced, scope, ledger, paths)?
    } else {
        replaced
    };
    let scope_start = scope.as_ptr() as usize - doc.as_ptr() as usize;
    let mut next = format!(
        "{}{}{}",
        &doc[..scope_start],
        replacement,
        &doc[scope_start + scope.len()..]
    );
    if matches!(node.kind, Step | Task) && !same_boundaries(doc, &next) {
        bail!(
            "the edit would remove or create a node boundary (a step heading or the task's `{DOC_REFERENCES}`): keep the line break before the next heading"
        );
    }
    let changed_cases =
        node.kind == Step && verification_body(scope) != verification_body(&replacement);
    let mut unticked = false;
    if changed_cases {
        let header_start = doc[..scope_start]
            .trim_end_matches('\n')
            .rfind('\n')
            .map_or(0, |at| at + 1);
        unticked = STEP_DONE
            .iter()
            .any(|mark| doc[header_start..scope_start].starts_with(mark));
        if unticked {
            next.replace_range(header_start + 4..header_start + 5, " ");
        }
    }
    Ok((next, id.to_owned(), unticked))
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
    let assigned = assign_cases(rest, body, ledger, paths)?;
    let mut next = format!(
        "{}{title}{assigned}{}",
        &doc[..header_start],
        &doc[body_end..]
    );
    if !same_boundaries(doc, &next) {
        bail!(
            "the edit would remove or create a node boundary (a step heading or the task's `{DOC_REFERENCES}`): keep the line break before the next heading"
        );
    }
    let ticked = STEP_DONE.iter().any(|done| mark.starts_with(done));
    let unticked = ticked && verification_body(body) != verification_body(&assigned);
    if unticked {
        next.replace_range(header_start + 4..header_start + 5, " ");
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
    /// A line of a verification section: also no Suite implementation detail.
    Verification,
}

/// Check new text for active ledger IDs, node boundaries, and Suite implementation detail.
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
        // Paths and make targets keep their punctuation, e.g. `src/a.rs` or nmk-run.
        let tokens = line
            .split(|ch: char| ch.is_whitespace() || "`'\"()[]<>,;:（），、：；".contains(ch))
            .map(|token| token.trim_end_matches(['.', '。']));
        if verification
            && tokens
                .filter(|token| !token.is_empty())
                .any(|token| paths.contains(token) || token.starts_with(TARGET_PREFIX))
        {
            bail!("line {} describes Suite implementation", line_no + 1);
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

/// Fill generated IDs on new case headings and preserve IDs already present in the old body.
fn assign_cases(
    body: &str,
    previous: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<String> {
    let mut current = false;
    let mut seen = false;
    let mut added = String::new();
    let mut used = std::collections::BTreeSet::new();
    // Lines already in the old section are not linted again; only new text must comply.
    let old_lines = verification_body(previous);
    for line in body.split_inclusive('\n') {
        if closes_cases(line) {
            current = line
                .strip_prefix("### ")
                .is_some_and(|title| title.trim() == VERIFICATION_TITLE);
            if current && std::mem::replace(&mut seen, true) {
                bail!("step already has a verification section");
            }
        }
        if !current {
            added.push_str(line);
            continue;
        }
        if !old_lines.contains(&line.trim_end_matches(['\n', '\r'])) {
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
        added.push_str(line.trim_end());
        added.push_str(&format!(" {{#{id}}}"));
        if line.ends_with('\n') {
            added.push('\n');
        }
    }
    let wrapped = format!("{STEP_OPEN}spec00 example\n{added}");
    cases(&wrapped, "spec00")?;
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
