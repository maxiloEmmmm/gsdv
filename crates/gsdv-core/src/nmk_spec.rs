//! Stable case names from a step's verification section.

use anyhow::{Context, Result, bail};
use std::collections::BTreeMap;

/// Title of a step's verification section (`### 需要验证如下`).
pub const VERIFICATION_TITLE: &str = "需要验证如下";
/// Title prefix of a benchmark case, e.g. `benchmark 启动 case 需要达到 200ms`.
const BENCHMARK_PREFIX: &str = "benchmark ";
/// Separator between a benchmark case and its target.
const TARGET_SEPARATOR: &str = " 需要达到 ";
/// Title suffix of every case.
const CASE_SUFFIX: &str = " case";
/// Heading of a step whose checkbox is open.
pub const STEP_OPEN: &str = "## [ ]";
/// Headings of a step whose checkbox is ticked.
const STEP_DONE: [&str; 2] = ["## [x]", "## [X]"];
/// Any level-2 heading; it ends a step body.
const SECTION: &str = "## ";

/// A case committed in the step document, e.g. `marjie/k3f9`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Case {
    /// Fully qualified QA Feature name.
    pub feature: String,
    /// Verbatim performance target when this is a benchmark.
    pub target: Option<String>,
}

impl Case {
    /// Suite category that must run this case, e.g. a target -> Benchmark.
    pub fn kind(&self) -> super::nmk_qa::SuiteKind {
        if self.target.is_some() {
            super::nmk_qa::SuiteKind::Benchmark
        } else {
            super::nmk_qa::SuiteKind::Business
        }
    }
}

/// A step's body in a task document: after its heading, up to the next level-2 heading.
/// Example: "## [ ]aaaaaa 标题\n正文\n## [x]bbbbbb 下一个" + "aaaaaa" -> Some("正文\n").
pub fn step_body<'a>(text: &'a str, step: &str) -> Option<&'a str> {
    let mut start = None;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let heading = line.starts_with(SECTION);
        if let Some(begin) = start
            && heading
        {
            return Some(&text[begin..offset]);
        }
        if heading && start.is_none() {
            let id = std::iter::once(STEP_OPEN)
                .chain(STEP_DONE)
                .find_map(|mark| line.strip_prefix(mark));
            if id.is_some_and(|id| id.starts_with(step)) {
                start = Some(offset + line.len());
            }
        }
        offset += line.len();
    }
    start.map(|begin| &text[begin..])
}

/// Read the declared cases from committed Markdown, e.g. heading `case {#k3f9}`
/// in step `marjie` -> Feature `marjie/k3f9`.
pub fn cases(text: &str, step: &str) -> Result<Vec<Case>> {
    let body = step_body(text, step).context("step not found")?;
    let mut verification = false;
    let mut seen = false;
    let mut all = BTreeMap::new();
    for line in body.lines() {
        if let Some(title) = line.strip_prefix("### ") {
            verification = title.trim() == VERIFICATION_TITLE;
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
            let feature = format!("{step}/{id}");
            if all.insert(id, Case { feature, target }).is_some() {
                bail!("duplicate case ID {id}");
            }
        }
    }
    Ok(all.into_values().collect())
}

/// A scoped request to update a committed requirement document.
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
}

/// Apply a complete scoped edit, e.g. step `marjie` replaces one sentence in its body.
pub fn edit(
    doc: &str,
    node: &super::nmk_model::NmkRequirement,
    change: &Edit,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
) -> Result<(String, String, bool)> {
    use super::data::WorkflowAgentTargetKind::{Step, Task};
    let id = node.id.rsplit('-').next().unwrap_or(&node.id);
    match change {
        Edit::AddStep { title, body } => {
            if node.kind != Task || title.trim().is_empty() || title.lines().count() != 1 {
                bail!("add-step requires a task and a one-line title");
            }
            lint(title, ledger, paths, Lint::Section)?;
            lint(body, ledger, paths, Lint::Section)?;
            let step = loop {
                let candidate = format!("{:06x}", rand::random::<u32>() & 0x00ff_ffff);
                if !doc.contains(&candidate) {
                    break candidate;
                }
            };
            let body = assign_cases(body, "", ledger, paths)?;
            Ok((
                format!(
                    "{}\n\n{STEP_OPEN}{step} {}\n{}\n",
                    doc.trim_end(),
                    title.trim(),
                    body.trim_end()
                ),
                step,
                false,
            ))
        }
        Edit::Replace { old, new } => {
            if old.is_empty() {
                if doc.is_empty() && node.kind == super::data::WorkflowAgentTargetKind::Repo {
                    lint(new, ledger, paths, Lint::Document)?;
                    return Ok((new.clone(), id.to_owned(), false));
                }
                bail!("the old fragment must contain text");
            }
            let scope = match node.kind {
                Step => step_body(doc, id).context("step not found")?,
                Task => doc
                    .split_inclusive('\n')
                    .scan(0, |offset, line| {
                        let start = *offset;
                        *offset += line.len();
                        Some((start, line))
                    })
                    .find(|(_, line)| line.starts_with(SECTION))
                    .map_or(doc, |(start, _)| &doc[..start]),
                _ => doc,
            };
            let matches = scope.match_indices(old).collect::<Vec<_>>();
            if matches.len() != 1 {
                bail!(
                    "fragment appears {} times in this node; expected exactly once",
                    matches.len()
                );
            }
            let at = matches[0].0;
            // A level-2 heading in a step or task would cut the node short.
            let rules = match node.kind {
                Step | Task => Lint::Section,
                _ => Lint::Document,
            };
            lint(new, ledger, paths, rules)?;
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
    }
}

/// Which rules a new fragment must follow.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Lint {
    /// A whole document: no generated step headings.
    Document,
    /// A step or task body: no level-2 heading at all.
    Section,
    /// A line of a verification section: also no Suite implementation detail.
    Verification,
}

/// Check new text for active ledger IDs, headings that break the node, and Suite
/// implementation detail. Example: "see c84." -> rejected; "## 背景" in a step -> rejected.
fn lint(
    fragment: &str,
    ledger: &std::collections::BTreeSet<String>,
    paths: &std::collections::BTreeSet<String>,
    rules: Lint,
) -> Result<()> {
    let verification = rules == Lint::Verification;
    for (line_no, line) in fragment.lines().enumerate() {
        let line = line.trim_start();
        if line.starts_with(SECTION) && (line.starts_with("## [") || rules != Lint::Document) {
            bail!(
                "line {} adds a level-2 heading or changes the step heading",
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
        // Paths and make targets keep their punctuation, e.g. `src/a.rs` or qa-run.
        let tokens = line
            .split(|ch: char| ch.is_whitespace() || "`'\"()[]<>,;:（），、：；".contains(ch))
            .map(|token| token.trim_end_matches(['.', '。']));
        if verification
            && tokens
                .filter(|token| !token.is_empty())
                .any(|token| paths.contains(token) || token.starts_with("qa-"))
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

/// An existing verification section without its heading, e.g. the case descriptions.
fn verification_body(body: &str) -> Vec<&str> {
    body.lines()
        .skip_while(|line| {
            line.strip_prefix("### ")
                .is_none_or(|title| title.trim() != VERIFICATION_TITLE)
        })
        .skip(1)
        .take_while(|line| !line.starts_with("### "))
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
        if let Some(title) = line.strip_prefix("### ") {
            current = title.trim() == VERIFICATION_TITLE;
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
